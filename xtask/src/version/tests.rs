//! Tests for `cargo xtask version`.

use super::*;
use crate::runner::mock::MockRunner;
use crate::workspace::{member, workspace_root};

/// A root manifest shaped like the real one.
const ROOT: &str = r#"[workspace]
resolver = "3"
members = [
    "crates/polywright",
    "crates/polywright-ui",
    "crates/polywright-testkit",
    "xtask",
]

[workspace.package]
version = "0.1.0" # moved by `cargo xtask version`
edition = "2024"
rust-version = "1.97"

[workspace.dependencies]
polywright-ui = { path = "crates/polywright-ui" }
polywright-testkit = { path = "crates/polywright-testkit" }
serde = { version = "1", features = ["derive"] }

[profile.release]
# A comment that a TOML round trip would lose.
lto = "fat"
"#;

const CHANGELOG_TEXT: &str =
    "# Changelog\n\n## Unreleased\n\n- Did a thing.\n\n## 0.0.9 - 2026-09-01\n\n- Older.\n";

fn args(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn member_named(path: &str, name: &str, version_line: &str) -> Member {
    member(
        path,
        format!("[package]\nname = \"{name}\"\n{version_line}\n"),
    )
    .unwrap()
}

/// Write `files` under a fresh temp directory.
fn tree(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (path, body) in files {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, body).unwrap();
    }
    dir
}

const CI: &str = "jobs:\n  test:\n    runs-on: x\n  coverage:\n    strategy:\n      matrix:\n        package: [polywright-ui, polywright]\n  ci-success:\n    needs: [test, coverage]\n";
const ALPHA: &str = "env:\n  EXPECTED_ARCHIVES: \"2\"\n  EXPECTED_INSTALLERS: '2'\njobs:\n  build:\n    strategy:\n      matrix:\n        include:\n          - target: x86_64-unknown-linux-gnu\n            installer: polywright-linux-x64.AppImage\n          - target: aarch64-apple-darwin\n            installer: polywright-macos-arm64.dmg\n";

/// A workspace that passes every check.
fn passing_tree() -> tempfile::TempDir {
    tree(&[
        ("Cargo.toml", ROOT),
        (CHANGELOG, CHANGELOG_TEXT),
        (
            "crates/polywright/Cargo.toml",
            "[package]\nname = \"polywright\"\nversion.workspace = true\n",
        ),
        (
            "crates/polywright-ui/Cargo.toml",
            "[package]\nname = \"polywright-ui\"\nversion.workspace = true\n",
        ),
        (
            "crates/polywright-testkit/Cargo.toml",
            "[package]\nname = \"polywright-testkit\"\nversion.workspace = true\n",
        ),
        (
            "xtask/Cargo.toml",
            "[package]\nname = \"xtask\"\nversion.workspace = true\n",
        ),
        (workflow::CI_WORKFLOW, CI),
        (workflow::ALPHA_WORKFLOW, ALPHA),
    ])
}

// ── Arguments ────────────────────────────────────────────────────────────────

#[test]
fn parse_reads_both_forms_and_rejects_the_rest() {
    assert_eq!(
        VersionMode::parse(&args(&["--check"])).unwrap(),
        VersionMode::Check
    );
    assert_eq!(
        VersionMode::parse(&args(&["1.2.3"])).unwrap(),
        VersionMode::Set("1.2.3".to_owned())
    );
    let usage = VersionMode::parse(&[]).unwrap_err();
    assert!(usage.to_string().contains("--check"), "{usage}");
    assert!(VersionMode::parse(&args(&["1.2"])).is_err());
    assert!(VersionMode::parse(&args(&["1.2.3", "4.5.6"])).is_err());
}

#[test]
fn only_a_bare_triple_is_a_version() {
    for ok in ["0.1.0", "10.20.30"] {
        assert!(validate_semver(ok).is_ok(), "{ok}");
    }
    for bad in ["0.1", "0.1.2.3", "0..2", "0.1.x", "0.1.2-alpha", ""] {
        assert!(validate_semver(bad).is_err(), "{bad}");
    }
}

#[test]
fn workspace_version_reads_the_package_table() {
    assert_eq!(workspace_version(ROOT).unwrap(), "0.1.0");
    let err = workspace_version("[workspace]\nmembers = []\n").unwrap_err();
    assert!(
        err.to_string().contains("no `[workspace.package] version`"),
        "{err}"
    );
    assert!(workspace_version("[workspace\n").is_err());
}

// ── Set ──────────────────────────────────────────────────────────────────────

