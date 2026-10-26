//! Leviath's own mime rows under the project's: read once, then again with
//! each capability snapshot, and the built-in rows when Leviath can't say.

use std::collections::BTreeMap;

use leviath_core::mime::MimeType;
use leviath_core::mime::registry::MimeRow;
use polywright_backend::BackendError;
use polywright_backend::fake::FakeBackendCall;
use polywright_core::store::ItemStore;

use super::support::*;

/// Leviath's rows with one it was told about: `.level` files are
/// `application/x-level`, of the `family` named.
fn leviath_rows(family: &str) -> BTreeMap<String, MimeRow> {
    let level = MimeRow {
        family: Some(family.to_string()),
        text: Some(true),
        extensions: Some(vec!["level".to_string()]),
        ..MimeRow::default()
    };
    BTreeMap::from([("application/x-level".to_string(), level)])
}

fn mime(text: &str) -> MimeType {
    MimeType::parse(text).unwrap()
}

/// How many times Leviath's rows were asked for.
fn reads(unit: &Unit) -> usize {
    let calls = unit.rig.backend.inner.calls();
    calls
        .iter()
        .filter(|call| **call == FakeBackendCall::MimeRows)
        .count()
}

#[test]
fn leviath_s_rows_sit_under_the_project_s_and_are_read_again_with_a_snapshot() {
    let rig = Rig::new(Vec::new());
    rig.backend
        .inner
        .on_mime_rows(Ok(leviath_rows("document")))
        .on_mime_rows(Ok(leviath_rows("level")));
    let project: toml::Table = toml::from_str("[\"audio/wav\"]\nfamily = \"speech\"\n").unwrap();
    rig.store.inner.save_mime_rows(&project).unwrap();
    let unit = rig.unit();
    // What doesn't wait on Leviath has the built-in rows until it is read.
    assert_eq!(unit.service.kept_registry().from_extension("level"), None);
    assert_eq!(reads(&unit), 0);
    let (_, registry) = unit.service.kinds().unwrap();
    let level = registry.from_extension("level").unwrap();
    assert_eq!(
        unit.service.kept_registry().from_extension("level"),
        Some(level.clone())
    );
    assert_eq!(level.as_str(), "application/x-level");
    assert_eq!(registry.info(&level).family, "document");
    assert_eq!(registry.info(&mime("audio/wav")).family, "speech");
    assert!(!registry.info(&mime("audio/wav")).text);
    // Kept until the next snapshot.
    let (_, again) = unit.service.kinds().unwrap();
    assert_eq!(again.info(&level).family, "document");
    assert_eq!(reads(&unit), 1);
    unit.service.snapshot().unwrap();
    let (_, fresh) = unit.service.kinds().unwrap();
    assert_eq!(fresh.info(&level).family, "level");
    assert_eq!(reads(&unit), 2);
}

#[test]
fn leviath_out_of_reach_leaves_the_built_in_rows_or_the_ones_read_last() {
    let down = || Err(BackendError::Transport("reset".to_string()));
    let rig = Rig::new(Vec::new());
    rig.backend.inner.on_mime_rows(down());
    let unit = rig.unit();
    let (_, registry) = unit.service.kinds().unwrap();
    assert_eq!(registry.from_extension("level"), None);
    assert!(!registry.info(&mime("image/png")).text);
    // Not asked again on every call.
    unit.service.kinds().unwrap();
    assert_eq!(reads(&unit), 1);

    let rig = Rig::new(Vec::new());
    rig.backend
        .inner
        .on_mime_rows(Ok(leviath_rows("document")))
        .on_mime_rows(down());
    let unit = rig.unit();
    unit.service.kinds().unwrap();
    unit.service.snapshot().unwrap();
    let (_, kept) = unit.service.kinds().unwrap();
    assert_eq!(
        kept.from_extension("level").map(|found| found.to_string()),
        Some("application/x-level".to_string())
    );

    // Rows that don't load are as good as none.
    let rig = Rig::new(Vec::new());
    let broken = BTreeMap::from([("png".to_string(), MimeRow::default())]);
    rig.backend.inner.on_mime_rows(Ok(broken));
    let unit = rig.unit();
    let (_, registry) = unit.service.kinds().unwrap();
    assert_eq!(registry.from_extension("level"), None);
}
