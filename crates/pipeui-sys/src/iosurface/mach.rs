//! The Mach service behind `welcome`'s `mach` name: `bootstrap_check_in`
//! on a name no plist declares (launchd makes it in the caller's domain),
//! then a thread that answers requests with the current generation's
//! IOSurface send rights. Message layouts are protocol §4.1's.

use std::ffi::CString;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use mach2::bootstrap::{bootstrap_check_in, bootstrap_port};
use mach2::kern_return::KERN_SUCCESS;
use mach2::mach_port::{mach_port_deallocate, mach_port_mod_refs};
use mach2::message::{
    MACH_MSG_PORT_DESCRIPTOR, MACH_MSG_SUCCESS, MACH_MSG_TYPE_MOVE_SEND,
    MACH_MSG_TYPE_MOVE_SEND_ONCE, MACH_MSGH_BITS_COMPLEX, MACH_MSGH_BITS_REMOTE_MASK, MACH_RCV_MSG,
    MACH_RCV_TIMEOUT, MACH_RCV_TRAILER_AUDIT, MACH_SEND_MSG, MACH_SEND_TIMEOUT, mach_msg,
    mach_msg_audit_trailer_t, mach_msg_destroy, mach_msg_header_t,
};
use mach2::port::{MACH_PORT_NULL, MACH_PORT_RIGHT_RECEIVE, mach_port_t};
use mach2::traps::mach_task_self;

use super::{PidCheck, Ring, Surface};

/// A request's `msgh_id`.
pub const REQUEST_ID: i32 = 0x7077_0001;

/// A reply's `msgh_id`.
pub const REPLY_ID: i32 = 0x7077_0002;

/// A reply's status: the surfaces follow.
pub const STATUS_OK: u32 = 0;

/// A reply's status: the request named a generation that isn't current.
pub const STATUS_STALE: u32 = 1;

/// How long the service waits for a request before checking whether it
/// should stop, in milliseconds.
const POLL_MS: u32 = 100;

/// How long a reply may take to send, in milliseconds.
const SEND_MS: u32 = 1000;

/// A request: a header and the generation (§4.1 step 3).
const REQUEST_SIZE: u32 = 28;

/// A request as it arrives, with the audit trailer the kernel appends.
#[repr(C)]
#[derive(Debug, Default)]
struct Received {
    /// The header.
    header: mach_msg_header_t,
    /// The generation asked for.
    generation: u32,
    /// Who sent it.
    trailer: mach_msg_audit_trailer_t,
}

/// A request the service will answer.
#[derive(Debug, Clone, Copy)]
struct Request {
    /// The send-once right to reply on.
    reply: mach_port_t,
    /// The generation asked for.
    generation: u32,
    /// The sender's pid.
    pid: i32,
}

/// The receive right a name is checked in with. Dropping it removes the
/// name.
#[derive(Debug)]
struct ReceiveRight(mach_port_t);

impl Drop for ReceiveRight {
    fn drop(&mut self) {
        // SAFETY: this task holds exactly one receive right on the name,
        // which nothing else releases.
        unsafe { mach_port_mod_refs(mach_task_self(), self.0, MACH_PORT_RIGHT_RECEIVE, -1) };
    }
}

/// A running service. Dropping it stops the thread within [`POLL_MS`],
/// which then releases the name.
#[derive(Debug)]
pub(crate) struct Service {
    /// The bootstrap name.
    name: String,
    /// Tells the thread to stop.
    stop: Arc<AtomicBool>,
}

impl Service {
    /// Check `name` in and answer requests for `ring`'s surfaces from the
    /// processes `pids` allows.
    pub(crate) fn start(
        name: &str,
        ring: Arc<Mutex<Ring>>,
        pids: Arc<dyn PidCheck>,
    ) -> Result<Self, String> {
        let port = check_in(name)?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = Arc::clone(&stop);
        let spawned = std::thread::Builder::new()
            .name("pipeui-iosurface".to_owned())
            .spawn(move || serve(&port, &ring, pids.as_ref(), &stopping));
        spawned
            .as_ref()
            .map(drop)
            .map_err(ToString::to_string)
            .map(|()| Self {
                name: name.to_owned(),
                stop,
            })
    }

