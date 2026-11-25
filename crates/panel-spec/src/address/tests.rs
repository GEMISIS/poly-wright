use super::*;

/// `facts` as the parts an address is read over.
fn of<'a>(facts: &'a [Facts<'a>]) -> Parts<impl Fn(usize) -> Facts<'a> + 'a> {
    Parts::new(facts.len(), |at| facts[at])
}

#[test]
fn json_is_read_by_type_in_any_case_up_to_the_cap() {
    assert!(is_inline_json("application/json", 10));
    assert!(is_inline_json("Application/JSON", MAX_INLINE_JSON));
    assert!(is_inline_json("application/vnd.x+json", 1));
    assert!(!is_inline_json("application/json", MAX_INLINE_JSON + 1));
    assert!(!is_inline_json("text/plain", 1));
}

#[test]
fn text_is_told_by_its_type_whatever_its_case_or_parameters() {
    for mime in [
        "text/plain",
        "text/csv",
        "Text/Markdown; charset=utf-8",
        "application/json",
        "application/vnd.x+json",
        "application/yaml",
        "application/x-yaml",
        "application/toml",
        "application/csv",
    ] {
        assert!(is_text(mime), "{mime}");
    }
    for mime in [
        "application/pdf",
        "image/png",
        "application/octet-stream",
        "",
        "text",
    ] {
        assert!(!is_text(mime), "{mime}");
    }
}

/// A sprite's slot as it is recorded: the index, the key pose, the sheet.
fn sprite() -> Vec<Facts<'static>> {
    vec![
        Facts {
            slot: "sprite",
            mime: Some("application/json"),
            file: Some("a-sprite.json"),
            sheet: Some("a-sprite.png"),
        },
        Facts {
            slot: "sprite",
            mime: Some("image/png"),
            file: Some("a-sprite-key.png"),
            sheet: None,
        },
        Facts {
            slot: "sprite",
            mime: Some("image/png"),
            file: Some("a-sprite.png"),
            sheet: None,
        },
    ]
}

#[test]
fn a_bare_slot_is_the_sheet_and_an_indexed_one_the_file_at_that_place() {
    let parts = sprite();
    assert_eq!(place(&of(&parts), "sprite", "image/"), Some(2));
    assert_eq!(media_place(&of(&parts), "sprite"), Some(2));
    assert_eq!(place(&of(&parts), "sprite#1", "image/"), Some(0));
    assert_eq!(place(&of(&parts), "sprite#2", "image/"), Some(1));
    assert_eq!(place(&of(&parts), "sprite#3", "audio/"), Some(2));
    assert_eq!(media_place(&of(&parts), "sprite#2"), Some(1));
    assert_eq!(place(&of(&parts), "sprite#4", "image/"), None);
    assert_eq!(place(&of(&parts), "other", "image/"), None);
}

#[test]
fn without_an_index_naming_a_sheet_the_first_of_the_type_is_shown() {
    let mut parts = sprite();
    parts[0].sheet = None;
    assert_eq!(place(&of(&parts), "sprite", "image/"), Some(1));
    assert_eq!(place(&of(&parts), "sprite", "application/"), Some(0));
    // No audio there: the slot's first.
    assert_eq!(place(&of(&parts), "sprite", "audio/"), Some(0));
    parts[0].sheet = Some("missing.png");
    assert_eq!(place(&of(&parts), "sprite", "image/"), Some(1));
}

#[test]
fn media_prefers_a_picture_then_a_sound_then_the_first() {
    let sound = Facts {
        slot: "voice",
        mime: Some("audio/wav"),
        file: Some("v.wav"),
        sheet: None,
    };
    let unknown = Facts {
        slot: "misc",
        ..Facts::default()
    };
    let parts = [sound, unknown];
    assert_eq!(media_place(&of(&parts), "voice"), Some(0));
    assert_eq!(media_place(&of(&parts), "misc"), Some(1));
    assert_eq!(media_place(&of(&parts), "none"), None);
}

#[test]
fn a_table_file_carries_more_of_its_text_than_any_other() {
    for mime in [
        "text/csv",
        "TEXT/CSV; header=present",
        "text/tab-separated-values",
    ] {
        assert!(is_table(mime), "{mime}");
        assert_eq!(head_limit(mime), TABLE_HEAD);
    }
    for mime in ["text/plain", "application/json", "text/csv2", ""] {
        assert!(!is_table(mime), "{mime}");
        assert_eq!(head_limit(mime), TEXT_HEAD);
    }
    const { assert!(TABLE_HEAD > TEXT_HEAD) };
    // Every table type is text, so its start is carried at all.
    assert!(TABLE_TYPES.iter().all(|mime| is_text(mime)));
}

#[test]
fn a_page_lasts_a_whole_second_of_a_document_s_timeline() {
    assert_eq!(PAGE_MS, 1_000);
    // Page 3 of a document is its frame three pages in.
    assert_eq!(3 * PAGE_MS / PAGE_MS, 3);
}
