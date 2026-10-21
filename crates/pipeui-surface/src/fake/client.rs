//! A scripted client, sans-IO: it answers the host's bytes with its own,
//! draws a deterministic pattern into the frames file, can echo input as
//! emits, and can misbehave on purpose.

use std::fs::{File, OpenOptions};
use std::io;

use crate::codec::{LineDecoder, MAX_LONG_LINE, decode, encode};
use crate::frames::Canvas;
use crate::proto::{AppMsg, Format, Frame, Hello, HostMsg, PortMsg, Rect, VERSION};

/// The checkerboard's cell size, in pixels.
const CELL: u32 = 8;

/// Ways to break the protocol, each of which the host must survive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Misbehaviour {
    /// A hello with the wrong token.
    BadToken,
    /// A hello for protocol v2.
    WrongVersion,
    /// No hello at all.
    NoHello,
    /// Garbage bytes instead of a hello.
    Garbage,
    /// A frame for a slot the view doesn't have.
    UnownedSlot,
    /// After a resize, more frames tagged with the old generation than
    /// there are slots.
    StaleGeneration,
    /// A title line over 64 KiB.
    Oversize,
    /// A first frame whose damage lies outside the frame.
    OutOfBoundsDamage,
    /// 3,000 log lines at once.
    Flood,
    /// Half a line, then the connection closes.
    HalfLine,
    /// The frames file truncated to nothing after drawing the first frame.
    TruncateFrames,
}

/// What a [`FakeClient`] does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Script {
    /// Its name in `hello`.
    pub name: String,
    /// The formats it offers.
    pub formats: Vec<String>,
    /// The profiles it offers.
    pub profiles: Vec<String>,
    /// Whether to emit each input back on an `echo` port.
    pub echo: bool,
    /// The most frames to send; `None` for no limit.
    pub max_frames: Option<u64>,
    /// How to break the protocol, if at all.
    pub misbehaviour: Option<Misbehaviour>,
}

impl Default for Script {
    fn default() -> Self {
        Self {
            name: "fake-app".to_owned(),
            formats: vec!["bgra8".to_owned()],
            profiles: Vec::new(),
            echo: false,
            max_frames: None,
            misbehaviour: None,
        }
    }
}

impl Script {
    /// The default script, misbehaving as `misbehaviour`.
    pub fn misbehaving(misbehaviour: Misbehaviour) -> Self {
        Self {
            misbehaviour: Some(misbehaviour),
            ..Self::default()
        }
    }
}

/// Where the client writes pixels.
pub trait Pixels: Send {
    /// Switch to the frames file at `path`.
    fn open(&mut self, path: &str) -> io::Result<()>;
    /// Write `bytes` at `offset`.
    fn write_at(&mut self, offset: u64, bytes: &[u8]) -> io::Result<()>;
    /// Truncate the file to nothing.
    fn truncate(&mut self) -> io::Result<()>;
}

/// The real frames file, written with positional writes.
#[derive(Debug, Default)]
pub struct FilePixels {
    /// The open file.
    file: Option<File>,
}

impl FilePixels {
    /// The open file, or an error before `open`.
    fn file(&self) -> io::Result<&File> {
        self.file
            .as_ref()
            .ok_or_else(|| io::Error::other("no frames file is open"))
    }
}

impl Pixels for FilePixels {
    fn open(&mut self, path: &str) -> io::Result<()> {
        let file = OpenOptions::new().read(true).write(true).open(path)?;
        self.file = Some(file);
        Ok(())
    }

    fn write_at(&mut self, offset: u64, bytes: &[u8]) -> io::Result<()> {
        write_all_at(self.file()?, bytes, offset)
    }

    fn truncate(&mut self) -> io::Result<()> {
        self.file()?.set_len(0)
    }
}

/// Write all of `bytes` at `offset`.
#[cfg(unix)]
fn write_all_at(file: &File, bytes: &[u8], offset: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::write_all_at(file, bytes, offset)
}

/// Write all of `bytes` at `offset`.
#[cfg(windows)]
fn write_all_at(file: &File, bytes: &[u8], offset: u64) -> io::Result<()> {
    use std::os::windows::fs::FileExt;
    if bytes.is_empty() {
        return Ok(());
    }
    file.seek_write(bytes, offset).and_then(|written| {
        // A file write moves at least one byte; never spin on zero.
        let written = written.max(1);
        write_all_at(
            file,
            bytes.get(written..).unwrap_or_default(),
            offset + written as u64,
        )
    })
}

/// The RGBA the host should show at `(x, y)` of frame `seq`: the first 8
/// pixels of row 0 carry `seq`'s bytes, little-endian, in red; the rest is
/// a checkerboard.
pub fn expected_pixel(x: u32, y: u32, seq: u64) -> [u8; 4] {
    if y == 0 && x < 8 {
        let byte = seq
            .to_le_bytes()
            .get(x as usize)
            .copied()
            .unwrap_or_default();
        return [byte, 0, 0, 255];
    }
    if (x / CELL + y / CELL).is_multiple_of(2) {
        [240, 240, 240, 255]
    } else {
        [32, 96, 160, 255]
    }
}

