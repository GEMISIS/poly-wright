//! The measured check on its own.

use super::*;

/// A cut of `component` on the panel `panel`, with `part`.
fn cut(panel: &str, component: &str, part: Option<&str>) -> Cut {
    Cut {
        panel: panel.to_owned(),
        component: component.to_owned(),
        title: "Fields".to_owned(),
        part: part.map(str::to_owned),
        by: 0.0,
    }
}

/// Draw one frame with `ctx`, running `draw`.
fn frame(ctx: &Context, draw: impl FnMut(&mut Ui)) {
    let mut drawn = ctx.run_ui(egui::RawInput::default(), draw);
    drawn.textures_delta.clear();
}

#[test]
fn a_cut_says_what_and_by_how_much() {
    let mut fields = cut("p", "fields", None);
    fields.by = 119.6;
    assert_eq!(
        fields.words(),
        "Fields (`fields`) is cut off: 120 points of it don't show."
    );
    let mut edge = cut("p", "fields", Some("The right side"));
    edge.by = 40.0;
    assert_eq!(
        edge.words(),
        "The right side in Fields (`fields`) is cut off: 40 points of it don't show."
    );
}

#[test]
fn only_what_the_last_frame_drew_reports_and_within_slack_is_whole() {
    let ctx = Context::default();
    frame(&ctx, |ui| {
        begin(ui, "old");
        report(ui, &|| cut("old", "a", None), 300.0, 100.0);
    });
    frame(&ctx, |ui| {
        begin(ui, "new");
        report(
            ui,
            &|| panic!("nothing is cut, so nothing is made"),
            100.5,
            100.0,
        );
        report(ui, &|| cut("new", "c", None), 150.0, 100.0);
        // A panel that didn't begin this frame keeps nothing, whether it
        // began an earlier one or never did.
        report(ui, &|| cut("old", "d", None), 150.0, 100.0);
        report(ui, &|| cut("never", "e", None), 150.0, 100.0);
    });
    let cuts = cut_off(&ctx);
    assert_eq!(cuts.len(), 1, "{cuts:?}");
    assert_eq!((cuts[0].component.as_str(), cuts[0].by), ("c", 50.0));
    // A frame that draws no panel: none of them is drawn, none reports.
    frame(&ctx, |_| {});
    assert_eq!(cut_off(&ctx), Vec::new());
}

#[test]
fn a_frame_that_moved_a_measure_has_not_settled() {
    let ctx = Context::default();
    assert!(settled(&ctx));
    frame(&ctx, |ui| moved(ui));
    assert!(!settled(&ctx));
    frame(&ctx, |_| {});
    assert!(settled(&ctx));
}

#[test]
fn a_part_that_cannot_say_its_panel_reports_to_the_one_drawing() {
    let ctx = Context::default();
    // Outside any panel, nothing is kept.
    frame(&ctx, |ui| report_current(ui, "a".to_owned(), 5.0));
    assert_eq!(cut_off(&ctx), Vec::new());
    frame(&ctx, |ui| {
        begin(ui, "board");
        // A panel with no view drawing has no component to name.
        report_current(ui, "nothing".to_owned(), 5.0);
        enter(ui, "form", "Sign-up");
        report_current(ui, "The title of node `a`".to_owned(), 7.0);
        leave(ui);
        report_current(ui, "after".to_owned(), 5.0);
        enter(ui, "form", "Sign-up");
        end(ui);
        report_current(ui, "after the panel".to_owned(), 5.0);
    });
    let cuts = cut_off(&ctx);
    assert_eq!(cuts.len(), 1, "{cuts:?}");
    assert_eq!(
        (cuts[0].panel.as_str(), cuts[0].component.as_str()),
        ("board", "form")
    );
    assert_eq!(cuts[0].title, "Sign-up");
    assert_eq!(cuts[0].by, 7.0);
}
