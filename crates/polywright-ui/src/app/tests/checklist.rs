//! The setup checklist: in full in Settings > Setup, and compact on its own.

use eframe::egui::{self, OutputCommand};
use egui_kittest::kittest::{NodeT, Queryable};
use polywright_core::setup::{BackendStatus, ProviderPreference, SetupReport};
use polywright_core::{Command, Event, Subject};
use polywright_testkit::tracing_guard;

use super::Rig;
use super::banners::set_up_but_missing;
use super::settings::settings_with;
use crate::model::setup::ProviderPending;
use crate::model::setup::SetupState;
use crate::screens::settings::SettingsSection;
use crate::tests::fixtures::{missing_report, openrouter_left_out, ready_report};
use crate::views::setup_checklist::{
    ALL_SET, CHECKING, FULL_FROM, GIT_CONFIRM, Item, RUNNER_URL, RowState, SPECIALISTS_ACTION,
    Variant, rows, show, summary,
};
use crate::views::{Confirm, Out, UiState};

/// Setup that has `report`.
fn loaded(report: SetupReport) -> SetupState {
    SetupState {
        report: Some(report),
        ..SetupState::default()
    }
}

/// The URL the last frame asked to open, if any.
fn opened(rig: &Rig) -> Option<String> {
    rig.harness
        .output()
        .platform_output
        .commands
        .iter()
        .find_map(|command| match command {
            OutputCommand::OpenUrl(open) => Some(open.url.clone()),
            _ => None,
        })
}

#[test]
fn the_full_checklist_leads_with_one_primary_action_and_keeps_details_folded() {
    let _trace = tracing_guard();
    let mut rig = settings_with(set_up_but_missing(), SettingsSection::Setup);
    assert!(
        rig.has_label("1 of 3 ready — connect a model to start talking with the Project Agent.")
    );
    assert!(rig.has_label_containing("The Project Agent needs a model to talk with you."));
    assert!(rig.has_label("Saved with the project"));
    assert!(!rig.has_label_containing("Leviath"), "only in Details");
    rig.click("Details");
    rig.harness.run();
    assert!(rig.has_label_containing("OpenRouter: Not connected."));

    rig.control("Learn how").click_accesskit();
    rig.harness.step();
    assert_eq!(opened(&rig).as_deref(), Some(RUNNER_URL));
    rig.reveal_and_click("Check again");
    assert_eq!(rig.commands(), [Command::CheckSetup]);

    rig.reveal_and_click("Connect");
    rig.harness.run();
    assert_eq!(rig.app().settings_section(), Some(SettingsSection::Model));
}

/// Settings' "Make it a repository" button, or with `popover` the one
/// that confirms it, the one beside its words.
fn make_it_a_repository(rig: &Rig, popover: bool) -> egui_kittest::Node<'_> {
    beside_words(rig, "Make it a repository", GIT_CONFIRM, popover)
}

/// The button `label`, or with `popover` the one that confirms it. The
/// popover keeps inside Settings' sheet, so it opens below the row's button
/// or above it: its button is the one beside the confirmation's `words`,
/// and the row's is the other.
fn beside_words<'a>(
    rig: &'a Rig,
    label: &'a str,
    words: &'a str,
    popover: bool,
) -> egui_kittest::Node<'a> {
    let mut buttons: Vec<_> = rig
        .harness
        .query_all_by_label(label)
        .filter(|node| node.accesskit_node().role() == egui::accesskit::Role::Button)
        .collect();
    buttons.sort_by(|a, b| a.rect().top().total_cmp(&b.rect().top()));
    let Some(words) = rig.harness.query_all_by_label_contains(words).next() else {
        return buttons.remove(0);
    };
    let words = words.rect().center().y;
    buttons.sort_by(|a, b| {
        let (a, b) = (a.rect().center().y - words, b.rect().center().y - words);
        a.abs().total_cmp(&b.abs())
    });
    if popover {
        buttons.remove(0)
    } else {
        buttons.pop().expect("the row's button")
    }
}

