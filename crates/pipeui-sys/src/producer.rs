//! Test support (feature `test-support`): producers that act like a real
//! app. [`App`] speaks the protocol's lines over the real socket (and on
//! Unix collects the fds that come with them); each platform's module
//! fetches the host's surfaces the way protocol §4 and §4.1 say and draws
//! [`bgra`]'s pattern into them, which `decode_seq` reads back.
//!
//! Helpers panic instead of returning errors: they run inside tests.

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(windows)]
pub mod windows;

use std::io::{Read, Write};

use pipeui_surface::fake::expected_pixel;
use pipeui_surface::{ENV_TOKEN, ENV_VIEW};
use serde_json::{Value, json};

#[cfg(unix)]
pub use unix::FdQueue;

/// The bytes a producer draws at `(x, y)` of frame `seq`, B, G, R, A:
/// pipeui-surface's fake pattern, which its `decode_seq` reads back.
pub fn bgra(x: u32, y: u32, seq: u64) -> [u8; 4] {
    let [r, g, b, a] = expected_pixel(x, y, seq);
    [b, g, r, a]
}

/// One app connection.
pub struct App {
    /// The socket's reading half.
    reader: Box<dyn Read + Send>,
    /// Its writing half.
    writer: Box<dyn Write + Send>,
    /// Bytes read but not yet a whole line.
    pending: Vec<u8>,
    /// The fds received so far, oldest first.
    #[cfg(unix)]
    fds: FdQueue,
}

impl App {
    /// Connect as `env`'s `PIPEUI_VIEW` says, send `hello` with its token
    /// and `profiles`, and return the app and the host's answer.
    pub fn launch(env: &[(String, String)], profiles: &[&str]) -> (Self, Value) {
        let get = |key: &str| {
            env.iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.clone())
                .unwrap_or_default()
        };
        let mut app = Self::connect(&get(ENV_VIEW));
        app.send(&json!({
            "t": "hello",
            "v": 1,
            "token": get(ENV_TOKEN),
            "name": "pipeui-sys-producer",
            "formats": ["bgra8"],
            "profiles": profiles,
        }));
        let answer = app.receive();
        (app, answer)
    }

    /// [`App::launch`] from this process's environment, as a launched app.
    pub fn from_env(profiles: &[&str]) -> (Self, Value) {
        let env: Vec<(String, String)> = std::env::vars().collect();
        Self::launch(&env, profiles)
    }

    /// Send one message.
    pub fn send(&mut self, message: &Value) {
        self.try_send(message).expect("write a line");
    }

    /// Send one message, failing once the host has closed the connection.
    pub fn try_send(&mut self, message: &Value) -> std::io::Result<()> {
        let line = format!("{message}\n");
        self.writer.write_all(line.as_bytes())
    }

    /// The next message.
    pub fn receive(&mut self) -> Value {
        loop {
            if let Some(end) = self.pending.iter().position(|&byte| byte == b'\n') {
                let line: Vec<u8> = self.pending.drain(..=end).collect();
                return serde_json::from_slice(&line).expect("a JSON line");
            }
            let mut buf = [0u8; 4096];
            let read = self.reader.read(&mut buf).expect("read the socket");
            let read = (read > 0).then_some(read).expect("the host closed");
            self.pending
                .extend_from_slice(buf.get(..read).unwrap_or_default());
        }
    }

    /// The next message of type `kind`, skipping others.
    pub fn until(&mut self, kind: &str) -> Value {
        loop {
            let message = self.receive();
            if message["t"] == kind {
                return message;
            }
        }
    }

    /// Show `slot` as frame `seq` of `generation`, wait for its `release`,
    /// and say `bye`.
    pub fn show_and_leave(&mut self, slot: u32, seq: u64, generation: u64) {
        self.send(&json!({"t": "frame", "slot": slot, "seq": seq, "generation": generation}));
        self.until("release");
        self.send(&json!({"t": "bye"}));
    }
}

