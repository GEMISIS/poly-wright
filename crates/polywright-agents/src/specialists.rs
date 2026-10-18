//! The specialists: Leviath run graphs sent inline with each task.
//!
//! Each graph is written in TOML beside this file, in the same format as a
//! Leviath blueprint's `[graph]` table, and embedded at compile time. An
//! inline graph has no directory of its own, so none of them names a file of
//! code or a script tool. Check one with the real CLI by prepending a
//! `[blueprint]` header (`name`, `version`) and running `lev validate <dir>`
//! against a throwaway `LEVIATH_HOME`.
//!
//! Stages name models and never a provider, so Leviath starts each one on the
//! user's own provider preference (`default_provider`, `provider_order`,
//! `override_model`), as it does its bundled agents. Meta's `muse-spark-1.3`
//! is listed first, then a model from each other vendor. No graph has a
//! compaction model: Leviath runs one only on the provider it names, which
//! would bypass that preference.
//!
//! An unattended task allows file writes and edits, never the shell, so every
//! shell command a coder or scaffolder runs asks the user. Their stages say
//! so: learn from files, batch the few commands they must run (one test
//! command, reused), say why before each, and never work around a denial.

use polywright_backend::SpecialistDefinition;
use serde_json::Value;

use crate::{CODER_ID, INVESTIGATOR_ID, SCAFFOLDER_ID};

const CODER: &str = include_str!("graphs/coder.toml");
const INVESTIGATOR: &str = include_str!("graphs/investigator.toml");
const SCAFFOLDER: &str = include_str!("graphs/scaffolder.toml");

/// Every specialist, in the order the Project Agent sees them.
pub(crate) fn all() -> Vec<SpecialistDefinition> {
    vec![
        specialist(
            CODER_ID,
            "Coder",
            "Makes one bounded code change in its own git worktree, adds or updates the tests that \
             prove it, runs them, and reports what changed, the files touched, the tests run and \
             any caveats. Give it one change with concrete acceptance criteria. If the change \
             needs a decision only the user can make, it stops and reports the decision instead. \
             Each shell command it runs, such as its test command, waits for the user to approve \
             it.",
            false,
            CODER,
        ),
        specialist(
            INVESTIGATOR_ID,
            "Investigator",
            "Answers one question about the codebase by reading its files, with no shell and no \
             edits, and reports its findings with path:line references. Use it before asking the \
             user whenever the answer is in the code but takes more than a few reads to find.",
            true,
            INVESTIGATOR,
        ),
        specialist(
            SCAFFOLDER_ID,
            "Scaffolder",
            "Creates a new project's initial structure from accepted scaffold instructions: the \
             smallest working skeleton, with a README and a test command that passes, then \
             reports what it created. Only for setting up a project, not for features. Each \
             shell command it runs, such as an install or its test command, waits for the user \
             to approve it.",
            false,
            SCAFFOLDER,
        ),
    ]
}

fn specialist(
    id: &str,
    name: &str,
    description: &str,
    read_only: bool,
    source: &str,
) -> SpecialistDefinition {
    SpecialistDefinition {
        id: id.to_string(),
        name: name.to_string(),
        description: description.to_string(),
        read_only,
        graph: graph(source),
    }
}

/// The JSON form of the `[graph]` table in `source`.
fn graph(source: &str) -> Value {
    let mut file: Value = toml::from_str(source).expect("an embedded graph is valid TOML");
    file["graph"].take()
}
