//! The made desk: how a run's check stage gets at a file its own media
//! stage made, to measure it ([`crate::context_mcp`]'s `check_made`).
//!
//! A check stage sees only stand-ins for the media its run made: the
//! bytes live in the run's part store, which Leviath serves by the run's
//! id. The context tools run in a process of their own, started by
//! Leviath, with no way to that store; PolyWright's service has one, the
//! same it lands the run's media through ([`crate::outputs`]). So they
//! meet in the run's own staged folder
//! ([`polywright_context::stage::StagedRun`]), in [`MADE_DIR`]:
//!
//! 1. `check_made` leaves a request, `<id>.request.json`, naming the made
//!    entry (its name, or its sha256), and waits up to [`MADE_WAIT`] for
//!    the answer, reading every [`MADE_POLL`].
//! 2. The service, reading every task's folder while it runs
//!    ([`Service::poll_made`]), fetches the file from the run as landing
//!    does, by its sha256 when the entry is one and by its name otherwise,
//!    and leaves it beside the request as `<id>.blob` with its answer,
//!    `<id>.answer.json`; a file the run doesn't have is answered as not
//!    something this run made ([`Service::answer_made`]).
//! 3. The tool measures the file and holds it to the part's contract.
//!
//! The tool never reads outside the run's folder: a request is resolved
//! only through the run's own id, so a sha256 of some other run's part, or
//! a path, is nothing this run made. An answer that doesn't come in time
//! is written by the tool itself, so the wait happens once.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use leviath_core::mime::sha256_hex;
use polywright_backend::{BackendError, RunFile};
use polywright_context::stage::StagedRun;
use polywright_core::TaskId;
use serde::{Deserialize, Serialize};

use crate::service::Service;

/// Where, in a run's staged folder, made files are asked for and answered.
pub(crate) const MADE_DIR: &str = "made";

/// How long `check_made` waits for its file: within the two minutes
/// Leviath gives an MCP call.
pub(crate) const MADE_WAIT: Duration = Duration::from_secs(95);

/// How often a waiting check reads for its answer.
pub(crate) const MADE_POLL: Duration = Duration::from_millis(500);

/// How often a running task's made desk is read, in milliseconds.
pub(crate) const MADE_EVERY_MS: u64 = 1_000;

/// What a request that names nothing this run made is answered with.
pub(crate) const NOT_MADE: &str = "not something this run made";

/// A check stage's request for a file its run made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MadeRequest {
    /// The made entry: its name, or its sha256.
    pub(crate) made: String,
}

/// The service's answer: the file, beside the request, or why there is
/// none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MadeAnswer {
    /// The made entry the request named.
    pub(crate) made: String,
    /// Why there is no file, when there isn't.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) error: Option<String>,
}

/// The id a request for `made` is kept under: a name safe as a file's.
pub(crate) fn request_id(made: &str) -> String {
    let hash = sha256_hex(made.as_bytes());
    hash.get(..16).unwrap_or(&hash).to_owned()
}

/// The file of `id` with `suffix` in the made desk at `staged`.
fn desk_file(staged: &Path, id: &str, suffix: &str) -> PathBuf {
    staged.join(MADE_DIR).join(format!("{id}.{suffix}"))
}

/// What a run's part the request names is fetched as: a part by its
/// sha256 (64 hex digits), a file it handed back by its bare name; `None`
/// for anything else (a path, an empty name), which is nothing a run made.
fn run_file(made: &str) -> Option<RunFile> {
    let sha = made.len() == 64 && made.bytes().all(|b| b.is_ascii_hexdigit());
    if sha {
        return Some(RunFile::Blob(made.to_ascii_lowercase()));
    }
    let name = !made.is_empty()
        && made.len() <= 255
        && made != "."
        && made != ".."
        && !made.contains(['/', '\\']);
    name.then(|| RunFile::Artifact(made.to_owned()))
}

/// The answer left for `id` in the desk at `staged`, if any.
fn read_answer(staged: &Path, id: &str) -> Option<MadeAnswer> {
    let text = std::fs::read_to_string(desk_file(staged, id, "answer.json")).ok()?;
    serde_json::from_str(&text).ok()
}

/// Leave `answer` for `id` in the desk at `staged`, with `bytes` as its
/// file when there is one, and take its request away. One that can't be
/// written is only logged: the check then stops waiting at [`MADE_WAIT`].
pub(crate) fn write_answer(staged: &Path, id: &str, answer: &MadeAnswer, bytes: Option<&[u8]>) {
    let text = serde_json::to_string_pretty(answer).expect("an answer is JSON");
    let written = std::fs::create_dir_all(staged.join(MADE_DIR))
        .and_then(|()| match bytes {
            Some(bytes) => std::fs::write(desk_file(staged, id, "blob"), bytes),
            None => Ok(()),
        })
        .and_then(|()| std::fs::write(desk_file(staged, id, "answer.json"), text));
    if let Err(error) = written {
        tracing::warn!(%id, %error, "a made file's answer could not be written");
    }
    let _ = std::fs::remove_file(desk_file(staged, id, "request.json"));
}

