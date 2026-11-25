//! An agent that makes no piece, set up by PolyWright itself: a hookup of
//! the text block for one that only reads the project and reports, or of
//! the code block for one that changes its files ([`Work`]).
//!
//! Such an agent picks no item and lands on no piece
//! ([`polywright_core::hookup::Hookup::for_kind`] is `None`), so there is
//! nothing to wire and no model is asked to set it up: what it is for, and
//! what its work centres on, are its standing instructions, as an old
//! agent's are when it is converted ([`crate::agent_convert`]). It runs
//! like the built-in agent its block is: the text block's answer goes to
//! whoever asked, and the code block's changes land as the coder's do.

use leviath_core::mime::MimeRegistry;
use polywright_agents::blocks;
use polywright_backend::tools::CreateSpecialistArgs;
use polywright_core::hookup::{Hookup, InputValue};
use polywright_core::kind::KindCatalog;

use super::Made;
use super::listed::shown;
use super::route::Work;
use crate::hookup::preset::INSTRUCTIONS;
use crate::specialists::MAX_ID_CHARS;

/// The most words of its purpose a derived name takes.
const NAME_WORDS: usize = 4;

/// The name of an agent asked for as `purpose`, when it was given none:
/// its first few words, the first a capital.
pub(crate) fn name_of(purpose: &str) -> String {
    let words: Vec<&str> = purpose
        .split(|c: char| !c.is_alphanumeric() && c != '-' && c != '\'')
        .filter(|word| !word.is_empty())
        .take(NAME_WORDS)
        .collect();
    let said = words.join(" ");
    let mut chars = said.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => "Project agent".to_owned(),
    }
}

/// The id a new agent named `name` takes: its words in kebab-case, at most
/// [`MAX_ID_CHARS`] characters, numbered from 2 while `taken` says one is
/// another agent's.
pub(crate) fn id_of(name: &str, taken: &dyn Fn(&str) -> bool) -> String {
    let words: Vec<String> = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let mut stem = String::new();
    for word in words {
        let longer = stem.len() + word.len() + usize::from(!stem.is_empty());
        if longer > MAX_ID_CHARS - 3 {
            break;
        }
        if !stem.is_empty() {
            stem.push('-');
        }
        stem.push_str(&word);
    }
    if stem.is_empty() {
        stem = "project-agent".to_owned();
    }
    let mut id = stem.clone();
    let mut n = 2;
    while taken(&id) {
        id = format!("{stem}-{n}");
        n += 1;
    }
    id
}

/// Its standing instructions: what it is for, and what its work centres
/// on.
pub(crate) fn instructions(purpose: &str, focus: Option<&str>) -> String {
    let mut said = purpose.trim().to_owned();
    let focus = focus.map(str::trim).filter(|focus| !focus.is_empty());
    if let Some(focus) = focus {
        said.push_str(&format!("\n\nWhat its work centres on: {focus}"));
    }
    said
}

/// The agent `args` asks for, which does `work` on the whole project, as
/// `(id, name)`: its hookup, and how the lists show it in `catalog`.
pub(crate) fn made(
    args: &CreateSpecialistArgs,
    work: Work,
    (id, name): (&str, &str),
    (catalog, registry): (&KindCatalog, &MimeRegistry),
) -> Made {
    let block = blocks::block(work.block()).expect("a project agent's block is PolyWright's");
    let mut hookup = Hookup::for_project(id, name, &block.blueprint_name());
    let purpose = args.purpose.trim();
    // Its description is what it is for, in its first sentence.
    let line = purpose.lines().next().unwrap_or_default();
    let first = line.split_inclusive(". ").next().unwrap_or_default();
    first.trim().clone_into(&mut hookup.description);
    let told = instructions(purpose, args.focus.as_deref());
    hookup
        .with
        .insert(INSTRUCTIONS.to_owned(), InputValue::Text(told));
    let shown = shown(&hookup, catalog, registry);
    Made {
        hookup,
        shown,
        manifest: None,
    }
}

#[cfg(test)]
mod tests;
