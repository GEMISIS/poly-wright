//! Frames, file profile: the private per-view folder ([`FramesDir`]), the
//! shared frames file, and [`FileStore`], which copies a frame's damage
//! into the host-owned RGBA [`Canvas`] with safe positional reads.
//!
//! There is no mapping and no unsafe code: the host reads the file with
//! `read_at` (`seek_read` on Windows), only the damaged rows, and a short
//! read (the app truncated the file) is an error, never a crash. GPU
//! profiles plug in through [`Backend`] instead.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError, TryLockError};

use serde_json::{Map, Value};

use crate::model::Layout;
use crate::proto::{Format, Rect};
use crate::seams::{Rng, mint_id};

/// Where a session's frames go for the `file` profile.
pub trait FrameStore: Send {
    /// Create the frames file for `generation`, sized for `layout`, and
    /// return its path for `welcome` or `resize`. The previous generation's
    /// file is removed.
    fn create(&mut self, generation: u64, layout: &Layout) -> io::Result<String>;

    /// Copy `slot`'s `damage` (all of it for `None`) into the canvas.
    fn copy(&mut self, slot: u32, damage: Option<&[Rect]>) -> Result<(), String>;
}

/// A GPU profile, plugged in by the embedder (IOSurface, DXGI, DMA-BUF).
/// The session negotiates it, adds its fields to `welcome` and `resize`,
/// and hands it each validated frame instead of reading the file. When it
/// fails, the session falls back to `file` with a new generation.
pub trait Backend: Send {
    /// The profile's name in `hello` and `welcome`, such as `iosurface`.
    fn profile(&self) -> &str;

    /// Set up `generation`'s slots for `layout`, and return the fields to
    /// add to `welcome` or `resize`, such as `{"mach": "<service>"}`.
    fn create(&mut self, generation: u64, layout: &Layout) -> Result<Map<String, Value>, String>;

    /// Take in `slot`'s frame, so that the slot can be released.
    fn frame(&mut self, slot: u32, damage: Option<&[Rect]>) -> Result<(), String>;

    /// The OS handles to send with the `welcome` or `resize` line that
    /// announces the generation [`Backend::create`] just set up, such as
    /// `dmabuf`'s fds. Taken once per generation; none by default.
    fn take_handles(&mut self) -> Vec<Handle> {
        Vec::new()
    }
}

/// An OS handle sent with a line: a file descriptor, passed with
/// `SCM_RIGHTS` on the Unix socket.
#[cfg(unix)]
pub type Handle = std::os::fd::OwnedFd;

/// An OS handle sent with a line. Named pipes carry none, so a Windows
/// backend names its objects instead.
#[cfg(windows)]
pub type Handle = std::os::windows::io::OwnedHandle;

/// The host's copy of the latest frame, RGBA8, straight alpha.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Canvas {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width × height × 4` bytes, rows top to bottom.
    pub rgba: Vec<u8>,
}

impl Canvas {
    /// A transparent black canvas.
    pub fn new(width: u32, height: u32) -> Self {
        let len = u64::from(width) * u64::from(height) * 4;
        Self {
            width,
            height,
            rgba: vec![0; usize::try_from(len).unwrap_or_default()],
        }
    }

    /// The pixel at `(x, y)`, if it is inside.
    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        let inside = x < self.width && y < self.height;
        let at = (u64::from(y) * u64::from(self.width) + u64::from(x)) * 4;
        let at = usize::try_from(at).ok().filter(|_| inside)?;
        let bytes = self.rgba.get(at..at + 4)?;
        <[u8; 4]>::try_from(bytes).ok()
    }
}

/// The canvas, shared between the session's thread and the UI.
#[derive(Debug, Default)]
pub struct FrameBoard {
    /// The latest frame.
    canvas: Mutex<Canvas>,
}

impl FrameBoard {
    /// An empty board.
    pub fn new() -> Self {
        Self::default()
    }

