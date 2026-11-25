use egui::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use panel_spec::slice::{PartStatus, SliceItem, SlicePart};
use serde_json::json;

use super::*;
use crate::tests::{FakeHost, ViewBench, brand_item, item, view_harness};
use crate::views::file::OPEN;

fn size() -> egui::Vec2 {
    egui::vec2(560.0, 620.0)
}

/// A paper whose `source` slot holds `part`.
fn paper(part: SlicePart) -> ModelSlice {
    let mut paper: SliceItem = item("paper", "tides", json!({"title": "Tides"}));
    paper.parts.push(part);
    ModelSlice::Asset {
        item: paper,
        slot: "source".into(),
    }
}

/// A made PDF of 2765 bytes.
fn pdf() -> SlicePart {
    SlicePart {
        size: Some(2765),
        ..SlicePart::made("source", "papers/tides.pdf", "application/pdf")
    }
}

/// A bench showing the PDF over a host that says it has `pages`, and
/// draws them when `drawn`.
fn reading(pages: Option<u64>, drawn: bool) -> ViewBench {
    let mut bench = ViewBench::new(paper(pdf()));
    bench.host = FakeHost::default();
    if let Some(pages) = pages {
        bench
            .host
            .durations
            .insert("paper/tides".into(), pages * PAGE_MS);
    }
    if drawn {
        bench
            .host
            .frames
            .insert("paper/tides".into(), egui::TextureId::Managed(0));
    }
    bench
}

/// Whether the button `name` can be pressed.
fn enabled(harness: &Harness<'static, ViewBench>, name: &str) -> bool {
    let button = harness.get_by_role_and_label(Role::Button, name);
    !button.accesskit_node().is_disabled()
}

#[test]
fn pages_are_counted_from_a_document_s_length() {
    assert_eq!(pages_in(0), 0);
    assert_eq!(pages_in(3 * PAGE_MS), 3);
    assert_eq!(pages_in(PAGE_MS - 1), 0);
    assert_eq!(page_of(0, 14), "Page 1 of 14");
    assert_eq!(counted(1), "1 page");
    assert_eq!(counted(14), "14 pages");
}

#[test]
fn a_document_shows_its_first_page_with_what_it_is_and_how_long() {
    let harness = view_harness(Document, reading(Some(3), true), size());
    // Its slot, as words; then the file and its pages.
    assert!(harness.query_by_label("Source").is_some());
    let facts = "tides.pdf · application/pdf · 2.7 KB · 3 pages";
    assert!(harness.query_by_label(facts).is_some());
    assert!(harness.query_by_label("Page 1 of 3").is_some());
    let page = harness.get_by_label("Page 1 of 3 of tides.pdf");
    assert_eq!(page.accesskit_node().role(), Role::Image);
    // As wide as the room, and shaped as the picture of it is.
    assert!(page.rect().width() > 500.0);
    // The first page is asked for, where a video's frame at 0 is.
    assert_eq!(harness.state().host.frames_at.borrow().last(), Some(&0));
    // On the first page there is none before it.
    assert!(!enabled(&harness, PREVIOUS) && enabled(&harness, NEXT));
}

#[test]
fn the_pager_turns_the_pages_and_stops_at_either_end() {
    let mut harness = view_harness(Document, reading(Some(3), true), size());
    let press = |harness: &mut Harness<'static, ViewBench>, name: &str| {
        harness.get_by_role_and_label(Role::Button, name).click();
        harness.run_ok();
    };
    press(&mut harness, NEXT);
    assert!(harness.query_by_label("Page 2 of 3").is_some());
    assert_eq!(harness.state().state, json!({"page": 1}));
    assert_eq!(
        harness.state().host.frames_at.borrow().last(),
        Some(&PAGE_MS)
    );
    assert!(enabled(&harness, PREVIOUS) && enabled(&harness, NEXT));
    press(&mut harness, NEXT);
    assert!(harness.query_by_label("Page 3 of 3").is_some());
    assert!(!enabled(&harness, NEXT));
    press(&mut harness, PREVIOUS);
    assert!(harness.query_by_label("Page 2 of 3").is_some());
    // A page kept from a longer version of the file is its last now.
    let mut shorter = reading(Some(2), true);
    shorter.state = json!({"page": 9});
    let harness = view_harness(Document, shorter, size());
    assert!(harness.query_by_label("Page 2 of 2").is_some());
}