#[test]
fn set_rewrites_only_the_workspace_version_and_keeps_the_rest() {
    let out = set_workspace_version(ROOT, "0.2.0").unwrap();
    assert_eq!(workspace_version(&out).unwrap(), "0.2.0");
    assert!(
        out.contains("version = \"0.2.0\" # moved by `cargo xtask version`"),
        "{out}"
    );
    assert!(out.contains("rust-version = \"1.97\""), "{out}");
    assert!(out.contains("serde = { version = \"1\""), "{out}");
    assert!(out.contains("# A comment that a TOML round trip would lose."));
    assert_eq!(out.lines().count(), ROOT.lines().count());
    assert!(out.ends_with('\n'));
}

#[test]
fn set_rewrites_only_the_first_version_in_the_package_table() {
    let two = "[workspace.package]\nversion = \"0.1.0\"\nversion = \"9.9.9\"\n";
    let out = set_workspace_version(two, "0.2.0").unwrap();
    assert_eq!(
        out,
        "[workspace.package]\nversion = \"0.2.0\"\nversion = \"9.9.9\"\n"
    );
    // A version line elsewhere is not the workspace version.
    let elsewhere = "[package]\nversion = \"0.1.0\"\n";
    assert!(set_workspace_version(elsewhere, "0.2.0").is_err());
}

#[test]
fn set_refuses_a_bad_version_or_a_manifest_without_one() {
    assert!(set_workspace_version(ROOT, "nope").is_err());
    let err =
        set_workspace_version("[workspace.package]\nedition = \"2024\"", "0.2.0").unwrap_err();
    assert!(
        err.to_string().contains("no `version = \"...\"` line"),
        "{err}"
    );
}

#[test]
fn replace_version_leaves_lines_it_cannot_parse() {
    assert_eq!(replace_version("edition = \"2024\"", "1.0.0"), None);
    assert_eq!(replace_version("version", "1.0.0"), None);
    assert_eq!(replace_version("version = 1", "1.0.0"), None);
    assert_eq!(replace_version("version = \"open", "1.0.0"), None);
    assert_eq!(
        replace_version("  version=\"0.1.0\"", "1.0.0"),
        Some("  version=\"1.0.0\"".to_owned())
    );
}

#[test]
fn rolling_the_changelog_dates_unreleased_and_opens_a_fresh_one() {
    let rolled = roll_changelog(CHANGELOG_TEXT, "0.1.0", "2026-10-18").unwrap();
    assert_eq!(
        rolled,
        "# Changelog\n\n## Unreleased\n\n## 0.1.0 - 2026-10-18\n\n- Did a thing.\n\n## 0.0.9 - 2026-09-01\n\n- Older.\n"
    );
    let no_newline = roll_changelog("## Unreleased", "1.0.0", "2026-01-01").unwrap();
    assert_eq!(no_newline, "## Unreleased\n\n## 1.0.0 - 2026-01-01");
}

#[test]
fn rolling_touches_only_the_first_unreleased() {
    let rolled = roll_changelog("## Unreleased\n## Unreleased\n", "1.0.0", "2026-01-01").unwrap();
    assert_eq!(rolled.matches("## 1.0.0 - 2026-01-01").count(), 1);
    assert_eq!(rolled.matches(UNRELEASED).count(), 2);
}

#[test]
fn rolling_refuses_without_unreleased_or_with_the_version_already_there() {
    let err = roll_changelog("# Changelog\n\n## 0.0.9 - 2026-09-01\n", "0.1.0", "d").unwrap_err();
    assert!(
        err.to_string().contains("no `## Unreleased` heading"),
        "{err}"
    );
    let again = roll_changelog(CHANGELOG_TEXT, "0.0.9", "d").unwrap_err();
    assert!(
        again
            .to_string()
            .contains("already has a `## 0.0.9` section"),
        "{again}"
    );
    let bare = roll_changelog("## Unreleased\n## 0.0.9\n", "0.0.9", "d");
    assert!(bare.is_err());
}

#[test]
fn today_is_an_iso_date() {
    let today = today();
    assert_eq!(today.len(), 10, "{today}");
    assert!(
        time::Date::parse(&today, &time::format_description::well_known::Iso8601::DATE).is_ok(),
        "{today}"
    );
}

#[test]
fn set_writes_both_files_and_refreshes_the_lockfile() {
    let dir = passing_tree();
    let mock = MockRunner::new();
    run_with(
        &mock,
        VersionMode::Set("0.2.0".to_owned()),
        dir.path(),
        "2026-10-18",
    )
    .unwrap();
    let manifest = std::fs::read_to_string(dir.path().join("Cargo.toml")).unwrap();
    assert_eq!(workspace_version(&manifest).unwrap(), "0.2.0");
    let changelog = std::fs::read_to_string(dir.path().join(CHANGELOG)).unwrap();
    assert!(
        changelog.contains("## Unreleased\n\n## 0.2.0 - 2026-10-18\n"),
        "{changelog}"
    );
    assert_eq!(mock.arg_lists(), vec![vec!["update", "--workspace"]]);
    // The bumped tree still passes the check.
    assert!(check(dir.path()).unwrap().is_empty());
}

