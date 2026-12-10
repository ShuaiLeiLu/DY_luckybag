use std::{
    env,
    fs::{self, File, OpenOptions, TryLockError},
    io::{self, Read, Write},
    net::Shutdown,
    path::{Component, Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use socket2::{Domain, SockAddr, Socket, Type};

#[cfg(unix)]
#[path = "instance/unix.rs"]
mod platform;
#[cfg(windows)]
#[path = "instance/windows.rs"]
mod platform;

use platform::{ListenerSocket, SocketIdentity, WakeListener};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(1);
const MESSAGE_TIMEOUT: Duration = Duration::from_secs(2);
const MESSAGE_LIMIT: usize = 1 << 20;

#[derive(Deserialize)]
struct ForegroundRequest {
    #[serde(rename = "args")]
    _args: Option<Vec<Option<String>>>,
    #[serde(rename = "workingDir")]
    _working_dir: Option<String>,
    #[serde(rename = "activationToken")]
    _activation_token: Option<String>,
}

fn launch_message() -> Vec<u8> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Launch<'a> {
        args: Vec<String>,
        working_dir: &'a str,
        #[serde(skip_serializing_if = "str::is_empty")]
        activation_token: &'a str,
    }

    let args = env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let cwd = env::current_dir().unwrap_or_default();
    let token = ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"]
        .into_iter()
        .find_map(|name| env::var_os(name).filter(|value| !value.is_empty()))
        .unwrap_or_default();
    serde_json::to_vec(&Launch {
        args,
        working_dir: &cwd.to_string_lossy(),
        activation_token: &token.to_string_lossy(),
    })
    .expect("serialize the launch arguments")
}

pub(super) fn socket_path(name: &str, identifier: &str, dirs: &[PathBuf]) -> PathBuf {
    let key = if identifier.is_empty() {
        name.to_owned()
    } else {
        format!("{identifier}\n{name}")
    };
    let digest = format!("{:x}", Sha256::digest(key));
    // MyGo uses Go's Getuid, which returns -1 on Windows, and the first six digest bytes.
    #[cfg(windows)]
    let uid = -1i64;
    #[cfg(unix)]
    let uid = i64::from(unsafe { libc::getuid() });
    let name = format!("mygo-{uid}-{}.sock", &digest[..12]);
    dirs.iter()
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(|dir| clean_path(&dir.join(&name)))
        .find(|path| path.to_str().is_some_and(|path| path.len() < 100))
        .unwrap_or_else(|| clean_path(&PathBuf::from("/tmp").join(name)))
}

pub(super) fn desktop_profile_paths(
    local_app_data: Option<&Path>,
    temp: &Path,
) -> (PathBuf, String) {
    let local_app_data = local_app_data.filter(|path| !path.as_os_str().is_empty());
    let webview = clean_path(&local_app_data.unwrap_or(temp).join("ZhisuanLocal/WebView2"));
    // Only the WebView used the temporary directory in the Go desktop.
    let profile = local_app_data
        .filter(|path| path.is_absolute())
        .map(|path| desktop_profile_id(&path.join("ZhisuanLocal"), temp))
        .unwrap_or_default();
    (webview, profile)
}

pub(super) fn window_pin_path(app_data: Option<&Path>) -> Option<PathBuf> {
    app_data
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(|dir| clean_path(&dir.join("ZhisuanLocal").join("window-topmost")))
}

fn desktop_profile_id(root: &Path, temp: &Path) -> String {
    let root = clean_path(root);
    let temp = clean_temp_path(temp);
    #[cfg(unix)]
    let profile = format!("{}\n{}", root.display(), temp.display());
    #[cfg(windows)]
    let profile: String = format!("{}\n{}", root.display(), temp.display())
        .chars()
        .map(|character| match character {
            '/' => '\\',
            // Go lowercases each rune to a single code point.
            character => character.to_lowercase().next().unwrap_or(character),
        })
        .collect();
    format!("{:x}", Sha256::digest(profile))
}

fn clean_temp_path(temp: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        use std::path::Prefix;

        let mut components = temp.components();
        if let Some(Component::Prefix(prefix)) = components.next()
            && matches!(prefix.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..))
            && components.all(|component| matches!(component, Component::RootDir))
        {
            // Go's TempDir strips the trailing separator of a bare network share.
            return PathBuf::from(prefix.as_os_str());
        }
    }
    clean_path(temp)
}

fn clean_path(path: &Path) -> PathBuf {
    let mut clean = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => (),
            Component::ParentDir => match clean.components().next_back() {
                Some(Component::Normal(_)) => {
                    clean.pop();
                }
                Some(Component::RootDir) => (),
                _ => clean.push(component),
            },
            _ => clean.push(component),
        }
    }
    if clean.as_os_str().is_empty() {
        clean.push(".");
    }
    clean
}

pub(super) struct Instance {
    socket: PathBuf,
    address: SockAddr,
    _lock: File,
    listener: Option<Listener>,
}

struct Listener {
    stop: Arc<AtomicBool>,
    wake: WakeListener,
    identity: Option<SocketIdentity>,
    worker: JoinHandle<()>,
}

