//! The model bake-off: every candidate in `candidates.toml` runs each role's
//! tasks (`tasks/<role>/*.toml`) on OpenRouter, is scored on quality first and
//! speed second, and each role gets a proposed model order for the owner to
//! approve by hand.
//!
//! ```text
//! cargo xtask bakeoff [--roles r,..] [--models m,..] [--runs N] [--max-spend USD]
//!                     [--out DIR] [--dry-run] [--no-cache] [--judge MODEL]
//!                     [--refresh-ids] [--jobs N] [--timeout SECS]
//!                     [--check-timeout SECS] [--keep N] [--from-report FILE]
//! ```
//!
//! The key comes from `OPENROUTER_API_KEY` only. `--dry-run` prints the task
//! matrix and a cost estimate from the prices in `openrouter_ids.txt`, with no
//! network. A live run stops cleanly, writing a partial report, once the
//! running total of `usage.cost` reaches `--max-spend` (default 5.00 USD).
//! Nothing here ever writes into `crates/`.

pub mod cache;
pub mod candidates;
pub mod checks;
pub mod estimate;
pub mod judge;
pub mod openrouter;
pub mod report;
pub mod runner;
pub mod score;
pub mod tasks;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

/// Every role the bake-off ranks, in report order. `design` is not one:
/// only a project agent's own stages name it, and no task here measures
/// what they do, so its order in the roles table stays as approved.
pub const ROLES: [&str; 7] = [
    "defined", "open", "review", "vision", "fast", "chat", "decide",
];

/// The default cap on what one run may spend, in USD.
pub const DEFAULT_MAX_SPEND: f64 = 5.0;

/// The default per-request timeout, in seconds.
pub const DEFAULT_TIMEOUT_SECS: u64 = 180;

/// The default limit on one `cargo test` of candidate code, in seconds.
pub const DEFAULT_CHECK_TIMEOUT_SECS: u64 = 120;

/// How many (role, model) pairs run at once by default.
pub const DEFAULT_JOBS: usize = 6;

/// The usage text for `--help`.
pub const HELP: &str = "\
Usage: cargo xtask bakeoff [options]

  --roles r,..       Only these roles (defined, open, review, vision, fast, chat, decide)
  --models m,..      Only these candidates (full OpenRouter ids or bare names)
  --runs N           Repeat every task N times (default 1)
  --max-spend USD    Stop once usage.cost totals this much (default 5.00)
  --out DIR          Where the report goes (default target/bakeoff/<YYYY-MM-DD-HHMM>/)
  --dry-run          Print the task matrix and a cost estimate; no network
  --no-cache         Ignore and do not write target/bakeoff/cache
  --judge MODEL      Judge every candidate with MODEL instead of judge_order
  --refresh-ids      Rewrite tools/bakeoff/openrouter_ids.txt from OpenRouter and exit
  --jobs N           (role, model) pairs run at once (default 6)
  --timeout SECS     Per-request timeout; a timeout is a failure (default 180)
  --keep N           Entries a proposed list keeps, Meta included (default 7)
  --max-failure-rate R  Failure rate (0..1) from which a model goes after the rest (default 0.25)
  --from-report FILE Re-score FILE (a report.json) into --out: no network calls
  --check-timeout S  Wall-clock limit on one cargo test of candidate code; the
                     process group is killed and the run fails (default 120)

The key is read from OPENROUTER_API_KEY only.
";