    /// The canvas, unless the session is writing it right now. Never
    /// blocks: the UI thread calls this, and tries again next frame.
    pub fn try_lock(&self) -> Option<MutexGuard<'_, Canvas>> {
        match self.canvas.try_lock() {
            Ok(guard) => Some(guard),
            Err(TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }

    /// The canvas, waiting for a writer to finish. Not for a UI thread.
    pub fn lock(&self) -> MutexGuard<'_, Canvas> {
        self.canvas.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A view's private folder: `0700` on Unix, removed with everything in it
/// when dropped.
#[derive(Debug)]
pub struct FramesDir {
    /// The folder.
    path: PathBuf,
}

impl FramesDir {
    /// Create a folder with a random 128-bit name under `base`.
    pub fn create(base: &Path, rng: &dyn Rng) -> io::Result<Self> {
        let path = base.join(format!("pw-{}", mint_id(rng)?));
        private_dir(&path).map(|()| Self { path })
    }

    /// The folder's path.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for FramesDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Create `path`, readable by this user only.
#[cfg(unix)]
fn private_dir(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new().mode(0o700).create(path)
}

/// Create `path`; the per-user temp folder's ACL keeps it private.
#[cfg(windows)]
fn private_dir(path: &Path) -> io::Result<()> {
    fs::DirBuilder::new().create(path)
}

/// Create the empty file at `path`, readable by this user only.
#[cfg(unix)]
fn private_file(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

/// Create the empty file at `path`.
#[cfg(windows)]
fn private_file(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(path)
}

/// Read exactly `buf.len()` bytes at `offset`; a short read is an error.
#[cfg(unix)]
pub(crate) fn read_exact_at(file: &File, buf: &mut [u8], offset: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(file, buf, offset)
}

/// Read exactly `buf.len()` bytes at `offset`; a short read is an error.
#[cfg(windows)]
pub(crate) fn read_exact_at(file: &File, buf: &mut [u8], offset: u64) -> io::Result<()> {
    use std::os::windows::fs::FileExt;
    if buf.is_empty() {
        return Ok(());
    }
    file.seek_read(buf, offset).and_then(|read| match read {
        0 => Err(io::ErrorKind::UnexpectedEof.into()),
        read => read_exact_at(
            file,
            buf.get_mut(read..).unwrap_or_default(),
            offset + read as u64,
        ),
    })
}

/// One generation's frames file.
#[derive(Debug)]
struct FramesFile {
    /// The open file.
    file: File,
    /// Its path, removed when the next generation replaces it.
    path: PathBuf,
    /// Its layout.
    layout: Layout,
}

/// The `file` profile's store: a [`FramesDir`], the current generation's
/// file, and the [`FrameBoard`] frames are copied into.
#[derive(Debug)]
pub struct FileStore {
    /// The current file, once created. Dropped before the folder.
    current: Option<FramesFile>,
    /// The view's folder.
    dir: FramesDir,
    /// Where frames are copied to.
    board: std::sync::Arc<FrameBoard>,
    /// A reused read buffer.
    scratch: Vec<u8>,
}

impl FileStore {
    /// A store writing files into `dir` and frames onto `board`.
    pub fn new(dir: FramesDir, board: std::sync::Arc<FrameBoard>) -> Self {
        Self {
            current: None,
            dir,
            board,
            scratch: Vec::new(),
        }
    }

    /// The view's folder.
    pub fn dir(&self) -> &Path {
        self.dir.path()
    }
}

impl FrameStore for FileStore {
    fn create(&mut self, generation: u64, layout: &Layout) -> io::Result<String> {
        if let Some(old) = self.current.take() {
            let _ = fs::remove_file(&old.path);
        }
        let path = self.dir.path().join(format!("f{generation}"));
        let file = private_file(&path)
            .and_then(|file| file.set_len(layout.file_bytes()).map(|()| file))?;
        let text = path.to_string_lossy().into_owned();
        self.current = Some(FramesFile {
            file,
            path,
            layout: layout.clone(),
        });
        Ok(text)
    }

    fn copy(&mut self, slot: u32, damage: Option<&[Rect]>) -> Result<(), String> {
        let Some(frames) = &self.current else {
            return Err("there is no frames file yet".to_owned());
        };
        let layout = &frames.layout;
        let whole = [Rect::new(0, 0, layout.width, layout.height)];
        let rects = damage.unwrap_or(&whole);
        let mut canvas = self.board.lock();
        if canvas.width != layout.width || canvas.height != layout.height {
            *canvas = Canvas::new(layout.width, layout.height);
        }
        for rect in rects {
            copy_rect(
                &frames.file,
                layout,
                slot,
                *rect,
                &mut self.scratch,
                &mut canvas,
            )
            .map_err(|error| truncated(&error))?;
        }
        Ok(())
    }
}

/// The message for a failed read of the frames file.
fn truncated(error: &io::Error) -> String {
    format!(
        "the frames file could not be read ({error}): it is shorter than slots × slot_bytes, \
         so the app truncated or resized it"
    )
}

/// Copy one rectangle of `slot` into `canvas`, swizzling to RGBA. `rect`
/// was checked to lie inside the frame, so the arithmetic can't overflow.
fn copy_rect(
    file: &File,
    layout: &Layout,
    slot: u32,
    rect: Rect,
    scratch: &mut Vec<u8>,
    canvas: &mut Canvas,
) -> io::Result<()> {
    let stride = u64::from(layout.stride);
    let start =
        u64::from(slot) * layout.slot_bytes + u64::from(rect.y) * stride + u64::from(rect.x) * 4;
    let span = u64::from(rect.h - 1) * stride + u64::from(rect.w) * 4;
    scratch.resize(usize::try_from(span).unwrap_or_default(), 0);
    read_exact_at(file, scratch, start)?;
    let width = rect.w as usize;
    let rows = canvas
        .rgba
        .chunks_exact_mut(canvas.width as usize * 4)
        .skip(rect.y as usize);
    for (dst, src) in rows.zip(scratch.chunks(layout.stride as usize)) {
        let dst = dst.chunks_exact_mut(4).skip(rect.x as usize).take(width);
        for (out, pixel) in dst.zip(src.chunks_exact(4)) {
            out.copy_from_slice(&match layout.format {
                Format::Bgra8 => [pixel[2], pixel[1], pixel[0], pixel[3]],
                Format::Rgba8 => [pixel[0], pixel[1], pixel[2], pixel[3]],
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
