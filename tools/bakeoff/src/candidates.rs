//! `candidates.toml`: the ids each role tries, and the judge order.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

/// The candidates file, parsed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
pub struct Candidates {
    /// Judges, first choice first; a candidate gets the first of another
    /// family.
    pub judge_order: Vec<String>,
    /// Full ids measured and reported but proposed only when they beat every
    /// other candidate by a clear margin (they cost too much to be a default).
    #[serde(default)]
    pub candidate_only: Vec<String>,
    /// Role → its candidates' full OpenRouter ids.
    pub roles: BTreeMap<String, Vec<String>>,
}

impl Candidates {
    /// Read and check the file at `path`.
    pub fn load(path: &Path) -> Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        Self::parse(&text).with_context(|| format!("in {}", path.display()))
    }

    /// Parse and check `text`.
    pub fn parse(text: &str) -> Result<Self> {
        let candidates: Self = toml::from_str(text)?;
        if candidates.judge_order.is_empty() {
            bail!("`judge_order` lists no judge");
        }
        for (role, ids) in &candidates.roles {
            if !crate::ROLES.contains(&role.as_str()) {
                bail!("unknown role `{role}`");
            }
            for id in ids.iter().chain(&candidates.judge_order) {
                if !id.contains('/') {
                    bail!("`{id}` is not a full OpenRouter id (vendor/model)");
                }
            }
        }
        let listed: std::collections::BTreeSet<&String> =
            candidates.roles.values().flatten().collect();
        for id in &candidates.candidate_only {
            if !id.contains('/') {
                bail!("`{id}` in `candidate_only` is not a full OpenRouter id (vendor/model)");
            }
            if !listed.contains(id) {
                bail!("`{id}` in `candidate_only` is not a candidate of any role");
            }
        }
        Ok(candidates)
    }

    /// The judge for `candidate`: `judge` when given, else the first of
    /// `judge_order` whose family differs from the candidate's.
    pub fn judge_for(&self, candidate: &str, judge: Option<&str>) -> Option<String> {
        if let Some(judge) = judge {
            return Some(judge.to_owned());
        }
        self.judge_order
            .iter()
            .find(|j| family(j) != family(candidate))
            .cloned()
    }
}

/// The family (maker) of an OpenRouter id, as the core roles table names
/// it from the vendor prefix (`moonshotai` → `moonshot`, `x-ai` → `xai`,
/// `z-ai` → `zhipu`, `meta-llama` → `meta`), so this tool and the app agree.
pub fn family(id: &str) -> String {
    polywright_core::capability::roles::table().maker_of_route("openrouter", id)
}

/// The bare name of an id: its last path segment (`claude-opus-5.5`).
pub fn bare(id: &str) -> &str {
    id.rsplit_once('/').map_or(id, |(_, name)| name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families_and_bare_names() {
        assert_eq!(family("moonshotai/kimi-k3"), "moonshot");
        assert_eq!(family("x-ai/grok-4.7"), "xai");
        assert_eq!(family("z-ai/glm-5.3-prime"), "zhipu");
        assert_eq!(family("openai/gpt-6.1-sol"), "openai");
        assert_eq!(family("meta-llama/llama-5"), "meta");
        assert_eq!(family("meta/muse-wonder"), "meta");
        assert_eq!(bare("anthropic/claude-opus-5.5"), "claude-opus-5.5");
        assert_eq!(bare("plain"), "plain");
    }

    #[test]
    fn the_judge_is_never_of_the_candidates_family() {
        let c = Candidates::parse(
            "judge_order = [\"anthropic/claude-opus-5.5\", \"openai/gpt-6.1-sol\"]\n[roles]\nfast = [\"anthropic/claude-haiku-5.5\"]\n",
        )
        .unwrap();
        assert_eq!(
            c.judge_for("anthropic/claude-haiku-5.5", None).as_deref(),
            Some("openai/gpt-6.1-sol")
        );
        assert_eq!(
            c.judge_for("meta/muse-wonder", None).as_deref(),
            Some("anthropic/claude-opus-5.5")
        );
        assert_eq!(c.judge_for("x/y", Some("j/k")).as_deref(), Some("j/k"));
    }

    #[test]
    fn bad_files_are_refused() {
        assert!(Candidates::parse("judge_order = []\n").is_err());
        assert!(Candidates::parse("judge_order = [\"a/b\"]\n[roles]\npoetry = []\n").is_err());
        assert!(
            Candidates::parse("judge_order = [\"a/b\"]\n[roles]\nfast = [\"bare\"]\n").is_err()
        );
    }

    #[test]
    fn candidate_only_ids_are_checked_once_against_the_roles() {
        let ok = "judge_order = [\"a/j\"]\ncandidate_only = [\"a/x\"]\n[roles]\nfast = [\"a/x\"]\nopen = [\"a/x\"]\n";
        assert_eq!(Candidates::parse(ok).unwrap().candidate_only, ["a/x"]);
        let typo = ok.replace("[\"a/x\"]\n[roles]", "[\"a/xx\"]\n[roles]");
        let err = Candidates::parse(&typo).unwrap_err().to_string();
        assert!(err.contains("a/xx") && err.contains("any role"), "{err}");
        let bare = ok.replace("[\"a/x\"]\n[roles]", "[\"x\"]\n[roles]");
        assert!(
            Candidates::parse(&bare)
                .unwrap_err()
                .to_string()
                .contains("`x`")
        );
    }

    #[test]
    fn the_shipped_file_parses() {
        let c = Candidates::load(&crate::tool_dir().join("candidates.toml")).unwrap();
        for role in crate::ROLES {
            assert!(c.roles.contains_key(role), "{role}");
        }
        let known =
            crate::openrouter::load_ids_file(&crate::tool_dir().join(crate::openrouter::IDS_FILE))
                .unwrap();
        for id in c.roles.values().flatten().chain(&c.judge_order) {
            assert!(known.contains_key(id), "{id} is not on OpenRouter");
        }
        for id in &c.roles["vision"] {
            assert!(known[id].sees_images(), "{id} cannot see images");
        }
    }
}
