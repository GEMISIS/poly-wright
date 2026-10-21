//! Unix domain sockets: one socket file, `s`, in the view's `0700` folder.

use std::io::{self, Write};
use std::net::Shutdown;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};

use super::{Conn, Listener, MAX_SOCKET_PATH, Reader, WRITE_TIMEOUT, Writer};

/// A listening socket.
#[derive(Debug)]
struct SocketListener {
    /// The socket.
    listener: UnixListener,
    /// Its path.
    path: PathBuf,
}

/// Bind `dir/s`, refusing a path too long for `sun_path`.
pub(super) fn listen(dir: &Path) -> io::Result<Box<dyn Listener>> {
    let path = dir.join("s");
    let len = path.as_os_str().len();
    if len > MAX_SOCKET_PATH {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "the socket path {} is {len} bytes, over the {MAX_SOCKET_PATH} a Unix socket allows; \
                 point the temp folder (TMPDIR) somewhere shorter",
                path.display()
            ),
        ));
    }
    UnixListener::bind(&path)
        .map(|listener| Box::new(SocketListener { listener, path }) as Box<dyn Listener>)
}

/// Connect to the socket at `path`.
pub(super) fn connect(path: &str) -> io::Result<Box<dyn Conn>> {
    UnixStream::connect(path).map(|stream| Box::new(Socket(stream)) as Box<dyn Conn>)
}

impl Listener for SocketListener {
    fn accept(&self) -> io::Result<Box<dyn Conn>> {
        self.listener.accept().and_then(|(stream, _)| {
            stream
                .set_write_timeout(Some(WRITE_TIMEOUT))
                .map(|()| Box::new(Socket(stream)) as Box<dyn Conn>)
        })
    }

    fn wake(&self) {
        let _ = UnixStream::connect(&self.path);
    }

    fn address(&self) -> String {
        format!("unix:{}", self.path.display())
    }
}

/// A connected socket.
#[derive(Debug)]
struct Socket(UnixStream);

impl Conn for Socket {
    fn split(self: Box<Self>) -> io::Result<(Reader, Box<dyn Writer>)> {
        let stream = self.0;
        stream.try_clone().map(|reader| {
            (
                Box::new(reader) as Reader,
                Box::new(Socket(stream)) as Box<dyn Writer>,
            )
        })
    }
}

impl Write for Socket {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

impl Writer for Socket {
    fn shutdown(&mut self) {
        let _ = self.0.shutdown(Shutdown::Both);
    }
}
