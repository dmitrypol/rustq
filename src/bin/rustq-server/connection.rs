use rustq::{Response, respond};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpStream;
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::Duration;
use tracing::{error, warn};

const MAX_COMMAND_LENGTH: usize = 64 * 1024;
const MAX_COMMAND_READ_LENGTH: u64 = (MAX_COMMAND_LENGTH + "\r\n".len()) as u64;
const ACCEPT_RETRY_DELAY: Duration = Duration::from_millis(10);

#[derive(Clone)]
pub(super) struct ConnectionLimiter {
    /// Maximum number of handlers that may be active at once.
    maxclients: u64,
    /// Number of permits currently held by live client handlers.
    active: Arc<AtomicU64>,
}

impl ConnectionLimiter {
    pub(super) fn new(maxclients: u64) -> Self {
        Self {
            maxclients,
            active: Arc::new(AtomicU64::new(0)),
        }
    }

    fn try_acquire(&self) -> Option<ConnectionPermit> {
        let mut active = self.active.load(Ordering::Relaxed);
        loop {
            if active >= self.maxclients {
                return None;
            }
            match self.active.compare_exchange_weak(
                active,
                active + 1,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => return Some(ConnectionPermit(self.active.clone())),
                Err(updated) => active = updated,
            }
        }
    }
}

/// RAII permit for one active client connection.
///
/// Dropping the permit releases the slot, including when a handler exits
/// because of an I/O or protocol error.
struct ConnectionPermit(Arc<AtomicU64>);

impl Drop for ConnectionPermit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

#[derive(Clone, Default)]
pub(super) struct ShutdownToken {
    requested: Arc<AtomicBool>,
}

impl ShutdownToken {
    pub(super) fn request(&self) {
        self.requested.store(true, Ordering::Relaxed);
    }

    pub(super) fn is_requested(&self) -> bool {
        self.requested.load(Ordering::Relaxed)
    }
}

pub(super) trait ClientStream: Read + Write + Send + Sized + 'static {
    fn try_clone(&self) -> io::Result<Self>;
    fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()>;
}

impl ClientStream for TcpStream {
    fn try_clone(&self) -> io::Result<Self> {
        TcpStream::try_clone(self)
    }

    fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
        TcpStream::set_nonblocking(self, nonblocking)
    }
}

#[cfg(unix)]
impl ClientStream for UnixStream {
    fn try_clone(&self) -> io::Result<Self> {
        UnixStream::try_clone(self)
    }

    fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
        UnixStream::set_nonblocking(self, nonblocking)
    }
}

#[cfg(test)]
pub(super) fn serve_connections<I, S>(streams: I, shutdown: ShutdownToken) -> io::Result<()>
where
    I: IntoIterator<Item = io::Result<S>>,
    S: ClientStream,
{
    serve_connections_with_limit(streams, shutdown, ConnectionLimiter::new(u64::MAX))
}

pub(super) fn serve_connections_with_limit<I, S>(
    streams: I,
    shutdown: ShutdownToken,
    limiter: ConnectionLimiter,
) -> io::Result<()>
where
    I: IntoIterator<Item = io::Result<S>>,
    S: ClientStream,
{
    let mut streams = streams.into_iter();
    while !shutdown.is_requested() {
        let Some(stream) = streams.next() else {
            break;
        };

        match stream {
            Ok(stream) => {
                if let Err(error) = stream.set_nonblocking(false) {
                    warn!(%error, "failed to configure client connection");
                    continue;
                }
                let Some(permit) = limiter.try_acquire() else {
                    warn!(
                        maxclients = limiter.maxclients,
                        "maximum client connections reached"
                    );
                    continue;
                };
                let client_shutdown = shutdown.clone();
                thread::spawn(move || {
                    if let Err(error) = handle_client_with_permit(stream, client_shutdown, permit) {
                        error!(%error, "client connection failed");
                    }
                });
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(ACCEPT_RETRY_DELAY);
            }
            Err(error) => warn!(%error, "failed to accept client"),
        }
    }
    Ok(())
}

fn send_response<W: Write>(
    writer: &mut W,
    response: &Response,
    shutdown: &ShutdownToken,
) -> io::Result<bool> {
    let requests_shutdown = response.requests_shutdown();
    let delivery = writeln!(writer, "{response}").and_then(|()| {
        if requests_shutdown {
            writer.flush()
        } else {
            Ok(())
        }
    });

    if requests_shutdown {
        shutdown.request();
    }

    delivery.map(|()| requests_shutdown)
}

#[cfg(test)]
pub(super) fn handle_client<S: ClientStream>(stream: S, shutdown: ShutdownToken) -> io::Result<()> {
    handle_client_with_permit(
        stream,
        shutdown,
        ConnectionPermit(Arc::new(AtomicU64::new(1))),
    )
}

