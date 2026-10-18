//! `cargo xtask coverage`: gate each workspace package at a hard 100%.
//!
//! Each gated package gets one `cargo llvm-cov --package <pkg>
//! --fail-under-{lines,functions,regions} 100` run, which also writes a
//! browsable HTML report to `coverage/html/<pkg>`. llvm-cov's own thresholds do
//! the gating; there is no custom parsing, merging or aggregation. A package
//! total of 100% means every file in it is at 100%.
//!
//! **Why per package, not `--workspace`.** `-C instrument-coverage` emits a
//! record for every function in every binary that links it, called or not. A
//! `pub fn` from one crate is linked into every other crate's test binary, and
//! when a workspace-wide run merges them, a never-run copy can shadow the
//! covered one, so tested code reads below 100% in a way no test can fix (see
//! <https://github.com/llvm/llvm-project/issues/119558>). One package at a time
//! keeps few binaries in each profile, where llvm-cov counts accurately.
//!
//! Every `main.rs` (the composition roots where real I/O meets the tested
//! libraries) is left out of measurement via [`UNMEASURED`]. Branch coverage is
//! not collected: `cargo llvm-cov --branch` crashes on the same LLVM bug.

use anyhow::Result;

use crate::runner::{RealRunner, Runner};

/// The files left out of measurement: every binary's `main.rs`. Both
/// separators, because llvm-cov reports Windows paths with backslashes.
pub const UNMEASURED: &str = r"[\\/]main\.rs$";

/// The workspace members the gate does not run.
///
/// `xtask` is the gate itself, and `polywright-testkit` is dev-only test
/// scaffolding whose every line runs inside other packages' gated suites;
/// gating it alone would demand tests of test helpers. `cargo xtask version
/// --check` holds ci.yml's coverage matrix to every other member.
pub const UNGATED: &[&str] = &["xtask", "polywright-testkit"];

/// Where the JSON export behind the uncovered-region listing is written.
const REPORT_JSON: &str = "coverage/uncovered.json";

/// Which packages to gate, parsed from the arguments after `coverage`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoverageMode {
    /// No arguments: gate every gated package in turn (the local full check).
    All,
    /// `--package <pkg>`: gate exactly one package (CI's per-package fan-out).
    Package(String),
}

impl CoverageMode {
    /// Parse the arguments that follow `cargo xtask coverage`.
    pub fn parse(args: &[String]) -> Result<Self> {
        match args {
            [] => Ok(Self::All),
            [flag, pkg] if flag == "--package" => Ok(Self::Package(pkg.clone())),
            [flag] if flag == "--package" => anyhow::bail!(
                "`--package` needs a package name, e.g. \
                 `cargo xtask coverage --package polywright-core`"
            ),
            _ => anyhow::bail!(
                "unknown `coverage` arguments `{}` (expected nothing, or `--package <pkg>`)",
                args.join(" ")
            ),
        }
    }
}

/// Run the gate with the real runner, from the workspace root.
///
/// Starts from a clean slate: instrumented test binaries left over from an
/// earlier run (for example of another package, before an edit) are otherwise
/// still read by the report, and their stale copies of a function read as
/// uncovered. CI jobs start fresh; this makes local runs match them.
pub fn run(mode: CoverageMode) -> Result<()> {
    clean_stale_artifacts(&RealRunner)?;
    run_with(&RealRunner, mode, REPORT_JSON)
}

/// Remove every artifact earlier `cargo llvm-cov` runs left behind.
pub fn clean_stale_artifacts(runner: &dyn Runner) -> Result<()> {
    if runner.cargo(&["llvm-cov", "clean", "--workspace"])? {
        Ok(())
    } else {
        anyhow::bail!("`cargo llvm-cov clean --workspace` failed; is cargo-llvm-cov installed?")
    }
}

/// Run the gate on `runner`, writing the uncovered-region export to
/// `report_json` when a package falls short.
pub fn run_with(runner: &dyn Runner, mode: CoverageMode, report_json: &str) -> Result<()> {
    match mode {
        CoverageMode::All => {
            let packages = gated_packages(&runner.cargo_metadata()?);
            for pkg in &packages {
                gate_package(runner, pkg, report_json)?;
            }
            println!("[coverage] all {} gated package(s) at 100%", packages.len());
            Ok(())
        }
        CoverageMode::Package(pkg) => gate_package(runner, &pkg, report_json),
    }
}

