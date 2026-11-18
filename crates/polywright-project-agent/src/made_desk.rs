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
//!    ([`Service::poll_made`]), fetches the file from the run. A sha256 is
//!    fetched as the part it is. A name is looked up in the parts the run
//!    holds now, which a run still going keeps its made files among
//!    ([`resolve`]), and the part found is fetched by its sha256; a name
//!    the listing doesn't have is tried as one of the run's files by name,
//!    which a finished run has. The file is left beside the request as
//!    `<id>.blob` with its answer, `<id>.answer.json`. A file the run
//!    doesn't have is answered as not something this run made, with what it
//!    does hold; a listing that couldn't be read is answered as just that,
//!    never as not made ([`Service::answer_made`]).
//! 3. The tool measures the file and holds it to the part's contract.
//!
//! The tool never reads outside the run's folder: a request is resolved
//! only through the run's own id, so a sha256 of some other run's part, or
//! a path, is nothing this run made. An answer that doesn't come in time
//! is no answer: the request stays for the service, and asking again reads
//! the file once it comes. An answer is kept only when it is a file asked
//! for by its sha256, whose bytes can't change; any other is cleared when
//! its name is asked again, since a name can come to mean a newer part and
//! a refusal is only true for the moment it was given.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use leviath_core::mime::sha256_hex;
use polywright_backend::{Backend, BackendError, RunFile, RunPart};
use polywright_context::stage::StagedRun;
use polywright_core::TaskId;
use serde::{Deserialize, Serialize};

use crate::readers::Desk;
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

/// Whether `made` is a part's sha256: 64 hex digits.
fn is_sha(made: &str) -> bool {
    made.len() == 64 && made.bytes().all(|b| b.is_ascii_hexdigit())
}

/// What a run's part the request names is fetched as: a part by its
/// sha256 (64 hex digits), a file it handed back by its bare name; `None`
/// for anything else (a path, an empty name), which is nothing a run made.
fn run_file(made: &str) -> Option<RunFile> {
    if is_sha(made) {
        return Some(RunFile::Blob(made.to_ascii_lowercase()));
    }
    let name = !made.is_empty()
        && made.len() <= 255
        && made != "."
        && made != ".."
        && !made.contains(['/', '\\']);
    name.then(|| RunFile::Artifact(made.to_owned()))
}

/// How many of a run's held names a refusal lists.
const NAMES_SHOWN: usize = 12;

/// The first 12 hex digits of `sha256`, how a part with no name is shown.
fn short(sha256: &str) -> String {
    sha256
        .chars()
        .take(12)
        .collect::<String>()
        .to_ascii_lowercase()
}

/// The sha256 of the part of `parts` that `made` names: the last part
/// listed under exactly that name (a file made again under a name is the
/// newer take), or else the one `made` stands in for, a name whose stem
/// is the first 12 hex digits of a part's sha256, alone or after a `-`
/// (`audio-fb14b1a713c8.mp3`, which is all a check stage is shown of what
/// its run made, and `fb14b1a713c8.mp3`, which Leviath names an unnamed
/// part when it exports it).
fn resolve(parts: &[RunPart], made: &str) -> Option<String> {
    let named = parts
        .iter()
        .rev()
        .find(|part| part.name.as_deref() == Some(made));
    let stem = made.rsplit_once('.').map_or(made, |(stem, _)| stem);
    let tail = stem.rsplit_once('-').map_or(stem, |(_, tail)| tail);
    let stands_in = || {
        let wanted = tail.to_ascii_lowercase();
        let hex = wanted.len() == 12 && wanted.bytes().all(|b| b.is_ascii_hexdigit());
        let found = hex.then(|| parts.iter().rev().find(|p| short(&p.sha256) == wanted));
        found.flatten()
    };
    named
        .or_else(stands_in)
        .map(|part| part.sha256.to_ascii_lowercase())
}

/// The refusal for `made`, a name the run holds nothing under: it says
/// what the run does hold, so the next ask can name one. A part with no
/// name is listed by its short form and its type, which asks for it.
fn not_made(made: &str, parts: &[RunPart]) -> String {
    let mut held: Vec<String> = Vec::new();
    for part in parts {
        let label = match &part.name {
            Some(name) => format!("{name:?}"),
            None => format!("{} ({})", short(&part.sha256), part.mime_type),
        };
        if !held.contains(&label) {
            held.push(label);
        }
    }
    if held.is_empty() {
        return format!("{made:?} is {NOT_MADE}");
    }
    let more = held.len().saturating_sub(NAMES_SHOWN);
    held.truncate(NAMES_SHOWN);
    let tail = if more > 0 {
        format!(" and {more} more")
    } else {
        String::new()
    };
    format!("{made:?} is {NOT_MADE}; it holds {}{tail}", held.join(", "))
}

/// What one pass over the desk has read of the run's parts, read once, on
/// the first request that needs it: Leviath replays the run's file for each
/// listing. `Err` is why the listing couldn't be read.
type Held = Option<Result<Vec<RunPart>, String>>;

/// `file` of the run `run`, a refusal from the backend's `NotFound`, in
/// `missing`'s words, and any other failure as the fetch's own.
async fn get(
    backend: &dyn Backend,
    run: &str,
    file: RunFile,
    missing: impl FnOnce() -> String,
) -> Result<Vec<u8>, String> {
    backend
        .run_file(run.to_owned(), file)
        .await
        .map_err(|error| match error {
            BackendError::NotFound(raw) => {
                tracing::debug!(%raw, "a made file is not in the run");
                missing()
            }
            other => format!("PolyWright couldn't fetch it: {other}"),
        })
}

