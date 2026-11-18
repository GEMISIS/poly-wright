//! The open files' reducer: reads, saves, changes on disk, comparisons and
//! refusals.

use super::*;

const PATH: &str = "src/App.tsx";

fn text(text: &str) -> FileContent {
    FileContent::Text(text.to_owned())
}

/// A file read as `content`.
fn files_with(content: FileContent) -> Files {
    let mut files = Files::default();
    files.opening(PATH);
    files.opened(PATH, content);
    files
}

#[test]
fn a_picture_opens_read_only_as_media_with_the_part_it_is() {
    let picture = FileContent::Media {
        size: 10,
        media: MediaKind::Picture,
    };
    let mut files = files_with(picture.clone());
    let open = file(&files);
    assert_eq!(open.read_only, Some(ReadOnly::Media(MediaKind::Picture)));
    assert_eq!(open.media(), Some(MediaKind::Picture));
    assert_eq!((open.reads, open.owner.as_ref()), (1, None));
    assert!(!open.dirty());
    let part = FilePart {
        item: "sprite/hero".to_owned(),
        slot: "sheet".to_owned(),
    };
    let mut panels = Panels::default();
    files.owner(PATH, Some(part.clone()), &panels);
    files.owner("not-open.png", Some(part.clone()), &panels);
    let named = file(&files).owner.clone().unwrap();
    assert_eq!(
        (named.part, named.line.as_str(), named.panel),
        (part.clone(), "hero\u{2019}s sheet", None),
        "named by its id while the model names it nothing"
    );
    assert!(files.get("not-open.png").is_none());
    // Named again, by its title, once the model says it.
    let mut model = polywright_core::worker::ModelSnapshot::default();
    model
        .pickable
        .push("sprite", "sprite/hero", "Hero", Default::default());
    panels.model = std::sync::Arc::new(model);
    files.owners_again(&panels);
    assert_eq!(
        file(&files).owner.as_ref().unwrap().line,
        "Hero\u{2019}s sheet"
    );
    files.owner(PATH, None, &panels);
    files.owners_again(&panels);
    assert_eq!(file(&files).owner, None);
    files.changed(PATH, picture, None, 1.0);
    assert_eq!(file(&files).reads, 2, "read again");
    assert_eq!(files_with(text("a")).get(PATH).unwrap().media(), None);
}

#[test]
fn what_is_read_of_a_media_file_waits_for_the_page_to_take_it() {
    let mut files = Files::default();
    let arrival = (PATH.to_owned(), 3, FileAsk::Track, Err("gone".to_owned()));
    files.media_read(arrival.clone());
    assert_eq!(files.take_media(), [arrival]);
    assert_eq!(files.take_media(), []);
}

fn file(files: &Files) -> &OpenFile {
    files.get(PATH).expect("open")
}

#[test]
fn a_file_loads_then_holds_what_was_read() {
    let mut files = Files::default();
    files.opening(PATH);
    assert_eq!(file(&files).load, Load::Loading);
    files.opened(PATH, text("a"));
    let open = file(&files);
    assert_eq!(open.load, Load::Loaded);
    assert_eq!((open.text.as_str(), open.saved.as_str()), ("a", "a"));
    assert!(!open.dirty());
    files.opened("other.ts", text("b"));
    files.closed(PATH);
    assert!(files.get(PATH).is_none());
    assert!(
        files.open.is_empty(),
        "events about files not open are dropped"
    );
}

#[test]
fn a_file_too_large_or_not_text_is_read_only() {
    let large = files_with(FileContent::TooLarge {
        size: 3_000_000,
        head: "head".to_owned(),
    });
    assert_eq!(file(&large).read_only, Some(ReadOnly::TooLarge(3_000_000)));
    assert_eq!(file(&large).text, "head");
    let binary = files_with(FileContent::Binary { size: 9 });
    assert_eq!(file(&binary).read_only, Some(ReadOnly::Binary(9)));
    let mut edited = binary;
    edited.get_mut(PATH).unwrap().text = "x".to_owned();
    assert!(!file(&edited).dirty(), "read-only files are never dirty");
    let missing = files_with(FileContent::Missing);
    assert_eq!(file(&missing).text, "");
}

#[test]
fn edits_make_a_file_dirty_until_saved() {
    let mut files = files_with(text("a"));
    files.get_mut(PATH).unwrap().text = "ab".to_owned();
    assert!(file(&files).dirty());
    assert_eq!(files.unsaved(), [PATH]);
    files.saving(PATH, "ab");
    assert_eq!(file(&files).saving.as_deref(), Some("ab"));
    files.saved(PATH, "ab".to_owned(), 4.0);
    let open = file(&files);
    assert_eq!((open.saving.clone(), open.saved_at), (None, Some(4.0)));
    assert!(!open.dirty());
    assert!(files.unsaved().is_empty());
    files.saving("other.ts", "x");
    files.saved("other.ts", "x".to_owned(), 1.0);
}

