//! Named pipes, through `interprocess`'s safe local sockets: the pipe is
//! named after the view's private folder, `\\.\pipe\pw-<id>`.

use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::Arc;

use interprocess::local_socket::prelude::*;
use interprocess::local_socket::{GenericFilePath, ListenerOptions, Stream};

use super::{Conn, Listener, Reader, Writer};

/// A listening pipe.
#[derive(Debug)]
struct PipeListener {
    /// The pipe server.
    listener: interprocess::local_socket::Listener,
    /// Its name.
    name: String,
}

/// Listen on the pipe named after `dir`.
pub(super) fn listen(dir: &Path) -> io::Result<Box<dyn Listener>> {
    let leaf = dir.file_name().unwrap_or_default().to_string_lossy();
    let name = format!(r"\\.\pipe\{leaf}");
    let created = name
        .as_str()
        .to_fs_name::<GenericFilePath>()
        .and_then(|pipe| ListenerOptions::new().name(pipe).create_sync());
    created.map(|listener| Box::new(PipeListener { listener, name }) as Box<dyn Listener>)
}

/// Connect to the pipe `name`.
pub(super) fn connect(name: &str) -> io::Result<Box<dyn Conn>> {
    name.to_fs_name::<GenericFilePath>()
        .and_then(Stream::connect)
        .map(|stream| Box::new(Pipe(stream)) as Box<dyn Conn>)
}

impl Listener for PipeListener {
    fn accept(&self) -> io::Result<Box<dyn Conn>> {
        self.listener
            .accept()
            .map(|stream| Box::new(Pipe(stream)) as Box<dyn Conn>)
    }

    fn wake(&self) {
        let _ = connect(&self.name);
    }

    fn address(&self) -> String {
        format!("pipe:{}", self.name)
    }
}

/// A connected pipe.
#[derive(Debug)]
struct Pipe(Stream);

impl Conn for Pipe {
    /// The halves share the one stream: `&Stream` reads and writes, so
    /// the reader thread and the writer each hold it (what `split` did,
    /// before `interprocess` 2.4.7 deprecated it).
    fn split(self: Box<Self>) -> io::Result<(Reader, Box<dyn Writer>)> {
        let stream = Arc::new(self.0);
        let reader = PipeReader(Arc::clone(&stream));
        Ok((Box::new(reader), Box::new(PipeWriter(stream))))
    }
}

/// The reading half.
#[derive(Debug)]
struct PipeReader(Arc<Stream>);

impl Read for PipeReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        (&*self.0).read(buf)
    }
}

/// The writing half. The pipe closes when the driver drops it, right
/// after [`Writer::shutdown`]; named pipes can't wake a blocked reader
/// sooner.
#[derive(Debug)]
struct PipeWriter(Arc<Stream>);

impl Write for PipeWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        (&*self.0).write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        (&*self.0).flush()
    }
}

impl Writer for PipeWriter {
    fn shutdown(&mut self) {}
}
