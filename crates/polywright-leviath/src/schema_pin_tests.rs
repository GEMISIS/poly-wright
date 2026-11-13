//! The schema every document is checked against is the schema of the
//! Leviath revision the workspace is pinned to, so a pin bump cannot leave
//! it behind.

use std::path::PathBuf;

/// The fixture, with the line that names the revision it was copied from.
const FIXTURE: &str = include_str!("../tests/fixtures/leviath.graphql");

/// The workspace manifest, where the Leviath dependencies are pinned.
const MANIFEST: &str = include_str!("../../../Cargo.toml");

/// The revision each Leviath dependency of the workspace manifest is
/// pinned to.
fn pinned() -> Vec<String> {
    MANIFEST
        .lines()
        .filter(|line| line.contains("github.com/GEMISIS/leviath"))
        .filter_map(|line| line.split("rev = \"").nth(1))
        .filter_map(|rest| rest.split('"').next())
        .map(str::to_owned)
        .collect()
}

/// The fixture's stamped revision, and its schema without the stamp and
/// with plain line ends.
fn stamped() -> (String, String) {
    let text = FIXTURE.replace("\r\n", "\n");
    let (first, schema) = text.split_once('\n').expect("the fixture has lines");
    let rev = first
        .strip_prefix("# leviath-rev: ")
        .expect("the fixture's first line names its Leviath revision");
    (rev.to_owned(), schema.to_owned())
}

#[test]
fn the_fixture_is_the_schema_of_the_revision_leviath_is_pinned_to() {
    let (rev, _) = stamped();
    let pins = pinned();
    assert!(!pins.is_empty(), "no Leviath dependency is pinned");
    for pin in pins {
        assert_eq!(
            rev, pin,
            "tests/fixtures/leviath.graphql is Leviath {rev}'s schema, but Cargo.toml pins \
             Leviath {pin}: copy docs/schema/leviath.graphql from Leviath {pin} over it, put \
             `# leviath-rev: {pin}` on its first line, and fix the documents that no longer \
             match"
        );
    }
}

#[test]
fn the_fixture_is_the_schema_cargo_checked_out_when_it_is_on_disk() {
    let (rev, schema) = stamped();
    let home = std::env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(|home| PathBuf::from(home).join(".cargo"))
        });
    let checkouts = home.map(|home| home.join("git/checkouts"));
    // Cargo keeps a checkout of each revision under a directory named for
    // the repository and the revision's first seven characters.
    for repo in std::fs::read_dir(checkouts.unwrap_or_default())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|repo| repo.file_name().to_string_lossy().starts_with("leviath-"))
    {
        let file = repo
            .path()
            .join(rev.chars().take(7).collect::<String>())
            .join("docs/schema/leviath.graphql");
        if let Ok(theirs) = std::fs::read_to_string(&file) {
            assert!(
                theirs.replace("\r\n", "\n") == schema,
                "tests/fixtures/leviath.graphql differs from {}: copy docs/schema/leviath.graphql \
                 from Leviath {rev} over it, below the `# leviath-rev: {rev}` line",
                file.display()
            );
        }
    }
}
