//! The seams the hub runs behind: a [`Clock`], a [`Spawner`] for its
//! threads and an [`Rng`] for tokens and ids, with real implementations.
//! The `test-support` feature adds fakes in `fake`.

use std::io;
use std::time::Instant;

/// The time.
pub trait Clock: Send + Sync {
    /// Now.
    fn now(&self) -> Instant;
}

/// The system's monotonic clock.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

/// A job for a background thread.
pub type Job = Box<dyn FnOnce() + Send>;

/// Starts background threads.
pub trait Spawner: Send + Sync {
    /// Run `job` on a new thread named `name`.
    fn spawn(&self, name: &str, job: Job) -> io::Result<()>;
}

/// Real OS threads.
#[derive(Debug, Clone, Copy, Default)]
pub struct ThreadSpawner;

impl Spawner for ThreadSpawner {
    fn spawn(&self, name: &str, job: Job) -> io::Result<()> {
        std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(job)
            .map(drop)
    }
}

/// Random bytes.
pub trait Rng: Send + Sync {
    /// Fill `buf` with random bytes.
    fn fill(&self, buf: &mut [u8]) -> io::Result<()>;
}

/// The operating system's random source.
#[derive(Debug, Clone, Copy, Default)]
pub struct OsRng;

impl Rng for OsRng {
    fn fill(&self, buf: &mut [u8]) -> io::Result<()> {
        getrandom::fill(buf).map_err(random_error)
    }
}

/// A random-source failure as an I/O error.
pub(crate) fn random_error(error: getrandom::Error) -> io::Error {
    io::Error::other(format!("the system's random source failed: {error}"))
}

/// A 256-bit session token: 64 lowercase hex characters.
pub fn mint_token(rng: &dyn Rng) -> io::Result<String> {
    let mut bytes = [0u8; 32];
    rng.fill(&mut bytes)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// A 128-bit id: 26 lowercase base32 characters.
pub fn mint_id(rng: &dyn Rng) -> io::Result<String> {
    let mut bytes = [0u8; 16];
    rng.fill(&mut bytes)?;
    Ok(base32(&bytes))
}

/// `bytes` in RFC 4648 base32, lowercase, unpadded.
fn base32(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
    let mut out = String::new();
    let mut acc: u32 = 0;
    let mut bits = 0;
    for &byte in bytes {
        acc = (acc << 8) | u32::from(byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(char::from(ALPHABET[((acc >> bits) & 31) as usize]));
        }
    }
    let tail = (acc << (5 - bits)) & 31;
    out.extend((bits > 0).then(|| char::from(ALPHABET[tail as usize])));
    out
}

/// Whether two strings are equal, in time that depends only on their
/// lengths.
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    let diff = a
        .bytes()
        .zip(b.bytes())
        .fold(0u8, |acc, (x, y)| acc | (x ^ y));
    std::hint::black_box(diff) == 0 && a.len() == b.len()
}

#[cfg(test)]
mod tests;