#[test]
fn a_refused_set_writes_nothing() {
    let dir = passing_tree();
    std::fs::write(dir.path().join(CHANGELOG), "# Changelog\n").unwrap();
    let mock = MockRunner::new();
    let err = run_with(&mock, VersionMode::Set("0.2.0".to_owned()), dir.path(), "d").unwrap_err();
    assert!(err.to_string().contains("no `## Unreleased`"), "{err}");
    let manifest = std::fs::read_to_string(dir.path().join("Cargo.toml")).unwrap();
    assert_eq!(manifest, ROOT, "the manifest must be untouched");
    assert!(mock.calls.borrow().is_empty());
}

#[test]
fn set_fails_on_missing_files_or_a_failed_update() {
    let mock = MockRunner::new();
    let empty = tree(&[]);
    assert!(
        run_with(
            &mock,
            VersionMode::Set("0.2.0".to_owned()),
            empty.path(),
            "d"
        )
        .is_err()
    );

    let no_version = tree(&[("Cargo.toml", "[workspace]\nmembers = []\n")]);
    assert!(
        run_with(
            &mock,
            VersionMode::Set("0.2.0".to_owned()),
            no_version.path(),
            "d"
        )
        .is_err()
    );

    let no_changelog = tree(&[("Cargo.toml", ROOT)]);
    let err = run_with(
        &mock,
        VersionMode::Set("0.2.0".to_owned()),
        no_changelog.path(),
        "d",
    )
    .unwrap_err();
    assert!(err.to_string().contains("CHANGELOG.md"), "{err}");

    let bad_version = passing_tree();
    assert!(
        run_with(
            &mock,
            VersionMode::Set("x".to_owned()),
            bad_version.path(),
            "d"
        )
        .is_err()
    );

    let dir = passing_tree();
    let failing = MockRunner::new().with_outcomes(vec![Ok(false)]);
    let err = run_with(
        &failing,
        VersionMode::Set("0.2.0".to_owned()),
        dir.path(),
        "d",
    )
    .unwrap_err();
    assert!(
        err.to_string().contains("cargo update --workspace"),
        "{err}"
    );
    let spawn = MockRunner::new().with_outcomes(vec![Err("no cargo".to_owned())]);
    let dir = passing_tree();
    assert!(
        run_with(
            &spawn,
            VersionMode::Set("0.3.0".to_owned()),
            dir.path(),
            "d"
        )
        .is_err()
    );
}

#[cfg(unix)]
#[test]
fn set_reports_an_unwritable_file() {
    let dir = passing_tree();
    // A read-only manifest reads fine and then fails to write.
    let manifest = dir.path().join("Cargo.toml");
    let mut perms = std::fs::metadata(&manifest).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o444);
    std::fs::set_permissions(&manifest, perms).unwrap();
    let err = run_with(
        &MockRunner::new(),
        VersionMode::Set("0.2.0".to_owned()),
        dir.path(),
        "d",
    )
    .unwrap_err();
    assert!(err.to_string().contains("writing Cargo.toml"), "{err}");
}

// ── Check: (a) to (c) ────────────────────────────────────────────────────────

#[test]
fn consistent_manifests_pass() {
    let members = [
        member_named(
            "crates/polywright-ui",
            "polywright-ui",
            "version.workspace = true",
        ),
        member_named("xtask", "xtask", "version = { workspace = true }"),
    ];
    assert!(manifest_problems(ROOT, &members).unwrap().is_empty());
}

#[test]
fn a_non_triple_or_missing_workspace_version_is_reported() {
    let pre = ROOT.replace("version = \"0.1.0\"", "version = \"0.1.0-alpha\"");
    let found = manifest_problems(&pre, &[]).unwrap();
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].starts_with("[workspace.package] version: `0.1.0-alpha`"),
        "{found:?}"
    );

    let missing = ROOT.replace("version = \"0.1.0\" # moved by `cargo xtask version`\n", "");
    let found = manifest_problems(&missing, &[]).unwrap();
    assert_eq!(
        found,
        vec!["Cargo.toml has no `[workspace.package] version`"]
    );
}

#[test]
fn a_member_with_its_own_version_is_reported() {
    let members = [
        member_named("crates/a", "a", "version = \"0.1.0\""),
        member_named("crates/b", "b", "version.workspace = false"),
        member_named("crates/c", "c", ""),
    ];
    let found = manifest_problems(ROOT, &members).unwrap();
    assert_eq!(
        found,
        vec![
            "crates/a/Cargo.toml must say `version.workspace = true`, so it ships the workspace version",
            "crates/b/Cargo.toml must say `version.workspace = true`, so it ships the workspace version",
            "crates/c/Cargo.toml must say `version.workspace = true`, so it ships the workspace version",
        ]
    );
}

