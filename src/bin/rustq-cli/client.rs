use rustq::PONG_RESPONSE;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpStream;
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

pub(super) enum Endpoint {
    Tcp(String),
    #[cfg(unix)]
    Unix(PathBuf),
}

pub(super) enum ConnectedStream {
    Tcp(TcpStream),
    #[cfg(unix)]
    Unix(UnixStream),
}

impl Endpoint {
    pub(super) fn display_name(&self) -> String {
        match self {
            Self::Tcp(address) => address.clone(),
            #[cfg(unix)]
            Self::Unix(path) => path.display().to_string(),
        }
    }

    pub(super) fn connect(&self) -> io::Result<ConnectedStream> {
        match self {
            Self::Tcp(address) => TcpStream::connect(address).map(ConnectedStream::Tcp),
            #[cfg(unix)]
            Self::Unix(path) => UnixStream::connect(path).map(ConnectedStream::Unix),
        }
    }
}

impl Read for ConnectedStream {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Tcp(stream) => stream.read(buffer),
            #[cfg(unix)]
            Self::Unix(stream) => stream.read(buffer),
        }
    }
}

impl Write for ConnectedStream {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        match self {
            Self::Tcp(stream) => stream.write(buffer),
            #[cfg(unix)]
            Self::Unix(stream) => stream.write(buffer),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Tcp(stream) => stream.flush(),
            #[cfg(unix)]
            Self::Unix(stream) => stream.flush(),
        }
    }
}

pub(super) struct Client<S: ClientConnection> {
    stream: S,
    reader: BufReader<S>,
}

pub(super) trait ClientConnection: Read + Write {
    fn try_clone(&self) -> io::Result<Self>
    where
        Self: Sized;
}

impl ClientConnection for TcpStream {
    fn try_clone(&self) -> io::Result<Self> {
        TcpStream::try_clone(self)
    }
}

impl ClientConnection for ConnectedStream {
    fn try_clone(&self) -> io::Result<Self> {
        match self {
            Self::Tcp(stream) => stream.try_clone().map(Self::Tcp),
            #[cfg(unix)]
            Self::Unix(stream) => stream.try_clone().map(Self::Unix),
        }
    }
}

#[cfg(unix)]
impl ClientConnection for UnixStream {
    fn try_clone(&self) -> io::Result<Self> {
        UnixStream::try_clone(self)
    }
}

impl<S: ClientConnection> Client<S> {
    pub(super) fn connect(stream: S) -> io::Result<Self> {
        let reader = BufReader::new(stream.try_clone()?);
        Ok(Self { stream, reader })
    }

    pub(super) fn execute(&mut self, command: &str) -> io::Result<String> {
        let mut request = command.trim_end().to_owned();
        request.push('\n');
        self.stream.write_all(request.as_bytes())?;
        self.stream.flush()?;

        let mut response = String::new();
        if self.reader.read_line(&mut response)? == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "server closed the connection",
            ));
        }
        if response.trim_end() != PONG_RESPONSE {
            return Err(io::Error::new(
                io::ErrorKind::ConnectionAborted,
                format!("unexpected server response: {response:?}"),
            ));
        }
        Ok(response)
    }
}

#[cfg(test)]
mod tests {
    use super::{Client, Endpoint};
    use std::io::{BufRead, BufReader, Write};
    use std::net::{TcpListener, TcpStream};
    use std::thread;

    #[test]
    fn normalizes_command_terminators() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut command = String::new();
            BufReader::new(stream.try_clone().unwrap())
                .read_line(&mut command)
                .unwrap();
            assert_eq!(command, "PING\n");
            stream.write_all(b"PONG\n").unwrap();
        });
        let mut client = Client::connect(TcpStream::connect(address).unwrap()).unwrap();
        assert_eq!(client.execute("PING\n").unwrap(), "PONG\n");
        server.join().unwrap();
    }

    #[test]
    fn reports_an_unexpected_response() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(b"NOPE\n").unwrap();
        });
        let mut client = Client::connect(TcpStream::connect(address).unwrap()).unwrap();
        assert_eq!(
            client.execute("PING").unwrap_err().kind(),
            std::io::ErrorKind::ConnectionAborted
        );
        server.join().unwrap();
    }

    #[test]
    fn reports_a_closed_connection() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (_stream, _) = listener.accept().unwrap();
        });
        let mut client = Client::connect(TcpStream::connect(address).unwrap()).unwrap();
        assert!(matches!(
            client.execute("PING").unwrap_err().kind(),
            std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::ConnectionReset
        ));
        server.join().unwrap();
    }

    #[test]
    fn displays_tcp_endpoints() {
        assert_eq!(
            Endpoint::Tcp("127.0.0.1:1234".to_owned()).display_name(),
            "127.0.0.1:1234"
        );
    }
}