/// The `cargo` arguments that gate `pkg` and write its HTML to `html_dir`.
pub fn gate_args(pkg: &str, html_dir: &str) -> Vec<String> {
    [
        "llvm-cov",
        "--package",
        pkg,
        "--all-features",
        "--ignore-filename-regex",
        UNMEASURED,
        "--fail-under-lines",
        "100",
        "--fail-under-functions",
        "100",
        "--fail-under-regions",
        "100",
        "--html",
        "--output-dir",
        html_dir,
    ]
    .map(str::to_owned)
    .to_vec()
}

/// Gate one package, and on a shortfall list what is uncovered.
fn gate_package(runner: &dyn Runner, pkg: &str, report_json: &str) -> Result<()> {
    println!("[coverage] gating {pkg} at 100%");
    let html_dir = format!("coverage/html/{pkg}");
    let args = gate_args(pkg, &html_dir);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    if runner.cargo(&refs)? {
        return Ok(());
    }
    // Say what is uncovered, not just that something is: nobody opens the
    // HTML report on a CI runner, and a gap that shows on one OS only can only
    // be read from that machine's log.
    let uncovered = uncovered_regions(runner, pkg, report_json).unwrap_or_default();
    if !uncovered.is_empty() {
        println!("[coverage] {pkg}: uncovered regions (file:line:col):");
        for entry in &uncovered {
            println!("  {entry}");
        }
    }
    anyhow::bail!(
        "[coverage] {pkg} is below 100% (or its build or tests failed); \
         {html_dir}/html/index.html has the annotated source"
    )
}

/// The `file:line:col` of every region llvm-cov counted zero times.
///
/// Re-exports the profile the gate just measured (no rebuild, no re-run) as
/// JSON. Best effort: when the export or the parse fails the caller still
/// reports the shortfall, just without the detail.
fn uncovered_regions(runner: &dyn Runner, pkg: &str, report_json: &str) -> Option<Vec<String>> {
    let exported = runner
        .cargo(&[
            "llvm-cov",
            "report",
            "--package",
            pkg,
            // No `--all-features`: `report` re-reads the existing profile and
            // rejects build flags.
            "--ignore-filename-regex",
            UNMEASURED,
            "--json",
            "--output-path",
            report_json,
        ])
        .ok()?;
    if !exported {
        return None;
    }
    let text = std::fs::read_to_string(report_json).ok()?;
    let json: serde_json::Value = serde_json::from_str(&text).ok()?;
    Some(parse_uncovered(&json))
}

/// Pull the zero-count region entries out of an llvm-cov JSON export.
///
/// A segment is `[line, col, count, has_count, is_region_entry, is_gap]`. A
/// region *entry* with a recorded count of zero is the start of code that never
/// ran; other segments are noise here.
pub fn parse_uncovered(json: &serde_json::Value) -> Vec<String> {
    let mut out = Vec::new();
    for file in json["data"][0]["files"].as_array().into_iter().flatten() {
        let Some(name) = file["filename"].as_str() else {
            continue;
        };
        // The workspace-relative tail, for either separator.
        let short = name
            .rsplit_once("/src/")
            .or_else(|| name.rsplit_once("\\src\\"))
            .map_or(name, |(_, tail)| tail);
        let mut seen = std::collections::BTreeSet::new();
        for seg in file["segments"].as_array().into_iter().flatten() {
            let Some(s) = seg.as_array().filter(|s| s.len() >= 6) else {
                continue;
            };
            let count = s[2].as_u64().unwrap_or(1);
            let has_count = s[3].as_bool().unwrap_or(false);
            let is_entry = s[4].as_bool().unwrap_or(false);
            if is_entry && has_count && count == 0 {
                seen.insert((s[0].as_u64().unwrap_or(0), s[1].as_u64().unwrap_or(0)));
            }
        }
        out.extend(
            seen.into_iter()
                .map(|(line, col)| format!("{short}:{line}:{col}")),
        );
    }
    out
}