/// What one invocation was asked to do.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// The roles to run; every role when empty.
    pub roles: Vec<String>,
    /// The candidates to run; every listed candidate when empty.
    pub models: Vec<String>,
    /// How many times each task runs.
    pub runs: u32,
    /// The spend cap, in USD.
    pub max_spend: f64,
    /// Where the report goes, or `None` for a dated folder under
    /// `target/bakeoff/`.
    pub out: Option<PathBuf>,
    /// Print the matrix and estimate only.
    pub dry_run: bool,
    /// Bypass the response cache.
    pub no_cache: bool,
    /// The judge for every candidate, overriding `judge_order`.
    pub judge: Option<String>,
    /// Rewrite `openrouter_ids.txt` and exit.
    pub refresh_ids: bool,
    /// Concurrent (role, model) pairs.
    pub jobs: usize,
    /// Per-request timeout, in seconds.
    pub timeout_secs: u64,
    /// The wall-clock limit on one `cargo test` of a candidate's code, in
    /// seconds.
    pub check_timeout_secs: u64,
    /// How many entries a proposed list keeps, the Meta id included.
    pub keep: usize,
    /// The failure rate from which a model goes after every other.
    pub max_failure_rate: f64,
    /// A `report.json` to re-score instead of running anything.
    pub from_report: Option<PathBuf>,
    /// Print the usage and exit.
    pub help: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            roles: Vec::new(),
            models: Vec::new(),
            runs: 1,
            max_spend: DEFAULT_MAX_SPEND,
            out: None,
            dry_run: false,
            no_cache: false,
            judge: None,
            refresh_ids: false,
            jobs: DEFAULT_JOBS,
            timeout_secs: DEFAULT_TIMEOUT_SECS,
            check_timeout_secs: DEFAULT_CHECK_TIMEOUT_SECS,
            keep: score::DEFAULT_KEEP,
            max_failure_rate: score::DEFAULT_MAX_FAILURE_RATE,
            from_report: None,
            help: false,
        }
    }
}

impl Options {
    /// Parse the arguments after the binary's name.
    pub fn parse(args: &[String]) -> Result<Self> {
        let mut options = Self::default();
        let mut rest = args.iter();
        while let Some(flag) = rest.next() {
            match flag.as_str() {
                "--dry-run" => options.dry_run = true,
                "--no-cache" => options.no_cache = true,
                "--refresh-ids" => options.refresh_ids = true,
                "--help" | "-h" => options.help = true,
                "--roles" | "--models" | "--runs" | "--max-spend" | "--out" | "--judge"
                | "--jobs" | "--timeout" | "--check-timeout" | "--keep" | "--from-report"
                | "--max-failure-rate" => {
                    let Some(value) = rest.next() else {
                        bail!("`{flag}` needs a value");
                    };
                    options.set(flag, value)?;
                }
                other => bail!("unknown argument `{other}`\n\n{HELP}"),
            }
        }
        Ok(options)
    }

    /// Set the value flag `flag` to `value`.
    fn set(&mut self, flag: &str, value: &str) -> Result<()> {
        match flag {
            "--roles" => {
                self.roles = list(value);
                for role in &self.roles {
                    if !ROLES.contains(&role.as_str()) {
                        bail!(
                            "unknown role `{role}` (expected one of {})",
                            ROLES.join(", ")
                        );
                    }
                }
            }
            "--models" => self.models = list(value),
            "--runs" => {
                self.runs = value.parse().context("`--runs` takes a whole number")?;
                if self.runs == 0 {
                    bail!("`--runs` must be at least 1");
                }
            }
            "--max-spend" => {
                self.max_spend = value
                    .parse()
                    .context("`--max-spend` takes a number of USD")?;
                if self.max_spend.is_nan() || self.max_spend <= 0.0 {
                    bail!("`--max-spend` must be above 0");
                }
            }
            "--keep" => {
                self.keep = value.parse().context("`--keep` takes a whole number")?;
                if self.keep < score::MIN_OPENAI + 1 {
                    bail!("`--keep` must be at least {}", score::MIN_OPENAI + 1);
                }
            }
            "--max-failure-rate" => {
                self.max_failure_rate = value
                    .parse()
                    .context("`--max-failure-rate` takes a number")?;
                if !(self.max_failure_rate > 0.0 && self.max_failure_rate <= 1.0) {
                    bail!("`--max-failure-rate` must be above 0 and at most 1");
                }
            }
            "--from-report" => self.from_report = Some(PathBuf::from(value)),
            "--out" => self.out = Some(PathBuf::from(value)),
            "--judge" => self.judge = Some(value.to_owned()),
            "--jobs" => {
                self.jobs = value.parse().context("`--jobs` takes a whole number")?;
                self.jobs = self.jobs.max(1);
            }
            "--timeout" => self.timeout_secs = seconds(flag, value)?,
            _ => self.check_timeout_secs = seconds(flag, value)?,
        }
        Ok(())
    }

