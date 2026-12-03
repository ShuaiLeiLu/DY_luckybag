use std::{
    env,
    io::{self, BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    thread,
};

use super::{STILL_WAITING, TempDirectory, WAIT};
use crate::instance::Instance;

const SOCKET_ENV: &str = "ZHISUAN_INSTANCE_TEST_SOCKET";
const EVENT_PREFIX: &str = "instance-fixture:";

struct Process {
    child: Child,
    input: ChildStdin,
    events: Receiver<String>,
}

impl Process {
    fn spawn(path: &Path) -> Self {
        let mut child = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "instance::tests::processes::instance_fixture_child",
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(SOCKET_ENV, path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (sent, events) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Some((_, event)) = line.split_once(EVENT_PREFIX)
                    && sent.send(event.trim().to_owned()).is_err()
                {
                    break;
                }
            }
        });
        Self {
            child,
            input,
            events,
        }
    }

    fn expect(&self, expected: &str) {
        assert_eq!(self.events.recv_timeout(WAIT).unwrap(), expected);
    }

    fn tell(&mut self, action: &str) {
        writeln!(self.input, "{action}").unwrap();
        self.input.flush().unwrap();
    }

    fn finished(&mut self) {
        self.expect("exit");
        assert!(self.child.wait().unwrap().success());
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
#[ignore = "executed in a subprocess by the single-instance handoff test"]
fn instance_fixture_child() {
    let socket = PathBuf::from(env::var_os(SOCKET_ENV).unwrap());
    println!("{EVENT_PREFIX} trying");
    if let Some(mut instance) = Instance::acquire(socket, || {}).unwrap() {
        instance
            .listen(|| println!("{EVENT_PREFIX} activation"))
            .unwrap();
        println!("{EVENT_PREFIX} listening");
        let mut input = io::stdin().lock().lines();
        assert_eq!(input.next().unwrap().unwrap(), "stop");
        instance.stop_listening();
        println!("{EVENT_PREFIX} stopped");
        assert_eq!(input.next().unwrap().unwrap(), "exit");
    } else {
        println!("{EVENT_PREFIX} forwarded");
    }
    println!("{EVENT_PREFIX} exit");
}

#[test]
fn different_processes_forward_activations_and_wait_for_the_owner_to_exit() {
    let temp = TempDirectory::new();
    let socket = temp.socket();
    let mut first = Process::spawn(&socket);
    first.expect("trying");
    first.expect("listening");

    let mut duplicate = Process::spawn(&socket);
    duplicate.expect("trying");
    duplicate.expect("forwarded");
    first.expect("activation");
    duplicate.finished();

    first.tell("stop");
    first.expect("stopped");
    assert!(!socket.exists());
    let mut second = Process::spawn(&socket);
    second.expect("trying");
    assert!(matches!(
        second.events.recv_timeout(STILL_WAITING),
        Err(RecvTimeoutError::Timeout)
    ));
    first.tell("exit");
    first.finished();

    second.expect("listening");
    second.tell("stop");
    second.expect("stopped");
    second.tell("exit");
    second.finished();
    assert!(socket.with_extension("lock").is_file());
}
