use assert_cmd::Command;
use predicates::prelude::*;
use rstest::rstest;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Command as ProcessCommand, Stdio};
use std::sync::MutexGuard;
use tempfile::{NamedTempFile, TempDir};

mod utils;
use utils::{
    TestServer, logging_config, serialized_server, stop_server, stop_server_with_output,
    temp_workspace, test_config, unused_port, wait_for_server, wait_for_unixsocket_server,
};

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
fn shutdown_stops_tcp_server(serialized_server: MutexGuard<'static, ()>, temp_workspace: TempDir) {
    let _serialized_server = serialized_server;
    let port = unused_port();
    let address = format!("127.0.0.1:{port}");
    let config = test_config(temp_workspace.path(), port);
    let server = TestServer::new(
        ProcessCommand::new(env!("CARGO_BIN_EXE_rustq-server"))
            .args(["--config", config.to_str().unwrap()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let mut stream = wait_for_server(&address);
    let mut reader = BufReader::new(stream.try_clone().unwrap());

    stream.write_all(b"SHUTDOWN\n").unwrap();

    let mut response = String::new();
    reader.read_line(&mut response).unwrap();
    assert_eq!(response, "OK\n");
    response.clear();
    assert_eq!(reader.read_line(&mut response).unwrap(), 0);
    drop(stream);
    drop(reader);

    let output = server.wait_for_exit();
    assert!(output.status.success());
    assert!(TcpStream::connect(address).is_err());
}

#[rstest]
fn maxclients_zero_refuses_connections(
    serialized_server: MutexGuard<'static, ()>,
    temp_workspace: TempDir,
) {
    let _serialized_server = serialized_server;
    let port = unused_port();
    let address = format!("127.0.0.1:{port}");
    let config = temp_workspace.path().join("config.toml");
    fs::write(&config, format!("host = \"127.0.0.1\"\nport = {port}\n")).unwrap();
    let server = TestServer::new(
        ProcessCommand::new(env!("CARGO_BIN_EXE_rustq-server"))
            .args(["--config", config.to_str().unwrap(), "--maxclients", "0"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );

    let mut connection = wait_for_server(&address);
    connection
        .set_read_timeout(Some(std::time::Duration::from_secs(1)))
        .unwrap();
    connection.write_all(b"PING\n").unwrap();
    let mut response = [0_u8; 1];
    let result = connection.read(&mut response);
    assert!(matches!(result, Err(_) | Ok(0)));

    stop_server(server);
}

#[cfg(unix)]
#[rstest]
fn shutdown_over_unix_socket_stops_all_listeners(
    serialized_server: MutexGuard<'static, ()>,
    temp_workspace: TempDir,
) {
    let _serialized_server = serialized_server;
    let tcp_port = unused_port();
    let tcp_address = format!("127.0.0.1:{tcp_port}");
    let socket = temp_workspace.path().join("shutdown.sock");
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
    let mut stream = wait_for_unixsocket_server(&socket);
    let mut reader = BufReader::new(stream.try_clone().unwrap());

    stream.write_all(b"SHUTDOWN\n").unwrap();

    let mut response = String::new();
    reader.read_line(&mut response).unwrap();
    assert_eq!(response, "OK\n");
    response.clear();
    assert_eq!(reader.read_line(&mut response).unwrap(), 0);
    drop(stream);
    drop(reader);

    let output = server.wait_for_exit();
    assert!(output.status.success());
    assert!(TcpStream::connect(tcp_address).is_err());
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
#[case("rustq-cli", &["--maxclients", "42"])]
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
