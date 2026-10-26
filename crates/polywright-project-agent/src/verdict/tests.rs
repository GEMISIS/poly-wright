use std::collections::BTreeSet;

use polywright_core::task::TaskResult;
use serde_json::json;

use super::*;

fn built(ids: &[&str]) -> Vec<(String, String)> {
    ids.iter()
        .map(|id| (id.to_string(), id.to_uppercase()))
        .collect()
}

fn pair(id: &str, why: &str) -> (String, String) {
    (id.to_string(), why.to_string())
}

#[test]
fn the_verifier_s_lines_name_the_panels_it_rejects() {
    let built = built(&["app-preview", "files", "build"]);
    let failed = "- app-preview: Built panel uses webview, brief not met\n\
                  * `build` — its command is wrong.\n\
                  Nothing else to say.\n\
                  profiles look fine\n\
                  app-preview again: said twice";
    assert_eq!(
        rejections(&built, Some(failed), None, &BTreeSet::new()),
        [
            pair("app-preview", "Built panel uses webview, brief not met"),
            pair("build", "its command is wrong."),
        ]
    );
    // The first panel a line names is the one it is about.
    assert_eq!(
        rejections(
            &built,
            Some("files: needs the build output"),
            None,
            &BTreeSet::new()
        ),
        [pair("files", "needs the build output")]
    );
    // A line that names a panel and says nothing more still rejects it.
    assert_eq!(
        rejections(&built, Some("files"), None, &BTreeSet::new()),
        [pair("files", NO_REASON)]
    );
    assert!(rejections(&built, None, None, &BTreeSet::new()).is_empty());
    assert!(
        rejections(
            &built,
            Some("my-files-panel is fine"),
            None,
            &BTreeSet::new()
        )
        .is_empty()
    );
}

#[test]
fn a_panel_sent_back_counts_as_rejected_unless_it_was_built_again() {
    let built = built(&["board", "chart"]);
    let repairs = "board: refused, its pipes don't match\nchart: wrong colours";
    let repaired = BTreeSet::from(["chart".to_string()]);
    assert_eq!(
        rejections(&built, Some(""), Some(repairs), &repaired),
        [pair("board", "refused, its pipes don't match")]
    );
    // Given up on and sent back: said once, for what it was given up on.
    assert_eq!(
        rejections(&built, Some("board: broken"), Some(repairs), &repaired),
        [pair("board", "broken")]
    );
}

#[test]
fn the_summary_s_own_list_stands_in_for_the_region() {
    let designed = json!({
        "panels": [],
        "failed": [{"id": "board", "why": "broken"}, {"id": "chart", "why": "empty"}],
        "notes": ""
    });
    let result = TaskResult {
        summary: designed.to_string(),
        ..TaskResult::default()
    };
    assert_eq!(
        designed_failed(Some(&result)),
        "board: broken\nchart: empty"
    );
    assert_eq!(designed_failed(None), "");
    let prose = TaskResult {
        summary: "Done.".to_string(),
        ..TaskResult::default()
    };
    assert_eq!(designed_failed(Some(&prose)), "");
}

#[test]
fn the_check_stage_is_told_what_was_refused_in_the_workspace() {
    let work = tempfile::tempdir().unwrap();
    let refused = vec![
        (
            "board".to_string(),
            "its panel doesn't check".to_string(),
            "{\"id\":\"board\"}".to_string(),
        ),
        (
            "a panel".to_string(),
            "not a panel".to_string(),
            "oops".to_string(),
        ),
    ];
    write_refusals(work.path(), &refused, &[]).unwrap();
    let dir = work.path().join(CHECK_DIR);
    let list = std::fs::read_to_string(dir.join(REFUSED_FILE)).unwrap();
    assert!(list.starts_with(REFUSED_HEAD), "{list}");
    assert!(
        list.contains("\n## board\n\nits panel doesn't check\n"),
        "{list}"
    );
    assert!(list.contains("\n## a panel\n\nnot a panel\n"), "{list}");
    // It ends with the lines for `repairs`: one per panel it lists, and
    // only those, for the check stage to copy.
    assert!(
        list.ends_with(&format!(
            "\n{REPAIRS_HEAD}\n- board: refused: its panel doesn't check\n\
             - a panel: refused: not a panel\n"
        )),
        "{list}"
    );
    let unfinished = [(
        "chart".to_string(),
        "Its builder ran out of replies before submitting.\n\nNo file.".to_string(),
    )];
    write_refusals(work.path(), &[], &unfinished).unwrap();
    let list = std::fs::read_to_string(dir.join(REFUSED_FILE)).unwrap();
    assert!(
        list.ends_with(
            "\n- chart: unfinished: Its builder ran out of replies before submitting.\n"
        ),
        "{list}"
    );
    assert_eq!(list.matches("unfinished: ").count(), 1, "{list}");
    assert_eq!(
        std::fs::read_to_string(dir.join("board.json")).unwrap(),
        "{\"id\":\"board\"}"
    );
    assert!(
        !dir.join("a panel.json").exists(),
        "only a panel's own id names a file"
    );
    // Nothing refused any more: the list says so, so reading it never
    // fails, and saying it twice is fine.
    write_refusals(work.path(), &[], &[]).unwrap();
    let none = std::fs::read_to_string(dir.join(REFUSED_FILE)).unwrap();
    assert_eq!(none.trim_end(), NONE_REFUSED.trim_end());
    write_refusals(work.path(), &[], &[]).unwrap();
    // A fresh workspace gets the list too.
    let fresh = tempfile::tempdir().unwrap();
    write_refusals(fresh.path(), &[], &[]).unwrap();
    assert!(fresh.path().join(CHECK_DIR).join(REFUSED_FILE).is_file());
    // A workspace that can't hold it says so.
    let file = work.path().join("file");
    std::fs::write(&file, "").unwrap();
    assert!(write_refusals(&file, &refused, &[]).is_err());
    let held = work.path().join("held");
    std::fs::create_dir_all(held.join(CHECK_DIR).join(REFUSED_FILE)).unwrap();
    assert!(write_refusals(&held, &[], &[]).is_err());
    std::fs::create_dir_all(held.join(CHECK_DIR).join("board.json")).unwrap();
    assert!(write_refusals(&held, &refused, &[]).is_err());
}