#[cfg(unix)]
mod unix {
    //! The Unix side of [`App`]. On Linux the socket is read with
    //! `recvmsg`, keeping the fds that arrive; elsewhere no profile sends
    //! any, so it is read plainly.

    use std::collections::VecDeque;
    use std::io::Read;
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixStream;
    use std::sync::{Arc, Mutex, PoisonError};

    use super::App;

    /// The fds received, oldest first.
    pub type FdQueue = Arc<Mutex<VecDeque<OwnedFd>>>;

    /// The socket's reading half, filling `fds`.
    #[cfg(target_os = "linux")]
    fn reader(stream: UnixStream, fds: &FdQueue) -> Box<dyn Read + Send> {
        // Credentials come with every read, so the reader always meets a
        // message that isn't fds, as a real app's may.
        rustix::net::sockopt::set_socket_passcred(&stream, true).expect("SO_PASSCRED");
        Box::new(linux::FdReader {
            stream,
            fds: Arc::clone(fds),
        })
    }

    /// The socket's reading half.
    #[cfg(not(target_os = "linux"))]
    fn reader(stream: UnixStream, _fds: &FdQueue) -> Box<dyn Read + Send> {
        Box::new(stream)
    }

    #[cfg(target_os = "linux")]
    mod linux {
        //! `recvmsg` with room for fds and credentials.

        use std::io::{self, IoSliceMut, Read};
        use std::mem::MaybeUninit;
        use std::os::unix::net::UnixStream;
        use std::sync::PoisonError;

        use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, recvmsg};

        use super::FdQueue;

        /// The most fds one read takes.
        const MAX_FDS: usize = 8;

        /// A socket read with `recvmsg`.
        pub(super) struct FdReader {
            /// The socket.
            pub(super) stream: UnixStream,
            /// Where fds go.
            pub(super) fds: FdQueue,
        }

        impl Read for FdReader {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                let mut space = [MaybeUninit::uninit();
                    rustix::cmsg_space!(ScmRights(MAX_FDS), ScmCredentials(1))];
                let mut control = RecvAncillaryBuffer::new(&mut space);
                let got = recvmsg(
                    &self.stream,
                    &mut [IoSliceMut::new(buf)],
                    &mut control,
                    RecvFlags::CMSG_CLOEXEC,
                );
                let mut fds = self.fds.lock().unwrap_or_else(PoisonError::into_inner);
                for message in control.drain() {
                    if let RecvAncillaryMessage::ScmRights(received) = message {
                        fds.extend(received);
                    }
                }
                got.map(|got| got.bytes).map_err(io::Error::from)
            }
        }
    }

    impl App {
        /// Connect to `unix:<path>`.
        pub fn connect(address: &str) -> Self {
            let path = address.strip_prefix("unix:").unwrap_or(address);
            let stream = UnixStream::connect(path).expect("connect to PIPEUI_VIEW");
            let fds = FdQueue::default();
            Self {
                reader: reader(stream.try_clone().expect("clone the socket"), &fds),
                writer: Box::new(stream),
                pending: Vec::new(),
                fds,
            }
        }

        /// Up to `count` of the fds received so far, oldest first.
        pub fn take_fds(&self, count: usize) -> Vec<OwnedFd> {
            let mut fds = self.fds.lock().unwrap_or_else(PoisonError::into_inner);
            let count = count.min(fds.len());
            fds.drain(..count).collect()
        }
    }
}

#[cfg(windows)]
impl App {
    /// Connect to `pipe:<name>`.
    pub fn connect(address: &str) -> Self {
        let conn = pipeui_surface::transport::connect(address).expect("connect to PIPEUI_VIEW");
        let (reader, writer) = conn.split().expect("split the pipe");
        Self {
            reader,
            writer,
            pending: Vec::new(),
        }
    }
}

#[cfg(all(test, unix))]
mod tests;
