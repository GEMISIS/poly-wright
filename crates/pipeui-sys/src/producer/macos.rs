//! The `iosurface` app side, exactly as protocol §4.1 says: look the
//! service up, send one request with a send-once reply right, take the
//! surfaces from the reply's port descriptors, and draw with the CPU under
//! `IOSurfaceLock`. [`run`] shows one frame and leaves; [`serve`] is a
//! whole conformant app, for `surface-test`'s GPU checks.

use std::ffi::CString;

use mach2::bootstrap::{bootstrap_look_up, bootstrap_port};
use mach2::kern_return::KERN_SUCCESS;
use mach2::mach_port::{mach_port_allocate, mach_port_deallocate, mach_port_mod_refs};
use mach2::message::{
    MACH_MSG_SUCCESS, MACH_MSG_TYPE_COPY_SEND, MACH_MSG_TYPE_MAKE_SEND_ONCE, MACH_RCV_MSG,
    MACH_RCV_TIMEOUT, MACH_SEND_MSG, mach_msg, mach_msg_header_t,
};
use mach2::port::{MACH_PORT_NULL, MACH_PORT_RIGHT_RECEIVE};
use mach2::traps::mach_task_self;
use objc2_io_surface::IOSurfaceLockOptions;
use serde_json::{Value, json};

use super::{App, bgra};
use crate::iosurface::{PROFILE, REPLY_ID, REQUEST_ID, STATUS_OK, Surface};

/// How long to wait for the reply, in milliseconds.
const REPLY_MS: u32 = 5000;

/// The words a reply can take: header, body, three descriptors, two words
/// of data, and room for any trailer.
const REPLY_WORDS: usize = 64;

/// Fetch `generation`'s surfaces from the service `name` (§4.1 steps 1-5).
pub fn fetch(name: &str, generation: u64) -> Result<Vec<Surface>, String> {
    let text = CString::new(name).unwrap_or_default();
    let mut service = MACH_PORT_NULL;
    // SAFETY: `text` is NUL-terminated and outlives the call, `service` is
    // a valid out pointer, and libSystem sets `bootstrap_port`.
    let looked = unsafe { bootstrap_look_up(bootstrap_port, text.as_ptr(), &mut service) };
    if looked != KERN_SUCCESS {
        return Err(format!("bootstrap_look_up({name}) failed: {looked:#x}"));
    }
    let mut reply = MACH_PORT_NULL;
    // SAFETY: `reply` is a valid out pointer for a new receive right.
    unsafe { mach_port_allocate(mach_task_self(), MACH_PORT_RIGHT_RECEIVE, &mut reply) };
    let mut words = [0u32; REPLY_WORDS];
    let bits = MACH_MSG_TYPE_COPY_SEND | (MACH_MSG_TYPE_MAKE_SEND_ONCE << 8);
    let generation = u32::try_from(generation).unwrap_or_default();
    let request = [
        bits,
        28,
        service,
        reply,
        0,
        REQUEST_ID.cast_unsigned(),
        generation,
    ];
    words
        .iter_mut()
        .zip(request)
        .for_each(|(word, value)| *word = value);
    let size = u32::try_from(size_of_val(&words)).unwrap_or_default();
    // SAFETY: `words` holds a well-formed 28-byte request and has room for
    // the reply; this task holds the receive right on `reply`.
    let kr = unsafe {
        mach_msg(
            words.as_mut_ptr().cast::<mach_msg_header_t>(),
            MACH_SEND_MSG | MACH_RCV_MSG | MACH_RCV_TIMEOUT,
            28,
            size,
            reply,
            REPLY_MS,
            MACH_PORT_NULL,
        )
    };
    // SAFETY: both rights are this task's, released once each.
    unsafe {
        mach_port_deallocate(mach_task_self(), service);
        mach_port_mod_refs(mach_task_self(), reply, MACH_PORT_RIGHT_RECEIVE, -1);
    }
    let count = (words[6] as usize).min(3);
    let at = |index: usize| words.get(index).copied().unwrap_or_default();
    let answered = kr == MACH_MSG_SUCCESS && at(5) == REPLY_ID.cast_unsigned();
    let status = at(8 + 3 * count);
    let ports: Vec<u32> = (0..count).map(|slot| at(7 + 3 * slot)).collect();
    let surfaces: Option<Vec<Surface>> =
        ports.iter().map(|&port| Surface::from_port(port)).collect();
    for port in ports {
        // SAFETY: each descriptor moved a send right to this task.
        unsafe { mach_port_deallocate(mach_task_self(), port) };
    }
    match (answered, status, surfaces) {
        (true, STATUS_OK, Some(surfaces)) => Ok(surfaces),
        _ => Err(format!(
            "the host didn't hand over the surfaces (mach_msg {kr:#x}, id {:#x}, status {status})",
            at(5)
        )),
    }
}

