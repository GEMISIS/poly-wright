use panel_spec::slice::{Actor, Mutation, Origin};
use polywright_testkit::tracing_guard;
use serde_json::json;

use super::*;
use crate::fixture_tests::{character, env, memory, project};

fn mutation(seq: u64, at: Timestamp, actor: Actor, keys: &[&str], kinds: &[&str]) -> Entry {
    Entry::Mutation(Box::new(MutationEntry {
        seq,
        at,
        actor,
        origin: Origin::System,
        mutation: Mutation::DeleteItem { item: "a/b".into() },
        effects: vec![],
        commit: None,
        inverse: vec![],
        keys: keys.iter().map(|k| (*k).to_owned()).collect(),
        kinds: kinds.iter().map(|k| (*k).to_owned()).collect(),
        after_versions: BTreeMap::new(),
    }))
}

#[test]
fn entries_are_numbered_and_kept_a_file_a_month() {
    let p = project();
    character(&p.store, "mira", "Mira");
    character(&p.store, "tomas", "Tomas");
    let log = p.store.log();
    assert_eq!(log.last_seq().unwrap(), 2);
    let dir = p.root().join(".polywright/local/log");
    let files = list_files(&dir, "jsonl").unwrap();
    assert_eq!(files.len(), 1);
    let month = files[0].file_stem().unwrap().to_string_lossy().into_owned();
    assert_eq!(
        month,
        crate::clock::year_month(crate::clock::Timestamp::now().utc())
    );
    // An older month's file comes first; a newer, empty one is passed over
    // when numbering.
    let old = mutation(0, Timestamp::now(), Actor::User, &[], &[]);
    let line = serde_json::to_string(&old).unwrap();
    std::fs::write(dir.join("2000-01.jsonl"), format!("{line}\n")).unwrap();
    std::fs::write(dir.join("9999-12.jsonl"), "").unwrap();
    assert_eq!(log.entries().unwrap()[0].seq(), 0);
    assert_eq!(log.last_seq().unwrap(), 2);
    assert_eq!(log.get(2).unwrap().unwrap().keys(), ["character/tomas"]);
    assert_eq!(log.get(77).unwrap(), None);
}

#[test]
fn a_line_that_does_not_parse_is_skipped() {
    let _t = tracing_guard();
    let p = project();
    character(&p.store, "mira", "Mira");
    let dir = p.root().join(".polywright/local/log");
    let file = list_files(&dir, "jsonl").unwrap().remove(0);
    let mut text = std::fs::read_to_string(&file).unwrap();
    text.push_str("not json\n");
    std::fs::write(&file, text).unwrap();
    assert_eq!(p.store.log().entries().unwrap().len(), 1);
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    assert!(p.store.log().entries().is_err());
    assert!(p.store.log().get(1).is_err());
    assert!(p.store.log().last_seq().is_err());
}

#[test]
fn a_query_narrows_by_item_kind_actor_and_place_newest_first() {
    let log = Log::for_root(None);
    let at = Timestamp::now();
    let agent = Actor::Agent {
        id: "maker".into(),
        run: None,
    };
    for entry in [
        mutation(0, at, Actor::User, &["shot/a"], &["shot"]),
        mutation(0, at, agent.clone(), &["character/m"], &[]),
        mutation(0, at, Actor::External, &[], &["prop"]),
        mutation(0, at, Actor::System, &["shot/b"], &["shot"]),
    ] {
        log.append(|seq, _| match entry {
            Entry::Mutation(mut inner) => {
                inner.seq = seq;
                Entry::Mutation(inner)
            }
            other => other,
        })
        .unwrap();
    }
    log.append_landed("task_1", json!({}), Actor::User).unwrap();
    let seqs = |query: LogQuery| -> Vec<u64> {
        log.query(&query).unwrap().iter().map(Entry::seq).collect()
    };
    assert_eq!(seqs(LogQuery::default()), [5, 4, 3, 2, 1]);
    assert_eq!(
        seqs(LogQuery {
            item: Some("shot/a".into()),
            ..LogQuery::default()
        }),
        [1]
    );
    assert_eq!(
        seqs(LogQuery {
            kind: Some("shot".into()),
            ..LogQuery::default()
        }),
        [4, 1]
    );
    assert_eq!(
        seqs(LogQuery {
            kind: Some("character".into()),
            ..LogQuery::default()
        }),
        [2]
    );
    assert_eq!(
        seqs(LogQuery {
            kind: Some("prop".into()),
            ..LogQuery::default()
        }),
        [3]
    );
    for (actor, want) in [
        ("user", vec![5, 1]),
        ("maker", vec![2]),
        ("external", vec![3]),
        ("system", vec![4]),
    ] {
        assert_eq!(
            seqs(LogQuery {
                actor: Some(actor.into()),
                ..LogQuery::default()
            }),
            want,
            "{actor}"
        );
    }
    assert_eq!(
        seqs(LogQuery {
            after: Some(3),
            limit: Some(1),
            ..LogQuery::default()
        }),
        [5]
    );
    let entries = log.entries().unwrap();
    assert_eq!(entries[4].actor(), &Actor::User);
    assert_eq!(entries[4].at(), entries[4].at());
    assert!(entries[4].keys().is_empty());
    assert_eq!(entries[4].as_slice_entry(), None);
    assert_eq!(entries[0].as_slice_entry().unwrap().seq, 1);
}

