use assert_cmd::Command;
use predicates::prelude::*;
use rstest::{fixture, rstest};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command as ProcessCommand, Output, Stdio};
use std::sync::{Mutex, MutexGuard};
use std::thread;
use std::time::Duration;
use tempfile::{NamedTempFile, TempDir, tempdir};

static SERVER_TEST_LOCK: Mutex<()> = Mutex::new(());

#[fixture]
fn serialized_server() -> MutexGuard<'static, ()> {
    SERVER_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner())
}

#[fixture]
fn temp_workspace() -> TempDir {
    tempdir().unwrap()
}

fn test_config(directory: &Path, port: u16) -> PathBuf {
    let path = directory.join("config.toml");
    fs::write(&path, format!("host = \"127.0.0.1\"\nport = {port}\n")).unwrap();
    path
}

fn logging_config(directory: &Path, port: u16, level: &str, file: &Path) -> PathBuf {
    let path = directory.join("config.toml");
    fs::write(
        &path,
        format!(
            "host = \"127.0.0.1\"\nport = {port}\n[logging]\nlevel = \"{level}\"\nfile = \"{}\"\n",
            file.display()
        ),
    )
    .unwrap();
    path
}

fn unused_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn wait_for_server(address: &str) -> TcpStream {
    for _ in 0..50 {
        if let Ok(stream) = TcpStream::connect(address) {
            return stream;
        }
        thread::sleep(Duration::from_millis(20));
    }
    panic!("server did not start at {address}");
}

#[cfg(unix)]
fn wait_for_unixsocket_server(path: &Path) -> UnixStream {
    for _ in 0..50 {
        if let Ok(stream) = UnixStream::connect(path) {
            return stream;
        }
        thread::sleep(Duration::from_millis(20));
    }
    panic!("server did not start at {}", path.display());
}

struct TestServer {
    child: Option<Child>,
}

impl TestServer {
    fn new(child: Child) -> Self {
        Self { child: Some(child) }
    }