impl Instance {
    pub(super) fn acquire(
        socket: PathBuf,
        allow_foreground: impl FnOnce(),
    ) -> io::Result<Option<Self>> {
        let address = SockAddr::unix(&socket)?;
        let mut delay = Duration::from_millis(5);
        loop {
            if let Ok(stream) = connect(&address) {
                allow_foreground();
                forward(stream);
                return Ok(None);
            }
            let lock = open_lock(&socket.with_extension("lock"))?;
            match try_lock(&lock) {
                Ok(()) => {
                    return Ok(Some(Self {
                        socket,
                        address,
                        _lock: lock,
                        listener: None,
                    }));
                }
                Err(TryLockError::Error(error)) => return Err(error),
                Err(TryLockError::WouldBlock) => (),
            }
            drop(lock);
            thread::sleep(delay);
            delay = (delay * 2).min(Duration::from_millis(100));
        }
    }

    pub(super) fn listen(
        &mut self,
        on_activate: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<()> {
        if self.listener.is_some() {
            return Ok(());
        }
        let socket = Socket::new(Domain::UNIX, Type::STREAM, None)?;
        let _ = fs::remove_file(&self.socket);
        socket.bind(&self.address)?;
        let identity = SocketIdentity::read(&self.socket).ok();
        let registered = socket.listen(16).and_then(|()| ListenerSocket::new(socket));
        let (socket, wake) = match registered {
            Ok(pair) => pair,
            Err(error) => {
                self.remove_owned_socket(identity);
                return Err(error);
            }
        };
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let on_activate = Arc::new(on_activate);
        let worker = thread::Builder::new().spawn(move || {
            while let Ok(Some(mut stream)) = socket.accept() {
                if stopped.load(Ordering::Acquire) {
                    break;
                }
                let (stopped, on_activate) = (stopped.clone(), on_activate.clone());
                let _ = thread::Builder::new().spawn(move || {
                    if read_activation(&mut stream) && !stopped.load(Ordering::Acquire) {
                        on_activate();
                    }
                });
            }
        });
        let worker = match worker {
            Ok(worker) => worker,
            Err(error) => {
                self.remove_owned_socket(identity);
                return Err(error);
            }
        };
        self.listener = Some(Listener {
            stop,
            wake,
            identity,
            worker,
        });
        Ok(())
    }

    pub(super) fn stop_listening(&mut self) {
        if let Some(Listener {
            stop,
            wake,
            identity,
            worker,
        }) = self.listener.take()
        {
            stop.store(true, Ordering::Release);
            if let Err(error) = wake.signal()
                && !worker.is_finished()
            {
                eprintln!("无法结束工作台实例监听（{error}）");
                return;
            }
            let _ = worker.join();
            self.remove_owned_socket(identity);
        }
    }

    fn remove_owned_socket(&self, identity: Option<SocketIdentity>) {
        if let Some(identity) = identity
            && SocketIdentity::read(&self.socket).is_ok_and(|current| current == identity)
        {
            let _ = fs::remove_file(&self.socket);
        }
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        self.stop_listening();
    }
}

fn connect(address: &SockAddr) -> io::Result<Socket> {
    let socket = Socket::new(Domain::UNIX, Type::STREAM, None)?;
    socket.connect_timeout(address, CONNECT_TIMEOUT)?;
    Ok(socket)
}

fn forward(mut stream: Socket) {
    let message = launch_message();
    let deadline = Instant::now() + MESSAGE_TIMEOUT;
    let _ = stream.set_write_timeout(Some(MESSAGE_TIMEOUT));
    let _ = stream.write_all(&message);
    let _ = stream.shutdown(Shutdown::Write);
    let mut discarded = [0; 256];
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero()
            || stream.set_read_timeout(Some(remaining)).is_err()
            || !stream.read(&mut discarded).is_ok_and(|count| count > 0)
        {
            break;
        }
    }
}

fn open_lock(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};

        options.share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;

        options.mode(0o600);
    }
    options.open(path)
}

#[cfg(not(windows))]
fn try_lock(file: &File) -> Result<(), TryLockError> {
    file.try_lock()
}

#[cfg(windows)]
fn try_lock(file: &File) -> Result<(), TryLockError> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::{
        Foundation::ERROR_LOCK_VIOLATION,
        Storage::FileSystem::{LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY, LockFileEx},
        System::IO::OVERLAPPED,
    };

    // MyGo locks the first byte and keeps its handle open until the process exits.
    let mut offset = OVERLAPPED::default();
    let locked = unsafe {
        LockFileEx(
            file.as_raw_handle(),
            LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY,
            0,
            1,
            0,
            &mut offset,
        )
    };
    if locked != 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(ERROR_LOCK_VIOLATION as i32) {
        Err(TryLockError::WouldBlock)
    } else {
        Err(TryLockError::Error(error))
    }
}

fn read_activation(stream: &mut Socket) -> bool {
    let deadline = Instant::now() + MESSAGE_TIMEOUT;
    let mut data = Vec::with_capacity(128);
    let mut buffer = [0_u8; 4096];
    while data.len() < MESSAGE_LIMIT {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() || stream.set_read_timeout(Some(remaining)).is_err() {
            return false;
        }
        let count = buffer.len().min(MESSAGE_LIMIT - data.len());
        match stream.read(&mut buffer[..count]) {
            Ok(0) => break,
            Ok(count) => data.extend_from_slice(&buffer[..count]),
            Err(_) => return false,
        }
    }
    let root = data
        .iter()
        .copied()
        .find(|byte| !byte.is_ascii_whitespace());
    matches!(root, Some(b'{' | b'n'))
        && serde_json::from_slice::<Option<ForegroundRequest>>(&data).is_ok()
}

#[cfg(test)]
mod tests;
