//! `polywright key [--provider ID] < FILE`: store a provider's API key;
//! `polywright key --forget [--provider ID]`: take it away again.
//!
//! The key is read from stdin, which must be a pipe or a file: a key typed at
//! the terminal would be echoed, so that is refused. It is wrapped in a
//! [`Secret`] at once and stored by the service
//! ([`Command::StoreProviderKey`]) by the same rules the window follows: in
//! Leviath's own store when Leviath can serve (ready, or only short of a
//! provider, as a fresh Leviath is), so specialists can use it too, and in
//! PolyWright's own item otherwise. The provider is OpenRouter unless
//! `--provider` names another the catalog shows; one it does not show is a
//! usage error.
//!
//! The service checks Leviath before it stores the key when it has not
//! checked it yet, as it has not for this command, so the key goes where
//! Leviath stands now; it never first sends Leviath this provider's old key,
//! which the new one replaces. The command waits for the setup report that
//! follows the store and says where the key went: to Leviath, for
//! specialists too, or to PolyWright's own storage, and why Leviath did not
//! take it. It fails when PolyWright finds no key.
//!
//! `--forget` reads no stdin. It reads where the key is found, with
//! Leviath checked, then sends [`Command::ForgetKey`], the command Settings
//! sends: PolyWright's copy goes, and Leviath's when it can serve. It says
//! what came of it from the facts: removed from both, still set by an
//! environment variable, or what still holds it; and it fails when nothing
//! was removed (no key was stored, or Leviath kept its copy).

use std::io::{BufRead, Write};

use anyhow::Context;
use polywright_core::capability::ProviderAuth;
use polywright_core::provider_commands;
use polywright_core::providers::ProviderEntry;
use polywright_core::setup::{BackendStatus, KeyOrigin, ProviderCredential, SetupReport};
use polywright_core::worker::{NoticeLevel, Subject};
use polywright_core::{Command, Event, Secret, WorkerLink};

use crate::UsageError;
use crate::headless;
use crate::setup::{await_checked, await_setup, origin_text};

/// What `key` says when stdin is not one key.
pub const KEY_USAGE: &str =
    "pipe exactly one API key into stdin, for example `polywright key < key.txt`";

/// What `key` says when stdin is the terminal.
pub const NOT_FROM_A_TERMINAL: &str = "refusing to read an API key typed at the terminal, \
     where it would be echoed; pipe it in instead, for example `polywright key < key.txt`";

/// Read the key from `stdin`: one word, with surrounding whitespace ignored.
///
/// Refuses, with a [`UsageError`], a terminal (`is_terminal`), an empty
/// input, and anything with more than one word.
pub fn read_key(stdin: &mut dyn BufRead, is_terminal: bool) -> anyhow::Result<Secret> {
    if is_terminal {
        return Err(UsageError(NOT_FROM_A_TERMINAL.to_string()).into());
    }
    let mut text = String::new();
    stdin
        .read_to_string(&mut text)
        .context("could not read the API key from stdin")?;
    let mut words = text.split_whitespace();
    match (words.next(), words.next()) {
        (Some(key), None) => Ok(Secret::new(key.to_string())),
        _ => Err(UsageError(KEY_USAGE.to_string()).into()),
    }
}

/// The provider a key is for, by its id, or a [`UsageError`] when the
/// catalog does not show it.
pub fn provider(id: &str) -> anyhow::Result<&'static ProviderEntry> {
    provider_commands::offered(id).map_err(|message| UsageError(message).into())
}

/// Store `key` for `entry` through the service on `link`, and write where
/// the key went to `out`. Notices the service sends on the way go to `err`.
pub fn run(
    key: Secret,
    entry: &ProviderEntry,
    link: &WorkerLink,
    wait: &dyn Fn(),
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> anyhow::Result<()> {
    let store = Command::StoreProviderKey {
        provider: entry.id.to_string(),
        key,
    };
    headless::send(link, store)?;
    let report = await_setup(link, wait, err)?;
    headless::write_text(out, &stored_text(entry, &report)?)
}

/// What to say once `entry`'s key is stored, from the report that followed:
/// in Leviath, so specialists can use it; in PolyWright's own storage, and
/// why Leviath did not take it; or in the environment variable that wins
/// over both. Fails when the report does not find the key.
pub fn stored_text(entry: &ProviderEntry, report: &SetupReport) -> anyhow::Result<String> {
    let state = report
        .providers
        .iter()
        .find(|row| row.id == entry.id)
        .map(|row| &row.state);
    match state {
        Some(ProviderCredential::Key {
            origin: KeyOrigin::LeviathFile | KeyOrigin::LeviathKeychain,
        }) => Ok(format!(
            "Stored the {} key in Leviath; specialists can use it.\n",
            entry.name
        )),
        Some(ProviderCredential::Key {
            origin: KeyOrigin::PolyWrightKeychain,
        }) => Ok(format!(
            "Stored the {} key in PolyWright's own storage; {}.\n",
            entry.name,
            not_in_leviath(&report.backend)
        )),
        Some(ProviderCredential::Key { origin }) => Ok(format!(
            "Stored the {} key.\nPolyWright finds it in {}.\n",
            entry.name,
            origin_text(origin)
        )),
        Some(
            ProviderCredential::Missing { detail }
            | ProviderCredential::StoreUnavailable { detail },
        ) => anyhow::bail!("the key was stored, but PolyWright still finds none: {detail}"),
        Some(ProviderCredential::Grant { .. }) | None => {
            anyhow::bail!("the key was stored, but PolyWright still finds none")
        }
    }
}

/// The key provider `id` names, for `--forget`, or a [`UsageError`] when
/// the catalog does not show it or it signs in instead.
pub fn key_provider(id: &str) -> anyhow::Result<&'static ProviderEntry> {
    let entry = provider(id)?;
    match entry.auth {
        ProviderAuth::ApiKey => Ok(entry),
        _ => Err(UsageError(format!(
            "{} connects with a sign-in, not a key: sign out in Settings › Providers",
            entry.name
        ))
        .into()),
    }
}

