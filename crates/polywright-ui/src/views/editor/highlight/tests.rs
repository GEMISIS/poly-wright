//! How the editor's text is laid out: colors by token, comments slanted,
//! headings heavier, matches tinted.

use eframe::egui::Color32;

use super::*;
use crate::theme::syntax::{DARK_SYNTAX, LIGHT_SYNTAX};

/// Each run's text and format.
fn sections(job: &LayoutJob) -> Vec<(&str, eframe::egui::TextFormat)> {
    job.sections
        .iter()
        .map(|section| {
            let range = section.byte_range.start.0..section.byte_range.end.0;
            (
                job.text.get(range).unwrap_or_default(),
                section.format.clone(),
            )
        })
        .collect()
}

#[test]
fn every_token_takes_its_own_color() {
    let colors = &DARK_SYNTAX;
    let tokens = [
        None,
        Some(Token::Keyword),
        Some(Token::Type),
        Some(Token::Function),
        Some(Token::String),
        Some(Token::Number),
        Some(Token::Comment),
        Some(Token::Punctuation),
        Some(Token::Tag),
        Some(Token::Attribute),
        Some(Token::Heading),
    ];
    let seen: Vec<Color32> = tokens.iter().map(|token| color(*token, colors)).collect();
    assert_eq!(seen[0], colors.plain);
    assert_eq!(seen[1], colors.keyword);
    assert_eq!(seen[6], colors.comment);
    assert_eq!(seen[10], colors.heading);
    assert_eq!(seen[9], colors.attribute);
    assert_eq!(seen[8], colors.tag);
    assert_eq!(seen[2], colors.type_name);
    assert_eq!(seen[3], colors.function);
    assert_eq!(seen[4], colors.string);
    assert_eq!(seen[5], colors.number);
    assert_eq!(seen[7], colors.punctuation);
}

#[test]
fn runs_follow_the_tokens_with_comments_slanted() {
    let text = "let a = 1; // one";
    let job = job(text, Language::Rust, &LIGHT_SYNTAX, &Marks::default());
    assert_eq!(job.text, text);
    let runs = sections(&job);
    assert_eq!(runs[0].0, "let");
    assert_eq!(runs[0].1.color, LIGHT_SYNTAX.keyword);
    assert_eq!(runs[1].0, " a ");
    assert_eq!(runs[1].1.color, LIGHT_SYNTAX.plain);
    let comment = runs.last().unwrap();
    assert_eq!(comment.0, "// one");
    assert!(comment.1.italics);
    assert!(
        runs.iter()
            .all(|(_, format)| format.background == Color32::TRANSPARENT)
    );
}

#[test]
fn headings_are_heavier() {
    let job = job(
        "# Title\nbody",
        Language::Markdown,
        &DARK_SYNTAX,
        &Marks::default(),
    );
    let runs = sections(&job);
    assert_eq!(runs[0].0, "# Title");
    assert_eq!(runs[0].1.font_id, font(CODE_SIZE, Weight::MonoMedium));
    assert_eq!(runs[1].1.font_id, crate::widgets::code::code_font());
}

#[test]
fn matches_are_tinted_and_the_one_shown_more_strongly() {
    let text = "plan plans plan";
    let marks = Marks {
        found: vec![0..4, 5..9, 11..15],
        current: Some(1),
        kept: Some(9..11),
    };
    let job = job(text, Language::Plain, &DARK_SYNTAX, &marks);
    let runs = sections(&job);
    let tinted: Vec<(&str, Color32)> = runs
        .iter()
        .filter(|(_, format)| format.background != Color32::TRANSPARENT)
        .map(|(text, format)| (*text, format.background))
        .collect();
    assert_eq!(
        tinted,
        [
            ("plan", DARK_SYNTAX.found),
            ("plan", DARK_SYNTAX.found_current),
            ("s ", DARK_SYNTAX.idle_selection),
            ("plan", DARK_SYNTAX.found),
        ]
    );
    let joined: String = runs.iter().map(|(text, _)| *text).collect();
    assert_eq!(joined, text);
}

#[test]
fn a_match_across_tokens_is_tinted_in_each() {
    let text = "a = \"b\"";
    let marks = Marks {
        found: vec![Range { start: 2, end: 6 }],
        ..Marks::default()
    };
    let job = job(text, Language::Script, &DARK_SYNTAX, &marks);
    let runs = sections(&job);
    let tinted: Vec<&str> = runs
        .iter()
        .filter(|(_, format)| format.background == DARK_SYNTAX.found)
        .map(|(text, _)| *text)
        .collect();
    assert_eq!(tinted, ["=", " ", "\"b"]);
}

#[test]
fn empty_text_still_has_a_run_for_the_cursor() {
    let job = job("", Language::Rust, &DARK_SYNTAX, &Marks::default());
    assert_eq!(job.sections.len(), 1);
    assert!(job.text.is_empty());
}

#[test]
fn the_salt_changes_with_whatever_changes_the_layout() {
    let none = Marks::default();
    let base = salt(true, Language::Rust, &none);
    assert_eq!(base, salt(true, Language::Rust, &none));
    assert_ne!(base, salt(false, Language::Rust, &none));
    assert_ne!(base, salt(true, Language::Script, &none));
    let found = Marks {
        found: vec![Range { start: 0, end: 1 }],
        ..Marks::default()
    };
    assert_ne!(base, salt(true, Language::Rust, &found));
    let kept = Marks {
        kept: Some(0..1),
        ..Marks::default()
    };
    assert_ne!(base, salt(true, Language::Rust, &kept));
}