fn handle_client_with_permit<S: ClientStream>(
    mut stream: S,
    shutdown: ShutdownToken,
    _permit: ConnectionPermit,
) -> io::Result<()> {
    let _client_guard = rustq::stats::ClientGuard::new();
    let reader_stream = stream.try_clone()?;
    let mut reader = BufReader::new(reader_stream);
    let mut line = String::new();

    loop {
        line.clear();
        let bytes_read = (&mut reader)
            .take(MAX_COMMAND_READ_LENGTH)
            .read_line(&mut line)?;
        if bytes_read == 0 {
            return Ok(());
        }

        let command = line.strip_suffix('\n').unwrap_or(&line);
        let command = command.strip_suffix('\r').unwrap_or(command);
        if command.len() > MAX_COMMAND_LENGTH {
            writeln!(stream, "ERR command too long")?;
            return Ok(());
        }

        rustq::stats::Stats::record_command();
        if let Some(response) = respond(command)
            && send_response(&mut stream, &response, &shutdown)?
        {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ConnectionLimiter, ShutdownToken, handle_client, send_response, serve_connections,
    };
    use rustq::respond;
    use std::io::{self, BufRead, BufReader, Write};
    use std::net::{TcpListener, TcpStream};
    use std::thread;

    #[test]
    fn handles_client_requests() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            handle_client(stream, ShutdownToken::default())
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
    fn accepts_maximum_command_then_rejects_oversized_command() {
        const MAX_COMMAND_LENGTH: usize = 64 * 1024;
        const ECHO_PREFIX_LENGTH: usize = "ECHO ".len();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            handle_client(stream, ShutdownToken::default())
        });

        let mut client = TcpStream::connect(address).unwrap();
        let maximum_payload = "x".repeat(MAX_COMMAND_LENGTH - ECHO_PREFIX_LENGTH);
        writeln!(client, "ECHO {maximum_payload}").unwrap();

        let mut reader = BufReader::new(client.try_clone().unwrap());
        let mut response = String::new();
        reader.read_line(&mut response).unwrap();
        assert_eq!(response.len(), maximum_payload.len() + 1);
        assert!(response.ends_with('\n'));
        assert!(
            response[..response.len() - 1]
                .bytes()
                .all(|byte| byte == b'x')
        );

        let oversized_payload = format!("{maximum_payload}x");
        writeln!(client, "ECHO {oversized_payload}").unwrap();
        response.clear();
        reader.read_line(&mut response).unwrap();
        assert_eq!(response, "ERR command too long\n");

        response.clear();
        assert_eq!(reader.read_line(&mut response).unwrap(), 0);
        assert!(server.join().unwrap().is_ok());
    }

    #[test]
    fn flushes_shutdown_response_then_closes_requesting_connection() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let shutdown = ShutdownToken::default();
        let server_shutdown = shutdown.clone();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            handle_client(stream, server_shutdown)
        });

        let mut client = TcpStream::connect(address).unwrap();
        client.write_all(b"SHUTDOWN\n").unwrap();
        let mut reader = BufReader::new(client);
        let mut response = String::new();

        assert_ne!(reader.read_line(&mut response).unwrap(), 0);
        assert_eq!(response, "OK\n");
        response.clear();
        assert_eq!(reader.read_line(&mut response).unwrap(), 0);
        assert!(server.join().unwrap().is_ok());
        assert!(shutdown.is_requested());
    }

    struct BrokenWriter;

    impl Write for BrokenWriter {
        fn write(&mut self, _buffer: &[u8]) -> io::Result<usize> {
            Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "client disconnected",
            ))
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn requests_shutdown_when_shutdown_response_delivery_fails() {
        let shutdown = ShutdownToken::default();
        let response = respond("SHUTDOWN").unwrap();

        let error = send_response(&mut BrokenWriter, &response, &shutdown).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
        assert!(shutdown.is_requested());
    }

    #[test]
    fn stops_accepting_after_nonblocking_listener_observes_shutdown() {
        let shutdown = ShutdownToken::default();
        let iterator_shutdown = shutdown.clone();
        let streams = std::iter::once_with(move || {
            iterator_shutdown.request();
            Err::<TcpStream, _>(io::Error::from(io::ErrorKind::WouldBlock))
        });

        assert!(serve_connections(streams, shutdown).is_ok());
    }

    #[test]
    fn handles_accept_errors_without_stopping() {
        let errors: Vec<std::io::Result<TcpStream>> =
            vec![Err(std::io::Error::other("accept failed"))];
        assert!(serve_connections(errors, ShutdownToken::default()).is_ok());
    }

    #[test]
    fn maxclients_zero_refuses_all_connections() {
        let limiter = ConnectionLimiter::new(0);

        assert!(limiter.try_acquire().is_none());
    }

    #[test]
    fn maxclients_releases_capacity_when_client_disconnects() {
        let limiter = ConnectionLimiter::new(1);
        let permit = limiter
            .try_acquire()
            .expect("first client should be accepted");

        assert!(limiter.try_acquire().is_none());
        drop(permit);
        assert!(limiter.try_acquire().is_some());
    }
}
