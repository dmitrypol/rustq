use clap::Parser;
use rustq::{Config, PING_COMMAND, PONG_RESPONSE};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpStream;
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(name = "rustq-cli")]
struct Args {
    address: Option<String>,

    #[arg(long, value_name = "PATH")]
    unixsocket: Option<PathBuf>,
}

fn main() -> io::Result<()> {
    let args = Args::parse();
    match args.unixsocket {
        Some(path) => run_unix_client(&path),
        None => run_client(&args.address.unwrap_or_else(default_address)),
    }
}

fn default_address() -> String {
    Config::default()
        .address()
        .expect("default server address is valid")
        .to_string()
}

fn run_client(address: &str) -> io::Result<()> {
    run_client_stream(TcpStream::connect(address)?)
}

#[cfg(unix)]
fn run_unix_client(path: &std::path::Path) -> io::Result<()> {
    run_client_stream(UnixStream::connect(path)?)
}

#[cfg(not(unix))]
fn run_unix_client(_path: &std::path::Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Unix sockets are not supported on this platform",
    ))
}

fn run_client_stream<S: Read + Write>(mut stream: S) -> io::Result<()> {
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
    #[cfg(unix)]
    use super::run_unix_client;
    use super::{Args, default_address, run_client};
    use clap::Parser;
    use rstest::rstest;
    use std::io::Write;
    use std::net::TcpListener;
    use std::path::PathBuf;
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
        assert_eq!(
            Args::try_parse_from(["rustq-cli", "--unixsocket", "/tmp/rustq.sock"])
                .unwrap()
                .unixsocket,
            Some(PathBuf::from("/tmp/rustq.sock"))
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

    #[cfg(unix)]
    #[test]
    fn reports_unix_socket_connection_failure() {
        let path = std::env::temp_dir().join(format!("rustq-missing-{}.sock", std::process::id()));
        assert!(run_unix_client(&path).is_err());
    }
}
