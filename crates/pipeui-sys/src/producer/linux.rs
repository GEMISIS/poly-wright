//! The `dmabuf` app side, exactly as protocol §4 says: take the fds that
//! came with `welcome`, map each with the CPU between
//! `DMA_BUF_IOCTL_SYNC` calls, and draw. Also [`MemfdAllocator`], a CPU
//! stand-in for DMA-BUF memory where no driver exports any (a container
//! with Mesa's lavapipe), so the backend still runs end to end.

use std::fs::File;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::fs::FileExt;

use rustix::fs::{MemfdFlags, memfd_create};
use rustix::ioctl::{Setter, ioctl, opcode};
use rustix::mm::{MapFlags, ProtFlags, mmap, munmap};

use super::{App, bgra};
use crate::dmabuf::{Allocator, Dmabuf, MODIFIER_LINEAR, PROFILE};
use crate::gpu::{Gpu, slot_texture, write_texture};

/// `DMA_BUF_SYNC_WRITE`.
const SYNC_WRITE: u64 = 2;

/// `DMA_BUF_SYNC_START`.
const SYNC_START: u64 = 0;

/// `DMA_BUF_SYNC_END`.
const SYNC_END: u64 = 4;

/// `DMA_BUF_IOCTL_SYNC`: `_IOW('b', 0, struct dma_buf_sync)`.
const DMA_BUF_IOCTL_SYNC: rustix::ioctl::Opcode = opcode::write::<u64>(b'b', 0);

/// Bracket CPU access to a DMA-BUF. Anything else (a memfd) refuses, which
/// is fine: it needs no bracket.
fn sync(fd: &OwnedFd, flags: u64) {
    // SAFETY: DMA_BUF_IOCTL_SYNC reads one struct dma_buf_sync, a u64.
    let _ = unsafe { ioctl(fd, Setter::<DMA_BUF_IOCTL_SYNC, u64>::new(flags)) };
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

/// Slots in memfds instead of DMA-BUFs, uploaded to their textures with
/// the CPU before each blit. A stand-in where no driver exports DMA-BUFs.
#[derive(Debug, Default)]
pub struct MemfdAllocator {
    /// Each slot's texture and memfd.
    slots: Vec<(wgpu::Texture, File, u32)>,
}

impl Allocator for MemfdAllocator {
    fn allocate(&mut self, gpu: &Gpu, width: u32, height: u32) -> Result<Dmabuf, String> {
        let stride = width * 4;
        let fd = memfd_create("pipeui-slot", MemfdFlags::CLOEXEC).expect("memfd_create");
        let file = File::from(fd);
        file.set_len(u64::from(stride) * u64::from(height))
            .expect("size the memfd");
        let fd = OwnedFd::from(file.try_clone().expect("dup the memfd"));
        let texture = slot_texture(&gpu.device, width, height);
        self.slots.push((texture.clone(), file, stride));
        Ok(Dmabuf {
            fd,
            stride,
            offset: 0,
            modifier: MODIFIER_LINEAR,
            texture,
        })
    }

    fn before_frame(&mut self, gpu: &Gpu, texture: &wgpu::Texture) -> Result<(), String> {
        let slot = self.slots.iter().find(|(slot, ..)| slot == texture);
        if let Some((texture, file, stride)) = slot {
            let mut bytes = vec![0; *stride as usize * texture.height() as usize];
            file.read_exact_at(&mut bytes, 0).expect("read the memfd");
            write_texture(gpu, texture, &bytes, *stride);
        }
        Ok(())
    }
}
