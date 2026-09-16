#![allow(dead_code)]

use rstest::fixture;
use std::io::{BufRead, BufReader};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, MutexGuard};
use std::thread;
use std::time::Duration;
use tempfile::TempDir;

const LOOPBACK: &str = "127.0.0.1";
const RETRIES: usize = 50;
const RETRY_DELAY: Duration = Duration::from_millis(20);
static SERVER_TEST_LOCK: Mutex<()> = Mutex::new(());

// Test server lifecycle

pub(crate) struct TestServer {
    child: Option<Child>,
    _workspace: Option<TempDir>,
}

impl TestServer {
    pub(crate) fn new(child: Child) -> Self {
        Self {
            child: Some(child),
            _workspace: None,
        }
    }

    pub(crate) fn start() -> (Self, TcpStream) {
        let workspace = tempfile::tempdir().unwrap();
        let port = unused_port();
        let monitor_port = unused_port();
        let config = workspace.path().join("config.toml");
        std::fs::write(
            &config,
            format!("host = \"127.0.0.1\"\nport = {port}\n[monitor]\nport = {monitor_port}\n"),
        )
        .unwrap();
        let child = Command::new(env!("CARGO_BIN_EXE_rustq-server"))
            .args(["--config", config.to_str().unwrap()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stream = wait_for_server(&format!("{LOOPBACK}:{port}"));
        (
            Self {
                child: Some(child),
                _workspace: Some(workspace),
            },
            stream,
        )
    }

    pub(crate) fn stop(mut self) -> std::process::Output {
        let mut child = self.child.take().unwrap();
        child.kill().unwrap();
        child.wait_with_output().unwrap()
    }

    pub(crate) fn wait_for_exit(mut self) -> std::process::Output {
        let mut child = self.child.take().unwrap();
        for _ in 0..RETRIES {
            if child.try_wait().unwrap().is_some() {
                return child.wait_with_output().unwrap();
            }
            thread::sleep(RETRY_DELAY);
        }

        child.kill().unwrap();
        let output = child.wait_with_output().unwrap();
        panic!(
            "server did not exit after SHUTDOWN; forced status: {}",
            output.status
        );
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

pub(crate) fn stop_server(server: TestServer) {
    let _ = server.stop();
}

pub(crate) fn stop_server_with_output(server: TestServer) -> std::process::Output {
    server.stop()
}

#[fixture]
pub(crate) fn serialized_server() -> MutexGuard<'static, ()> {
    SERVER_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner())
}

#[fixture]
pub(crate) fn temp_workspace() -> TempDir {
    tempfile::tempdir().unwrap()
}

pub(crate) fn test_config(directory: &Path, port: u16) -> PathBuf {
    let path = directory.join("config.toml");
    std::fs::write(&path, format!("host = \"127.0.0.1\"\nport = {port}\n")).unwrap();
    path
}

pub(crate) fn logging_config(directory: &Path, port: u16, level: &str, file: &Path) -> PathBuf {
    let path = directory.join("config.toml");
    std::fs::write(
        &path,
        format!(
            "host = \"127.0.0.1\"\nport = {port}\n[logging]\nlevel = \"{level}\"\nfile = \"{}\"\n",
            file.display()
        ),
    )
    .unwrap();
    path
}

pub(crate) fn unused_port() -> u16 {
    std::net::TcpListener::bind((LOOPBACK, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

pub(crate) fn wait_for_server(address: &str) -> TcpStream {
    for _ in 0..RETRIES {
        if let Ok(stream) = TcpStream::connect(address) {
            return stream;
        }
        thread::sleep(RETRY_DELAY);
    }
    panic!("server did not start at {address}");
}

pub(crate) fn read_response(reader: &mut BufReader<TcpStream>) -> String {
    let mut response = String::new();
    reader.read_line(&mut response).unwrap();
    response
}

#[cfg(unix)]
pub(crate) fn wait_for_unixsocket_server(path: &std::path::Path) -> std::os::unix::net::UnixStream {
    for _ in 0..RETRIES {
        if let Ok(stream) = std::os::unix::net::UnixStream::connect(path) {
            return stream;
        }
        thread::sleep(RETRY_DELAY);
    }
    panic!("server did not start at {}", path.display());
}
