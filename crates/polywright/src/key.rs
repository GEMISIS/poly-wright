//! `polywright key [--share] < FILE`: store the model API key.
//!
//! The key is read from stdin, which must be a pipe or a file: a key typed at
//! the terminal would be echoed, so that is refused. It is wrapped in a
//! [`Secret`] at once and stored by the service ([`Command::StoreApiKey`]),
//! which always writes PolyWright's own keychain item and reads that item
//! from then on. With `--share` (consent to change the user's Leviath setup)
//! the service also gives the key to Leviath through Leviath's own settings,
//! which works whichever credential store Leviath keeps its keys in.
//!
//! Without `--share` the key is PolyWright's alone, which it reads only when
//! its credential source is [`CredentialSource::PolyWright`], so the command
//! makes sure the source is switched. It then reports where PolyWright now
//! finds a key, and fails if it still finds none.
//!
//! Storing a key never asks the service to check Leviath: the command waits
//! for the one setup report that follows each settings command, and reads
//! only its credentials.

use std::io::{BufRead, Write};

use anyhow::Context;
use polywright_core::settings::CredentialSource;
use polywright_core::setup::CredentialStatus;
use polywright_core::{Command, Secret, WorkerLink};

use crate::UsageError;
use crate::headless;
use crate::setup::{await_setup, origin_text};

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

/// Store `key` through the service on `link`, shared with Leviath when
/// `share` is set, and write where PolyWright now finds a key to `out`.
/// Notices the service sends on the way go to `err`.
pub fn run(
    key: Secret,
    share: bool,
    link: &WorkerLink,
    wait: &dyn Fn(),
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> anyhow::Result<()> {
    headless::send(
        link,
        Command::StoreApiKey {
            key,
            share_with_leviath: share,
        },
    )?;
    let mut report = await_setup(link, wait, err)?;
    if !share {
        headless::send(
            link,
            Command::SetCredentialSource(CredentialSource::PolyWright),
        )?;
        report = await_setup(link, wait, err)?;
    }
    headless::write_text(out, &stored_text(share, &report.credentials)?)
}

/// What to say once the key is stored, given where PolyWright now looks.
/// Fails when PolyWright still finds no key.
pub fn stored_text(share: bool, status: &CredentialStatus) -> anyhow::Result<String> {
    let Some(origin) = &status.found else {
        anyhow::bail!(
            "the key was stored, but PolyWright still finds none: {}",
            status.detail
        );
    };
    let stored = if share {
        "Stored the API key for PolyWright, and gave it to Leviath through its own settings so \
         specialists can use it."
    } else {
        "Stored the API key for PolyWright only, and switched PolyWright to reading its own key."
    };
    let mut text = format!(
        "{stored}\nPolyWright finds a key in {}.\n",
        origin_text(origin)
    );
    if !status.detail.is_empty() {
        text.push_str(&format!("{}\n", status.detail));
    }
    Ok(text)
}

#[cfg(test)]
#[path = "key_tests.rs"]
mod tests;
