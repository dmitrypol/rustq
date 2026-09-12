use clap::Parser;
use rustq::{Config, PING_COMMAND, PONG_RESPONSE};
use std::io::{self, BufRead, BufReader, Write};
use std::net::TcpStream;

#[derive(Debug, Parser)]
#[command(name = "rustq-cli")]
struct Args {
    address: Option<String>,
}

fn main() -> io::Result<()> {
    let address = Args::parse().address.unwrap_or_else(default_address);
    run_client(&address)
}

fn default_address() -> String {
    Config::default()
        .address()
        .expect("default server address is valid")
        .to_string()
}

fn run_client(address: &str) -> io::Result<()> {
    let mut stream = TcpStream::connect(&address)?;
    stream.write_all(PING_COMMAND.as_bytes())?;
    stream.flush()?;

    let mut response = String::new();
    BufReader::new(stream).read_line(&mut response)?;
    if response.trim_end() == PONG_RESPONSE {
        print!("{response}");
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::ConnectionAborted,
            format!("unexpected server response: {response:?}"),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{Args, default_address, run_client};
    use clap::Parser;
    use rstest::rstest;
    use std::io::Write;
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn uses_the_shared_default_address() {
        assert_eq!(default_address(), "127.0.0.1:1234");
        assert_eq!(Args::try_parse_from(["rustq-cli"]).unwrap().address, None);
        assert_eq!(
            Args::try_parse_from(["rustq-cli", "127.0.0.1:4321"])
                .unwrap()
                .address,
            Some("127.0.0.1:4321".to_owned())
        );
    }

    #[rstest]
    #[case(b"PONG\n", true)]
    #[case(b"NOPE\n", false)]
    fn validates_server_responses(#[case] response: &'static [u8], #[case] succeeds: bool) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(response).unwrap();
        });

        assert_eq!(run_client(&address.to_string()).is_ok(), succeeds);
        server.join().unwrap();
    }

    #[test]
    fn reports_connection_failure() {
        assert!(run_client("127.0.0.1:1").is_err());
    }
}