#[test]
fn making_the_folder_a_repository_is_confirmed_first() {
    let _trace = tracing_guard();
    let mut rig = settings_with(set_up_but_missing(), SettingsSection::Setup);
    make_it_a_repository(&rig, false).click_accesskit();
    rig.harness.run();
    assert_eq!(
        rig.label_count(GIT_CONFIRM),
        1,
        "asked once, where it was asked"
    );
    assert!(rig.commands().is_empty(), "not before the confirmation");
    rig.reveal_and_click("Cancel");
    rig.harness.run();
    assert!(!rig.has_label(GIT_CONFIRM));
    assert_eq!(rig.project_screen().ui_state.confirm, None);

    make_it_a_repository(&rig, false).click_accesskit();
    rig.harness.run();
    make_it_a_repository(&rig, true).click();
    rig.harness.step();
    rig.harness.step();
    assert_eq!(rig.commands(), [Command::InitGit]);
    rig.harness.run();
    assert!(rig.has_label("Making it a repository…"));
    rig.emit(Event::Refused {
        subject: Subject::Settings,
        message: "git is not installed.".to_string(),
    });
    rig.harness.run();
    assert!(rig.has_label("git is not installed."));
}

#[test]
fn a_project_without_its_configuration_can_be_set_up_from_the_checklist() {
    let _trace = tracing_guard();
    let mut rig = settings_with(
        SetupReport {
            project_state: false,
            ..ready_report()
        },
        SettingsSection::Setup,
    );
    assert!(rig.has_label("Not set up"));
    rig.reveal_and_click("Set up project");
    assert_eq!(rig.commands(), [Command::InitProjectState]);
    rig.harness.run();
    assert!(rig.has_label("Setting up…"));
    let ready = settings_with(ready_report(), SettingsSection::Setup);
    assert!(ready.has_label(ALL_SET));
}

#[test]
fn rows_still_being_checked_show_a_skeleton_not_unknown() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.commands();
    rig.harness
        .state_mut()
        .open_settings(Some(SettingsSection::Setup));
    rig.harness.run();
    assert!(rig.has_label(CHECKING));
    rig.emit(Event::Setup(SetupReport {
        backend: BackendStatus::Unknown,
        ..ready_report()
    }));
    rig.harness.run();
    assert!(rig.has_label("3 of 4 ready — checking the rest…"));
    assert!(!rig.has_label_containing("Unknown"));
}

#[test]
fn the_summary_counts_what_is_ready_and_names_the_next_step() {
    let mut working = loaded(ready_report());
    working.initializing_git = true;
    assert_eq!(summary(&rows(&working)), "3 of 4 ready — finishing setup…");
    let needs = loaded(SetupReport {
        backend: BackendStatus::NeedsAttention {
            problem: "Old.".to_string(),
            remedy: "Restart.".to_string(),
        },
        ..ready_report()
    });
    assert_eq!(
        summary(&rows(&needs)),
        "3 of 4 ready — set up the task runner so specialists can make changes."
    );
    let missing = rows(&loaded(SetupReport {
        connected: true,
        providers: ready_report().providers,
        ..missing_report()
    }));
    assert_eq!(
        summary(&missing),
        "1 of 3 ready — set up the task runner so specialists can make changes."
    );
    let git = rows(&loaded(SetupReport {
        git_repo: false,
        show_version_control: true,
        git_note: Some("Inside the repository at /code.".to_string()),
        ..ready_report()
    }));
    assert_eq!(git[2].details, "Inside the repository at /code.");
    assert_eq!(git[2].state, RowState::Optional, "never required");
    assert_eq!(summary(&git), ALL_SET);
    // A film edit with no repository: its work is not code, so version
    // control is not on its list at all.
    let film = rows(&loaded(SetupReport {
        git_repo: false,
        show_version_control: false,
        ..ready_report()
    }));
    let items: Vec<Item> = film.iter().map(|row| row.item).collect();
    assert_eq!(items, [Item::Model, Item::TaskRunner, Item::ProjectConfig]);
    assert_eq!(summary(&film), ALL_SET);
    // A folder that already is a repository shows it whatever its work.
    let kept = rows(&loaded(SetupReport {
        git_repo: true,
        show_version_control: false,
        ..ready_report()
    }));
    assert_eq!(kept[2].item, Item::VersionControl);
    assert_eq!(kept[2].state, RowState::Ready);
    assert_eq!(
        Item::VersionControl.step(),
        "set up version control, if you want it."
    );
    let config = rows(&loaded(SetupReport {
        project_state: false,
        ..ready_report()
    }));
    assert!(summary(&config).ends_with("travel with it."));
    assert_eq!(
        Item::ALL.map(Item::action),
        [
            "Connect",
            "Learn how",
            "Make it a repository",
            "Set up project"
        ]
    );
    assert_eq!(Variant::fitting(FULL_FROM), Variant::Full);
    assert_eq!(Variant::fitting(FULL_FROM - 1.0), Variant::Compact);
}