    /// The roles to run, in report order.
    pub fn selected_roles(&self) -> Vec<String> {
        ROLES
            .iter()
            .filter(|role| self.roles.is_empty() || self.roles.iter().any(|r| r == *role))
            .map(|role| (*role).to_owned())
            .collect()
    }

    /// Whether the candidate `id` was asked for (by full id or bare name).
    pub fn wants_model(&self, id: &str) -> bool {
        self.models.is_empty()
            || self
                .models
                .iter()
                .any(|m| m == id || m == candidates::bare(id))
    }
}

/// `value` as a whole number of seconds above 0, for `flag`.
fn seconds(flag: &str, value: &str) -> Result<u64> {
    let secs: u64 = value
        .parse()
        .with_context(|| format!("`{flag}` takes whole seconds"))?;
    if secs == 0 {
        bail!("`{flag}` must be at least 1 second");
    }
    Ok(secs)
}

/// `a,b , c` as `[a, b, c]`.
fn list(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The repository root: two folders above this crate's manifest.
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap_or_else(|_| Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
}

/// This tool's own folder (`tools/bakeoff`).
pub fn tool_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// The flags that reach the network or run candidates, which `--from-report`
/// (offline, from numbers already measured) cannot take.
fn online_flags(options: &Options) -> Vec<&'static str> {
    let same = Options::default();
    [
        (options.refresh_ids, "--refresh-ids"),
        (options.no_cache, "--no-cache"),
        (options.judge.is_some(), "--judge"),
        (options.runs != same.runs, "--runs"),
        (options.max_spend != same.max_spend, "--max-spend"),
        (options.jobs != same.jobs, "--jobs"),
        (options.timeout_secs != same.timeout_secs, "--timeout"),
        (
            options.check_timeout_secs != same.check_timeout_secs,
            "--check-timeout",
        ),
    ]
    .into_iter()
    .filter_map(|(set, flag)| set.then_some(flag))
    .collect()
}

/// The local date and minute, `2026-08-18-1432`, for a run's folder.
fn local_minute() -> String {
    let now = polywright_core::clock::Timestamp::now().local();
    format!(
        "{}-{:02}{:02}",
        polywright_core::clock::date(now.date()),
        now.hour(),
        now.minute()
    )
}

/// Re-score the report at `path` under the live `candidates.toml`, into the
/// folder `--out` names or a dated one.
pub fn rescore(options: &Options, path: &Path) -> Result<()> {
    let candidates = candidates::Candidates::load(&tool_dir().join("candidates.toml"))?;
    let out = options.out.clone().unwrap_or_else(|| {
        repo_root()
            .join("target/bakeoff")
            .join(format!("{}-rescored", local_minute()))
    });
    rescore_with(options, path, &candidates, &out)
}

/// Re-score the report at `path` under `candidates`, honouring `--roles`,
/// `--models` and `--dry-run` (print the proposed lists, write nothing), and
/// write the outputs into `out`. Never touches the network.
pub fn rescore_with(
    options: &Options,
    path: &Path,
    candidates: &candidates::Candidates,
    out: &Path,
) -> Result<()> {
    let online = online_flags(options);
    if !online.is_empty() {
        bail!(
            "`--from-report` re-scores offline and cannot take {}",
            online.join(", ")
        );
    }
    let mut report = report::read(path)?;
    report::select(&mut report, &options.roles, |id| options.wants_model(id));
    report::rescore(
        &mut report,
        candidates,
        options.keep,
        options.max_failure_rate,
    );
    if options.dry_run {
        print!("{}", report::roles_toml(&report));
        return Ok(());
    }
    report::write(out, &report)?;
    println!(
        "Re-scored {}. Report: {}",
        path.display(),
        out.join("report.md").display()
    );
    Ok(())
}

