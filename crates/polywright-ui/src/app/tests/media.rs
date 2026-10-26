//! Models & media: Find a model for… opens a capability request for the
//! content the user names; PolyWright keeps no routing table to edit.

use eframe::egui::accesskit::Role;
use egui_kittest::kittest::NodeT;
use polywright_core::capability::{ContentNeed, Direction};
use polywright_core::manifest::ProjectManifest;
use polywright_core::{Command, Event, Subject};
use polywright_testkit::tracing_guard;

use super::{Rig, startup_commands, summary};
use crate::screens::settings::SettingsSection;
use crate::tests::fixtures::ready_report;
use crate::views::settings_view::media::{ASKED, INTRO, NOT_A_TYPE};

/// A project window with Settings open at Models & media.
fn opened() -> Rig {
    let mut rig = Rig::new();
    assert_eq!(rig.commands(), startup_commands(false));
    rig.answer_startup(ready_report(), Vec::new());
    rig.emit(Event::ProjectConfig(Some(ProjectManifest::named("game"))));
    rig.emit(Event::SummaryLoaded(Ok(summary(Vec::new(), false))));
    rig.harness.run();
    if rig.has_label(crate::screens::project::drawer::CLOSE) {
        rig.click(crate::screens::project::drawer::CLOSE);
    }
    rig.commands();
    rig.harness
        .state_mut()
        .open_settings(Some(SettingsSection::Media));
    rig.harness.run();
    rig
}

impl Rig {
    /// Whether the control `name` is turned off.
    fn off(&self, name: &str) -> bool {
        self.control(name).accesskit_node().is_disabled()
    }
}

#[test]
fn find_a_model_asks_for_the_content_and_what_it_is_for() {
    let _trace = tracing_guard();
    let mut rig = opened();
    // Opening the section reads nothing: there is no table.
    assert_eq!(rig.commands(), Vec::<Command>::new());
    assert!(rig.has_label(INTRO));
    assert!(rig.off("Find a model"));
    rig.type_into(Role::TextInput, "Content type", "audio");
    assert!(rig.has_label(NOT_A_TYPE));
    assert!(rig.off("Find a model"));
    rig.type_into(Role::TextInput, "Content type", "/*");
    assert!(!rig.has_label(NOT_A_TYPE));
    rig.type_into(Role::TextInput, "What it is for", "Sound effects");
    rig.click("Find a model");
    assert_eq!(
        rig.commands(),
        [Command::FindModel(ContentNeed {
            mime: "audio/*".to_string(),
            direction: Direction::Write,
            why: "Sound effects".to_string(),
            purpose: Some("sound_effect".to_string()),
        })]
    );
    assert!(rig.has_label(ASKED));
}

#[test]
fn a_reader_with_no_purpose_or_an_unknown_one_is_asked_for_as_written() {
    let _trace = tracing_guard();
    let mut rig = opened();
    rig.type_into(Role::TextInput, "Content type", " model/obj ");
    rig.click("Reads");
    rig.click("Find a model");
    rig.type_into(Role::TextInput, "What it is for", "Zyx Things");
    rig.click("Find a model");
    let need = |purpose: Option<&str>, why: &str| {
        Command::FindModel(ContentNeed {
            mime: "model/obj".to_string(),
            direction: Direction::Read,
            why: why.to_string(),
            purpose: purpose.map(str::to_string),
        })
    };
    assert_eq!(
        rig.commands(),
        [need(None, ""), need(Some("zyx_things"), "Zyx Things")]
    );
}

#[test]
fn a_refusal_shows_above_the_form_and_trying_again_clears_it() {
    let _trace = tracing_guard();
    let mut rig = opened();
    rig.emit(Event::Refused {
        subject: Subject::Settings,
        message: "Could not read which models the task runner can use.".to_string(),
    });
    rig.harness.run();
    assert!(rig.has_label("Could not read which models the task runner can use."));
    rig.type_into(Role::TextInput, "Content type", "image/png");
    rig.click("Find a model");
    rig.harness.run();
    assert!(!rig.has_label("Could not read which models the task runner can use."));
}
