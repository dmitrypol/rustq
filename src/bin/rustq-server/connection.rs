use rustq::respond;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpStream;
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::thread;
use tracing::{error, warn};

pub(super) trait ClientStream: Read + Write + Send + Sized + 'static {
    fn try_clone(&self) -> io::Result<Self>;
}

impl ClientStream for TcpStream {
    fn try_clone(&self) -> io::Result<Self> {
        TcpStream::try_clone(self)
    }
}

#[cfg(unix)]
impl ClientStream for UnixStream {
    fn try_clone(&self) -> io::Result<Self> {
        UnixStream::try_clone(self)
    }
}

pub(super) fn serve_connections<I, S>(streams: I) -> io::Result<()>
where
    I: IntoIterator<Item = io::Result<S>>,
    S: ClientStream,
{
    for stream in streams {
        match stream {
            Ok(stream) => {
                thread::spawn(|| {
                    if let Err(error) = handle_client(stream) {
                        error!(%error, "client connection failed");
                    }
                });
            }
            Err(error) => warn!(%error, "failed to accept client"),
        }
    }
    Ok(())
}

pub(super) fn handle_client<S: ClientStream>(mut stream: S) -> io::Result<()> {
    let _client_guard = rustq::stats::ClientGuard::new();
    let reader_stream = stream.try_clone()?;
    for line in BufReader::new(reader_stream).lines() {
        let line = line?;
        rustq::stats::Stats::record_command();
        if let Some(response) = respond(&line) {
            writeln!(stream, "{response}")?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{handle_client, serve_connections};
    use std::io::{BufRead, BufReader, Write};
    use std::net::{TcpListener, TcpStream};
    use std::thread;

    #[test]
    fn handles_client_requests() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            handle_client(stream)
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
    }

    #[test]
    fn handles_accept_errors_without_stopping() {
        let errors: Vec<std::io::Result<TcpStream>> =
            vec![Err(std::io::Error::other("accept failed"))];
        assert!(serve_connections(errors).is_ok());
    }
}