/// Draw frame `seq`'s pattern into `surface` with the CPU.
pub fn draw(surface: &Surface, seq: u64) {
    let raw = surface.raw();
    let (width, height, stride) = (raw.width(), raw.height(), raw.bytes_per_row());
    // SAFETY: a write lock with no options and no seed out pointer.
    unsafe { raw.lock(IOSurfaceLockOptions::empty(), std::ptr::null_mut()) };
    let base = raw.base_address().as_ptr().cast::<u8>();
    // SAFETY: while locked, the base address points at bytes_per_row ×
    // height writable bytes, and nothing else touches them.
    let bytes = unsafe { std::slice::from_raw_parts_mut(base, stride * height) };
    for (y, row) in bytes.chunks_mut(stride).enumerate() {
        for (x, pixel) in row.chunks_exact_mut(4).take(width).enumerate() {
            let (x, y) = (x as u32, y as u32);
            pixel.copy_from_slice(&bgra(x, y, seq));
        }
    }
    // SAFETY: unlocks the lock taken above.
    unsafe { raw.unlock(IOSurfaceLockOptions::empty(), std::ptr::null_mut()) };
}

/// One generation's surfaces, and which slots the app owns.
struct Ring {
    /// The generation.
    generation: u64,
    /// Its surfaces, in slot order.
    surfaces: Vec<Surface>,
    /// Per slot: whether the app owns it.
    owned: Vec<bool>,
}

impl Ring {
    /// Fetch the generation a `welcome` or `resize` announces.
    fn fetch(line: &Value) -> Self {
        let generation = line["generation"].as_u64().unwrap_or_default();
        let name = line["mach"].as_str().unwrap_or_default();
        let surfaces = fetch(name, generation).expect("fetch the surfaces");
        let owned = vec![true; surfaces.len()];
        Self {
            generation,
            surfaces,
            owned,
        }
    }
}

/// A conformant app on the profile, as `surface-test` checks one, from the
/// launch environment `env`: a frame per `shown` into a slot it owns, each
/// `resize` followed, until the host says `bye`. Returns the frames sent.
///
/// The host closes the connection right after `bye`, so a frame drawn for
/// a `shown` sent just before it can meet a closed socket. That frame
/// doesn't count, and the `bye` already waiting to be read ends the loop.
pub fn serve(env: &[(String, String)]) -> u64 {
    let (mut app, welcome) = App::launch(env, &[PROFILE]);
    let mut ring = Ring::fetch(&welcome);
    let (mut seq, mut sent, mut want) = (0, 0, true);
    loop {
        let free = ring.owned.iter().position(|&owned| owned);
        if let Some(slot) = free.filter(|_| want) {
            (seq, want) = (seq + 1, false);
            draw(&ring.surfaces[slot], seq);
            ring.owned[slot] = false;
            let generation = ring.generation;
            let frame = json!({"t": "frame", "slot": slot, "seq": seq, "generation": generation});
            sent += u64::from(app.try_send(&frame).is_ok());
        }
        let line = app.receive();
        match line["t"].as_str().unwrap_or_default() {
            "release" => {
                let slot = line["slot"].as_u64().unwrap_or_default() as usize;
                ring.owned
                    .get_mut(slot)
                    .into_iter()
                    .for_each(|owned| *owned = true);
            }
            "shown" => want = true,
            "resize" => (ring, want) = (Ring::fetch(&line), true),
            "bye" => return sent,
            _ => {}
        }
    }
}

/// A whole app, as a launched child runs it: hello, fetch, draw frame 1
/// into slot 0, show it and leave.
pub fn run() {
    let (mut app, welcome) = App::from_env(&[PROFILE]);
    let generation = welcome["generation"].as_u64().unwrap_or_default();
    let name = welcome["mach"].as_str().unwrap_or_default();
    let surfaces = fetch(name, generation).expect("fetch the surfaces");
    draw(&surfaces[0], 1);
    app.show_and_leave(0, 1, generation);
}