/// The requests in the desk at `staged` that no answer answers yet, by id.
pub(crate) fn requests(staged: &Path) -> Vec<(String, MadeRequest)> {
    let entries = std::fs::read_dir(staged.join(MADE_DIR))
        .into_iter()
        .flatten();
    let mut asked: Vec<(String, MadeRequest)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let id = name.strip_suffix(".request.json")?.to_string();
            let text = std::fs::read_to_string(entry.path()).ok()?;
            let request: MadeRequest = serde_json::from_str(&text).ok()?;
            (read_answer(staged, &id).is_none()).then_some((id, request))
        })
        .collect();
    asked.sort_by(|a, b| a.0.cmp(&b.0));
    asked
}

/// The file `made` names among what the run of the desk at `staged` made:
/// asked of the service and waited for up to `wait`, reading every `poll`;
/// `Err` with why when there is none, or none came in time. A name that is
/// no made entry's is refused without asking.
pub(crate) fn ask(
    staged: &Path,
    made: &str,
    wait: Duration,
    poll: Duration,
) -> Result<Vec<u8>, String> {
    if run_file(made).is_none() {
        return Err(format!(
            "{made:?} is {NOT_MADE}: name a made entry, or its sha256"
        ));
    }
    let id = request_id(made);
    let found = |answer: MadeAnswer| match answer.error {
        Some(error) => Err(error),
        None => std::fs::read(desk_file(staged, &id, "blob"))
            .map_err(|error| format!("the made file couldn't be read: {error}")),
    };
    if let Some(answer) = read_answer(staged, &id) {
        return found(answer);
    }
    let request = MadeRequest {
        made: made.to_owned(),
    };
    let text = serde_json::to_string_pretty(&request).expect("a request is JSON");
    let asked = std::fs::create_dir_all(staged.join(MADE_DIR))
        .and_then(|()| std::fs::write(desk_file(staged, &id, "request.json"), text));
    if let Err(error) = asked {
        return Err(format!("the made file couldn't be asked for: {error}"));
    }
    let started = Instant::now();
    loop {
        if let Some(answer) = read_answer(staged, &id) {
            return found(answer);
        }
        if started.elapsed() >= wait {
            let late = MadeAnswer {
                made: made.to_owned(),
                error: Some(format!("{made:?} wasn't fetched in time")),
            };
            write_answer(staged, &id, &late, None);
            return found(late);
        }
        std::thread::sleep(poll);
    }
}

impl Service {
    /// Answer `task`'s requests for made files every
    /// [`Service::made_poll_ms`] while it runs, on the async runtime, each
    /// read on a blocking thread. One reader a task: a task whose desk is
    /// read already keeps its reader.
    pub(crate) fn poll_made(self: &Arc<Self>, task: &TaskId) {
        if !self.state().made_read.insert(task.clone()) {
            return;
        }
        let service = Arc::clone(self);
        let task = task.clone();
        self.runtime.spawn(async move {
            loop {
                let every = service.made_poll_ms.load(Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(every)).await;
                if !service.keep_reading_made(&task) {
                    break;
                }
                let reader = Arc::clone(&service);
                let read = task.clone();
                let _ = tokio::task::spawn_blocking(move || reader.answer_made(&read)).await;
            }
        });
    }

    /// Whether `task` still runs, so its desk is read again; once it does
    /// not, its reader is let go, under the same lock that starts one, so
    /// a task picked up meanwhile gets its own.
    fn keep_reading_made(&self, task: &TaskId) -> bool {
        let mut state = self.state();
        let running = state.tasks.contains_key(task);
        if !running {
            state.made_read.remove(task);
        }
        running
    }

    /// Answer every request for a made file in `task`'s desk: each fetched
    /// from the task's run as landing fetches its media, by sha256 or by
    /// name, through the run's own id alone. A task whose run hasn't been
    /// accepted yet keeps its requests for the next read.
    pub(crate) fn answer_made(&self, task: &TaskId) {
        let run = {
            let state = self.state();
            state
                .tasks
                .get(task)
                .and_then(|live| live.record.run_id.clone())
        };
        let Some(run) = run else {
            return;
        };
        let staged = StagedRun::new(&self.project.root, &task.0);
        for (id, request) in requests(staged.dir()) {
            let Some(file) = run_file(&request.made) else {
                continue;
            };
            let fetched = self.backend.run_file(run.clone(), file);
            let (bytes, error) = match self.runtime.block_on(fetched) {
                Ok(bytes) => (Some(bytes), None),
                Err(BackendError::NotFound(_)) => {
                    (None, Some(format!("{:?} is {NOT_MADE}", request.made)))
                }
                Err(error) => (None, Some(format!("PolyWright couldn't fetch it: {error}"))),
            };
            let answer = MadeAnswer {
                made: request.made,
                error,
            };
            write_answer(staged.dir(), &id, &answer, bytes.as_deref());
        }
    }
}

#[cfg(test)]
mod tests;
