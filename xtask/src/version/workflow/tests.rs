//! Tests for the workflow scanner, on fixtures written to the conventions
//! ci.yml and alpha.yml follow.

use super::*;

/// A ci.yml in the agreed shape: two-space job keys, one-line flow matrices,
/// a one-line `needs:`, and the YAML a scanner has to step over (block
/// scalars, nested `- ` lists, comments, blank lines).
const CI: &str = r#"name: CI

on:
  push:
    branches: [main]
  pull_request:
  workflow_call:

env:
  CARGO_TERM_COLOR: always

jobs:
  test:
    name: Test (${{ matrix.os }})
    runs-on: ${{ matrix.os }}
    strategy:
      matrix:
        os: [ubuntu-latest, ubuntu-24.04-arm, macos-latest, windows-latest]
    steps:
      - uses: actions/checkout@v4
      - run: |
          cargo test --workspace --all-features

  # Lints on every OS.
  clippy:
    runs-on: ubuntu-latest
    steps:
      - run: cargo clippy --all-targets --all-features -- -D warnings

  coverage:
    name: Coverage (${{ matrix.os }} / ${{ matrix.package }})
    runs-on: ${{ matrix.os }}
    strategy:
      fail-fast: false
      matrix:
        package: [polywright-core, polywright-audio, polywright-ui, polywright]
        os: [ubuntu-latest, macos-latest, windows-latest]
    steps:
      - run: cargo xtask coverage --package ${{ matrix.package }}

  ci-success:
    if: always()
    needs: [test, clippy, coverage]
    runs-on: ubuntu-latest
    steps:
      - run: echo ok
"#;

/// An alpha.yml in the agreed shape.
const ALPHA: &str = r#"name: Alpha

on:
  push:
    branches: [main]

env:
  EXPECTED_ARCHIVES: "3"

jobs:
  ci:
    uses: ./.github/workflows/ci.yml

  build:
    needs: ci
    strategy:
      matrix:
        include:
          - target: x86_64-unknown-linux-gnu
            runner: ubuntu-22.04
          - target: aarch64-apple-darwin
            runner: macos-latest
          - target: x86_64-pc-windows-msvc # MSVC
            runner: windows-latest
    runs-on: ${{ matrix.runner }}
    steps:
      - run: cargo build --release --target ${{ matrix.target }}

  release:
    needs: build
    steps:
      - run: test "$(ls dist | wc -l)" -eq "$EXPECTED_ARCHIVES"
"#;

fn gated() -> Vec<String> {
    [
        "polywright-core",
        "polywright-audio",
        "polywright-ui",
        "polywright",
    ]
    .map(str::to_owned)
    .to_vec()
}

// ── Scanning ─────────────────────────────────────────────────────────────────

#[test]
fn jobs_reads_every_job_key_in_order() {
    let ids: Vec<&str> = jobs(CI).iter().map(|j| j.id).collect();
    assert_eq!(ids, vec!["test", "clippy", "coverage", "ci-success"]);
    let ids: Vec<&str> = jobs(ALPHA).iter().map(|j| j.id).collect();
    assert_eq!(ids, vec!["ci", "build", "release"]);
}

#[test]
fn jobs_stops_at_the_next_top_level_key_and_skips_lines_before_the_first_job() {
    let text = "jobs:\n  # leading comment\n\n  a:\n    runs-on: x\n  b: # trailing\n    runs-on: y\nconcurrency:\n  c:\n";
    let found = jobs(text);
    let ids: Vec<&str> = found.iter().map(|j| j.id).collect();
    assert_eq!(ids, vec!["a", "b"]);
    assert_eq!(found[0].lines, vec!["    runs-on: x"]);
}

#[test]
fn a_workflow_without_jobs_has_none() {
    assert!(jobs("name: x\non: push\n").is_empty());
    assert!(jobs("").is_empty());
    // Only a column-zero `jobs:` opens the section; a trailing comment is fine.
    assert!(jobs("on:\n  jobs:\n  a:\n").is_empty());
    let ids: Vec<&str> = jobs("jobs: # all of them\n  a:\n")
        .iter()
        .map(|j| j.id)
        .collect();
    assert_eq!(ids, vec!["a"]);
}