/// Forget `entry`'s key through the service on `link`, the way Settings
/// does, and write what came of it to `out`. Where the key was found is
/// read first, with Leviath checked; then it is forgotten. Notes the
/// service sends on the way go to `err`; a refusal is the error, and so is
/// a forget that removed nothing: no key was stored, or Leviath kept its
/// copy.
pub fn forget(
    entry: &ProviderEntry,
    link: &WorkerLink,
    wait: &dyn Fn(),
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> anyhow::Result<()> {
    headless::send(link, Command::LoadSetup)?;
    let before = await_checked(link, wait, err)?;
    if !matches!(
        state_of(entry, Some(&before)),
        Some(ProviderCredential::Key { .. })
    ) {
        anyhow::bail!(
            "no {} key was stored in Leviath or PolyWright, so nothing was removed",
            entry.name
        );
    }
    // A service gone by now is found by the wait, which says so.
    let _sent = link.send(Command::ForgetKey(entry.id.to_string()));
    let mut waiting = ForgetWait {
        entry,
        report: None,
        answer: None,
        err,
    };
    headless::pump(link, wait, &mut waiting)?;
    let note = waiting.answer.unwrap_or_default();
    let text = forgotten_text(entry, waiting.report.as_ref(), note.as_deref())?;
    headless::write_text(out, &text)
}

/// `entry`'s row's state in `report`.
fn state_of<'a>(
    entry: &ProviderEntry,
    report: Option<&'a SetupReport>,
) -> Option<&'a ProviderCredential> {
    let rows = report.into_iter().flat_map(|report| &report.providers);
    let row = rows.into_iter().find(|row| row.id == entry.id);
    row.map(|row| &row.state)
}

/// Waits for the provider's answer to a forget, keeping the last setup
/// report before it.
struct ForgetWait<'a> {
    entry: &'a ProviderEntry,
    report: Option<SetupReport>,
    /// The provider's answer: what the user should know about it.
    answer: Option<Option<String>>,
    err: &'a mut dyn Write,
}

impl headless::Listener for ForgetWait<'_> {
    fn event(&mut self, event: Event) -> anyhow::Result<()> {
        match event {
            Event::Setup(report) => self.report = Some(report),
            Event::ProviderDone { provider, note } if provider == self.entry.id => {
                self.answer = Some(note);
            }
            Event::Refused {
                subject: Subject::Settings | Subject::Provider(_),
                message,
            } => anyhow::bail!("{message}"),
            Event::Notice {
                level: NoticeLevel::Error,
                text,
            } => anyhow::bail!("{text}"),
            // A warning comes again as the answer's note, said once at the
            // end.
            Event::Notice {
                level: NoticeLevel::Info,
                text,
            } => {
                let line = format!("{}: {text}\n", headless::notice_prefix(NoticeLevel::Info));
                headless::write_text(self.err, &line)?;
            }
            _ => {}
        }
        Ok(())
    }

    fn between(&mut self) -> anyhow::Result<()> {
        Ok(())
    }

    fn done(&self) -> bool {
        self.answer.is_some()
    }
}

/// What came of forgetting `entry`'s key, from the facts: the report that
/// followed (`after`) and the answer's `note`, which is set when Leviath
/// kept its copy or could not be asked. Never claims Leviath let go of a
/// key it kept: then it is an error, saying what still holds it. A key an
/// environment variable still sets is said as such.
pub fn forgotten_text(
    entry: &ProviderEntry,
    after: Option<&SetupReport>,
    note: Option<&str>,
) -> anyhow::Result<String> {
    let name = entry.name;
    let (in_leviath, variable) = match state_of(entry, after) {
        Some(ProviderCredential::Key { origin }) => match origin {
            KeyOrigin::LeviathFile | KeyOrigin::LeviathKeychain => {
                (Some(origin_text(origin)), None)
            }
            KeyOrigin::Environment(variable) => (None, Some(variable.as_str())),
            KeyOrigin::PolyWrightKeychain => (None, None),
        },
        _ => (None, None),
    };
    let still = match variable {
        Some(variable) => format!(", and it is still set by {variable}: unset it to stop using it"),
        None => String::new(),
    };
    if let Some(why) = note {
        anyhow::bail!("PolyWright's storage no longer holds the {name} key{still}. {why}");
    }
    if let Some(where_) = in_leviath {
        anyhow::bail!(
            "PolyWright's storage no longer holds the {name} key, but Leviath still does, in \
             {where_}{still}"
        );
    }
    Ok(match variable {
        Some(_) => format!("Leviath and PolyWright no longer hold the {name} key{still}.\n"),
        None => format!("Removed the {name} key from Leviath and PolyWright.\n"),
    })
}

/// Why a key is in PolyWright's own storage rather than Leviath's, from
/// Leviath's status after the store.
pub fn not_in_leviath(backend: &BackendStatus) -> String {
    match backend {
        BackendStatus::NotInstalled { .. } => "Leviath is not installed".to_string(),
        BackendStatus::NeedsAttention { problem, .. } => {
            format!("Leviath could not be started: {problem}")
        }
        BackendStatus::Ready { .. } | BackendStatus::NeedsProvider { .. } => {
            "Leviath didn't take it, so specialists can't use it yet".to_string()
        }
        BackendStatus::Unknown => "Leviath could not be checked".to_string(),
    }
}

#[cfg(test)]
#[path = "key_tests.rs"]
mod tests;
