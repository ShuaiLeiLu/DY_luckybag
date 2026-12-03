use std::{
    fs, io,
    os::{
        fd::AsRawFd,
        unix::{fs::MetadataExt, net::UnixStream},
    },
    path::Path,
};

use socket2::Socket;

#[derive(Eq, PartialEq)]
pub(super) struct SocketIdentity(u64, u64);

impl SocketIdentity {
    pub(super) fn read(path: &Path) -> io::Result<Self> {
        let metadata = fs::symlink_metadata(path)?;
        Ok(Self(metadata.dev(), metadata.ino()))
    }
}

pub(super) struct WakeListener(UnixStream);

impl WakeListener {
    pub(super) fn signal(self) -> io::Result<()> {
        drop(self.0);
        Ok(())
    }
}

pub(super) struct ListenerSocket {
    socket: Socket,
    wake: UnixStream,
}

impl ListenerSocket {
    pub(super) fn new(socket: Socket) -> io::Result<(Self, WakeListener)> {
        socket.set_nonblocking(true)?;
        let (wake, signal) = UnixStream::pair()?;
        Ok((Self { socket, wake }, WakeListener(signal)))
    }

    pub(super) fn accept(&self) -> io::Result<Option<Socket>> {
        let mut sockets = [
            libc::pollfd {
                fd: self.wake.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: self.socket.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        loop {
            // Both descriptors remain open for the duration of this poll.
            if unsafe { libc::poll(sockets.as_mut_ptr(), sockets.len() as libc::nfds_t, -1) } < 0 {
                let error = io::Error::last_os_error();
                if error.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(error);
            }
            if sockets[0].revents != 0 {
                return Ok(None);
            }
            match self.socket.accept() {
                Ok((stream, _)) => {
                    stream.set_nonblocking(false)?;
                    return Ok(Some(stream));
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::Interrupted
                            | io::ErrorKind::ConnectionAborted
                    ) => {}
                Err(error) => return Err(error),
            }
        }
    }
}
