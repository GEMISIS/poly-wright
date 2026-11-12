use polywright_core::task::{TaskDisposition, TaskLanding};

use super::*;
use crate::tests::fixtures::{conflicted_task, open_conflict};
use crate::views::asks_text::file_name;

#[test]
fn a_file_is_named_by_its_last_part() {
    assert_eq!(file_name("src/components/App.tsx"), "App.tsx");
    assert_eq!(file_name("README.md"), "README.md");
}

#[test]
fn the_title_says_who_changed_the_file() {
    let mut record = conflicted_task(
        "t",
        "Add auth",
        TaskDisposition::NeedsYou,
        vec![open_conflict("src/App.tsx", Some("why"))],
    );
    let conflict = record.open_conflicts()[0].clone();
    assert_eq!(
        title(&record, &conflict),
        "This task and your edits both changed App.tsx"
    );
    record.landing = Some(TaskLanding {
        undoing: true,
        ..record.landing.clone().unwrap_or_default()
    });
    assert_eq!(
        title(&record, &conflict),
        "Undoing “Add auth” and your edits both changed App.tsx"
    );
}

#[test]
fn only_files_the_resolver_gave_up_on_wait() {
    let record = conflicted_task(
        "t",
        "T",
        TaskDisposition::NeedsYou,
        vec![open_conflict("a", None), open_conflict("b", Some("why"))],
    );
    let waiting: Vec<&str> = waiting(&record)
        .iter()
        .map(|conflict| conflict.path.as_str())
        .collect();
    assert_eq!(waiting, ["b"]);
    assert_eq!(Sheet::on(&record.id).compare, None);
}
