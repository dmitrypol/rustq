use clap::Parser;
use rustq::{Config, respond};
use std::io::{self, BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;

const STARTUP_BANNER: &str = r"  ____            ___
 |  _ \ _   _ ___/ _ \ _   _  ___
 | |_) | | | / __| | | | | | |/ _ \
 |  _ <| |_| \__ \ |_| | |_| |  __/
 |_| \_\__,_|___/\__\_\__,_|\___|";

#[derive(Debug, Parser, PartialEq, Eq)]
#[command(name = "rustq-server")]
struct Args {
    #[arg(default_value = "config.toml")]
    config_path: String,

    #[arg(long)]
    port: Option<u16>,
}

fn main() -> io::Result<()> {
    let args = Args::parse();
    run_server(&args.config_path, args.port)
}

fn run_server(config_path: &str, port_override: Option<u16>) -> io::Result<()> {
    let mut config = Config::load(config_path)?;
    if let Some(port) = port_override {
        config.set_port(port);
    }
    let listener = TcpListener::bind(config.address()?)?;
    println!("{STARTUP_BANNER}");
    eprintln!("rustq-server listening on {}", listener.local_addr()?);

    serve_connections(listener.incoming())
}

fn serve_connections<I>(streams: I) -> io::Result<()>
where
    I: IntoIterator<Item = io::Result<TcpStream>>,
{
    for stream in streams {
        match stream {
            Ok(stream) => {
                thread::spawn(|| {
                    if let Err(error) = handle_client(stream) {
                        eprintln!("client connection failed: {error}");
                    }
                });
            }
            Err(error) => eprintln!("failed to accept client: {error}"),
        }
    }
    Ok(())
}

fn handle_client(mut stream: TcpStream) -> io::Result<()> {
    let reader_stream = stream.try_clone()?;
    let reader = BufReader::new(reader_stream);
    for line in reader.lines() {
        let line = line?;
        if let Some(response) = respond(&line) {
            writeln!(stream, "{response}")?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Args, serve_connections};
    use clap::Parser;
    use std::io::{BufRead, BufReader, Write};
    use std::net::{TcpListener, TcpStream};
    use std::thread;

    #[test]
    fn serves_requests_and_handles_accept_errors() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            serve_connections(vec![Ok(stream)])
        });
        let mut client = TcpStream::connect(address).unwrap();
        client.write_all(b"PING\nNOPE\n").unwrap();
        let mut reader = BufReader::new(client);
        let mut response = String::new();
        reader.read_line(&mut response).unwrap();
        assert_eq!(response, "PONG\n");
        response.clear();
        reader.read_line(&mut response).unwrap();
        assert_eq!(response, "ERR unknown request\n");
        drop(reader);
        assert!(server.join().unwrap().is_ok());

        assert!(serve_connections(vec![Err(std::io::Error::other("accept failed"))]).is_ok());
    }

    #[test]
    fn parses_config_and_port_arguments() {
        assert_eq!(
            Args::try_parse_from([
                "rustq-server".to_owned(),
                "custom.toml".to_owned(),
                "--port".to_owned(),
                "4321".to_owned()
            ])
            .unwrap(),
            Args {
                config_path: "custom.toml".to_owned(),
                port: Some(4321),
            }
        );
        assert_eq!(
            Args::try_parse_from(["rustq-server".to_owned(), "--port=4321".to_owned()]).unwrap(),
            Args {
                config_path: "config.toml".to_owned(),
                port: Some(4321),
            }
        );
        assert_eq!(
            Args::try_parse_from(["rustq-server".to_owned()]).unwrap(),
            Args {
                config_path: "config.toml".to_owned(),
                port: None,
            }
        );
    }

    #[test]
    fn rejects_invalid_arguments() {
        assert!(Args::try_parse_from(["rustq-server".to_owned(), "--port".to_owned()]).is_err());
        assert!(
            Args::try_parse_from([
                "rustq-server".to_owned(),
                "--port".to_owned(),
                "bad".to_owned()
            ])
            .is_err()
        );
        assert!(Args::try_parse_from(["rustq-server".to_owned(), "--unknown".to_owned()]).is_err());
        assert!(
            Args::try_parse_from([
                "rustq-server".to_owned(),
                "one.toml".to_owned(),
                "two.toml".to_owned()
            ])
            .is_err()
        );
        assert!(
            Args::try_parse_from([
                "rustq-server".to_owned(),
                "--port".to_owned(),
                "65536".to_owned()
            ])
            .is_err()
        );
    }
}