#[test]
fn a_page_not_drawn_yet_is_paper_that_says_so_and_a_long_one_scrolls() {
    // Not drawn: the pager is there, the page is paper.
    let harness = view_harness(Document, reading(Some(1), false), size());
    assert!(harness.query_by_label("Page 1 of 1").is_some());
    assert!(
        harness
            .query_by_label("tides.pdf · application/pdf · 2.7 KB · 1 page")
            .is_some()
    );
    let paper = harness.get_by_label("Page 1 of 1 of tides.pdf").rect();
    assert!((paper.width() / paper.height() - PAPER).abs() < 0.3);
    // A texture whose size nobody knows is shaped as paper too.
    let mut unsized_ = reading(Some(1), true);
    unsized_
        .host
        .frames
        .insert("paper/tides".into(), egui::TextureId::User(77));
    let harness = view_harness(Document, unsized_, size());
    assert!(harness.query_by_label("Page 1 of 1 of tides.pdf").is_some());
    // Filling its pane, the page has what is left of the room.
    let mut filling = reading(Some(1), true);
    filling.fill = true;
    let harness = view_harness(Document, filling, size());
    assert!(harness.query_by_label("Page 1 of 1").is_some());
}

#[test]
fn until_its_pages_are_counted_it_says_it_is_reading_them() {
    let mut harness = view_harness(Document, reading(None, false), size());
    assert!(harness.query_by_label(READING).is_some());
    assert!(
        harness
            .query_by_label("tides.pdf · application/pdf · 2.7 KB")
            .is_some()
    );
    assert!(
        harness
            .query_by_role_and_label(Role::Button, NEXT)
            .is_none()
    );
    // The file opens in its own app meanwhile.
    harness.get_by_role_and_label(Role::Button, OPEN).click();
    harness.run_ok();
    let asked: Vec<String> = harness
        .state()
        .responses
        .iter()
        .filter_map(|r| r.open_file.clone())
        .collect();
    assert_eq!(asked, ["papers/tides.pdf"]);
}

#[test]
fn a_document_whose_pages_can_t_be_drawn_is_the_plain_file() {
    // A host with no reader says it has no pages; one whose reader
    // failed says its frames did.
    let none = reading(Some(0), false);
    let mut failed = reading(Some(3), false);
    failed.host.frames_failed.insert("paper/tides".into());
    let mut unread = reading(None, false);
    unread.host.frames_failed.insert("paper/tides".into());
    for bench in [none, failed, unread] {
        let harness = view_harness(Document, bench, size());
        assert!(
            harness
                .query_by_label("tides.pdf · application/pdf · 2.7 KB")
                .is_some()
        );
        assert!(
            harness
                .query_by_role_and_label(Role::Button, OPEN)
                .is_some()
        );
        assert!(
            harness
                .query_by_role_and_label(Role::Button, NEXT)
                .is_none()
        );
        assert!(harness.query_by_label(READING).is_none());
    }
}

#[test]
fn it_is_called_what_its_label_says_and_says_when_there_is_nothing_to_read() {
    let labelled = reading(Some(2), true).props(json!({"label": "The paper"}));
    let harness = view_harness(Document, labelled, size());
    assert!(harness.query_by_label("The paper").is_some());
    let sectioned = reading(Some(2), true).props(json!({"label": "The paper", "section": "next"}));
    let mut harness = view_harness(Document, sectioned, size());
    assert!(harness.query_by_label("The paper").is_none());
    // Beside the pager, its Open button.
    harness.get_by_role_and_label(Role::Button, OPEN).click();
    harness.run_ok();
    assert!(
        harness
            .state()
            .responses
            .iter()
            .any(|r| r.open_file.is_some())
    );
    // Not made yet.
    let mut missing = pdf();
    missing.status = PartStatus::Missing;
    let harness = view_harness(Document, ViewBench::new(paper(missing)), size());
    assert!(harness.query_by_label(NOT_MADE).is_some());
    // No file at all, and a slice still on its way.
    let harness = view_harness(Document, ViewBench::new(brand_item("logo")), size());
    assert!(harness.query_by_label_contains("view.document").is_some());
    let harness = view_harness(Document, ViewBench::new(ModelSlice::Pending), size());
    assert!(harness.query_by_label(states::PENDING).is_some());
    assert_eq!(Document.id(), "view.document");
}