#[test]
fn job_keys_need_exactly_two_spaces_and_no_inline_value() {
    assert_eq!(job_key("  test:"), Some("test"));
    assert_eq!(job_key("  'quoted-job':"), Some("quoted-job"));
    assert_eq!(job_key("    nested:"), None);
    assert_eq!(job_key("  # comment:"), None);
    assert_eq!(job_key("  runs-on: ubuntu-latest"), None);
    assert_eq!(job_key("  no colon"), None);
    assert_eq!(job_key("top:"), None);
}

#[test]
fn job_finds_by_id() {
    assert_eq!(job(CI, "clippy").map(|j| j.id), Some("clippy"));
    assert_eq!(job(CI, "deploy"), None);
}

#[test]
fn sequence_reads_a_flow_list() {
    let coverage = job(CI, "coverage").unwrap();
    assert_eq!(sequence(&coverage.lines, "package"), Some(gated()));
    assert_eq!(
        sequence(&coverage.lines, "os"),
        Some(vec![
            "ubuntu-latest".to_owned(),
            "macos-latest".to_owned(),
            "windows-latest".to_owned()
        ])
    );
}

#[test]
fn sequence_reads_quoted_and_empty_flow_lists() {
    assert_eq!(
        sequence(&["    needs: [\"a\", 'b', ]  # c"], "needs"),
        Some(vec!["a".to_owned(), "b".to_owned()])
    );
    assert_eq!(sequence(&["    needs: []"], "needs"), Some(Vec::new()));
}

#[test]
fn sequence_reads_a_flow_list_over_several_lines() {
    let lines = [
        "    needs: [a,",
        "      b, # why",
        "      c]",
        "    runs-on: x",
    ];
    assert_eq!(
        sequence(&lines, "needs"),
        Some(vec!["a".to_owned(), "b".to_owned(), "c".to_owned()])
    );
    // An unclosed list runs to the end of the job rather than looping.
    assert_eq!(
        sequence(&["    needs: [a,", "      b"], "needs"),
        Some(vec!["a".to_owned(), "b".to_owned()])
    );
}

#[test]
fn sequence_reads_a_block_list() {
    let lines = [
        "    needs:",
        "      - test",
        "",
        "      # a comment",
        "      - \"clippy\" # trailing",
        "    runs-on: ubuntu-latest",
        "      - not-this",
    ];
    assert_eq!(
        sequence(&lines, "needs"),
        Some(vec!["test".to_owned(), "clippy".to_owned()])
    );
}

#[test]
fn sequence_reads_a_scalar_as_one_item_and_an_absent_key_as_none() {
    assert_eq!(
        sequence(&["    needs: build"], "needs"),
        Some(vec!["build".to_owned()])
    );
    assert_eq!(sequence(&["    runs-on: x"], "needs"), None);
    // `packages:` is not `package:`.
    assert_eq!(sequence(&["    packages: [a]"], "package"), None);
}

#[test]
fn target_count_counts_include_entries() {
    assert_eq!(target_count(&job(ALPHA, "build").unwrap()), 3);
    assert_eq!(target_count(&job(ALPHA, "release").unwrap()), 0);
}

#[test]
fn expected_archives_reads_quoted_and_bare_values() {
    assert_eq!(expected_archives(ALPHA), vec!["3"]);
    assert_eq!(
        expected_archives("  EXPECTED_ARCHIVES: 5 # five\n    EXPECTED_ARCHIVES: '5'\n"),
        vec!["5", "5"]
    );
    assert!(expected_archives("env:\n  OTHER: 1\n").is_empty());
}

#[test]
fn comments_and_quotes_are_stripped() {
    assert_eq!(strip_comment("  value # note"), "value");
    assert_eq!(strip_comment("# all comment"), "");
    assert_eq!(strip_comment("a#b"), "a#b");
    assert_eq!(unquote("\"x\""), "x");
    assert_eq!(unquote("'x'"), "x");
    assert_eq!(unquote("\"x'"), "\"x'");
    assert_eq!(unquote("\""), "\"");
    assert_eq!(indent("    x"), 4);
    assert!(is_blank("   "));
    assert!(is_blank("  # c"));
    assert!(!is_blank("  a: b"));
}

// ── (d) the coverage matrix ──────────────────────────────────────────────────

