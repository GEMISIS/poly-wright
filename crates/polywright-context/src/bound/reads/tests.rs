//! A read site is a line of the code that reads the value, checked
//! against the code and the item as they are.

use std::collections::BTreeMap;

use leviath_core::mime::MimeRegistry;

use super::*;
use crate::bound::ConstantBinding;
use crate::ids::ItemId;
use crate::item::PartRef;
use crate::kind::KindId;

/// A read site of `field` of the beetle at `path:line`.
fn site(field: &str, path: &str, line: usize) -> ReadSite {
    ReadSite {
        item: "character/beetle".to_owned(),
        field: field.to_owned(),
        path: ProjectPath::new(path).unwrap(),
        line,
    }
}

/// The beetle, its values file at `data/beetle.json`.
fn beetle() -> ItemRecord {
    let mut record = ItemRecord::new(KindId::new("character").unwrap(), ItemId("beetle".into()));
    let path = ProjectPath::new("data/beetle.json").unwrap();
    let registry = MimeRegistry::builtin();
    record.parts.push(PartRef::detect(
        VALUES_SLOT,
        path,
        b"{}".to_vec(),
        &registry,
    ));
    record
}

/// Checks `site` against `files` (path to text), the code loading what
/// `loaded` names.
fn check(
    site: &ReadSite,
    record: &ItemRecord,
    files: &BTreeMap<&str, &str>,
    loaded: bool,
) -> Result<ReadSite, String> {
    let text = |path: &ProjectPath| files.get(path.as_str()).map(|text| (*text).to_owned());
    let loads = |_: &str| loaded;
    verify(
        site,
        &Code {
            record,
            text: &text,
            loads: &loads,
        },
    )
}

#[test]
fn a_line_reads_a_value_by_its_key_or_as_its_marked_constant() {
    let item = "character/beetle";
    assert_eq!(
        reads_on("speed = data[\"move_speed\"]", item, "move_speed"),
        Some(How::Key)
    );
    assert_eq!(
        reads_on("speed = data.get('move_speed')", item, "move_speed"),
        Some(How::Key)
    );
    assert_eq!(
        reads_on(
            "const SPEED = 30 # polywright: character/beetle.move_speed",
            item,
            "move_speed"
        ),
        Some(How::Constant)
    );
    // Named, but not read: a comment, a longer key, another item's mark.
    for line in [
        "# move_speed is left unread",
        "data[\"move_speed_max\"]",
        "const SPEED = 30 # polywright: character/frog.move_speed",
    ] {
        assert_eq!(reads_on(line, item, "move_speed"), None, "{line}");
    }
}

#[test]
fn a_read_site_that_moved_is_found_again_only_when_it_is_the_one() {
    let text = "a\nb = d[\"speed\"]\nc\n";
    assert_eq!(
        found_in(&site("speed", "s.src", 2), text),
        Some((2, How::Key))
    );
    assert_eq!(
        found_in(&site("speed", "s.src", 3), text),
        Some((2, How::Key))
    );
    assert_eq!(
        found_in(&site("speed", "s.src", 0), text),
        Some((2, How::Key))
    );
    let twice = "b = d[\"speed\"]\nc = d['speed']\n";
    assert_eq!(found_in(&site("speed", "s.src", 9), twice), None);
    assert_eq!(
        found_in(&site("speed", "s.src", 2), twice),
        Some((2, How::Key))
    );
    assert_eq!(found_in(&site("speed", "s.src", 1), "x\n"), None);
}

#[test]
fn a_key_is_read_from_a_values_file_the_code_loads_that_holds_it() {
    let record = beetle();
    let script = "var d = load(\"data/beetle.json\")\nspeed = d[\"move_speed\"]\n";
    let files = BTreeMap::from([
        (
            "data/beetle.json",
            "{\"move_speed\": 30, \"jump_velocity\": 50}",
        ),
        ("scripts/beetle.src", script),
    ]);
    let read = check(
        &site("move_speed", "scripts/beetle.src", 5),
        &record,
        &files,
        true,
    );
    assert_eq!(read, Ok(site("move_speed", "scripts/beetle.src", 2)));
    // Run 14's beetle: its values file holds jump_velocity, its script
    // never reads it.
    let unread = check(
        &site("jump_velocity", "scripts/beetle.src", 2),
        &record,
        &files,
        true,
    );
    assert!(
        unread
            .unwrap_err()
            .starts_with("no line of scripts/beetle.src reads it")
    );
    // Read, but from a file no code loads, or one without the member.
    let unloaded = check(
        &site("move_speed", "scripts/beetle.src", 2),
        &record,
        &files,
        false,
    );
    assert!(unloaded.unwrap_err().contains("holds move_speed"));
    let other = "x = d[\"lives\"]\n";
    let files = BTreeMap::from([("data/beetle.json", "{}"), ("scripts/beetle.src", other)]);
    assert!(
        check(
            &site("lives", "scripts/beetle.src", 1),
            &record,
            &files,
            true
        )
        .is_err()
    );
    let gone = check(&site("lives", "scripts/gone.src", 1), &record, &files, true);
    assert_eq!(gone, Err("scripts/gone.src is not there".to_owned()));
}

#[test]
fn a_constant_is_read_where_it_is_marked_and_bound() {
    let mut record = beetle();
    let line = "const SPEED = 30 # polywright: character/beetle.move_speed\n";
    let files = BTreeMap::from([("scripts/beetle.src", line)]);
    let marked = site("move_speed", "scripts/beetle.src", 1);
    let unbound = check(&marked, &record, &files, true);
    assert!(unbound.unwrap_err().contains("not bound to it"));
    record.constants.push(ConstantBinding {
        field: "move_speed".to_owned(),
        path: ProjectPath::new("scripts/beetle.src").unwrap(),
        name: "SPEED".to_owned(),
    });
    assert_eq!(check(&marked, &record, &files, true), Ok(marked));
}

#[test]
fn the_manifest_keeps_one_read_site_a_field() {
    let mut reads = CodeReads::default();
    reads.keep(&[site("speed", "a.src", 1), site("lives", "a.src", 2)]);
    reads.keep(&[site("speed", "b.src", 4)]);
    assert_eq!(
        reads.reads,
        [site("lives", "a.src", 2), site("speed", "b.src", 4)]
    );
    assert_eq!(reads.of("character/beetle").count(), 2);
    assert_eq!(reads.of("character/frog").count(), 0);
    let text = serde_json::to_string(&reads).unwrap();
    assert_eq!(serde_json::from_str::<CodeReads>(&text).unwrap(), reads);
    assert!(serde_json::from_str::<CodeReads>("{\"read\": []}").is_err());
    assert_eq!(
        serde_json::from_str::<CodeReads>("{}").unwrap(),
        CodeReads::default()
    );
}
