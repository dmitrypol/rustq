use clap::Parser;
use rustq::{PING_COMMAND, PONG_RESPONSE};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpStream;
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(name = "rustq-cli")]
struct Args {
    #[arg(short = 'H', long, default_value = "127.0.0.1")]
    host: String,

    #[arg(short = 'p', long, default_value_t = 1234)]
    port: u16,

    #[arg(short = 'u', long, value_name = "PATH")]
    unixsocket: Option<PathBuf>,
}

fn main() -> io::Result<()> {
    let args = Args::parse();
    match args.unixsocket {
        Some(path) => run_unix_client(&path),
        None => run_client(&format!("{}:{}", args.host, args.port)),
    }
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
    use super::{Args, run_client};
    use clap::Parser;
    use rstest::rstest;
    use std::io::Write;
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::thread;

    #[test]
    fn uses_the_shared_default_address() {
        let defaults = Args::try_parse_from(["rustq-cli"]).unwrap();
        assert_eq!(defaults.host, "127.0.0.1");
        assert_eq!(defaults.port, 1234);
        assert_eq!(
            Args::try_parse_from(["rustq-cli", "--host", "127.0.0.1", "--port", "4321"])
                .unwrap()
                .host,
            "127.0.0.1"
        );
        assert_eq!(
            Args::try_parse_from(["rustq-cli", "--port", "4321"])
                .unwrap()
                .port,
            4321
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