#[test]
fn a_matching_coverage_matrix_passes_in_any_order() {
    assert!(matrix_drift(CI, &gated()).is_empty());
    let mut reversed = gated();
    reversed.reverse();
    assert!(matrix_drift(CI, &reversed).is_empty());
}

#[test]
fn a_missing_extra_or_duplicate_package_is_reported() {
    let mut more = gated();
    more.push("polywright-new".to_owned());
    let drift = matrix_drift(CI, &more);
    assert_eq!(
        drift,
        vec!["polywright-new is gated but missing from .github/workflows/ci.yml's coverage matrix"]
    );

    let fewer: Vec<String> = gated().into_iter().skip(1).collect();
    let drift = matrix_drift(CI, &fewer);
    assert_eq!(drift.len(), 1, "{drift:?}");
    assert!(
        drift[0].starts_with("polywright-core is in .github/workflows/ci.yml's coverage matrix but is not a gated package"),
        "{drift:?}"
    );

    let doubled = CI.replace(
        "package: [polywright-core,",
        "package: [polywright-core, polywright-core,",
    );
    assert_eq!(
        matrix_drift(&doubled, &gated()),
        vec!["polywright-core is listed twice in .github/workflows/ci.yml's coverage matrix"]
    );
}

#[test]
fn a_missing_coverage_job_or_matrix_is_reported() {
    let no_job = CI.replace("  coverage:\n", "  cov:\n");
    assert_eq!(
        matrix_drift(&no_job, &gated()),
        vec![".github/workflows/ci.yml has no `coverage` job"]
    );
    let no_matrix = CI.replace("        package: [", "        crates: [");
    assert_eq!(
        matrix_drift(&no_matrix, &gated()),
        vec![".github/workflows/ci.yml's `coverage` job has no `package:` matrix"]
    );
}

// ── (e) ci-success needs every other job ─────────────────────────────────────

#[test]
fn ci_success_needing_every_other_job_passes() {
    assert!(needs_drift(CI).is_empty());
}

#[test]
fn a_job_ci_success_does_not_need_is_reported() {
    let missing = CI.replace("needs: [test, clippy, coverage]", "needs: [test, coverage]");
    assert_eq!(
        needs_drift(&missing),
        vec!["`clippy` is not in `ci-success`'s needs, so it can fail without blocking a merge"]
    );
}

#[test]
fn needing_an_unknown_job_or_itself_is_reported() {
    let unknown = CI.replace(
        "needs: [test, clippy, coverage]",
        "needs: [test, clippy, coverage, fmt, ci-success]",
    );
    assert_eq!(
        needs_drift(&unknown),
        vec![
            "`ci-success` needs `fmt`, which is not another job in .github/workflows/ci.yml",
            "`ci-success` needs `ci-success`, which is not another job in .github/workflows/ci.yml",
        ]
    );
}

#[test]
fn a_missing_ci_success_job_or_needs_is_reported() {
    let no_job = CI.replace("  ci-success:\n", "  all-green:\n");
    assert_eq!(
        needs_drift(&no_job),
        vec![".github/workflows/ci.yml has no `ci-success` job"]
    );
    let no_needs = CI.replace("    needs: [test, clippy, coverage]\n", "");
    assert_eq!(
        needs_drift(&no_needs),
        vec![".github/workflows/ci.yml's `ci-success` job has no `needs:` list"]
    );
}

// ── (f) alpha's archive count ────────────────────────────────────────────────

#[test]
fn a_matching_archive_count_passes() {
    assert!(archive_drift(ALPHA).is_empty());
}

#[test]
fn a_target_count_that_disagrees_is_reported() {
    let five = ALPHA.replace("EXPECTED_ARCHIVES: \"3\"", "EXPECTED_ARCHIVES: \"5\"");
    assert_eq!(
        archive_drift(&five),
        vec![
            ".github/workflows/alpha.yml's `build` matrix lists 3 target(s) but EXPECTED_ARCHIVES is 5"
        ]
    );
}

