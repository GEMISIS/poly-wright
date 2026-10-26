use super::*;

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
