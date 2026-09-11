use rustq::{Config, respond};
use std::env;
use std::io::{self, BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;

const STARTUP_BANNER: &str = r"  ____            ___
 |  _ \ _   _ ___/ _ \ _   _  ___
 | |_) | | | / __| | | | | | |/ _ \
 |  _ <| |_| \__ \ |_| | |_| |  __/
 |_| \_\__,_|___/\__\_\__,_|\___|";

fn main() -> io::Result<()> {
    let config_path = env::args()
        .nth(1)
        .unwrap_or_else(|| "config.toml".to_owned());
    run_server(&config_path)
}

fn run_server(config_path: &str) -> io::Result<()> {
    let config = Config::load(&config_path)?;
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
    use super::serve_connections;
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
}
