//! The `dmabuf` app side, exactly as protocol §4 says: take the fds that
//! came with `welcome`, map each with the CPU between
//! `DMA_BUF_IOCTL_SYNC` calls, and draw.

use std::os::fd::{AsFd, OwnedFd};

use rustix::ioctl::{Setter, ioctl, opcode};
use rustix::mm::{MapFlags, ProtFlags, mmap, munmap};

use super::{App, bgra};
use crate::dmabuf::PROFILE;

/// `DMA_BUF_SYNC_WRITE`.
const SYNC_WRITE: u64 = 2;

/// `DMA_BUF_SYNC_START`.
const SYNC_START: u64 = 0;

/// `DMA_BUF_SYNC_END`.
const SYNC_END: u64 = 4;

/// `DMA_BUF_IOCTL_SYNC`: `_IOW('b', 0, struct dma_buf_sync)`.
const DMA_BUF_IOCTL_SYNC: rustix::ioctl::Opcode = opcode::write::<u64>(b'b', 0);

/// Bracket CPU access to a DMA-BUF. Only a DMA-BUF accepts it, so this
/// also proves the host sent one.
fn sync(fd: &OwnedFd, flags: u64) {
    // SAFETY: DMA_BUF_IOCTL_SYNC reads one struct dma_buf_sync, a u64.
    unsafe { ioctl(fd, Setter::<DMA_BUF_IOCTL_SYNC, u64>::new(flags)) }
        .expect("DMA_BUF_IOCTL_SYNC on the host's DMA-BUF");
}

/// Draw frame `seq`'s pattern into the buffer `fd`, laid out as `stride`
/// bytes per row from `offset`.
pub fn draw(fd: &OwnedFd, stride: u32, offset: u32, width: u32, height: u32, seq: u64) {
    let len = offset as usize + stride as usize * height as usize;
    // SAFETY: a fresh shared mapping of the first `len` bytes of a buffer
    // the host sized to hold them.
    let at = unsafe {
        mmap(
            std::ptr::null_mut(),
            len,
            ProtFlags::READ | ProtFlags::WRITE,
            MapFlags::SHARED,
            fd.as_fd(),
            0,
        )
    }
    .expect("map the DMA-BUF");
    // SAFETY: the mapping is `len` writable bytes that only this function
    // touches until it is unmapped below.
    let bytes = unsafe { std::slice::from_raw_parts_mut(at.cast::<u8>(), len) };
    sync(fd, SYNC_START | SYNC_WRITE);
    let rows = bytes.get_mut(offset as usize..).unwrap_or_default();
    for (y, row) in rows.chunks_mut(stride as usize).enumerate() {
        for (x, pixel) in row.chunks_exact_mut(4).take(width as usize).enumerate() {
            pixel.copy_from_slice(&bgra(x as u32, y as u32, seq));
        }
    }
    sync(fd, SYNC_END | SYNC_WRITE);
    // SAFETY: unmaps exactly the mapping made above, which nothing uses
    // any more.
    unsafe { munmap(at, len) }.expect("unmap the DMA-BUF");
}

/// A whole app, as a launched child runs it: hello, take the fds, draw
/// frame 1 into slot 0, show it and leave.
pub fn run() {
    let (mut app, welcome) = App::from_env(&[PROFILE]);
    let number = |value: &serde_json::Value| value.as_u64().unwrap_or_default();
    let field = |name: &str| number(&welcome[name]) as u32;
    let first = |name: &str| number(&welcome[name][0]) as u32;
    let fds = app.take_fds(field("slots") as usize);
    let (width, height) = (field("width"), field("height"));
    draw(
        &fds[0],
        first("strides"),
        first("offsets"),
        width,
        height,
        1,
    );
    app.show_and_leave(0, 1, number(&welcome["generation"]));
}