/// Do what `options` asks.
pub fn run(options: Options) -> Result<()> {
    if options.help {
        print!("{HELP}");
        return Ok(());
    }
    if let Some(path) = &options.from_report {
        return rescore(&options, path);
    }
    let tokio = tokio::runtime::Runtime::new()?;
    if options.refresh_ids {
        return tokio.block_on(openrouter::refresh_ids(&tool_dir()));
    }
    let root = repo_root();
    let candidates = candidates::Candidates::load(&tool_dir().join("candidates.toml"))?;
    let models = openrouter::load_ids_file(&tool_dir().join(openrouter::IDS_FILE))?;
    let plan = runner::Plan::build(&options, &candidates, &models)?;
    if options.dry_run {
        print!("{}", estimate::render(&plan, &models, &options));
        return Ok(());
    }
    let Ok(key) = std::env::var("OPENROUTER_API_KEY") else {
        bail!("set OPENROUTER_API_KEY to run the bake-off (or pass --dry-run)");
    };
    let out = options
        .out
        .clone()
        .unwrap_or_else(|| root.join("target/bakeoff").join(local_minute()));
    tokio.block_on(runner::run(&root, &out, &options, plan, models, key))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn defaults_and_every_flag_parse() {
        assert_eq!(Options::parse(&[]).unwrap(), Options::default());
        let options = Options::parse(&args(&[
            "--roles",
            "fast, chat",
            "--models",
            "claude-opus-5.5,openai/gpt-6.1-sol",
            "--runs",
            "3",
            "--max-spend",
            "2.5",
            "--out",
            "x",
            "--dry-run",
            "--no-cache",
            "--judge",
            "openai/gpt-6.1-sol",
            "--jobs",
            "0",
            "--timeout",
            "30",
            "--check-timeout",
            "45",
            "--keep",
            "5",
            "--max-failure-rate",
            "0.5",
            "--from-report",
            "r.json",
            "-h",
        ]))
        .unwrap();
        assert_eq!(options.check_timeout_secs, 45);
        assert_eq!(options.keep, 5);
        assert!((options.max_failure_rate - 0.5).abs() < 1e-9);
        assert_eq!(options.from_report, Some(PathBuf::from("r.json")));
        assert!(options.help);
        assert_eq!(options.roles, ["fast", "chat"]);
        assert_eq!(options.selected_roles(), ["fast", "chat"]);
        assert_eq!(options.runs, 3);
        assert!((options.max_spend - 2.5).abs() < 1e-9);
        assert_eq!(options.out, Some(PathBuf::from("x")));
        assert!(options.dry_run && options.no_cache);
        assert_eq!(options.jobs, 1);
        assert_eq!(options.timeout_secs, 30);
        assert!(options.wants_model("anthropic/claude-opus-5.5"));
        assert!(options.wants_model("openai/gpt-6.1-sol"));
        assert!(!options.wants_model("openai/gpt-6-luna"));
    }

    /// The candidates the fixture report is re-scored under.
    fn fixture_candidates() -> candidates::Candidates {
        candidates::Candidates::parse(
            "judge_order = [\"anthropic/claude-opus-5.5\"]\n\
             candidate_only = [\"anthropic/claude-fable-5.1\"]\n\
             [roles]\n\
             chat = [\"anthropic/claude-opus-5.5\", \"anthropic/claude-fable-5.1\"]\n",
        )
        .unwrap()
    }

    #[test]
    fn a_past_report_is_re_scored_without_the_network() {
        let out = tempfile::tempdir().unwrap();
        let fixture = tool_dir().join("fixtures/report.json");
        let options = Options {
            from_report: Some(fixture.clone()),
            ..Options::default()
        };
        let candidates = fixture_candidates();
        rescore_with(&options, &fixture, &candidates, out.path()).unwrap();
        let roles = std::fs::read_to_string(out.path().join("roles.proposed.toml")).unwrap();
        // The stale order is replaced; fable is measured, not proposed; the
        // Meta id is spelled as roles.toml spells it.
        assert!(
            roles.contains(
                "chat = [\"claude-opus-5.5\", \"claude-sonnet-5.5\", \"gpt-6.1-terra\", \
                 \"grok-4.7\", \"gpt-6.1-sol\", \"muse-wonder-1.0\"]"
            ),
            "{roles}"
        );
        // A role candidates.toml lacks breaks ties by the report's order.
        assert!(
            roles.contains("mystery = [\"head\", \"zeta\", \"alpha\", \"muse-wonder-1.0\"]"),
            "{roles}"
        );
        let md = std::fs::read_to_string(out.path().join("report.md")).unwrap();
        for said in [
            "claude-fable-5.1: measured, not proposed (cost): candidate-only, lead 0.0 <= 3.0",
            "Not in the proposed order",
            "role `mystery` is not in candidates.toml",
        ] {
            assert!(md.contains(said), "{said}\n{md}");
        }
        // A missing file is named.
        let missing = out.path().join("none.json");
        assert!(rescore_with(&options, &missing, &candidates, out.path()).is_err());
    }

    #[test]
    fn re_scoring_honours_roles_models_and_dry_run_and_refuses_online_flags() {
        let out = tempfile::tempdir().unwrap();
        let fixture = tool_dir().join("fixtures/report.json");
        let candidates = fixture_candidates();
        let narrowed = Options {
            roles: vec!["chat".into()],
            models: vec!["claude-opus-5.5".into(), "gpt-6.1-terra".into()],
            ..Options::default()
        };
        rescore_with(&narrowed, &fixture, &candidates, out.path()).unwrap();
        let roles = std::fs::read_to_string(out.path().join("roles.proposed.toml")).unwrap();
        assert!(
            roles.contains("chat = [\"claude-opus-5.5\", \"gpt-6.1-terra\"]"),
            "{roles}"
        );
        assert!(!roles.contains("mystery"), "{roles}");
        // A dry run writes nothing.
        let empty = tempfile::tempdir().unwrap();
        let dry = Options {
            dry_run: true,
            ..Options::default()
        };
        rescore_with(&dry, &fixture, &candidates, &empty.path().join("out")).unwrap();
        assert!(!empty.path().join("out").exists());
        // Flags that reach the network are refused, each named.
        let base = Options::default;
        for (flag, options) in [
            (
                "--refresh-ids",
                Options {
                    refresh_ids: true,
                    ..base()
                },
            ),
            (
                "--no-cache",
                Options {
                    no_cache: true,
                    ..base()
                },
            ),
            (
                "--judge",
                Options {
                    judge: Some("x/y".into()),
                    ..base()
                },
            ),
            ("--runs", Options { runs: 2, ..base() }),
            (
                "--max-spend",
                Options {
                    max_spend: 1.0,
                    ..base()
                },
            ),
            ("--jobs", Options { jobs: 1, ..base() }),
            (
                "--timeout",
                Options {
                    timeout_secs: 5,
                    ..base()
                },
            ),
            (
                "--check-timeout",
                Options {
                    check_timeout_secs: 5,
                    ..base()
                },
            ),
        ] {
            let err = rescore_with(&options, &fixture, &candidates, out.path())
                .unwrap_err()
                .to_string();
            assert!(err.contains(flag) && err.contains("offline"), "{err}");
        }
    }

    #[test]
    fn bad_arguments_are_named() {
        for bad in [
            &["--bogus"][..],
            &["--runs"],
            &["--runs", "0"],
            &["--roles", "poetry"],
            &["--max-spend", "-1"],
            &["--timeout", "0"],
            &["--check-timeout", "0"],
            &["--timeout", "soon"],
            &["--keep", "2"],
            &["--keep", "many"],
            &["--max-failure-rate", "0"],
            &["--max-failure-rate", "2"],
            &["--max-failure-rate", "lots"],
        ] {
            assert!(Options::parse(&args(bad)).is_err(), "{bad:?}");
        }
    }
}
