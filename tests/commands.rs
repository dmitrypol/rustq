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

    assert_eq!(
        read_response(&mut reader),
        "PING - Check whether the server is reachable | ECHO <text...> - Echo the provided text | HELP - List available commands and their usage\n"
    );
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
        .stdout(predicate::eq(
            "PING - Check whether the server is reachable\nECHO <text...> - Echo the provided text\nHELP - List available commands and their usage\n",
        ));
}
