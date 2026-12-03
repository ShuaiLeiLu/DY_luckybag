use std::{
    fs::OpenOptions,
    io,
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, AsRawSocket, FromRawHandle, OwnedHandle},
    },
    path::Path,
    ptr,
    sync::Arc,
};

use socket2::Socket;
use windows_sys::Win32::{
    Foundation::{WAIT_FAILED, WAIT_OBJECT_0},
    Networking::WinSock::{
        FD_ACCEPT, WSAEnumNetworkEvents, WSAEventSelect, WSAGetLastError, WSANETWORKEVENTS,
    },
    Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE,
        FILE_SHARE_READ, FILE_SHARE_WRITE, GetFileInformationByHandle,
    },
    System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects},
};

#[derive(Eq, PartialEq)]
pub(super) struct SocketIdentity(u32, u32, u32);

impl SocketIdentity {
    pub(super) fn read(path: &Path) -> io::Result<Self> {
        let file = OpenOptions::new()
            .access_mode(0)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // AF_UNIX binds a reparse point, so the handle identifies the entry itself.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(
            info.dwVolumeSerialNumber,
            info.nFileIndexHigh,
            info.nFileIndexLow,
        ))
    }
}

pub(super) struct WakeListener(Arc<OwnedHandle>);

impl WakeListener {
    pub(super) fn signal(self) -> io::Result<()> {
        if unsafe { SetEvent(self.0.as_raw_handle()) } == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
}

pub(super) struct ListenerSocket {
    socket: Socket,
    wake: Arc<OwnedHandle>,
    ready: OwnedHandle,
}

impl ListenerSocket {
    pub(super) fn new(socket: Socket) -> io::Result<(Self, WakeListener)> {
        let wake = Arc::new(event()?);
        let ready = event()?;
        if unsafe {
            WSAEventSelect(
                socket.as_raw_socket() as usize,
                ready.as_raw_handle() as isize,
                FD_ACCEPT as i32,
            )
        } != 0
        {
            return Err(socket_error());
        }
        let signal = WakeListener(wake.clone());
        Ok((
            Self {
                socket,
                wake,
                ready,
            },
            signal,
        ))
    }

    pub(super) fn accept(&self) -> io::Result<Option<Socket>> {
        let handles = [self.wake.as_raw_handle(), self.ready.as_raw_handle()];
        loop {
            // The stop event is first so it wins when a connection and shutdown arrive together.
            match unsafe {
                WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, INFINITE)
            } {
                WAIT_OBJECT_0 => return Ok(None),
                WAIT_FAILED => return Err(io::Error::last_os_error()),
                ready if ready == WAIT_OBJECT_0 + 1 => (),
                _ => return Err(io::Error::other("unexpected instance listener wait result")),
            }
            let mut networks = WSANETWORKEVENTS::default();
            // Enumerating the network events resets the event and the provider record together.
            if unsafe {
                WSAEnumNetworkEvents(
                    self.socket.as_raw_socket() as usize,
                    self.ready.as_raw_handle() as isize,
                    &mut networks,
                )
            } != 0
            {
                return Err(socket_error());
            }
            match self.socket.accept() {
                Ok((stream, _)) => {
                    // Accepted sockets inherit event selection and nonblocking mode.
                    if unsafe { WSAEventSelect(stream.as_raw_socket() as usize, 0, 0) } != 0 {
                        return Err(socket_error());
                    }
                    stream.set_nonblocking(false)?;
                    return Ok(Some(stream));
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::Interrupted
                            | io::ErrorKind::ConnectionAborted
                            | io::ErrorKind::ConnectionReset
                    ) => {}
                Err(error) => return Err(error),
            }
        }
    }
}

fn event() -> io::Result<OwnedHandle> {
    let handle = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
    if handle.is_null() {
        Err(io::Error::last_os_error())
    } else {
        Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
    }
}

fn socket_error() -> io::Error {
    io::Error::from_raw_os_error(unsafe { WSAGetLastError() })
}
