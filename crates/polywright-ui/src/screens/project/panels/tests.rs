use panel_spec::slice::Region;
use panel_spec::{ErrorCode, Where};

use super::*;

#[test]
fn a_task_clicked_in_a_panel_opens_in_the_drawer_and_other_items_are_left() {
    // Live run 11's Build Progress: a task's row clicked did nothing.
    let project = polywright_core::Project {
        root: "/nowhere".into(),
        name: "nowhere".to_owned(),
    };
    let mut parts = crate::tests::fixtures::Parts::default();
    parts.model.tasks.loaded(vec![crate::tests::fixtures::task(
        "t1",
        "Slice: code",
        polywright_core::TaskStatus::Succeeded,
    )]);
    let egui = Context::default();
    let clicked = ["hero/hop".to_owned(), "task/t1".to_owned()];
    open_clicked(&egui, &mut parts.ctx(&project), &clicked);
    assert!(parts.ui_state.drawer_open);
    assert_eq!(parts.ui_state.drawer_tab, crate::views::DrawerTab::Tasks);
    assert_eq!(
        parts.ui_state.chat.task,
        Some(polywright_core::TaskId("t1".to_owned()))
    );
    assert!(
        parts.model.take_alerts().is_empty(),
        "the hero is left quietly"
    );
}

#[test]
fn a_file_asked_to_open_is_one_inside_the_project() {
    let project = polywright_core::Project {
        root: "/work/film".into(),
        name: "film".to_owned(),
    };
    let mut parts = crate::tests::fixtures::Parts::default();
    let asked = [
        "papers/tides.pdf",
        "/etc/passwd",
        "../other/secret.pdf",
        "papers/../../out.pdf",
        "",
        "data.csv",
    ]
    .map(str::to_owned);
    open_files(&mut parts.ctx(&project), &asked);
    assert_eq!(
        parts.requests,
        [
            crate::screens::ShellRequest::OpenFile("/work/film/papers/tides.pdf".into()),
            crate::screens::ShellRequest::OpenFile("/work/film/data.csv".into()),
        ]
    );
}

#[test]
fn stops_go_to_the_worker_by_key() {
    let key = panel_spec::ActionKey::command("command/tests");
    let sent = stop_commands("checks", vec![key.clone()]);
    assert_eq!(
        sent,
        [Command::Panel(PanelCommand::Stop {
            panel: "checks".to_owned(),
            action: key,
        })]
    );
}

#[test]
fn check_again_asks_the_worker_once_for_every_agent_pressed() {
    assert_eq!(recheck_command("audio", Vec::new()), None);
    assert_eq!(
        recheck_command("audio", vec!["sound-designer".to_owned()]),
        Some(Command::Panel(PanelCommand::CheckAgents {
            panel: "audio".to_owned(),
            agents: vec!["sound-designer".to_owned()],
        }))
    );
}

#[test]
fn an_agent_button_asks_with_everything_it_was_given() {
    let request = InvokeRequest {
        agent: "painter".to_owned(),
        prompt: "Bluer".to_owned(),
        template: "{{item.title}} bluer".to_owned(),
        items: vec!["art/a".to_owned()],
        region: Some(Region::Rect {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        }),
        halo: Some(0.2),
        slot: Some("sheet".to_owned()),
        only: true,
        pieces: Some("add".to_owned()),
        copy: vec!["art/b".to_owned()],
        typed: Some("make the sky bluer".to_owned()),
    };
    let asked = ask(request.clone());
    assert_eq!(asked.agent, "painter");
    assert_eq!(asked.prompt, "Bluer");
    assert_eq!(asked.template, "{{item.title}} bluer");
    assert_eq!(asked.items, ["art/a"]);
    assert!(asked.region.is_some());
    assert_eq!(asked.halo, Some(0.2));
    assert_eq!(asked.slot.as_deref(), Some("sheet"));
    assert!(asked.only);
    assert_eq!(asked.pieces, PiecesAsk::Add);
    assert_eq!(asked.copy, ["art/b"]);
    assert_eq!(asked.typed.as_deref(), Some("make the sky bluer"));
    // Named by none, or by a word the check refuses, it remakes.
    for pieces in [None, Some("more".to_owned())] {
        let asked = ask(InvokeRequest {
            pieces,
            ..request.clone()
        });
        assert_eq!(asked.pieces, PiecesAsk::Remake);
    }
}

#[test]
fn panels_take_the_shell_s_palette_in_either_appearance() {
    use crate::theme::palette::palette_of;
    use eframe::egui::Theme as Appearance;
    let dark = crate::theme::panel::panel_theme_for(&eframe::egui::Visuals::dark());
    assert_eq!(dark.accent, palette_of(Appearance::Dark).accent);
    assert_eq!(dark.series[0], crate::theme::series::DARK_SERIES[0]);
    let light = crate::theme::panel::panel_theme_for(&eframe::egui::Visuals::light());
    assert_eq!(light.raised, palette_of(Appearance::Light).raised);
    assert_eq!(light.series[0], crate::theme::series::LIGHT_SERIES[0]);
    // Bold in a panel's documents is the shell's own weight.
    let bold = crate::theme::family(crate::theme::Weight::SemiBold);
    assert_eq!(dark.strong, Some(bold));
}

#[test]
fn small_pictures_stay_crisp_and_large_ones_smooth() {
    use eframe::egui::TextureFilter;
    let sprite = host::picture_options(32, 32, false);
    assert_eq!(sprite.magnification, TextureFilter::Nearest);
    assert_eq!(sprite.minification, TextureFilter::Linear);
    let photo = host::picture_options(480, 300, false);
    assert_eq!(photo.magnification, TextureFilter::Linear);
    // What its part's spec calls pixel art is, whatever its size.
    let reference = host::picture_options(480, 300, true);
    assert_eq!(reference.magnification, TextureFilter::Nearest);
}

#[test]
fn a_problem_details_its_suggestions_place_and_code() {
    let error = PanelError::new(ErrorCode::UnknownPack, "no ctl.x")
        .suggest(["ctl.select"])
        .at(Where::new().panel("p").component("main"));
    let said = details(&error).unwrap();
    assert!(said.starts_with("Try: ctl.select\nAt "), "{said}");
    assert!(said.ends_with("Code: UnknownPack"), "{said}");
    let bare = PanelError::new(ErrorCode::ParseError, "bad");
    assert_eq!(details(&bare).unwrap(), "Code: ParseError");
}

#[test]
fn a_panel_s_well_is_sunken_against_its_card_in_either_appearance() {
    for visuals in [
        eframe::egui::Visuals::dark(),
        eframe::egui::Visuals::light(),
    ] {
        let theme = crate::theme::panel::panel_theme_for(&visuals);
        assert_ne!(theme.inset, theme.raised);
    }
}

#[test]
fn a_page_with_no_file_drawn_asks_nothing_of_a_view() {
    assert_eq!(PanelViews::default().file_least(), 0.0);
}