    fn stop(mut self) -> Output {
        let mut child = self.child.take().unwrap();
        child.kill().unwrap();
        child.wait_with_output().unwrap()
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

fn stop_server(server: TestServer) {
    let _ = server.stop();
}

fn stop_server_with_output(server: TestServer) -> Output {
    server.stop()
}

#[rstest]
fn server_and_cli_exchange_messages(
    serialized_server: MutexGuard<'static, ()>,
    temp_workspace: TempDir,
) {
    let _serialized_server = serialized_server;
    let config_port = unused_port();
    let override_port = unused_port();
    let config = test_config(temp_workspace.path(), config_port);
    let address = format!("127.0.0.1:{override_port}");
    let server = TestServer::new(
        ProcessCommand::new(env!("CARGO_BIN_EXE_rustq-server"))
            .args(["--config", config.to_str().unwrap()])
            .args(["--port", &override_port.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );

    let mut probe = wait_for_server(&address);
    let mut cli = ProcessCommand::new(env!("CARGO_BIN_EXE_rustq-cli"))
        .args(["--host", "127.0.0.1", "--port", &override_port.to_string()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    cli.stdin.take().unwrap().write_all(b"PING\n").unwrap();
    let cli = cli.wait_with_output().unwrap();
    assert!(cli.status.success());
    assert_eq!(
        cli.stdout,
        format!("127.0.0.1:{override_port}> PONG\n127.0.0.1:{override_port}> ").as_bytes()
    );

    probe.write_all(b"NOPE\n").unwrap();
    let mut response = String::new();
    BufReader::new(probe).read_line(&mut response).unwrap();
    assert_eq!(response, "ERR unknown request\n");

    stop_server(server);
}

#[rstest]
fn cli_executes_positional_commands(
    serialized_server: MutexGuard<'static, ()>,
    temp_workspace: TempDir,
) {
    let _serialized_server = serialized_server;
    let port = unused_port();
    let config = test_config(temp_workspace.path(), port);
    let server = TestServer::new(
        ProcessCommand::new(env!("CARGO_BIN_EXE_rustq-server"))
            .args(["--config", config.to_str().unwrap()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let _probe = wait_for_server(&format!("127.0.0.1:{port}"));

    Command::cargo_bin("rustq-cli")
        .unwrap()
        .args(["--port", &port.to_string(), "ping", "PING"])
        .assert()
        .success()
        .stdout(predicate::eq("PONG\nPONG\n"));

    stop_server(server);
}

#[test]
fn server_exits_for_invalid_config() {
    let config = NamedTempFile::new().unwrap();
    fs::write(config.path(), "port = not-a-number\n").unwrap();

    Command::cargo_bin("rustq-server")
        .unwrap()
        .args(["--config", config.path().to_str().unwrap()])
        .assert()
        .failure();
}

#[rstest]
#[case("rustq-server")]
#[case("rustq-cli")]
fn binaries_report_help(#[case] binary: &str) {
    Command::cargo_bin(binary)
        .unwrap()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("Usage:"));
}

#[rstest]
#[case("rustq-server", &["--port", "not-a-port"])]
#[case("rustq-server", &["--unknown"])]
#[case("rustq-cli", &["--unknown"])]
fn binaries_reject_invalid_arguments(#[case] binary: &str, #[case] arguments: &[&str]) {
    Command::cargo_bin(binary)
        .unwrap()
        .args(arguments)
        .assert()
        .failure();
}

#[rstest]
fn server_exits_for_missing_config(temp_workspace: TempDir) {
    let config = temp_workspace.path().join("missing.toml");
    let server = ProcessCommand::new(env!("CARGO_BIN_EXE_rustq-server"))
        .args(["--config", config.to_str().unwrap()])
        .output()
        .unwrap();

    assert!(!server.status.success());
    assert!(!config.exists());
}

#[rstest]
fn server_logs_to_terminal_by_default(
    serialized_server: MutexGuard<'static, ()>,
    temp_workspace: TempDir,
) {
    let _serialized_server = serialized_server;
    let port = unused_port();
    let config = test_config(temp_workspace.path(), port);
    let server = TestServer::new(
        ProcessCommand::new(env!("CARGO_BIN_EXE_rustq-server"))
            .args(["--config", config.to_str().unwrap()])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );

    let probe = wait_for_server(&format!("127.0.0.1:{port}"));
    drop(probe);
    let output = stop_server_with_output(server);
    let terminal_output = String::from_utf8_lossy(&output.stdout);
    assert!(terminal_output.contains("____"));
    assert!(terminal_output.contains("rustq-server listening"));
    assert!(output.stderr.is_empty());
}

#[rstest]
fn server_logs_only_to_file_when_configured(
    serialized_server: MutexGuard<'static, ()>,
    temp_workspace: TempDir,
) {
    let _serialized_server = serialized_server;
    let port = unused_port();
    let log = temp_workspace.path().join("server.log");
    let config = logging_config(temp_workspace.path(), port, "info", &log);
    let server = TestServer::new(
        ProcessCommand::new(env!("CARGO_BIN_EXE_rustq-server"))
            .args(["--config", config.to_str().unwrap()])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );

    let probe = wait_for_server(&format!("127.0.0.1:{port}"));
    drop(probe);
    let output = stop_server_with_output(server);
    let log_contents = fs::read_to_string(&log).unwrap();
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());
    assert!(log_contents.contains("rustq-server listening"));
}

#[rstest]
fn server_log_level_filters_info_messages(
    serialized_server: MutexGuard<'static, ()>,
    temp_workspace: TempDir,
) {
    let _serialized_server = serialized_server;
    let port = unused_port();
    let log = temp_workspace.path().join("server.log");
    let config = logging_config(temp_workspace.path(), port, "warn", &log);
    let server = TestServer::new(
        ProcessCommand::new(env!("CARGO_BIN_EXE_rustq-server"))
            .args(["--config", config.to_str().unwrap()])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );

    let probe = wait_for_server(&format!("127.0.0.1:{port}"));
    drop(probe);
    let _output = stop_server_with_output(server);
    let log_contents = fs::read_to_string(&log).unwrap();
    assert!(!log_contents.contains("rustq-server listening"));
}

#[rstest]
fn command_line_log_level_overrides_config(
    serialized_server: MutexGuard<'static, ()>,
    temp_workspace: TempDir,
) {
    let _serialized_server = serialized_server;
    let port = unused_port();
    let log = temp_workspace.path().join("server.log");
    let config = logging_config(temp_workspace.path(), port, "warn", &log);
    let server = TestServer::new(
        ProcessCommand::new(env!("CARGO_BIN_EXE_rustq-server"))
            .args(["--config", config.to_str().unwrap(), "--log-level", "info"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );

    let probe = wait_for_server(&format!("127.0.0.1:{port}"));
    drop(probe);
    let _output = stop_server_with_output(server);
    let log_contents = fs::read_to_string(&log).unwrap();
    assert!(log_contents.contains("rustq-server listening"));
}

#[rstest]
fn command_line_log_file_overrides_configured_file(
    serialized_server: MutexGuard<'static, ()>,
    temp_workspace: TempDir,
) {
    let _serialized_server = serialized_server;
    let port = unused_port();
    let configured_log = temp_workspace.path().join("configured.log");
    let override_log = temp_workspace.path().join("override.log");
    let config = logging_config(temp_workspace.path(), port, "info", &configured_log);
    let server = TestServer::new(
        ProcessCommand::new(env!("CARGO_BIN_EXE_rustq-server"))
            .args([
                "--config",
                config.to_str().unwrap(),
                "--log-file",
                override_log.to_str().unwrap(),
                "--daemonize=false",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );

    let probe = wait_for_server(&format!("127.0.0.1:{port}"));
    drop(probe);
    let _output = stop_server_with_output(server);

    assert!(
        fs::read_to_string(&override_log)
            .unwrap()
            .contains("rustq-server listening")
    );
    assert!(!configured_log.exists());
}

#[rstest]
fn server_rejects_invalid_command_line_log_level(temp_workspace: TempDir) {
    let config = test_config(temp_workspace.path(), unused_port());
    let server = ProcessCommand::new(env!("CARGO_BIN_EXE_rustq-server"))
        .args([
            "--config",
            config.to_str().unwrap(),
            "--log-level",
            "verbose",
        ])
        .output()
        .unwrap();

    assert!(!server.status.success());
}

#[cfg(unix)]
#[rstest]
fn server_accepts_unix_socket_connections(
    serialized_server: MutexGuard<'static, ()>,
    temp_workspace: TempDir,
) {
    let _serialized_server = serialized_server;
    let tcp_port = unused_port();
    let socket = temp_workspace.path().join("rustq.sock");
    let config = temp_workspace.path().join("config.toml");
    fs::write(
        &config,
        format!(
            "host = \"127.0.0.1\"\nport = {tcp_port}\nunixsocket = \"{}\"\n",
            socket.display()
        ),
    )
    .unwrap();

    let server = TestServer::new(
        ProcessCommand::new(env!("CARGO_BIN_EXE_rustq-server"))
            .args(["--config", config.to_str().unwrap()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let mut socket_probe = wait_for_unixsocket_server(&socket);
    socket_probe.write_all(b"PING\n").unwrap();
    let mut response = String::new();
    BufReader::new(socket_probe)
        .read_line(&mut response)
        .unwrap();
    assert_eq!(response, "PONG\n");

    Command::cargo_bin("rustq-cli")
        .unwrap()
        .args(["--unixsocket", socket.to_str().unwrap()])
        .write_stdin("PING\n")
        .assert()
        .success()
        .stdout(predicate::str::starts_with(format!(
            "{}> ",
            socket.display()
        )))
        .stdout(predicate::str::contains("PONG\n"));

    Command::cargo_bin("rustq-cli")
        .unwrap()
        .args(["--unixsocket", socket.to_str().unwrap(), "ping"])
        .assert()
        .success()
        .stdout(predicate::eq("PONG\n"));

    stop_server(server);
}

#[cfg(unix)]
#[rstest]
fn server_unixsocket_flag_overrides_config(
    serialized_server: MutexGuard<'static, ()>,
    temp_workspace: TempDir,
) {
    let _serialized_server = serialized_server;
    let tcp_port = unused_port();
    let socket = temp_workspace.path().join("override.sock");
    let config = test_config(temp_workspace.path(), tcp_port);

    let server = TestServer::new(
        ProcessCommand::new(env!("CARGO_BIN_EXE_rustq-server"))
            .args([
                "--config",
                config.to_str().unwrap(),
                "--unixsocket",
                socket.to_str().unwrap(),
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let mut connection = wait_for_unixsocket_server(&socket);
    connection.write_all(b"PING\n").unwrap();
    let mut response = String::new();
    BufReader::new(connection).read_line(&mut response).unwrap();
    assert_eq!(response, "PONG\n");

    stop_server(server);
}