/// What the compact checklist's harness holds: the setup, the window's
/// state, and the commands sent.
type Compact = (SetupState, UiState, Vec<Command>);

/// A harness drawing the compact checklist of `setup`.
fn compact(setup: SetupState) -> egui_kittest::Harness<'static, Compact> {
    crate::tests::themed(
        |ui, (setup, ui_state, outbox): &mut Compact| {
            let mut out = Out { outbox };
            show(ui, Variant::Compact, setup, ui_state, &mut out);
        },
        (setup, UiState::default(), Vec::new()),
    )
}

#[test]
fn the_compact_checklist_links_each_missing_item_to_its_action() {
    let _trace = tracing_guard();
    let mut harness = compact(loaded(missing_report()));
    harness.run();
    assert!(
        harness
            .query_by_label(
                "0 of 3 ready — connect a model to start talking with the Project Agent."
            )
            .is_some()
    );
    harness.get_by_label("Connect").click();
    harness.run();
    assert_eq!(
        harness.state().1.open_settings,
        Some(SettingsSection::Model)
    );
    harness.get_by_label("Set up project").click();
    harness.run();
    assert_eq!(harness.state().2, [Command::InitProjectState]);
    harness.get_by_label("Learn how").click();
    harness.run();
    harness.get_by_label("Make it a repository").click();
    harness.run();
    assert_eq!(harness.state().1.confirm, Some(Confirm::InitGit));
    assert!(harness.query_by_label(GIT_CONFIRM).is_some());

    let mut busy = loaded(missing_report());
    busy.wait_on("openrouter", ProviderPending::SavingKey);
    let mut harness = compact(busy);
    harness.run();
    assert!(
        harness
            .query_by_label("Model connection: Connecting…")
            .is_some()
    );
    let mut checking = compact(SetupState::default());
    checking.run();
    assert!(checking.query_by_label(CHECKING).is_some());
    assert_eq!(rows(&SetupState::default())[0].state, RowState::Loading);
}

/// A ready project whose Leviath prefers Anthropic and leaves OpenRouter
/// out.
fn left_out_report() -> SetupReport {
    SetupReport {
        specialists: vec![openrouter_left_out()],
        ..ready_report()
    }
}

/// What letting specialists use OpenRouter asks first.
const CONFIRM_WORDS: &str = "This adds OpenRouter to the end";

/// The action that lets specialists use OpenRouter.
const LET_USE: &str = "Let specialists use OpenRouter";

/// Settings' "Let specialists use OpenRouter" button, or with `popover`
/// the one that confirms it.
fn let_specialists_use(rig: &Rig, popover: bool) -> egui_kittest::Node<'_> {
    let label = match popover {
        true => LET_USE,
        false => SPECIALISTS_ACTION,
    };
    beside_words(rig, label, CONFIRM_WORDS, popover)
}

