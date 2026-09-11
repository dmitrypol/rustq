use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn test_config(port: u16) -> PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("rustq-test-{}-{unique}.toml", std::process::id()));
    fs::write(&path, format!("host = \"127.0.0.1\"\nport = {port}\n")).unwrap();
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

fn stop_server(mut server: std::process::Child) {
    server.kill().unwrap();
    server.wait().unwrap();
}

#[test]
fn server_and_cli_exchange_messages() {
    let config_port = unused_port();
    let override_port = unused_port();
    let config = test_config(config_port);
    let address = format!("127.0.0.1:{override_port}");
    let server = Command::new(env!("CARGO_BIN_EXE_rustq-server"))
        .arg(&config)
        .args(["--port", &override_port.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();

    let mut probe = wait_for_server(&address);
    let cli = Command::new(env!("CARGO_BIN_EXE_rustq-cli"))
        .arg(&address)
        .output()
        .unwrap();
    assert!(cli.status.success());
    assert_eq!(cli.stdout, b"PONG\n");

    probe.write_all(b"NOPE\n").unwrap();
    let mut response = String::new();
    BufReader::new(probe).read_line(&mut response).unwrap();
    assert_eq!(response, "ERR unknown request\n");

    stop_server(server);
    fs::remove_file(config).unwrap();
}

#[test]
fn server_exits_for_invalid_config() {
    let config = std::env::temp_dir().join(format!("rustq-invalid-{}.toml", std::process::id()));
    fs::write(&config, "port = not-a-number\n").unwrap();
    let server = Command::new(env!("CARGO_BIN_EXE_rustq-server"))
        .arg(&config)
        .output()
        .unwrap();

    assert!(!server.status.success());
    fs::remove_file(config).unwrap();
}

#[test]
fn server_reports_help_and_argument_errors() {
    let help = Command::new(env!("CARGO_BIN_EXE_rustq-server"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("Usage:"));

    let invalid_port = Command::new(env!("CARGO_BIN_EXE_rustq-server"))
        .args(["--port", "not-a-port"])
        .output()
        .unwrap();
    assert!(!invalid_port.status.success());

    let unknown_option = Command::new(env!("CARGO_BIN_EXE_rustq-server"))
        .arg("--unknown")
        .output()
        .unwrap();
    assert!(!unknown_option.status.success());
}

#[test]
fn cli_reports_help_and_argument_errors() {
    let help = Command::new(env!("CARGO_BIN_EXE_rustq-cli"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("Usage:"));

    let unknown_option = Command::new(env!("CARGO_BIN_EXE_rustq-cli"))
        .arg("--unknown")
        .output()
        .unwrap();
    assert!(!unknown_option.status.success());
}

#[test]
fn server_exits_for_missing_config() {
    let config = std::env::temp_dir().join(format!(
        "rustq-missing-{}-{}.toml",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let server = Command::new(env!("CARGO_BIN_EXE_rustq-server"))
        .arg(&config)
        .output()
        .unwrap();

    assert!(!server.status.success());
    assert!(!config.exists());
}