/// The gated packages: the workspace members in `cargo metadata` JSON, minus
/// [`UNGATED`], in metadata order.
pub fn gated_packages(meta: &serde_json::Value) -> Vec<String> {
    let members: Vec<&str> = meta["workspace_members"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str)
        .collect();
    let names: Vec<String> = meta["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["id"].as_str().is_some_and(|id| members.contains(&id)))
        .filter_map(|p| p["name"].as_str())
        .map(str::to_owned)
        .collect();
    gated(&names)
}

/// `names` minus [`UNGATED`], in order.
pub fn gated(names: &[String]) -> Vec<String> {
    names
        .iter()
        .filter(|n| !UNGATED.contains(&n.as_str()))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::mock::MockRunner;

    /// A minimal `cargo metadata` JSON with these members.
    fn meta_with(pkgs: &[&str]) -> serde_json::Value {
        let ids: Vec<String> = pkgs
            .iter()
            .map(|p| format!("path+file:///w/{p}#0.1.0"))
            .collect();
        let packages: Vec<serde_json::Value> = pkgs
            .iter()
            .zip(&ids)
            .map(|(name, id)| serde_json::json!({ "id": id, "name": name }))
            .collect();
        serde_json::json!({ "workspace_members": ids, "packages": packages })
    }

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    /// The `--package` value of each recorded gate call.
    fn gated_in(mock: &MockRunner) -> Vec<String> {
        mock.arg_lists()
            .iter()
            .filter_map(|a| a.get(2).cloned())
            .collect()
    }

    #[test]
    fn parse_reads_both_forms_and_rejects_the_rest() {
        assert_eq!(CoverageMode::parse(&[]).unwrap(), CoverageMode::All);
        assert_eq!(
            CoverageMode::parse(&args(&["--package", "polywright-core"])).unwrap(),
            CoverageMode::Package("polywright-core".to_owned())
        );
        let missing = CoverageMode::parse(&args(&["--package"])).unwrap_err();
        assert!(
            missing.to_string().contains("needs a package name"),
            "{missing}"
        );
        let unknown = CoverageMode::parse(&args(&["--gate", "x"])).unwrap_err();
        assert!(unknown.to_string().contains("--gate x"), "{unknown}");
    }

    #[test]
    fn the_gate_invocation_is_the_documented_one() {
        assert_eq!(
            gate_args("polywright-core", "coverage/html/polywright-core").join(" "),
            "llvm-cov --package polywright-core --all-features --ignore-filename-regex \
             [\\\\/]main\\.rs$ --fail-under-lines 100 --fail-under-functions 100 \
             --fail-under-regions 100 --html --output-dir coverage/html/polywright-core"
        );
    }

    #[test]
    fn stale_artifacts_are_cleaned_first() {
        let mock = MockRunner::new();
        clean_stale_artifacts(&mock).unwrap();
        assert_eq!(
            mock.arg_lists(),
            vec![vec!["llvm-cov", "clean", "--workspace"]]
        );
        let failing = MockRunner::new().with_outcomes(vec![Ok(false)]);
        let err = clean_stale_artifacts(&failing).unwrap_err();
        assert!(err.to_string().contains("llvm-cov clean"), "{err}");
    }

    #[test]
    fn one_package_is_one_gate_call() {
        let mock = MockRunner::new();
        run_with(
            &mock,
            CoverageMode::Package("polywright-ui".to_owned()),
            "unused",
        )
        .unwrap();
        assert_eq!(
            mock.arg_lists(),
            vec![gate_args("polywright-ui", "coverage/html/polywright-ui")]
        );
    }

    #[test]
    fn all_gates_every_member_but_the_ungated_ones() {
        let mock = MockRunner::new().with_metadata(Some(meta_with(&[
            "polywright-core",
            "xtask",
            "polywright-ui",
            "polywright-testkit",
            "polywright",
        ])));
        run_with(&mock, CoverageMode::All, "unused").unwrap();
        assert_eq!(
            gated_in(&mock),
            vec!["polywright-core", "polywright-ui", "polywright"]
        );
    }

    #[test]
    fn all_stops_at_the_first_failing_package() {
        let mock = MockRunner::new()
            .with_metadata(Some(meta_with(&["polywright-core", "polywright-ui"])))
            .with_outcomes(vec![Ok(false), Ok(false)]);
        let err = run_with(&mock, CoverageMode::All, "unused").unwrap_err();
        assert!(err.to_string().contains("polywright-core"), "{err}");
        // The gate, then the report export; polywright-ui never ran.
        assert_eq!(mock.calls.borrow().len(), 2);
    }

    #[test]
    fn all_propagates_a_metadata_failure() {
        let mock = MockRunner::new().with_metadata(None);
        assert!(run_with(&mock, CoverageMode::All, "unused").is_err());
    }

    #[test]
    fn a_spawn_failure_is_an_error() {
        let mock = MockRunner::new().with_outcomes(vec![Err("no cargo".to_owned())]);
        let err = run_with(&mock, CoverageMode::Package("p".to_owned()), "unused").unwrap_err();
        assert_eq!(err.to_string(), "no cargo");
    }

    #[test]
    fn a_shortfall_exports_the_report_and_names_the_package() {
        let dir = tempfile::tempdir().unwrap();
        let report = dir.path().join("uncovered.json");
        let report = report.to_str().unwrap();
        let json = r#"{"data": [{"files": [{
            "filename": "/w/crates/polywright-core/src/worker.rs",
            "segments": [[12, 5, 0, true, true, false]]
        }]}]}"#;
        let mock = MockRunner::new()
            .with_outcomes(vec![Ok(false)])
            .with_report(json);
        let err = run_with(
            &mock,
            CoverageMode::Package("polywright-core".to_owned()),
            report,
        )
        .unwrap_err();
        assert!(
            err.to_string().contains("polywright-core is below 100%"),
            "{err}"
        );
        let export = &mock.arg_lists()[1];
        assert_eq!(export[..2], ["llvm-cov", "report"]);
        assert_eq!(export.last().map(String::as_str), Some(report));
        assert_eq!(
            uncovered_regions(&MockRunner::new(), "polywright-core", report),
            Some(vec!["worker.rs:12:5".to_owned()])
        );
    }

    #[test]
    fn a_failed_or_unreadable_export_still_reports_the_shortfall() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("never-written.json");
        let missing = missing.to_str().unwrap();
        // The export itself fails.
        let mock = MockRunner::new().with_outcomes(vec![Ok(false), Ok(false)]);
        assert!(run_with(&mock, CoverageMode::Package("p".to_owned()), missing).is_err());
        // The export cannot spawn.
        let mock = MockRunner::new().with_outcomes(vec![Ok(false), Err("gone".to_owned())]);
        assert!(run_with(&mock, CoverageMode::Package("p".to_owned()), missing).is_err());
        // The export "succeeds" but writes nothing.
        assert_eq!(uncovered_regions(&MockRunner::new(), "p", missing), None);
        // The export writes something that is not JSON.
        let garbled = dir.path().join("garbled.json");
        let garbled = garbled.to_str().unwrap();
        let mock = MockRunner::new().with_report("not json");
        assert_eq!(uncovered_regions(&mock, "p", garbled), None);
    }

    #[test]
    fn parse_uncovered_reports_only_zero_count_region_entries() {
        let json = serde_json::json!({
            "data": [{
                "files": [{
                    "filename": "/w/crates/polywright-ui/src/app.rs",
                    "segments": [
                        [191, 1, 0, true, true, false],
                        [192, 8, 0, true, true, false],
                        [191, 1, 0, true, true, false],
                        [200, 4, 7, true, true, false],
                        [210, 2, 0, true, false, false],
                        [220, 2, 0, false, true, false],
                        [230, 1]
                    ]
                }, {
                    "segments": [[1, 1, 0, true, true, false]]
                }]
            }]
        });
        assert_eq!(parse_uncovered(&json), vec!["app.rs:191:1", "app.rs:192:8"]);
    }

    #[test]
    fn parse_uncovered_shortens_windows_paths_and_keeps_unshortenable_ones() {
        let json = serde_json::json!({"data": [{"files": [
            {"filename": "D:\\a\\pw\\crates\\polywright-ui\\src\\lib.rs",
             "segments": [[803, 13, 0, true, true, false]]},
            {"filename": "build.rs", "segments": [[4, 2, 0, true, true, false]]}
        ]}]});
        assert_eq!(
            parse_uncovered(&json),
            vec!["lib.rs:803:13", "build.rs:4:2"]
        );
    }

    #[test]
    fn parse_uncovered_is_quiet_on_a_clean_or_foreign_report() {
        let clean = serde_json::json!({"data": [{"files": [{
            "filename": "/w/src/a.rs", "segments": [[1, 1, 3, true, true, false]]
        }]}]});
        assert!(parse_uncovered(&clean).is_empty());
        assert!(parse_uncovered(&serde_json::json!({})).is_empty());
        assert!(parse_uncovered(&serde_json::json!({"data": []})).is_empty());
    }

    #[test]
    fn gated_packages_ignores_non_members_and_empty_metadata() {
        let mut meta = meta_with(&["polywright-core", "xtask"]);
        meta["packages"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"id": "registry+anyhow#1.0.0", "name": "anyhow"}));
        assert_eq!(gated_packages(&meta), vec!["polywright-core"]);
        assert!(gated_packages(&serde_json::json!({})).is_empty());
    }
}