#[test]
fn a_change_on_disk_reloads_a_clean_file_and_credits_its_task() {
    let mut files = files_with(text("a"));
    files.changed(PATH, text("b"), Some("Add auth".to_owned()), 2.0);
    let open = file(&files);
    assert_eq!((open.text.as_str(), open.saved.as_str()), ("b", "b"));
    assert_eq!(open.updated_by, Some(("Add auth".to_owned(), 2.0)));
    files.changed(PATH, text("c"), None, 3.0);
    assert_eq!(file(&files).updated_by, None);
    files.changed("other.ts", text("x"), None, 3.0);
}

#[test]
fn a_change_over_unsaved_edits_waits_for_the_user() {
    let mut files = files_with(text("a"));
    files.get_mut(PATH).unwrap().text = "mine".to_owned();
    files.changed(PATH, text("theirs"), Some("Add auth".to_owned()), 2.0);
    let open = file(&files);
    assert_eq!(open.text, "mine");
    assert_eq!(
        open.newer,
        Some(Newer {
            content: text("theirs"),
            by: Some("Add auth".to_owned())
        })
    );
    files.keep_mine(PATH);
    let open = file(&files);
    assert_eq!(open.newer, None);
    assert_eq!(open.saved, "theirs", "the next save writes over theirs");
    assert!(open.dirty());
}

#[test]
fn the_newer_version_can_be_taken_and_credits_its_task() {
    let mut files = files_with(text("a"));
    files.get_mut(PATH).unwrap().text = "mine".to_owned();
    files.changed(PATH, text("theirs"), Some("Add auth".to_owned()), 2.0);
    files.comparing(PATH);
    files.compared(PATH, "diff --git a/x b/x\n@@ -1 +1 @@\n-mine\n+theirs\n");
    assert!(matches!(file(&files).compare, Some(Compare::Loaded(_))));
    files.use_newer(PATH, 5.0);
    let open = file(&files);
    assert_eq!(open.text, "theirs");
    assert_eq!(open.compare, None);
    assert_eq!(open.updated_by, Some(("Add auth".to_owned(), 5.0)));
    files.use_newer(PATH, 6.0);
    assert_eq!(file(&files).text, "theirs", "nothing newer to take");
}

#[test]
fn a_change_matching_the_edits_settles_them() {
    let mut files = files_with(text("a"));
    files.get_mut(PATH).unwrap().text = "same".to_owned();
    files.comparing(PATH);
    files.changed(PATH, text("same"), None, 2.0);
    let open = file(&files);
    assert!(!open.dirty());
    assert_eq!((open.newer.clone(), open.compare.clone()), (None, None));
}

#[test]
fn a_removed_file_waits_even_without_edits_and_keeping_it_puts_it_back() {
    let mut files = files_with(text("a"));
    files.changed(PATH, FileContent::Missing, None, 2.0);
    assert_eq!(
        file(&files).newer,
        Some(Newer {
            content: FileContent::Missing,
            by: None
        })
    );
    files.keep_mine(PATH);
    assert_eq!(file(&files).saved, "");
    assert!(file(&files).dirty(), "saving puts it back");
    files.keep_mine(PATH);
    files.keep_mine("other.ts");
    files.use_newer("other.ts", 1.0);
}

#[test]
fn a_comparison_can_be_put_away() {
    let mut files = files_with(text("a"));
    files.comparing(PATH);
    assert_eq!(file(&files).compare, Some(Compare::Loading));
    files.end_compare(PATH);
    assert_eq!(file(&files).compare, None);
    files.comparing("other.ts");
    files.compared("other.ts", "");
    files.end_compare("other.ts");
}

#[test]
fn a_refusal_fails_a_first_read_or_says_why_a_save_did_not_happen() {
    let mut files = Files::default();
    files.opening(PATH);
    files.refused(PATH, "gone".to_owned());
    assert_eq!(file(&files).load, Load::Failed("gone".to_owned()));
    let mut files = files_with(text("a"));
    files.saving(PATH, "b");
    files.refused(PATH, "changed".to_owned());
    let open = file(&files);
    assert_eq!(open.refusal.as_deref(), Some("changed"));
    assert_eq!(open.saving, None);
    files.saving(PATH, "b");
    assert_eq!(file(&files).refusal, None, "trying again clears it");
    files.saved(PATH, "b".to_owned(), 1.0);
    files.refused("other.ts", "x".to_owned());
}

#[test]
fn a_stopped_worker_ends_every_wait() {
    let mut files = Files::default();
    files.opening("loading.ts");
    files.opening(PATH);
    files.opened(PATH, text("a"));
    files.opening("idle.ts");
    files.opened("idle.ts", text("i"));
    files.saving(PATH, "b");
    files.comparing(PATH);
    files.comparing("idle.ts");
    files.compared("idle.ts", "");
    files.worker_stopped("stopped");
    assert_eq!(
        files.get("loading.ts").unwrap().load,
        Load::Failed("stopped".to_owned())
    );
    let open = file(&files);
    assert_eq!(open.saving, None);
    assert_eq!(open.refusal.as_deref(), Some("stopped"));
    assert_eq!(open.compare, None);
    assert!(matches!(
        files.get("idle.ts").unwrap().compare,
        Some(Compare::Loaded(_))
    ));
}
