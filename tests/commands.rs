use std::io::{BufReader, Write};

mod utils;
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