    /// The bootstrap name.
    pub(crate) fn name(&self) -> &str {
        &self.name
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// `bootstrap_check_in(name)`: a receive right for a new name in this
/// user's launchd domain.
fn check_in(name: &str) -> Result<ReceiveRight, String> {
    let text = CString::new(name).unwrap_or_default();
    let mut port = MACH_PORT_NULL;
    // SAFETY: `text` is NUL-terminated and outlives the call, `port` is a
    // valid out pointer, and libSystem sets `bootstrap_port` at start-up.
    let kr = unsafe { bootstrap_check_in(bootstrap_port, text.as_ptr(), &mut port) };
    (kr == KERN_SUCCESS)
        .then_some(ReceiveRight(port))
        .ok_or(format!("bootstrap_check_in({name}) failed: {kr:#x}"))
}

/// Answer requests on `port` until told to stop.
fn serve(port: &ReceiveRight, ring: &Mutex<Ring>, pids: &dyn PidCheck, stop: &AtomicBool) {
    while !stop.load(Ordering::SeqCst) {
        if let Some(request) = receive(port) {
            answer(request, ring, pids);
        }
    }
}

/// The next well-formed request, or `None` after [`POLL_MS`] without one.
/// Malformed messages are destroyed, with any rights they carried.
fn receive(port: &ReceiveRight) -> Option<Request> {
    let mut buf = Received::default();
    // MACH_RCV_TRAILER_TYPE(FORMAT_0) | MACH_RCV_TRAILER_ELEMENTS(AUDIT).
    let trailer = (MACH_RCV_TRAILER_AUDIT as i32 & 0xf) << 24;
    let size = u32::try_from(size_of::<Received>()).unwrap_or_default();
    // SAFETY: `buf` is a writable repr(C) buffer of `size` bytes and this
    // task holds the receive right on `port`.
    let kr = unsafe {
        mach_msg(
            &mut buf.header,
            MACH_RCV_MSG | MACH_RCV_TIMEOUT | trailer,
            0,
            size,
            port.0,
            POLL_MS,
            MACH_PORT_NULL,
        )
    };
    let header = buf.header;
    let received = kr == MACH_MSG_SUCCESS;
    let valid = received
        && header.msgh_size == REQUEST_SIZE
        && header.msgh_id == REQUEST_ID
        && header.msgh_bits & MACH_MSGH_BITS_COMPLEX == 0
        && header.msgh_bits & MACH_MSGH_BITS_REMOTE_MASK == MACH_MSG_TYPE_MOVE_SEND_ONCE;
    if received && !valid {
        // SAFETY: a message was received into `buf`; destroying it releases
        // whatever rights it carried.
        unsafe { mach_msg_destroy(&mut buf.header) };
    }
    let pid = i32::try_from(buf.trailer.msgh_audit.val[5]).unwrap_or_default();
    valid.then_some(Request {
        reply: header.msgh_remote_port,
        generation: buf.generation,
        pid,
    })
}

/// Answer `request`: the surfaces if it is for the current generation,
/// `STATUS_STALE` if not, nothing (a send-once notification) if `pids`
/// refuses its sender.
fn answer(request: Request, ring: &Mutex<Ring>, pids: &dyn PidCheck) {
    if !pids.allowed(request.pid) {
        // SAFETY: the reply right is a send-once right this task received
        // and owns; releasing it sends the requester a send-once
        // notification instead of a reply.
        unsafe { mach_port_deallocate(mach_task_self(), request.reply) };
        return;
    }
    let ring = ring.lock().unwrap_or_else(PoisonError::into_inner);
    let current = u64::from(request.generation) == ring.generation;
    let ports: Vec<mach_port_t> = ring
        .surfaces
        .iter()
        .filter(|_| current)
        .map(Surface::mach_port)
        .collect();
    drop(ring);
    let status = u32::from(!current) * STATUS_STALE;
    send(&mut reply(
        request.reply,
        &ports,
        request.generation,
        status,
    ));
}

/// The reply, as 32-bit words: header, body, one port descriptor per
/// surface (moving its send right), then `{generation, status}`.
pub(crate) fn reply(
    to: mach_port_t,
    ports: &[mach_port_t],
    generation: u32,
    status: u32,
) -> Vec<u32> {
    let count = u32::try_from(ports.len()).unwrap_or_default();
    let size = 4 * (9 + 3 * count);
    let bits = MACH_MSG_TYPE_MOVE_SEND_ONCE | MACH_MSGH_BITS_COMPLEX;
    let id = REPLY_ID.cast_unsigned();
    let mut words = vec![bits, size, to, MACH_PORT_NULL, MACH_PORT_NULL, id, count];
    // mach_msg_port_descriptor_t: name, pad1, then pad2 (16 bits),
    // disposition and type (8 bits each), little-endian.
    let kind = (MACH_MSG_PORT_DESCRIPTOR << 24) | (MACH_MSG_TYPE_MOVE_SEND << 16);
    for &port in ports {
        words.extend([port, 0, kind]);
    }
    words.extend([generation, status]);
    words
}

/// Send a message built by [`reply`]. A send that fails leaves its rights
/// with this task, so they are destroyed rather than leaked.
pub(crate) fn send(words: &mut [u32]) -> i32 {
    let size = words.get(1).copied().unwrap_or_default();
    let header = words.as_mut_ptr().cast::<mach_msg_header_t>();
    // SAFETY: `words` is a well-formed, 4-byte aligned message of `size`
    // bytes, laid out by `reply`, and every right it names is this
    // task's to move.
    let kr = unsafe {
        mach_msg(
            header,
            MACH_SEND_MSG | MACH_SEND_TIMEOUT,
            size,
            0,
            MACH_PORT_NULL,
            SEND_MS,
            MACH_PORT_NULL,
        )
    };
    if kr != MACH_MSG_SUCCESS {
        // SAFETY: the failed send returned the message's rights to this
        // task; destroying it releases them.
        unsafe { mach_msg_destroy(header) };
    }
    kr
}

#[cfg(test)]
mod tests;
