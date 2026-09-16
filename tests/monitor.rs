use rstest::rstest;
use std::fs;
use std::io::{Read, Write};
use std::process::{Command as ProcessCommand, Stdio};
use std::sync::MutexGuard;
use tempfile::TempDir;

mod utils;
use utils::{
    TestServer, serialized_server, stop_server, temp_workspace, unused_port, wait_for_server,
};

#[rstest]
fn info_endpoint_reports_server_stats(
    serialized_server: MutexGuard<'static, ()>,
    temp_workspace: TempDir,
) {
    let _serialized_server = serialized_server;
    let command_port = unused_port();
    let monitor_port = unused_port();
    let monitor_address = format!("127.0.0.1:{monitor_port}");
    let config = temp_workspace.path().join("config.toml");
    fs::write(
        &config,
        format!("host = \"127.0.0.1\"\nport = {command_port}\n[monitor]\nport = {monitor_port}\n"),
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

    let mut monitor = wait_for_server(&monitor_address);
    monitor
        .write_all(b"GET /info HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .unwrap();
    let mut response = String::new();
    monitor.read_to_string(&mut response).unwrap();

    assert!(response.starts_with("HTTP/1.1 200 OK\r\n"));
    assert!(response.contains("Content-Type: application/json\r\n"));
    assert!(response.contains("\"uptime_in_seconds\":"));
    assert!(response.contains("\"connected_clients\":"));
    assert!(response.contains("\"total_commands_processed\":"));

    stop_server(server);
}