#[test]
fn every_kind_of_entry_reads_back_as_written() {
    let store = memory();
    character(&store, "mira", "Mira");
    let landed = store
        .record_landing("t", json!({"x": 1}), Actor::User)
        .unwrap();
    let undone = Entry::LandingUndone(LandingUndoneEntry {
        seq: 9,
        at: Timestamp::now(),
        actor: Actor::User,
        of: landed,
    });
    for entry in store.log().entries().unwrap().into_iter().chain([undone]) {
        let line = serde_json::to_string(&entry).unwrap();
        assert_eq!(serde_json::from_str::<Entry>(&line).unwrap(), entry);
        let _ = (entry.seq(), entry.at(), entry.actor(), entry.keys());
    }
    let _ = env(Mutation::DeleteItem { item: "a/b".into() });
}

#[test]
fn a_prior_names_the_record_of_its_own_item_only() {
    let record = crate::item::ItemRecord::new(
        crate::kind::KindId::new("shot").unwrap(),
        crate::ids::ItemId("a".into()),
    );
    let item = Prior::Item {
        key: "shot/a".into(),
        record: Some(Box::new(record.clone())),
    };
    assert_eq!(item.item("shot/a"), Some(&record));
    assert_eq!(item.item("shot/b"), None);
    let kind = Prior::Kind {
        id: "shot".into(),
        def: None,
        after_sha256: None,
    };
    assert_eq!(kind.item("shot/a"), None);
}

#[cfg(unix)]
#[test]
fn an_append_the_folder_refuses_is_an_error() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join(".polywright/local/log");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    let log = Log::for_root(Some(temp.path()));
    assert!(log.append_landed("t", json!(null), Actor::User).is_err());
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn the_last_seq_is_remembered_until_another_writer_appends() {
    let _t = tracing_guard();
    let p = project();
    character(&p.store, "mira", "Mira");
    // Another log over the same folder, as in another process.
    let other = Log::for_root(Some(p.root()));
    assert_eq!(other.last_seq().unwrap(), 1);
    let dir = p.root().join(".polywright/local/log");
    let file = list_files(&dir, "jsonl").unwrap().remove(0);
    let line =
        serde_json::to_string(&mutation(2, Timestamp::now(), Actor::User, &[], &[])).unwrap();
    files::append_line(&file, &line).unwrap();
    assert_eq!(p.store.log().last_seq().unwrap(), 2);
    assert_eq!(character(&p.store, "tomas", "Tomas").seq, Some(3));
    assert_eq!(other.last_seq().unwrap(), 3);
    // A line torn by a crash is ended, and numbering goes on past it.
    let mut text = std::fs::read_to_string(&file).unwrap();
    text.push_str("{\"torn");
    std::fs::write(&file, text).unwrap();
    assert_eq!(character(&p.store, "ana", "Ana").seq, Some(4));
    assert_eq!(other.last_seq().unwrap(), 4);
    assert_eq!(p.store.log().get(4).unwrap().unwrap().seq(), 4);
    assert_eq!(p.store.log().entries().unwrap().len(), 4);
}
