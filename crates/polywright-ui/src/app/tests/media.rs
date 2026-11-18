//! Models & media: Find a model for… opens a capability request for the
//! content the user names; PolyWright keeps no routing table to edit.

use eframe::egui::accesskit::Role;
use egui_kittest::kittest::NodeT;
use polywright_core::capability::{ContentNeed, Direction};
use polywright_core::clock::Timestamp;
use polywright_core::manifest::ProjectManifest;
use polywright_core::{Command, Event, Subject};
use polywright_testkit::tracing_guard;

use super::{Rig, startup_commands, summary};
use crate::screens::settings::SettingsSection;
use crate::tests::fixtures::ready_report;
use crate::views::settings_view::media::{ASKED, INTRO, NOT_A_TYPE, limits};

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
    // Opening it reads the media models' limits, once: a read, no run.
    assert_eq!(rig.commands(), [Command::LoadMediaLimits]);
    rig.harness.run();
    assert_eq!(rig.commands(), Vec::<Command>::new());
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
    // Opening the section reads nothing more: there is no table.
    assert_eq!(rig.commands(), Vec::<Command>::new());
    assert!(rig.has_label(limits::LOADING));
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

/// The limits Models & media is told: Lyria's from its documentation,
/// Veo's unknown, and Stable Audio's the user corrected.
fn told(rig: &mut Rig, web_research: bool) {
    use polywright_core::capability::limits::{LimitSource, MediaLimit};
    let row = |model: &str, seconds: Option<f64>, source: LimitSource| MediaLimit {
        model: model.to_string(),
        seconds,
        source,
        least: None,
        landed: Vec::new(),
        learned: false,
    };
    rig.emit(Event::MediaLimits {
        limits: vec![
            row(
                "lyria-3-clip-preview",
                Some(30.0),
                LimitSource::Documented {
                    source_url: "https://ai.google.dev/lyria".to_string(),
                },
            ),
            row(
                "stable-audio-2",
                Some(47.0),
                LimitSource::Corrected { source_url: None },
            ),
            row("veo-3.1-lite", None, LimitSource::Unknown),
        ],
        web_research,
    });
    rig.harness.run();
}

#[test]
fn each_media_model_shows_its_limit_and_where_it_comes_from() {
    let _trace = tracing_guard();
    let mut rig = opened();
    told(&mut rig, false);
    assert!(rig.has_label(limits::LIMITS_INTRO));
    assert!(rig.has_label("Up to 30 s"));
    assert!(rig.has_label(&format!("· {}", limits::FROM_DOCS)));
    assert!(rig.has_label(&format!("· {}", limits::CORRECTED)));
    assert!(rig.has_label(limits::NO_RESEARCH));
    // Only the documented one has a source to open.
    assert!(rig.has_label(limits::SOURCE));
    rig.control(limits::SOURCE).click_accesskit();
    rig.harness.step();
    let opened: Vec<String> = rig
        .harness
        .output()
        .platform_output
        .commands
        .iter()
        .filter_map(|command| match command {
            eframe::egui::OutputCommand::OpenUrl(open) => Some(open.url.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(opened, ["https://ai.google.dev/lyria"]);
    told(&mut rig, true);
    assert!(rig.has_label(limits::NOT_YET));
    rig.emit(Event::MediaLimits {
        limits: Vec::new(),
        web_research: true,
    });
    rig.harness.run();
    assert!(rig.has_label(limits::NONE));
}

#[test]
fn the_limits_are_read_again_each_time_the_section_opens() {
    let _trace = tracing_guard();
    let mut rig = opened();
    told(&mut rig, true);
    // Another section, then back: read again.
    rig.harness
        .state_mut()
        .open_settings(Some(SettingsSection::General));
    rig.harness.run();
    rig.harness
        .state_mut()
        .open_settings(Some(SettingsSection::Media));
    rig.harness.run();
    assert_eq!(rig.commands(), [Command::LoadMediaLimits]);
    // Closed, then opened again: read again.
    rig.click(crate::screens::settings::CLOSE);
    rig.harness.run();
    rig.harness
        .state_mut()
        .open_settings(Some(SettingsSection::Media));
    rig.harness.run();
    assert_eq!(rig.commands(), [Command::LoadMediaLimits]);
}

#[test]
fn a_correction_is_sent_once_it_is_a_length() {
    let _trace = tracing_guard();
    let mut rig = opened();
    told(&mut rig, true);
    let field = limits::field_name("lyria-3-clip-preview");
    let save = limits::save_name("lyria-3-clip-preview");
    rig.type_into(Role::TextInput, &field, "zero");
    assert!(rig.off(&save));
    let mut rig = opened();
    told(&mut rig, true);
    rig.type_into(Role::TextInput, &field, "45");
    assert!(!rig.off(&save));
    rig.reveal_and_click(&save);
    assert_eq!(
        rig.commands(),
        [Command::CorrectMediaLimit {
            model: "lyria-3-clip-preview".to_string(),
            seconds: 45.0,
        }]
    );
    // Return in the field sends it as well.
    rig.type_into(Role::TextInput, &field, "12");
    rig.harness.key_press(eframe::egui::Key::Enter);
    rig.harness.step();
    assert_eq!(
        rig.commands(),
        [Command::CorrectMediaLimit {
            model: "lyria-3-clip-preview".to_string(),
            seconds: 12.0,
        }]
    );
}

#[test]
fn what_takes_showed_is_said_on_both_sides_and_only_then_can_be_forgotten() {
    use polywright_core::capability::limits::{Landed, LimitSource, MediaLimit};
    let _trace = tracing_guard();
    let mut rig = opened();
    let seen = MediaLimit {
        model: "tune-pro".to_string(),
        seconds: Some(70.0),
        source: LimitSource::Seen,
        least: Some(55.0),
        landed: vec![Landed {
            asked: 45.0,
            made: 48.17,
            at: Timestamp::now(),
        }],
        learned: true,
    };
    let documented = MediaLimit {
        model: "tune-clip".to_string(),
        seconds: Some(30.0),
        source: LimitSource::Documented {
            source_url: "https://example.com/tune".to_string(),
        },
        least: None,
        landed: Vec::new(),
        learned: false,
    };
    rig.emit(Event::MediaLimits {
        limits: vec![seen, documented],
        web_research: true,
    });
    rig.harness.run();
    assert!(rig.has_label("Up to 70 s"));
    assert!(rig.has_label("At least 55 s"));
    assert!(rig.has_label(&format!("· {}", limits::SEEN_LONG)));
    // What it made as asked shows beside what it missed.
    assert!(rig.has_label("Made 48.2 s when asked for 45 s"));
    assert!(rig.has_label(&format!("· {}", limits::SEEN_MADE)));
    // Only the row something was learned on can forget it.
    let forget = limits::forget_name("tune-pro");
    assert!(rig.has_label(&forget));
    assert!(!rig.has_label(&limits::forget_name("tune-clip")));
    // Scrolled to, then hovered: it says what it does.
    rig.control(&forget).scroll_to_me();
    rig.harness.run();
    rig.control(&forget).hover();
    rig.harness.run();
    assert!(rig.has_label(limits::FORGET_HINT));
    rig.reveal_and_click(&forget);
    assert_eq!(
        rig.commands(),
        [Command::ForgetSeenLimit {
            model: "tune-pro".to_string(),
        }]
    );
}
