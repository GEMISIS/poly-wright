//! The connection between host and app, behind the [`Listener`] and
//! [`Conn`] seams: a Unix domain socket in the view's private folder on
//! macOS and Linux, a named pipe on Windows. Local only, never TCP.

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

use std::io::{self, Read, Write};
use std::path::Path;
use std::time::Duration;

use crate::frames::Handle;

/// How long a write to the app may block before the app counts as not
/// reading.
pub const WRITE_TIMEOUT: Duration = Duration::from_secs(2);

/// The longest Unix socket path, in bytes: `sun_path` holds 104 on macOS.
pub const MAX_SOCKET_PATH: usize = 99;

/// The reading half of a connection.
pub type Reader = Box<dyn Read + Send>;

/// The writing half of a connection.
pub trait Writer: Write + Send {
    /// Close the connection both ways, waking a blocked reader where the
    /// platform can.
    fn shutdown(&mut self);

    /// Write `bytes` with `handles` attached to the first of them. Only the
    /// Unix socket can (`SCM_RIGHTS`); elsewhere it is an error.
    fn write_with_handles(&mut self, bytes: &[u8], handles: Vec<Handle>) -> io::Result<()> {
        drop((bytes, handles));
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "this connection can't carry handles",
        ))
    }
}

/// An accepted or opened connection.
pub trait Conn: Send {
    /// Split into halves for a reader thread and a writer.
    fn split(self: Box<Self>) -> io::Result<(Reader, Box<dyn Writer>)>;
}

/// Accepts connections for one view.
pub trait Listener: Send + Sync {
    /// The next connection. Blocks.
    fn accept(&self) -> io::Result<Box<dyn Conn>>;

    /// Wake a blocked [`Listener::accept`], by connecting to itself.
    fn wake(&self);

    /// `PIPEUI_VIEW`'s value: `unix:<path>` or `pipe:<name>`.
    fn address(&self) -> String;
}

/// Makes a view's listener.
pub trait Transport: Send + Sync {
    /// Listen inside the view's private folder `dir`.
    fn listen(&self, dir: &Path) -> io::Result<Box<dyn Listener>>;
}

/// The platform's transport: Unix sockets, or named pipes on Windows.
#[derive(Debug, Clone, Copy, Default)]
pub struct PlatformTransport;

impl Transport for PlatformTransport {
    fn listen(&self, dir: &Path) -> io::Result<Box<dyn Listener>> {
        listen(dir)
    }
}

/// Listen inside `dir`, on the platform's transport.
#[cfg(unix)]
pub fn listen(dir: &Path) -> io::Result<Box<dyn Listener>> {
    unix::listen(dir)
}

/// Listen inside `dir`, on the platform's transport.
#[cfg(windows)]
pub fn listen(dir: &Path) -> io::Result<Box<dyn Listener>> {
    windows::listen(dir)
}

/// Connect to `PIPEUI_VIEW`'s `address`, as an app does.
pub fn connect(address: &str) -> io::Result<Box<dyn Conn>> {
    #[cfg(unix)]
    if let Some(path) = address.strip_prefix("unix:") {
        return unix::connect(path);
    }
    #[cfg(windows)]
    if let Some(name) = address.strip_prefix("pipe:") {
        return windows::connect(name);
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("can't connect to `{address}`: this platform takes `{SCHEME}<…>`"),
    ))
}

/// The address scheme on this platform.
#[cfg(unix)]
const SCHEME: &str = "unix:";

/// The address scheme on this platform.
#[cfg(windows)]
const SCHEME: &str = "pipe:";

#[cfg(test)]
mod tests;
