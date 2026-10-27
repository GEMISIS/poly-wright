//! Agent versions: kept, listed newest first, read back, skipped when
//! nothing changed, trimmed to [`KEEP`] while the designed one stays.

use super::*;

#[test]
fn versions_count_up_and_list_newest_first() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    assert_eq!(list(root, "tidy"), vec![]);
    let first = record(root, "tidy", "one", AgentChange::Designed, "")
        .unwrap()
        .unwrap();
    assert_eq!(first.seq, 1);
    let second = record(root, "tidy", "two", AgentChange::You, "Renamed it")
        .unwrap()
        .unwrap();
    assert_eq!(second.seq, 2);
    assert_eq!(second.summary, "Renamed it");
    let listed = list(root, "tidy");
    assert_eq!(listed, vec![second.clone(), first.clone()]);
    assert_eq!(load(root, "tidy", 1).as_deref(), Some("one"));
    assert_eq!(load(root, "tidy", 2).as_deref(), Some("two"));
    assert_eq!(load(root, "tidy", 3), None);
    assert_eq!(designed(&listed), Some(&first));
    assert!(versions_dir(root, "tidy").ends_with(".polywright/local/agent-versions/tidy"));
}

#[test]
fn the_same_text_again_is_no_new_version() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    record(root, "tidy", "one", AgentChange::Designed, "").unwrap();
    assert_eq!(
        record(root, "tidy", "one", AgentChange::You, "Nothing").unwrap(),
        None
    );
    assert_eq!(list(root, "tidy").len(), 1);
}

#[test]
fn only_the_newest_are_kept_and_the_designed_one() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    record(root, "tidy", "designed", AgentChange::Designed, "").unwrap();
    for at in 0..KEEP + 3 {
        record(root, "tidy", &format!("edit {at}"), AgentChange::You, "").unwrap();
    }
    let listed = list(root, "tidy");
    assert_eq!(listed.len(), KEEP + 1);
    assert_eq!(listed[0].seq, KEEP as u64 + 4);
    let kept = designed(&listed).unwrap();
    assert_eq!(kept.seq, 1);
    assert_eq!(load(root, "tidy", 1).as_deref(), Some("designed"));
    // A newer design takes the older one's place.
    record(root, "tidy", "redesigned", AgentChange::Designed, "").unwrap();
    record(root, "tidy", "after", AgentChange::You, "").unwrap();
    let listed = list(root, "tidy");
    assert_eq!(designed(&listed).unwrap().seq, KEEP as u64 + 5);
    assert_eq!(load(root, "tidy", 1), None, "the older design went");
    assert_eq!(listed.len(), KEEP);
}

#[test]
fn a_version_that_does_not_read_is_passed_over() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    record(root, "tidy", "one", AgentChange::Earlier, "").unwrap();
    let dir = versions_dir(root, "tidy");
    std::fs::write(dir.join("000002.json"), "not json").unwrap();
    std::fs::create_dir(dir.join("000003.json")).unwrap();
    assert_eq!(list(root, "tidy").len(), 1);
    assert_eq!(load(root, "tidy", 2), None);
    let next = record(root, "tidy", "two", AgentChange::You, "")
        .unwrap()
        .unwrap();
    assert_eq!(next.seq, 2, "counted from what reads");
}

#[test]
fn a_version_that_can_t_be_written_says_why() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    std::fs::create_dir_all(root.join(MARKER_DIR)).unwrap();
    std::fs::write(root.join(MARKER_DIR).join("local"), "a file").unwrap();
    assert!(record(root, "tidy", "one", AgentChange::You, "").is_err());
}

#[test]
fn who_changed_it_reads_in_words() {
    assert_eq!(AgentChange::Designed.words(), "PolyWright designed it");
    assert_eq!(AgentChange::You.words(), "You");
    assert_eq!(AgentChange::Earlier.words(), "Changed outside PolyWright");
}