#[test]
fn a_malformed_member_manifest_is_an_error() {
    let broken = Member {
        path: "crates/x".to_owned(),
        name: "x".to_owned(),
        manifest: "[package\n".to_owned(),
    };
    assert!(manifest_problems(ROOT, &[broken]).is_err());
}

#[test]
fn an_internal_dependency_with_a_version_or_no_path_is_reported() {
    let pinned = ROOT.replace(
        "polywright-ui = { path = \"crates/polywright-ui\" }",
        "polywright-ui = { path = \"crates/polywright-ui\", version = \"0.1.0\" }\n\
         polywright = \"0.1\"\npolywright-git = { git = \"https://example.com/x\" }",
    );
    let mut found = internal_pins(&pinned).unwrap();
    found.sort();
    assert_eq!(
        found,
        vec![
            "[workspace.dependencies] polywright carries a version; internal crates are path-only, since nothing is published and a pin can only drift",
            "[workspace.dependencies] polywright-git is not a path dependency",
            "[workspace.dependencies] polywright-ui carries a version; internal crates are path-only, since nothing is published and a pin can only drift",
        ]
    );
    assert!(internal_pins(ROOT).unwrap().is_empty());
    assert!(internal_pins("[workspace]\n").unwrap().is_empty());
    assert!(internal_pins("[workspace\n").is_err());
}

// ── Check: (d) to (f) and the whole command ──────────────────────────────────

#[test]
fn a_consistent_tree_passes_the_check() {
    let dir = passing_tree();
    assert_eq!(check(dir.path()).unwrap(), Vec::<String>::new());
    assert!(run_with(&MockRunner::new(), VersionMode::Check, dir.path(), "d").is_ok());
}

#[test]
fn missing_workflows_are_reported_not_passed() {
    let dir = passing_tree();
    std::fs::remove_file(dir.path().join(workflow::CI_WORKFLOW)).unwrap();
    std::fs::remove_file(dir.path().join(workflow::ALPHA_WORKFLOW)).unwrap();
    let found = check(dir.path()).unwrap();
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(
        found[0].starts_with(".github/workflows/ci.yml is missing"),
        "{found:?}"
    );
    assert!(
        found[1].starts_with(".github/workflows/alpha.yml is missing"),
        "{found:?}"
    );
    let err = run_with(&MockRunner::new(), VersionMode::Check, dir.path(), "d").unwrap_err();
    assert!(err.to_string().starts_with("2 version problem(s)"), "{err}");
}

#[test]
fn workflow_drift_is_reported_through_the_check() {
    let dir = passing_tree();
    std::fs::write(
        dir.path().join(workflow::CI_WORKFLOW),
        CI.replace("[test, coverage]", "[coverage]")
            .replace("[polywright-ui, polywright]", "[polywright-ui, xtask]"),
    )
    .unwrap();
    std::fs::write(
        dir.path().join(workflow::ALPHA_WORKFLOW),
        ALPHA.replace("\"2\"", "\"5\""),
    )
    .unwrap();
    let found = check(dir.path()).unwrap();
    assert_eq!(found.len(), 4, "{found:?}");
    assert!(
        found[0].starts_with("polywright is gated but missing"),
        "{found:?}"
    );
    assert!(
        found[1].starts_with("xtask is in .github/workflows/ci.yml's coverage matrix"),
        "{found:?}"
    );
    assert!(
        found[2].starts_with("`test` is not in `ci-success`'s needs"),
        "{found:?}"
    );
    assert!(
        found[3].contains("lists 2 target(s) but EXPECTED_ARCHIVES is 5"),
        "{found:?}"
    );
}

#[test]
fn the_check_fails_when_the_manifests_cannot_be_read() {
    let empty = tree(&[]);
    assert!(check(empty.path()).is_err());
    let dir = passing_tree();
    std::fs::write(
        dir.path().join("xtask/Cargo.toml"),
        "[package]\nname = \"xtask\"\nversion = [\n",
    )
    .unwrap();
    assert!(run_with(&MockRunner::new(), VersionMode::Check, dir.path(), "d").is_err());
}

/// The real manifests pass (a) to (c). The workflows are checked once they
/// exist; until then their absence is the only thing the check may report.
#[test]
fn the_real_workspace_passes_the_manifest_checks() {
    let root = workspace_root();
    let (root_manifest, members) = workspace::read_members(&root).unwrap();
    assert!(members.len() >= 6, "{members:?}");
    assert_eq!(
        manifest_problems(&root_manifest, &members).unwrap(),
        Vec::<String>::new()
    );
    for problem in check(&root).unwrap() {
        assert!(problem.contains("is missing or unreadable"), "{problem}");
    }
}