#[test]
fn a_missing_conflicting_or_malformed_count_is_reported() {
    let none = ALPHA.replace("  EXPECTED_ARCHIVES: \"3\"\n", "");
    assert_eq!(
        archive_drift(&none),
        vec![".github/workflows/alpha.yml has no `EXPECTED_ARCHIVES: \"N\"` line"]
    );
    let conflicting = ALPHA.replace(
        "    needs: build\n",
        "    needs: build\n    env:\n      EXPECTED_ARCHIVES: \"4\"\n",
    );
    assert_eq!(
        archive_drift(&conflicting),
        vec![".github/workflows/alpha.yml sets EXPECTED_ARCHIVES to both 3 and 4"]
    );
    let word = ALPHA.replace("EXPECTED_ARCHIVES: \"3\"", "EXPECTED_ARCHIVES: \"three\"");
    assert_eq!(
        archive_drift(&word),
        vec![".github/workflows/alpha.yml's EXPECTED_ARCHIVES is `three`, not a number"]
    );
}

#[test]
fn a_workflow_without_a_target_matrix_is_reported() {
    let none = ALPHA.replace("- target:", "- triple:");
    assert_eq!(
        archive_drift(&none),
        vec![".github/workflows/alpha.yml has no build matrix with `- target:` entries"]
    );
}

/// An alpha.yml whose build matrix names each target's installer.
const INSTALLERS: &str = r#"env:
  EXPECTED_INSTALLERS: "2" # one per target

jobs:
  build:
    strategy:
      matrix:
        include:
          - target: x86_64-unknown-linux-gnu
            installer: polywright-linux-x64.AppImage
          - target: aarch64-apple-darwin # Apple silicon
            installer: "polywright-macos-arm64.dmg"
  release:
    steps:
      - run: echo
"#;

#[test]
fn matrix_entries_pair_each_target_with_its_installer() {
    let build = job(INSTALLERS, "build").unwrap();
    assert_eq!(
        matrix_entries(&build),
        vec![
            (
                "x86_64-unknown-linux-gnu".to_owned(),
                Some("polywright-linux-x64.AppImage".to_owned())
            ),
            (
                "aarch64-apple-darwin".to_owned(),
                Some("polywright-macos-arm64.dmg".to_owned())
            ),
        ]
    );
    assert_eq!(expected(INSTALLERS, "EXPECTED_INSTALLERS"), vec!["2"]);
    // An `installer:` before any target belongs to none.
    let stray = Job {
        id: "x",
        lines: vec!["installer: a.dmg", "- target: t"],
    };
    assert_eq!(matrix_entries(&stray), vec![("t".to_owned(), None)]);
}

#[test]
fn installers_matching_the_packager_and_the_count_pass() {
    assert!(installer_drift(INSTALLERS).is_empty());
}

#[test]
fn a_wrong_missing_or_unknown_installer_is_reported() {
    let wrong = INSTALLERS.replace("polywright-linux-x64.AppImage", "linux.AppImage");
    assert_eq!(
        installer_drift(&wrong),
        vec![
            ".github/workflows/alpha.yml's `x86_64-unknown-linux-gnu` installer is \
             `linux.AppImage`, but `cargo xtask package` makes \
             `polywright-linux-x64.AppImage`"
        ]
    );
    let missing = INSTALLERS.replace("            installer: polywright-linux-x64.AppImage\n", "");
    let found = installer_drift(&missing);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].contains("entry has no `installer:`"), "{found:?}");
    assert!(
        found[1].contains("lists 1 installer(s) but EXPECTED_INSTALLERS is 2"),
        "{found:?}"
    );
    let unknown = INSTALLERS.replace("x86_64-unknown-linux-gnu", "riscv64gc-unknown-linux-gnu");
    let found = installer_drift(&unknown);
    assert!(
        found[0].contains("no installer for `riscv64gc"),
        "{found:?}"
    );
}

#[test]
fn a_missing_or_malformed_installer_count_is_reported() {
    let none = INSTALLERS.replace("  EXPECTED_INSTALLERS: \"2\" # one per target\n", "");
    assert_eq!(
        installer_drift(&none),
        vec![".github/workflows/alpha.yml has no `EXPECTED_INSTALLERS: \"N\"` line"]
    );
    let word = INSTALLERS.replace("\"2\"", "two");
    assert_eq!(
        installer_drift(&word),
        vec![".github/workflows/alpha.yml's EXPECTED_INSTALLERS is `two`, not a number"]
    );
}
