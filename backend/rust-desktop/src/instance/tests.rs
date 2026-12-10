#[cfg(windows)]
use super::socket_path;
use super::{Instance, desktop_profile_id, desktop_profile_paths, window_pin_path};
use serde_json::Value;
use socket2::{Domain, SockAddr, Socket, Type};
use std::{
    fs::{self, File, TryLockError},
    io::{self, Read, Write},
    net::Shutdown,
    path::{Path, PathBuf},
    sync::{
        Arc, Barrier,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::Duration,
};

const WAIT: Duration = Duration::from_secs(3);
const STILL_WAITING: Duration = Duration::from_millis(150);
const WITHOUT_WAITING_ON_PARTIAL_MESSAGE: Duration = Duration::from_millis(700);
static TEMP_ID: AtomicUsize = AtomicUsize::new(0);

struct TempDirectory(PathBuf);

impl TempDirectory {
    fn new() -> Self {
        loop {
            let sequence = TEMP_ID.fetch_add(1, Ordering::Relaxed);
            let directory =
                std::env::temp_dir().join(format!("qhi{:x}-{sequence:x}", std::process::id()));
            match fs::create_dir(&directory) {
                Ok(()) => return Self(directory),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("could not create the instance test directory: {error}"),
            }
        }
    }

    fn socket(&self) -> PathBuf {
        self.0.join("workspace.sock")
    }
}

impl Drop for TempDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn desktop_uses_the_original_webview_folder_when_local_app_data_is_unavailable() {
    #[cfg(windows)]
    let temp = Path::new(r"C:\Users\Alice\Temp");
    #[cfg(not(windows))]
    let temp = Path::new("/tmp");
    let expected = temp.join("ZhisuanLocal").join("WebView2");
    for local in [None, Some(Path::new(""))] {
        assert_eq!(
            desktop_profile_paths(local, temp),
            (expected.clone(), String::new())
        );
    }
    let relative = Path::new("Profiles").join("..").join("Local");
    let (webview, profile) = desktop_profile_paths(Some(&relative), temp);
    assert_eq!(
        webview,
        Path::new("Local").join("ZhisuanLocal").join("WebView2")
    );
    assert!(profile.is_empty());

    let local = temp.join("Local");
    let (webview, profile) = desktop_profile_paths(Some(&local), temp);
    assert_eq!(webview, local.join("ZhisuanLocal").join("WebView2"));
    assert_eq!(
        profile,
        desktop_profile_id(&local.join("ZhisuanLocal"), temp)
    );
}

#[test]
fn the_window_pin_accepts_the_original_appdata_paths() {
    let data = TempDirectory::new();
    let suffix = Path::new("ZhisuanLocal").join("window-topmost");
    assert_eq!(window_pin_path(None), None);
    assert_eq!(window_pin_path(Some(Path::new(""))), None);
    assert_eq!(window_pin_path(Some(&data.0)), Some(data.0.join(&suffix)));
    let relative = Path::new("old").join("..").join("roaming");
    assert_eq!(
        window_pin_path(Some(&relative)),
        Some(Path::new("roaming").join(suffix))
    );
}

#[test]
#[cfg(windows)]
fn desktop_profile_matches_go_for_lexical_paths_and_windows_case_mapping() {
    for (root, temp, expected) in [
        (
            "İΟΣ",
            "Temp",
            "5d59f3b67ff0a4e3ddea9a6186d19ecb88510b35a59278bad37a68248923ce4a",
        ),
        (
            "Users/Alice/AppData/Local/ZhisuanLocal",
            "Users/Alice/AppData/Local/Temp",
            "9c60c113a1c4f086096a9643da8d4028d04f67df5d26ad6364926ba929d12de4",
        ),
        (
            "Users/ALICE/AppData/Local/Old/../ZhisuanLocal",
            "Users/Alice/AppData/Local/Temp/./Session/..",
            "9c60c113a1c4f086096a9643da8d4028d04f67df5d26ad6364926ba929d12de4",
        ),
        (
            "Users/İΟΣ/AppData/Local/ZhisuanLocal",
            "Users/İΟΣ/AppData/Local/Temp",
            "cbbe2e945628d957eb7fafb6345553372a949bf2ae161fb2736d0ca7a672c075",
        ),
        (
            "Users/Alice/AppData/Local/ZhisuanLocal",
            "",
            "252f593838da9c25366ae131671f89139ac0e98523ece0d758ea8dcf62631fbb",
        ),
    ] {
        assert_eq!(
            desktop_profile_id(Path::new(root), Path::new(temp)),
            expected,
            "{root} and {temp}"
        );
    }
}

#[test]
#[cfg(target_os = "windows")]
fn desktop_profile_matches_go_for_drive_and_unc_paths() {
    assert_eq!(
        desktop_profile_id(
            Path::new(r"C:\Users\Żółć\AppData\..\ZhisuanLocal"),
            Path::new(r"\\Server\Share\"),
        ),
        "a1f79a7f88d75a85a2abde6aa25807d50846d642aea94942f8cc1086c97306ec"
    );
    assert_eq!(
        desktop_profile_id(
            Path::new(r"C:/Users/Alice/AppData/Temp/../Local/ZhisuanLocal"),
            Path::new(r"C:\Users\Alice\AppData\Local\TEMP\"),
        ),
        "dde287086c30b564cf505c18ddb8bbdf28a7f4e74f185619024b1f3363fc5db8"
    );
}

#[test]
#[cfg(windows)]
fn windows_socket_name_and_path_limit_match_the_packaged_go_client() {
    let metadata: Value = serde_json::from_str(include_str!("../../../../desktop.json")).unwrap();
    let name = metadata["name"].as_str().unwrap();
    let identifier = metadata["identifier"].as_str().unwrap();
    let file = "mygo--1-c891437ebcba.sock";
    let exact_root = PathBuf::from("x".repeat(99 - file.len() - 1));
    let too_long = PathBuf::from(format!("{}x", exact_root.display()));
    let too_long_utf8 = PathBuf::from("汉".repeat(27));
    let short_root = PathBuf::from("run");

    assert_eq!(
        socket_path(name, identifier, std::slice::from_ref(&exact_root)),
        exact_root.join(file)
    );
    assert_eq!(
        socket_path(
            name,
            identifier,
            &[PathBuf::new(), too_long, too_long_utf8, short_root.clone()],
        ),
        short_root.join(file)
    );
    assert_eq!(
        socket_path(name, identifier, &[]),
        [std::path::MAIN_SEPARATOR_STR, "tmp", file]
            .iter()
            .collect::<PathBuf>()
    );
    assert_eq!(
        socket_path(
            name,
            identifier,
            &[PathBuf::from("outer")
                .join(&exact_root)
                .join("..")
                .join("..")
                .join("run")]
        ),
        short_root.join(file)
    );
    assert_eq!(
        socket_path(name, "", std::slice::from_ref(&short_root)),
        short_root.join("mygo--1-c174e9eacc1a.sock")
    );
}

#[test]
fn a_duplicate_launch_activates_the_primary_and_passes_foreground_permission() {
    let temp = TempDirectory::new();
    let path = temp.socket();
    let mut primary = Instance::acquire(path.clone(), || panic!("expected to own the lock"))
        .unwrap()
        .unwrap();
    let (activation, activated) = mpsc::channel();
    let foreground_grants = Arc::new(AtomicUsize::new(0));
    let observed_grants = foreground_grants.clone();
    primary
        .listen(move || {
            activation
                .send(observed_grants.load(Ordering::Acquire))
                .unwrap()
        })
        .unwrap();

    for count in 1..=2 {
        let duplicate = Instance::acquire(path.clone(), || {
            foreground_grants.fetch_add(1, Ordering::Release);
        })
        .unwrap();
        assert!(duplicate.is_none());
        assert_eq!(activated.recv_timeout(WAIT).unwrap(), count);
    }
    assert!(matches!(
        activated.try_recv(),
        Err(mpsc::TryRecvError::Empty)
    ));
}

#[test]
fn a_duplicate_launch_waits_until_the_activation_is_queued() {
    let temp = TempDirectory::new();
    let path = temp.socket();
    let mut primary = Instance::acquire(path.clone(), || {}).unwrap().unwrap();
    let (reader, reading) = mpsc::channel();
    let allow_queueing = Arc::new(Barrier::new(2));
    primary
        .listen({
            let allow_queueing = allow_queueing.clone();
            move || {
                reader.send(()).unwrap();
                allow_queueing.wait();
            }
        })
        .unwrap();
    let (forwarded, result) = mpsc::channel();
    let duplicate = thread::spawn(move || {
        forwarded
            .send(Instance::acquire(path, || {}).unwrap().is_none())
            .unwrap();
    });
    reading.recv_timeout(WAIT).unwrap();
    let before_queueing = result.recv_timeout(STILL_WAITING);
    allow_queueing.wait();
    duplicate.join().unwrap();
    assert!(matches!(before_queueing, Err(RecvTimeoutError::Timeout)));
    assert!(result.recv_timeout(WAIT).unwrap());
}

#[test]
fn an_unfinished_activation_does_not_block_another_launch() {
    let temp = TempDirectory::new();
    let path = temp.socket();
    let mut primary = Instance::acquire(path.clone(), || {}).unwrap().unwrap();
    let (activation, activated) = mpsc::channel();
    primary
        .listen(move || activation.send(()).unwrap())
        .unwrap();
    let mut unfinished = super::connect(&SockAddr::unix(&path).unwrap()).unwrap();
    unfinished.write_all(br#"{"args":"#).unwrap();
    let duplicate = thread::spawn(move || Instance::acquire(path, || {}).unwrap().is_none());
    let result = activated.recv_timeout(WITHOUT_WAITING_ON_PARTIAL_MESSAGE);
    drop(unfinished);
    assert!(duplicate.join().unwrap());
    result.expect("the complete launch should activate the window while the other is still open");
}

#[test]
fn listener_shutdown_does_not_wait_for_an_unfinished_activation() {
    let temp = TempDirectory::new();
    let path = temp.socket();
    let mut primary = Instance::acquire(path.clone(), || {}).unwrap().unwrap();
    let (activation, activated) = mpsc::channel();
    primary
        .listen(move || {
            let _ = activation.send(());
        })
        .unwrap();
    let mut unfinished = super::connect(&SockAddr::unix(&path).unwrap()).unwrap();
    unfinished.set_send_buffer_size(4096).unwrap();
    unfinished.set_write_timeout(Some(WAIT)).unwrap();
    unfinished.write_all(br#"{"workingDir":"#).unwrap();
    // Exceed the send buffer so the listener has accepted the connection and read from it.
    unfinished.write_all(&vec![b' '; 128 * 1024]).unwrap();
    let start = std::time::Instant::now();
    primary.stop_listening();
    assert!(start.elapsed() < WITHOUT_WAITING_ON_PARTIAL_MESSAGE);
    assert!(!path.exists());
    let _ = unfinished.write_all(br#""fixture"}"#);
    let _ = unfinished.shutdown(Shutdown::Write);
    assert!(activated.recv_timeout(STILL_WAITING).is_err());
}

#[test]
fn a_complete_activation_at_the_read_limit_does_not_wait_for_socket_eof() {
    let temp = TempDirectory::new();
    let path = temp.socket();
    let mut primary = Instance::acquire(path.clone(), || {}).unwrap().unwrap();
    let (activation, activated) = mpsc::channel();
    primary
        .listen(move || activation.send(()).unwrap())
        .unwrap();
    let mut stream = super::connect(&SockAddr::unix(&path).unwrap()).unwrap();
    stream.set_write_timeout(Some(WAIT)).unwrap();
    let mut message = vec![b' '; super::MESSAGE_LIMIT];
    message[..2].copy_from_slice(b"{}");
    stream.write_all(&message).unwrap();
    activated
        .recv_timeout(WITHOUT_WAITING_ON_PARTIAL_MESSAGE)
        .expect("MyGo reads no further after the message limit");
}

#[test]
fn an_original_listener_without_a_lock_file_still_receives_the_launch() {
    let temp = TempDirectory::new();
    let path = temp.socket();
    let old_listener = Socket::new(Domain::UNIX, Type::STREAM, None).unwrap();
    old_listener.bind(&SockAddr::unix(&path).unwrap()).unwrap();
    old_listener.listen(1).unwrap();
    let (received, message) = mpsc::channel();
    let old_instance = thread::spawn(move || {
        let (mut connection, _) = old_listener.accept().unwrap();
        connection.set_read_timeout(Some(WAIT)).unwrap();
        let mut data = Vec::new();
        connection.read_to_end(&mut data).unwrap();
        received.send(data).unwrap();
    });

    let foreground_grants = AtomicUsize::new(0);
    assert!(
        Instance::acquire(path.clone(), || {
            foreground_grants.fetch_add(1, Ordering::Relaxed);
        })
        .unwrap()
        .is_none()
    );
    let forwarded: Value = serde_json::from_slice(&message.recv_timeout(WAIT).unwrap()).unwrap();
    let args: Vec<_> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    assert_eq!(forwarded["args"], serde_json::json!(args));
    assert_eq!(
        forwarded["workingDir"],
        std::env::current_dir().unwrap().to_string_lossy().as_ref()
    );
    let expected_token = ["XDG_ACTIVATION_TOKEN", "DESKTOP_STARTUP_ID"]
        .into_iter()
        .find_map(|name| std::env::var_os(name).filter(|value| !value.is_empty()));
    assert_eq!(
        forwarded.get("activationToken").and_then(Value::as_str),
        expected_token
            .as_deref()
            .map(|token| token.to_string_lossy())
            .as_deref()
    );
    assert_eq!(foreground_grants.load(Ordering::Relaxed), 1);
    assert!(!path.with_extension("lock").exists());
    old_instance.join().unwrap();
}

#[cfg(windows)]
#[test]
fn the_windows_lock_uses_the_original_first_byte_and_cannot_be_replaced() {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::{
        Storage::FileSystem::{LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY, LockFileEx},
        System::IO::OVERLAPPED,
    };

    let temp = TempDirectory::new();
    let path = temp.socket().with_extension("lock");
    let adjacent = super::open_lock(&path).unwrap();
    let mut offset = OVERLAPPED::default();
    offset.Anonymous.Anonymous.Offset = 1;
    assert_ne!(
        unsafe {
            LockFileEx(
                adjacent.as_raw_handle(),
                LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY,
                0,
                1,
                0,
                &mut offset,
            )
        },
        0
    );

    let primary = super::open_lock(&path).unwrap();
    super::try_lock(&primary).unwrap();
    let duplicate = super::open_lock(&path).unwrap();
    assert!(matches!(
        super::try_lock(&duplicate),
        Err(TryLockError::WouldBlock)
    ));
    assert!(fs::remove_file(&path).is_err());
    drop(primary);
    super::try_lock(&duplicate).unwrap();
    drop(duplicate);
    drop(adjacent);
    fs::remove_file(path).unwrap();
}

#[test]
fn the_lock_survives_startup_and_listener_shutdown_until_the_owner_exits() {
    let temp = TempDirectory::new();
    let path = temp.socket();
    let mut primary = Instance::acquire(path.clone(), || panic!("expected to own the lock"))
        .unwrap()
        .unwrap();
    let other_handle = File::options()
        .read(true)
        .write(true)
        .open(path.with_extension("lock"))
        .unwrap();
    assert!(matches!(
        other_handle.try_lock(),
        Err(TryLockError::WouldBlock)
    ));
    drop(other_handle);

    let (activation, activated) = mpsc::channel();
    let (startup_result, startup_complete) = mpsc::channel();
    let startup = thread::spawn({
        let path = path.clone();
        move || {
            let launch = Instance::acquire(path, || {}).map(|instance| instance.is_none());
            startup_result.send(launch).unwrap();
        }
    });
    assert!(matches!(
        startup_complete.recv_timeout(STILL_WAITING),
        Err(RecvTimeoutError::Timeout)
    ));
    primary
        .listen(move || activation.send(()).unwrap())
        .unwrap();
    activated.recv_timeout(WAIT).unwrap();
    assert!(startup_complete.recv_timeout(WAIT).unwrap().unwrap());
    startup.join().unwrap();

    primary.stop_listening();
    assert!(!path.exists());
    let (handoff_result, handoff_complete) = mpsc::channel();
    let reloader = thread::spawn({
        let path = path.clone();
        move || {
            let launch = Instance::acquire(path, || {}).map(|instance| instance.is_some());
            handoff_result.send(launch).unwrap();
        }
    });
    assert!(matches!(
        handoff_complete.recv_timeout(STILL_WAITING),
        Err(RecvTimeoutError::Timeout)
    ));
    drop(primary);
    assert!(handoff_complete.recv_timeout(WAIT).unwrap().unwrap());
    reloader.join().unwrap();
    assert!(path.with_extension("lock").exists());
    assert!(
        Instance::acquire(path, || panic!("expected to own the lock"))
            .unwrap()
            .is_some()
    );
}

fn send_legacy_message(path: &Path, message: &[u8]) {
    let address = SockAddr::unix(path).unwrap();
    let mut stream = Socket::new(Domain::UNIX, Type::STREAM, None).unwrap();
    stream.connect_timeout(&address, WAIT).unwrap();
    stream.set_write_timeout(Some(WAIT)).unwrap();
    stream.set_read_timeout(Some(WAIT)).unwrap();
    stream.write_all(message).unwrap();
    stream.shutdown(Shutdown::Write).unwrap();
    io::copy(&mut stream, &mut io::sink()).unwrap();
}

#[test]
fn a_stale_socket_is_replaced_and_only_valid_launch_messages_activate_the_window() {
    let temp = TempDirectory::new();
    let path = temp.socket();
    let stale = Socket::new(Domain::UNIX, Type::STREAM, None).unwrap();
    stale.bind(&SockAddr::unix(&path).unwrap()).unwrap();
    drop(stale);
    assert!(path.exists());

    let mut primary = Instance::acquire(path.clone(), || panic!("expected to own the lock"))
        .unwrap()
        .unwrap();
    let (activation, activated) = mpsc::channel();
    primary
        .listen(move || activation.send(()).unwrap())
        .unwrap();
    for malformed in [
        b"" as &[u8],
        b"[]",
        b"invalid",
        b"{} trailing",
        br#"{"args":42}"#,
        br#"{"workingDir":false}"#,
        br#"{"activationToken":[]}"#,
    ] {
        send_legacy_message(&path, malformed);
        assert!(matches!(
            activated.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
    }
    send_legacy_message(
        &path,
        br#"{"args":["--opened-twice"],"workingDir":"fixture","activationToken":""}"#,
    );
    activated.recv_timeout(WAIT).unwrap();
    drop(primary);
    assert!(!path.exists());
}

#[cfg(unix)]
#[test]
fn shutting_down_an_old_listener_leaves_the_replacement_socket_intact() {
    let temp = TempDirectory::new();
    let path = temp.socket();
    let mut primary = Instance::acquire(path.clone(), || {}).unwrap().unwrap();
    primary.listen(|| {}).unwrap();

    let previous = path.with_file_name("original.sock");
    fs::rename(&path, &previous).unwrap();
    let current = SockAddr::unix(&path).unwrap();
    let replacement = Socket::new(Domain::UNIX, Type::STREAM, None).unwrap();
    replacement.bind(&current).unwrap();
    replacement.listen(1).unwrap();
    replacement.set_nonblocking(true).unwrap();

    let (stopped, done) = mpsc::channel();
    let worker = thread::spawn(move || {
        primary.stop_listening();
        stopped.send(()).unwrap();
    });
    let stopped = done.recv_timeout(WAIT);
    if stopped.is_err() {
        // Unblock an old implementation that is still accepting on the renamed path.
        let _ = super::connect(&SockAddr::unix(&previous).unwrap());
    }
    worker.join().unwrap();
    stopped.expect("shutdown waited on the replacement listener");
    assert!(path.exists());
    assert!(super::connect(&SockAddr::unix(&previous).unwrap()).is_err());
    assert_eq!(
        replacement.accept().unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
    let _client = super::connect(&current).unwrap();
    replacement.accept().unwrap();
}

#[cfg(windows)]
#[test]
fn windows_wait_accepts_connections_and_stops_with_no_peer_connection() {
    let socket = Socket::new(Domain::IPV4, Type::STREAM, None).unwrap();
    let local = std::net::SocketAddrV4::new(std::net::Ipv4Addr::LOCALHOST, 0);
    socket.bind(&SockAddr::from(local)).unwrap();
    socket.listen(1).unwrap();
    let address = socket.local_addr().unwrap().as_socket().unwrap();
    let (socket, wake) = super::ListenerSocket::new(socket).unwrap();
    let (result, received) = mpsc::channel();
    let worker = thread::spawn(move || {
        for _ in 0..2 {
            let mut connection = socket.accept().unwrap().unwrap();
            connection.set_read_timeout(Some(WAIT)).unwrap();
            let mut data = [0];
            connection.read_exact(&mut data).unwrap();
            result.send(Some(data[0])).unwrap();
        }
        assert!(socket.accept().unwrap().is_none());
        result.send(None).unwrap();
    });
    for value in [7, 9] {
        let mut client = std::net::TcpStream::connect_timeout(&address, WAIT).unwrap();
        client.write_all(&[value]).unwrap();
        assert_eq!(received.recv_timeout(WAIT).unwrap(), Some(value));
    }
    wake.signal().unwrap();
    assert_eq!(received.recv_timeout(WAIT).unwrap(), None);
    worker.join().unwrap();
}

#[cfg(windows)]
#[test]
fn windows_socket_cleanup_checks_the_file_identity() {
    let temp = TempDirectory::new();
    let path = temp.socket();
    fs::write(&path, "original").unwrap();
    let identity = super::SocketIdentity::read(&path).unwrap();
    let moved = path.with_file_name("moved.sock");
    fs::rename(&path, &moved).unwrap();
    fs::write(&path, "replacement").unwrap();
    assert!(super::SocketIdentity::read(&moved).unwrap() == identity);
    assert!(super::SocketIdentity::read(&path).unwrap() != identity);
}

mod processes;