/// The `seq` a fake client's frame on `canvas` carries.
pub fn decode_seq(canvas: &Canvas) -> Option<u64> {
    let mut bytes = [0u8; 8];
    for (x, byte) in (0..8).zip(bytes.iter_mut()) {
        *byte = canvas.pixel(x, 0)?[0];
    }
    Some(u64::from_le_bytes(bytes))
}

/// The geometry of the current generation.
#[derive(Debug, Clone, PartialEq)]
struct Geometry {
    /// The pixel format.
    format: Format,
    /// Width in pixels.
    width: u32,
    /// Height in pixels.
    height: u32,
    /// Bytes per row.
    stride: u32,
    /// Bytes per slot.
    slot_bytes: u64,
    /// The generation.
    generation: u64,
}

/// A scripted client. Feed it the host's bytes with
/// [`FakeClient::receive`] and send [`FakeClient::take_output`] back.
pub struct FakeClient {
    /// What it does.
    script: Script,
    /// Where pixels go.
    pixels: Box<dyn Pixels>,
    /// Splits the host's bytes into lines.
    decoder: LineDecoder,
    /// Bytes for the host.
    out: Vec<u8>,
    /// Everything the host sent.
    received: Vec<HostMsg>,
    /// The current generation, after `welcome`.
    geometry: Option<Geometry>,
    /// Per slot: whether the client owns it.
    owned: Vec<bool>,
    /// The last frame's seq.
    seq: u64,
    /// Whether the next frame is due.
    want: bool,
    /// Whether the view is visible.
    visible: bool,
    /// Whether the client is finished and wants to close.
    done: bool,
    /// Problems the client hit, such as a failed file write.
    errors: Vec<String>,
}

impl FakeClient {
    /// A client for `token` running `script`, with its first line queued.
    pub fn new(token: &str, script: Script, pixels: Box<dyn Pixels>) -> Self {
        let mut client = Self {
            script,
            pixels,
            decoder: LineDecoder::new(MAX_LONG_LINE),
            out: Vec::new(),
            received: Vec::new(),
            geometry: None,
            owned: Vec::new(),
            seq: 0,
            want: false,
            visible: true,
            done: false,
            errors: Vec::new(),
        };
        let token = match client.script.misbehaviour {
            Some(Misbehaviour::BadToken) => "0".repeat(64),
            _ => token.to_owned(),
        };
        let hello = AppMsg::Hello(Hello {
            v: if client.script.misbehaviour == Some(Misbehaviour::WrongVersion) {
                2
            } else {
                VERSION
            },
            token,
            name: client.script.name.clone(),
            formats: client.script.formats.clone(),
            profiles: client.script.profiles.clone(),
        });
        match client.script.misbehaviour {
            Some(Misbehaviour::NoHello) => {}
            Some(Misbehaviour::Garbage) => client.out.extend(b"\xff\xfe not a message\n"),
            _ => client.send(&hello),
        }
        client
    }

    /// Bytes from the host.
    pub fn receive(&mut self, bytes: &[u8]) {
        self.decoder.push(bytes);
        while let Ok(Some(line)) = self.decoder.next_line() {
            match decode::<HostMsg>(&line) {
                Ok(message) => self.handle(message),
                Err(error) => self.errors.push(error),
            }
        }
    }

