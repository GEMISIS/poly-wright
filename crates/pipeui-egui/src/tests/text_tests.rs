//! Text elements: text, markdown, code, progress, badge.

use egui_kittest::kittest::Queryable;
use pipeui_core::payload::Payload;
use pipeui_core::wellknown::{PROGRESS, RUN, STATUS};
use serde_json::json;

use super::*;
use crate::host::{ImageKey, Picture};
use crate::text::code_job;

#[test]
fn text_shows_its_value_or_prop_in_each_style() {
    let mut harness = super::editing::piped(
        json!({"kind": "column", "children": [
            {"kind": "text", "text": "Title", "style": "title"},
            {"kind": "text", "text": "Heading", "style": "heading"},
            {"kind": "text", "text": "Caption", "style": "caption"},
            {"kind": "text", "text": "Mono", "style": "mono"},
            {"kind": "text", "text": "Body", "wrap": false},
            {"kind": "text", "id": "live", "text": "Before"}
        ]}),
        &["live.click"],
    );
    for label in ["Title", "Heading", "Caption", "Mono", "Body", "Before"] {
        harness.get_by_label(label);
    }
    apply(
        &mut harness,
        vec![value("live", "value", Payload::json(&json!(42)))],
    );
    harness.get_by_label("42").click();
    harness.run_ok();
    assert_eq!(
        take(&mut harness),
        [ev("live", "click", pointer("click", None))]
    );
}

#[test]
fn code_pretty_prints_json_and_numbers_lines() {
    let mut harness = harness(json!({"kind": "column", "children": [
        {"kind": "code", "id": "json", "line_numbers": true, "height": 120},
        {"kind": "code", "id": "plain", "text": "fn main() {}", "wrap": true},
        {"kind": "code", "id": "bad"},
        {"kind": "code", "id": "tail"}
    ]}));
    harness.get_by_label("fn main() {}");
    apply(
        &mut harness,
        vec![
            value("json", "value", Payload::json(&json!({"a": 1}))),
            value("plain", "value", Payload::text("let x = 1;")),
            value("bad", "value", typed("application/json", "{oops")),
            // A log's last lines, as a list, read as lines.
            value(
                "tail",
                "value",
                Payload::json(&json!(["-- Configuring", "-- Done"])),
            ),
        ],
    );
    harness.get_by_label("-- Configuring\n-- Done");
    harness.get_by_label("1  {\n2    \"a\": 1\n3  }");
    harness.get_by_label("let x = 1;");
    harness.get_by_label("{oops");
    let theme = Theme::dark();
    assert_eq!(code_job("a\nb", &theme, false).text, "a\nb");
    let numbered = code_job(&"x\n".repeat(10), &theme, true).text;
    assert!(numbered.starts_with(" 1  x\n"), "{numbered:?}");
    assert!(numbered.ends_with("11  "), "{numbered:?}");
}

