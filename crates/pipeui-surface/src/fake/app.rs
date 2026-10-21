//! [`FakeApp`]: a [`FakeClient`] on its own thread, connected the way a
//! real app connects, from the launch environment.

use std::io::Read;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, bounded};

use super::client::{FakeClient, FilePixels, Script};
use crate::conformance::AppProcess;
use crate::proto::HostMsg;
use crate::transport::connect;
use crate::{ENV_TOKEN, ENV_VIEW};

/// How a [`FakeApp`] run went.
#[derive(Debug, Clone, PartialEq)]
pub struct FakeReport {
    /// Everything the host sent.
    pub received: Vec<HostMsg>,
    /// Frames sent.
    pub frames: u64,
    /// Problems the client hit, starting with a failed connect.
    pub errors: Vec<String>,
}

/// A fake app running on a thread.
#[derive(Debug)]
pub struct FakeApp {
    /// Asks the thread to stop after its next read.
    stop: Arc<AtomicBool>,
    /// The thread's report, once it finishes.
    done: Receiver<FakeReport>,
}

/// `key`'s value in `env`.
fn lookup<'a>(env: &'a [(String, String)], key: &str) -> &'a str {
    env.iter()
        .find(|(name, _)| name == key)
        .map_or("", |(_, value)| value.as_str())
}

impl FakeApp {
    /// Launch a fake app with `env`, as a host would launch a real one.
    pub fn launch(env: &[(String, String)], script: Script) -> Self {
        let address = lookup(env, ENV_VIEW).to_owned();
        let token = lookup(env, ENV_TOKEN).to_owned();
        let stop = Arc::new(AtomicBool::new(false));
        let (report, done) = bounded(1);
        let flag = Arc::clone(&stop);
        std::thread::spawn(move || run(&address, &token, script, &flag, &report));
        Self { stop, done }
    }

    /// The run's report, waiting up to `timeout` for it to finish.
    pub fn wait(&self, timeout: Duration) -> Option<FakeReport> {
        self.done.recv_timeout(timeout).ok()
    }
}

impl AppProcess for FakeApp {
    fn kill(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// Connect, then trade bytes until the client or the host is done.
fn run(address: &str, token: &str, script: Script, stop: &AtomicBool, report: &Sender<FakeReport>) {
    let mut client = FakeClient::new(token, script, Box::new(FilePixels::default()));
    let mut errors = Vec::new();
    match connect(address).and_then(|conn| conn.split()) {
        Ok((mut reader, mut writer)) => {
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                let wrote = writer.write_all(&client.take_output());
                if wrote.is_err() || client.is_done() || stop.load(Ordering::SeqCst) {
                    break;
                }
                let read = reader.read(&mut buf).unwrap_or(0);
                if read == 0 {
                    break;
                }
                client.receive(buf.get(..read).unwrap_or_default());
            }
            writer.shutdown();
        }
        Err(error) => errors.push(format!("could not connect to `{address}`: {error}")),
    }
    errors.extend(client.errors().iter().cloned());
    let _ = report.send(FakeReport {
        received: client.received().to_vec(),
        frames: client.frames_sent(),
        errors,
    });
}