/// The bytes of what `made` names in the run `run`, or the words that say
/// why there are none. A sha256 is fetched as the part it is. A name is
/// looked up among the parts the run holds now ([`resolve`]), which is the
/// only place a run still going keeps what it made; a run's files by name
/// are those of its final answer, so that route is the fallback for a run
/// that has finished. When neither has it, the answer says what the run
/// does hold, or, when the listing couldn't be read, that it couldn't be:
/// never that the file isn't there, which isn't known.
async fn fetch(
    backend: &dyn Backend,
    run: &str,
    made: &str,
    held: &mut Held,
) -> Result<Vec<u8>, String> {
    if is_sha(made) {
        let blob = RunFile::Blob(made.to_ascii_lowercase());
        return get(backend, run, blob, || not_made(made, &[])).await;
    }
    if held.is_none() {
        let read = backend.run_parts(run.to_owned()).await;
        *held = Some(read.map_err(|error| {
            tracing::warn!(%error, "the run's parts couldn't be listed");
            error.to_string()
        }));
    }
    let listed = held.as_ref().and_then(|read| read.as_ref().ok());
    let parts = listed.map_or(&[][..], Vec::as_slice);
    let missing = || match held.as_ref().and_then(|read| read.as_ref().err()) {
        Some(why) => format!(
            "PolyWright couldn't read what the run holds ({why}), so {made:?} wasn't \
             checked: ask again"
        ),
        None => not_made(made, parts),
    };
    match resolve(parts, made) {
        Some(sha) => get(backend, run, RunFile::Blob(sha), missing).await,
        None => get(backend, run, RunFile::Artifact(made.to_owned()), missing).await,
    }
}

/// The answer left for `id` in the desk at `staged`, if any.
fn read_answer(staged: &Path, id: &str) -> Option<MadeAnswer> {
    let text = std::fs::read_to_string(desk_file(staged, id, "answer.json")).ok()?;
    serde_json::from_str(&text).ok()
}

/// Leave `answer` for `id` in the desk at `staged`, with `bytes` as its
/// file when there is one, its request taken away first: a request asked
/// again once the answer is seen is never the one taken away. One that
/// can't be written is only logged: the check then stops waiting at
/// [`MADE_WAIT`].
pub(crate) fn write_answer(staged: &Path, id: &str, answer: &MadeAnswer, bytes: Option<&[u8]>) {
    let _ = std::fs::remove_file(desk_file(staged, id, "request.json"));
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
    named_made(made)?;
    post(staged, made)?;
    wait_answer(staged, made, wait, poll)
}

/// `Err` saying so when `made` names no made entry nor a sha256.
fn named_made(made: &str) -> Result<(), String> {
    match run_file(made) {
        Some(_) => Ok(()),
        None => Err(format!(
            "{made:?} is {NOT_MADE}: name a made entry, or its sha256"
        )),
    }
}

/// The answer to a request for `made` already left in the desk at `staged`
/// ([`post`]), waited for up to `wait`, reading every `poll`: the file's
/// bytes, or `Err` with why there are none. The request is not left again,
/// so an answer that came in since it was left is the one read.
pub(crate) fn wait_answer(
    staged: &Path,
    made: &str,
    wait: Duration,
    poll: Duration,
) -> Result<Vec<u8>, String> {
    named_made(made)?;
    let id = request_id(made);
    let started = Instant::now();
    loop {
        if let Some(answer) = read_answer(staged, &id) {
            return match answer.error {
                Some(error) => Err(error),
                None => std::fs::read(desk_file(staged, &id, "blob"))
                    .map_err(|error| format!("the made file couldn't be read: {error}")),
            };
        }
        if started.elapsed() >= wait {
            // No answer is written: the service may still answer, and a
            // later ask reads it.
            return Err(format!("{made:?} wasn't fetched in time"));
        }
        std::thread::sleep(poll);
    }
}

/// Leave the request for `made` in the desk at `staged` for the service,
/// without waiting for its answer, so several asked one after another are
/// fetched together. An answer left by an earlier ask is kept only when it
/// is a file asked for by its sha256, whose bytes can't change, and then
/// there is nothing to ask; any other is cleared first, since a refusal is
/// only true for the moment it was given and a name can come to mean a
/// newer part.
pub(crate) fn post(staged: &Path, made: &str) -> Result<(), String> {
    let id = request_id(made);
    let kept = read_answer(staged, &id).is_some_and(|a| a.error.is_none() && is_sha(made));
    if kept {
        return Ok(());
    }
    let _ = std::fs::remove_file(desk_file(staged, &id, "answer.json"));
    let _ = std::fs::remove_file(desk_file(staged, &id, "blob"));
    let request = MadeRequest {
        made: made.to_owned(),
    };
    let text = serde_json::to_string_pretty(&request).expect("a request is JSON");
    std::fs::create_dir_all(staged.join(MADE_DIR))
        .and_then(|()| std::fs::write(desk_file(staged, &id, "request.json"), text))
        .map_err(|error| format!("the made file couldn't be asked for: {error}"))
}

impl Service {
    /// Answer `task`'s requests for made files every
    /// [`Service::made_poll_ms`] while it runs, on the async runtime, each
    /// read on a blocking thread ([`crate::readers`]).
    pub(crate) fn poll_made(self: &Arc<Self>, task: &TaskId) {
        let every = |service: &Service| service.made_poll_ms.load(Ordering::SeqCst);
        self.read_desk(task, Desk::Made, every, |service, task| {
            service.answer_made(task);
        });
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
        let mut held: Held = None;
        for (id, request) in requests(staged.dir()) {
            if run_file(&request.made).is_none() {
                continue;
            }
            let fetched = fetch(self.backend.as_ref(), &run, &request.made, &mut held);
            let (bytes, error) = match self.runtime.block_on(fetched) {
                Ok(bytes) => (Some(bytes), None),
                Err(words) => (None, Some(words)),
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
