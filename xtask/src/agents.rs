//! `cargo xtask agents`: write every built-in agent's graph, drawn.
//!
//! ```text
//! cargo xtask agents                 write target/agent-graphs.md
//! cargo xtask agents --out FILE      write FILE instead
//! ```
//!
//! The Markdown (a Mermaid flowchart and a stage table per agent, and a
//! legend of the roles) is built by `polywright_agents::diagram::markdown`,
//! from the graphs the catalog ships. This command runs the integration test
//! that writes it, so xtask takes no dependency on the agents crate.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

use crate::runner::{RealRunner, Runner};
use crate::workspace;

/// Where the Markdown goes by default, relative to the workspace root.
pub const DEFAULT_OUT: &str = "target/agent-graphs.md";

/// The environment variable the test writes the Markdown to.
pub const WRITE_VAR: &str = "POLYWRIGHT_WRITE_DIAGRAMS";

/// What `cargo xtask agents` was asked to do.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentsMode {
    /// Where to write the Markdown, or `None` for [`DEFAULT_OUT`].
    pub out: Option<PathBuf>,
}

impl AgentsMode {
    /// Parse the arguments after `cargo xtask agents`.
    pub fn parse(args: &[String]) -> Result<Self> {
        let mut mode = Self::default();
        let mut rest = args.iter();
        while let Some(flag) = rest.next() {
            if flag != "--out" {
                bail!("unknown `agents` argument `{flag}` (expected --out FILE)");
            }
            let Some(value) = rest.next() else {
                bail!("`--out` needs a value, e.g. `cargo xtask agents --out graphs.md`");
            };
            mode.out = Some(PathBuf::from(value));
        }
        Ok(mode)
    }
}

/// The file the Markdown is written to for `mode`, under `root`.
pub fn target(root: &Path, mode: &AgentsMode) -> PathBuf {
    match &mode.out {
        Some(out) => root.join(out),
        None => root.join(DEFAULT_OUT),
    }
}

/// Write the agents' diagrams for `mode`.
pub fn run(mode: AgentsMode) -> Result<()> {
    run_with(&RealRunner, &workspace::workspace_root(), &mode)
}

/// Write the agents' diagrams for `mode` through `runner`, from the
/// workspace at `root`, and print where they went.
pub fn run_with(runner: &dyn Runner, root: &Path, mode: &AgentsMode) -> Result<()> {
    let out = target(root, mode);
    let path = out.display().to_string();
    let args = [
        "test",
        "--quiet",
        "-p",
        "polywright-agents",
        "--test",
        "diagram",
    ];
    anyhow::ensure!(
        runner.run("cargo", &args, &[(WRITE_VAR, &path)])?,
        "writing the agent graphs failed; see above"
    );
    println!("{path}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::mock::MockRunner;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn the_default_is_under_target_and_out_replaces_it() {
        let root = Path::new("/repo");
        let mode = AgentsMode::parse(&[]).unwrap();
        assert!(target(root, &mode).ends_with("target/agent-graphs.md"));
        let mode = AgentsMode::parse(&args(&["--out", "g.md"])).unwrap();
        assert_eq!(target(root, &mode), root.join("g.md"));
    }

    #[test]
    fn bad_arguments_are_named() {
        let err = AgentsMode::parse(&args(&["--bogus"])).unwrap_err();
        assert!(err.to_string().contains("`--bogus`"), "{err}");
        let err = AgentsMode::parse(&args(&["--out"])).unwrap_err();
        assert!(err.to_string().contains("needs a value"), "{err}");
    }

    #[test]
    fn running_runs_the_diagram_test_once_and_failing_is_an_error() {
        let runner = MockRunner::new();
        run_with(&runner, Path::new("/repo"), &AgentsMode::default()).unwrap();
        let call = &runner.calls.borrow()[0];
        assert_eq!(call.program, "cargo");
        assert!(call.args.contains(&"diagram".to_string()));
        let failing = MockRunner::new().with_outcomes(vec![Ok(false)]);
        let err = run_with(&failing, Path::new("/repo"), &AgentsMode::default()).unwrap_err();
        assert!(err.to_string().contains("agent graphs failed"), "{err}");
    }
}