#[test]
fn specialists_are_let_use_a_provider_only_once_the_user_confirms() {
    let _trace = tracing_guard();
    let mut rig = settings_with(left_out_report(), SettingsSection::Setup);
    assert!(rig.has_label("4 of 5 ready — let specialists use OpenRouter."));
    assert!(rig.has_label(&Item::Specialists("openrouter").why()));
    assert!(rig.has_label("Not allowed yet"));
    rig.click("Details");
    rig.harness.run();
    assert!(rig.has_label_containing("that serves it: Anthropic. OpenRouter goes at the end"));

    let_specialists_use(&rig, false).click_accesskit();
    rig.harness.run();
    assert!(rig.has_label_containing(CONFIRM_WORDS));
    assert!(rig.commands().is_empty(), "not before the confirmation");
    rig.reveal_and_click("Cancel");
    rig.harness.run();
    assert!(!rig.has_label_containing(CONFIRM_WORDS));
    assert_eq!(rig.project_screen().ui_state.confirm, None);

    let_specialists_use(&rig, false).click_accesskit();
    rig.harness.run();
    let_specialists_use(&rig, true).click();
    rig.harness.step();
    rig.harness.step();
    assert_eq!(
        rig.commands(),
        [Command::LetSpecialistsUse("openrouter".to_string())]
    );
    rig.harness.run();
    assert!(rig.has_label("Adding…"));
    rig.emit(Event::Refused {
        subject: Subject::Provider("openrouter".to_string()),
        message: "Leviath didn’t take the change.".to_string(),
    });
    rig.harness.run();
    assert!(rig.has_label("Leviath didn’t take the change."));
    assert!(rig.has_label("Not allowed yet"));
}

#[test]
fn a_sign_in_while_a_model_is_connected_leaves_the_row_ready() {
    let mut setup = loaded(ready_report());
    setup.wait_on("codex", ProviderPending::SigningIn);
    let row = &rows(&setup)[0];
    assert_eq!(row.state, RowState::Ready);
    assert_eq!(row.value, "OpenRouter");
}

#[test]
fn details_never_list_shown_providers_as_missing_under_a_hidden_connection() {
    let hidden = SetupReport {
        connected: true,
        ..missing_report()
    };
    let row = &rows(&loaded(hidden))[0];
    assert_eq!(row.value, "Connected");
    assert_eq!(
        row.details,
        "Connected. You can add OpenRouter or ChatGPT (OpenAI) in Settings."
    );
    let locked = SetupReport {
        providers: vec![crate::tests::fixtures::openrouter_row(
            polywright_core::setup::ProviderCredential::StoreUnavailable {
                detail: "Unlock your keychain.".to_string(),
            },
        )],
        ..missing_report()
    };
    assert_eq!(
        rows(&loaded(locked))[0].details,
        "OpenRouter: Unlock your keychain.",
        "never a doubled full stop"
    );
}

#[test]
fn the_specialists_row_shows_only_while_a_shown_provider_is_left_out() {
    let _trace = tracing_guard();
    let hidden = SetupReport {
        specialists: vec![polywright_core::setup::SpecialistStanding {
            provider: "meta".to_string(),
            ..openrouter_left_out()
        }],
        ..ready_report()
    };
    for preference in [
        ProviderPreference::Unknown,
        ProviderPreference::NotSetUp,
        ProviderPreference::Preferred { made_default: true },
    ] {
        let mut standing = openrouter_left_out();
        standing.standing = preference;
        let setup = loaded(SetupReport {
            specialists: vec![standing],
            ..ready_report()
        });
        assert_eq!(rows(&setup).len(), 4);
        assert_eq!(summary(&rows(&setup)), ALL_SET);
    }
    assert_eq!(
        rows(&loaded(hidden)).len(),
        4,
        "a hidden provider gets no row"
    );
    let mut rig = settings_with(left_out_report(), SettingsSection::Setup);
    rig.emit(Event::Setup(ready_report()));
    rig.harness.run();
    assert!(rig.has_label(ALL_SET));
    assert!(!rig.has_label(&Item::Specialists("openrouter").title()));
}

#[test]
fn the_compact_checklist_asks_before_letting_specialists_use_a_provider() {
    let _trace = tracing_guard();
    let mut harness = compact(loaded(left_out_report()));
    harness.run();
    assert!(
        harness
            .query_by_label("Specialists on OpenRouter: Not allowed yet")
            .is_some()
    );
    harness.get_by_label(SPECIALISTS_ACTION).click();
    harness.run();
    assert_eq!(
        harness.state().1.confirm,
        Some(Confirm::Prefer("openrouter".to_string()))
    );
    assert!(harness.query_by_label_contains(CONFIRM_WORDS).is_some());
    assert!(harness.state().2.is_empty());
}