    /// Bytes for the host.
    pub fn take_output(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.out)
    }

    /// Everything the host sent so far.
    pub fn received(&self) -> &[HostMsg] {
        &self.received
    }

    /// Whether the client is finished and wants to close.
    pub fn is_done(&self) -> bool {
        self.done
    }

    /// The frames sent so far.
    pub fn frames_sent(&self) -> u64 {
        self.seq
    }

    /// Problems the client hit.
    pub fn errors(&self) -> &[String] {
        &self.errors
    }

    /// Queue `message`.
    fn send(&mut self, message: &AppMsg) {
        self.out.extend(encode(message));
    }

    /// Handle one message from the host.
    fn handle(&mut self, message: HostMsg) {
        self.received.push(message.clone());
        match message {
            HostMsg::Welcome(welcome) => {
                self.generation(Geometry {
                    format: welcome.format,
                    width: welcome.width,
                    height: welcome.height,
                    stride: welcome.stride,
                    slot_bytes: welcome.slot_bytes,
                    generation: welcome.generation,
                });
                self.owned = vec![true; welcome.slots as usize];
                self.open(welcome.file.as_deref());
                self.after_welcome();
            }
            HostMsg::Resize(resize) => {
                let old = self.geometry.as_ref().map(|geometry| geometry.generation);
                let format = self.geometry.as_ref().map_or(Format::Bgra8, |g| g.format);
                self.generation(Geometry {
                    format,
                    width: resize.width,
                    height: resize.height,
                    stride: resize.stride,
                    slot_bytes: resize.slot_bytes,
                    generation: resize.generation,
                });
                self.owned.fill(true);
                self.open(resize.file.as_deref());
                if self.script.misbehaviour == Some(Misbehaviour::StaleGeneration) {
                    self.stale_frames(old.unwrap_or_default());
                }
            }
            HostMsg::Release { slot } => {
                let _ = self
                    .owned
                    .get_mut(slot as usize)
                    .map(|owned| std::mem::replace(owned, true));
            }
            HostMsg::Shown { .. } => self.want = true,
            HostMsg::Visible { visible } => self.visible = visible,
            HostMsg::Pointer(_)
            | HostMsg::Wheel(_)
            | HostMsg::Key(_)
            | HostMsg::Text { .. }
            | HostMsg::Focus { .. } => self.echo(&message),
            HostMsg::Refuse { .. } | HostMsg::Bye { .. } => self.done = true,
            HostMsg::Port(_) | HostMsg::Unknown => {}
        }
        self.render();
    }

    /// Start a new generation.
    fn generation(&mut self, geometry: Geometry) {
        self.geometry = Some(geometry);
        self.want = true;
    }

    /// Open the frames file, noting a failure.
    fn open(&mut self, path: Option<&str>) {
        let opened = self.pixels.open(path.unwrap_or_default());
        self.note(opened);
    }

    /// Keep `result`'s error, if any.
    fn note(&mut self, result: io::Result<()>) {
        if let Err(error) = result {
            self.errors.push(error.to_string());
        }
    }

    /// What a misbehaving client does once welcomed.
    fn after_welcome(&mut self) {
        match self.script.misbehaviour {
            Some(Misbehaviour::Oversize) => self.send(&AppMsg::Title {
                text: "x".repeat(70 * 1024),
            }),
            Some(Misbehaviour::Flood) => {
                for index in 0..3000 {
                    self.send(&AppMsg::Log {
                        level: crate::proto::LogLevel::Info,
                        text: format!("flood {index}"),
                    });
                }
            }
            Some(Misbehaviour::HalfLine) => {
                self.out.extend(b"{\"t\":\"fra");
                self.done = true;
            }
            _ => {}
        }
    }

    /// Send `slots + 1` frames tagged with the replaced `generation`.
    fn stale_frames(&mut self, generation: u64) {
        for slot in 0..=self.owned.len() as u32 {
            self.seq += 1;
            self.send(&AppMsg::Frame(Frame {
                slot,
                seq: self.seq,
                generation,
                damage: None,
            }));
        }
    }

    /// Emit `input` back on the `echo` port, when echoing.
    fn echo(&mut self, input: &HostMsg) {
        if self.script.echo {
            self.send(&AppMsg::Emit(PortMsg {
                name: "echo".to_owned(),
                mime: "application/json".to_owned(),
                data: Some(serde_json::to_value(input).unwrap_or_default()),
                base64: None,
            }));
        }
    }

    /// Draw and send the next frame, if one is due and a slot is free.
    fn render(&mut self) {
        let under_limit = self.script.max_frames.is_none_or(|max| self.seq < max);
        let slot = self.owned.iter().position(|&owned| owned);
        let Some(geometry) = self.geometry.clone() else {
            return;
        };
        let Some(slot) = slot.filter(|_| self.want && self.visible && under_limit && !self.done)
        else {
            return;
        };
        self.want = false;
        self.seq += 1;
        let bytes = draw(&geometry, self.seq);
        let written = self
            .pixels
            .write_at(slot as u64 * geometry.slot_bytes, &bytes);
        self.note(written);
        if self.script.misbehaviour == Some(Misbehaviour::TruncateFrames) {
            let truncated = self.pixels.truncate();
            self.note(truncated);
        }
        self.owned[slot] = false;
        let (wire_slot, damage) = match self.script.misbehaviour {
            Some(Misbehaviour::UnownedSlot) => (self.owned.len() as u32, None),
            Some(Misbehaviour::OutOfBoundsDamage) => (
                slot as u32,
                Some(vec![Rect::new(0, 0, geometry.width + 1, geometry.height)]),
            ),
            _ => (slot as u32, None),
        };
        self.send(&AppMsg::Frame(Frame {
            slot: wire_slot,
            seq: self.seq,
            generation: geometry.generation,
            damage,
        }));
    }
}

/// One slot's bytes for frame `seq`.
fn draw(geometry: &Geometry, seq: u64) -> Vec<u8> {
    let mut bytes = vec![0u8; geometry.slot_bytes as usize];
    for (y, row) in bytes.chunks_exact_mut(geometry.stride as usize).enumerate() {
        for (x, pixel) in row
            .chunks_exact_mut(4)
            .take(geometry.width as usize)
            .enumerate()
        {
            let [r, g, b, a] = expected_pixel(x as u32, y as u32, seq);
            pixel.copy_from_slice(&match geometry.format {
                Format::Bgra8 => [b, g, r, a],
                Format::Rgba8 => [r, g, b, a],
            });
        }
    }
    bytes
}