#[test]
fn progress_shows_fractions_spinners_and_outcomes() {
    let mut harness = harness(json!({"kind": "column", "children": [
        {"kind": "progress", "id": "idle"},
        {"kind": "progress", "id": "labelled", "label": "Build"},
        {"kind": "progress", "id": "fraction"},
        {"kind": "progress", "id": "busy"},
        {"kind": "progress", "id": "done", "label": "Deploy"},
        {"kind": "progress", "id": "failed"}
    ]}));
    // Nothing fed them: no bar sits at 0%.
    assert_eq!(harness.query_all_by_label("0%").count(), 0);
    assert_eq!(harness.query_all_by_label("Build 0%").count(), 0);
    apply(
        &mut harness,
        vec![
            value(
                "fraction",
                "value",
                typed(PROGRESS, r#"{"value": 0.25, "label": "Copy"}"#),
            ),
            value("labelled", "value", typed(PROGRESS, r#"{"value": 0.5}"#)),
            value("busy", "value", typed(RUN, r#"{"state": "running"}"#)),
            value("done", "value", typed(RUN, r#"{"state": "succeeded"}"#)),
            value(
                "failed",
                "value",
                typed(RUN, r#"{"state": "failed", "message": "exit 1"}"#),
            ),
        ],
    );
    harness.get_by_label("Copy 25%");
    harness.get_by_label("Build 50%");
    harness.get_by_label("Running");
    harness.get_by_label("Deploy: Succeeded");
    harness.get_by_label("exit 1").click();
    harness.run_ok();
    assert_eq!(
        take(&mut harness),
        [ev("failed", "click", pointer("click", None))]
    );
    apply(
        &mut harness,
        vec![value(
            "fraction",
            "value",
            typed(PROGRESS, r#"{"value": 0.5}"#),
        )],
    );
    harness.get_by_label("50%");
}

#[test]
fn a_run_that_has_not_started_draws_no_bar() {
    let mut harness = harness(json!({"kind": "column", "children": [
        {"kind": "progress", "id": "export", "label": "Export"},
        {"kind": "text", "text": "After"}
    ]}));
    assert_eq!(harness.query_all_by_label("Export 0%").count(), 0);
    apply(
        &mut harness,
        vec![value("export", "value", typed(RUN, r#"{"state": "idle"}"#))],
    );
    assert_eq!(harness.query_all_by_label("Export 0%").count(), 0);
    assert_eq!(harness.query_all_by_label("Export: Idle").count(), 0);
    apply(
        &mut harness,
        vec![value(
            "export",
            "value",
            typed(RUN, r#"{"state": "running"}"#),
        )],
    );
    harness.get_by_label("Export");
}

#[test]
fn badges_show_statuses_and_text() {
    let mut harness = harness(json!({"kind": "column", "children": [
        {"kind": "badge", "id": "a", "text": "Not run", "level": "unknown"},
        {"kind": "badge", "id": "b"},
        {"kind": "badge", "id": "c", "level": "warn"},
        {"kind": "badge"}
    ]}));
    harness.get_by_label("Not run");
    apply(
        &mut harness,
        vec![
            value(
                "b",
                "value",
                typed(
                    STATUS,
                    r#"{"level": "error", "text": "3 failing", "detail": "see log"}"#,
                ),
            ),
            value("c", "value", Payload::text("plain")),
        ],
    );
    harness.get_by_label("plain");
    harness.get_by_label("3 failing").hover();
    harness.run_ok();
    harness.get_by_label("see log");
}

const DOCUMENT: &str = "# Title\n\nSome *soft* and **strong** and `code`.\n\n## Part\n\n### Small\n\n\
    - bullet\n1. numbered\n\n> quoted words\n\n---\n\n```mermaid\nflowchart LR\n```\n\n```\nnpm test\n```\n\n\
    | Name | Owner |\n|---|---|\n| Client | Sam |\n\nSee [the docs](https://example.com) now.\n\n\
    ![Flow](assets/flow.png)\n\n![Gone](missing.png) ![Bad](bad.png) ![Ready](ready.png)";

#[test]
fn markdown_draws_every_block_and_emits_links() {
    let mut harness = super::editing::piped(
        json!({"kind": "markdown", "id": "doc", "text": DOCUMENT}),
        &["doc.click"],
    );
    for label in [
        "Title",
        "Part",
        "Small",
        "bullet",
        "numbered",
        "quoted words",
        "flowchart LR",
        "npm test",
        "Name",
        "Client",
    ] {
        harness.get_by_label(label);
    }
    harness.get_by_label("Loading... Flow");
    {
        let host = &mut harness.state_mut().host;
        assert_eq!(
            host.images
                .take_wanted()
                .into_iter()
                .map(|wanted| wanted.key)
                .collect::<Vec<_>>(),
            [
                ImageKey::Path("assets/flow.png".into()),
                ImageKey::Path("missing.png".into()),
                ImageKey::Path("bad.png".into()),
                ImageKey::Path("ready.png".into()),
            ]
        );
        host.images
            .fail(ImageKey::Path("missing.png".into()), Picture::Missing);
        host.images.fail(
            ImageKey::Path("bad.png".into()),
            Picture::Failed("Not a picture".into()),
        );
    }
    let ctx = harness.ctx.clone();
    harness.state_mut().host.images.insert(
        &ctx,
        ImageKey::Path("ready.png".into()),
        egui::ColorImage::new([4, 2], vec![egui::Color32::RED; 8]),
    );
    harness.run_ok();
    harness.get_by_label("Missing: missing.png");
    harness.get_by_label("Not a picture");
    // A small picture is drawn at its own size, never blown up to the
    // text's width.
    let ready = harness.get_by_label("Ready").rect();
    assert_eq!((ready.width(), ready.height()), (4.0, 2.0));
    harness.get_by_label("the docs").click();
    harness.run_ok();
    assert_eq!(
        take(&mut harness),
        [ev(
            "doc",
            "link",
            json!({"type": "link", "modifiers": {"shift": false, "ctrl": false, "alt": false, "meta": false}, "href": "https://example.com"})
        )]
    );
    harness.get_by_label("Client").click();
    harness.run_ok();
    assert_eq!(
        take(&mut harness),
        [ev("doc", "click", pointer("click", None))]
    );
    apply(
        &mut harness,
        vec![value("doc", "value", Payload::text("Replaced"))],
    );
    harness.get_by_label("Replaced");
}
