use std::io::{BufReader, Write};

mod utils;
use assert_cmd::Command;
use predicates::prelude::*;
use utils::{TestServer, read_response};

#[test]
fn executes_multiple_commands_over_one_connection() {
    let (_server, mut stream) = TestServer::start();
    let mut reader = BufReader::new(stream.try_clone().unwrap());

    stream
        .write_all(b"PING\nECHO hello integration\nNOPE\n")
        .unwrap();

    assert_eq!(read_response(&mut reader), "PONG\n");
    assert_eq!(read_response(&mut reader), "hello integration\n");
    assert_eq!(read_response(&mut reader), "ERR unknown request\n");
}

#[test]
fn commands_are_case_insensitive() {
    let (_server, mut stream) = TestServer::start();
    let mut reader = BufReader::new(stream.try_clone().unwrap());

    stream.write_all(b"pInG\neChO RustQ\n").unwrap();

    assert_eq!(read_response(&mut reader), "PONG\n");
    assert_eq!(read_response(&mut reader), "RustQ\n");
}

#[test]
fn help_lists_registered_commands() {
    let (_server, mut stream) = TestServer::start();
    let mut reader = BufReader::new(stream.try_clone().unwrap());

    stream.write_all(b"HELP\n").unwrap();

    let response = read_response(&mut reader);
    let entries = response.trim_end().split(" | ").collect::<Vec<_>>();
    assert!(!entries.is_empty());
    assert!(entries.iter().all(|entry| entry.contains(" - ")));
}

#[test]
fn cli_prints_help_commands_on_separate_lines() {
    let (_server, stream) = TestServer::start();
    let port = stream.peer_addr().unwrap().port();

    Command::cargo_bin("rustq-cli")
        .unwrap()
        .args(["--port", &port.to_string(), "help"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "INFO - Show server, client, and command statistics\n",
        ));
}

#[test]
fn info_reports_server_client_and_command_sections() {
    let (_server, mut stream) = TestServer::start();
    let mut reader = BufReader::new(stream.try_clone().unwrap());

    stream.write_all(b"INFO\n").unwrap();

    let response = read_response(&mut reader);
    assert!(response.contains("# Server"));
    assert!(response.contains("# Clients"));
    assert!(response.contains("# Stats"));
    assert!(response.contains("rustq_version:"));
    assert!(response.contains("connected_clients:"));
    assert!(response.contains("total_commands_processed:"));
}
