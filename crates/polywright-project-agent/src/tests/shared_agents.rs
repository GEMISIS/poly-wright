//! Agents saved for every project, across two projects on one machine:
//! a block with its instructions saved as a preset, an agent with its own
//! blueprint saved as a copy installed in Leviath under a shared name, each
//! listed in the other project and hooked up to its kinds from the agent's
//! page, with what it lacks said when it can't be; a name something else
//! holds asked about first; and removing what the user saved.

use std::sync::Arc;

use polywright_agents::agent_maker::{EXAMPLE, EXAMPLE_PREFIX};
use polywright_backend::BackendError;
use polywright_context::testing::Seed;
use polywright_core::agent_page::{AgentPage, AgentPageCommand, AgentPageEvent, Fit, Share};
use polywright_core::blueprints;
use polywright_core::hookup::{Hookup, InputValue};
use polywright_core::kind::KindDef;
use polywright_core::saved_agents::{NameTaken, Origin, SavedAgent};
use polywright_core::settings::{SettingsStore, UserSettings};
use polywright_core::store::StateStore;
use polywright_core::{Command, Event};

use super::kinds::with_story;
use super::support::*;
use crate::leviath_agents::save::{NO_SAVING, NOT_SAVED};

/// The prefix project A's own blueprints are installed under.
const PREFIX: &str = "polywright-demo-abc123-";

/// The frame artist: the picture block with `instructions`, drawing a
/// shot's frame from its cast's sheets.
fn artist(instructions: &str) -> Hookup {
    let text = format!(
        r#"
schema = 2
id = "frame-artist"
name = "Frame artist"
description = "Draws a shot's frame."
blueprint = "polywright-make-image"
for = "shot"

[inputs]
references = "shot.characters.sheet"

[with]
instructions = "{instructions}"

[outputs]
image = "shot.frame"
"#
    );
    toml::from_str(&text).unwrap()
}

/// The frame checker: an agent with a blueprint of its own, the maker's
/// example, installed under [`PREFIX`].
fn checker() -> Hookup {
    let text = format!(
        r#"
schema = 2
id = "frame-checker"
name = "Frame checker"
description = "Draws a shot's frame and checks it."
blueprint = "{PREFIX}frame-checker"
for = "shot"

[inputs]
references = "shot.characters.sheet"

[with]
rules = "No text in the frame."

[outputs]
image = "shot.frame"
"#
    );
    toml::from_str(&text).unwrap()
}

/// The checker's own blueprint, handing work to the blocks.
fn checker_manifest() -> String {
    EXAMPLE.replace(EXAMPLE_PREFIX, PREFIX)
}

/// A note: a kind with no picture.
fn note() -> KindDef {
    let text = r#"
id = "note"
name = "Note"
fields = { type = "object", properties = { text = { type = "string" } } }
"#;
    toml::from_str(text).unwrap()
}

/// A project on the story's kinds and items.
fn project() -> Rig {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    rig
}

/// A second project on the same machine as `a`: the same settings and the
/// same Leviath, on the story's kinds and a note.
fn beside(a: &Rig) -> Rig {
    let mut b = project();
    b.settings = Arc::clone(&a.settings);
    b.backend = Arc::clone(&a.backend);
    b.store.inner.save_kind(&note()).unwrap();
    b
}

/// What the worker told agents' pages since the last look.
fn pages(unit: &Unit) -> Vec<AgentPageEvent> {
    let events = unit.events().into_iter();
    let pages = events.filter_map(|event| match event {
        Event::AgentPage(page) => Some(page),
        _ => None,
    });
    pages.collect()
}

/// The one page the worker showed since the last look.
fn shown(unit: &Unit) -> AgentPage {
    match pages(unit).as_slice() {
        [AgentPageEvent::Loaded(page)] => *page.clone(),
        other => unreachable!("{other:?}"),
    }
}

/// Why the worker refused, since the last look.
fn refused(unit: &Unit) -> String {
    match pages(unit).as_slice() {
        [AgentPageEvent::Refused { problems, .. }] => problems.join(" "),
        other => unreachable!("{other:?}"),
    }
}

/// What the user's settings record saving as `name`.
fn record(unit: &Unit, name: &str) -> Option<SavedAgent> {
    let settings = unit.rig.settings.inner.load().unwrap();
    settings.saved_agents.get(name).cloned()
}

/// Where the project's agent `id` stands for every project.
fn share(unit: &Unit, id: &str) -> Share {
    let page = unit.service.agent_page_now(id).unwrap();
    page.share.unwrap()
}

/// The kinds of `fits` the agent fits, and those it would lack something
/// on.
fn sorted(fits: &[Fit]) -> (Vec<Option<String>>, Vec<Option<String>>) {
    let (fit, lack): (Vec<&Fit>, Vec<&Fit>) = fits.iter().partition(|f| f.problems.is_empty());
    let kinds = |fits: Vec<&Fit>| fits.into_iter().map(|f| f.kind.clone()).collect();
    (kinds(fit), kinds(lack))
}

#[test]
fn a_block_agent_is_saved_as_a_preset_that_another_project_hooks_to_its_own_kinds() {
    let a = project();
    a.store
        .inner
        .save_hookup(&artist("Muted palette."))
        .unwrap();
    let b = beside(&a);
    let a = a.unit();
    let unsaved = Share::Unsaved {
        name: "frame-artist".to_string(),
    };
    assert_eq!(share(&a, "frame-artist"), unsaved);
    // Saved from its page: kept by PolyWright, nothing installed in Leviath.
    a.service.save_shared("frame-artist", None);
    let Some(Share::Saved { copy, current }) = shown(&a).share else {
        unreachable!()
    };
    assert!(current && copy.saved && copy.preset);
    let saved = record(&a, "frame-artist").unwrap();
    assert!(saved.is_preset());
    assert_eq!(saved.agent, "frame-artist");
    assert!(a.rig.backend.inner.installed_blueprints().is_empty());
    let ledger = a.rig.store.inner.load_decisions().unwrap();
    assert!(
        ledger
            .iter()
            .any(|d| d.summary.contains("for every project"))
    );
    // Its own project lists it once, as its own.
    let listed = a.service.agent_summaries();
    let mine: Vec<&_> = listed.iter().filter(|s| s.id == "frame-artist").collect();
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].origin(), Origin::Project);
    // Changed since: saving it again replaces it without a question.
    a.rig
        .store
        .inner
        .save_hookup(&artist("Bright palette."))
        .unwrap();
    assert!(matches!(
        share(&a, "frame-artist"),
        Share::Saved { current: false, .. }
    ));
    a.service.save_shared("frame-artist", None);
    assert!(matches!(
        shown(&a).share,
        Some(Share::Saved { current: true, .. })
    ));
    assert!(
        record(&a, "frame-artist")
            .unwrap()
            .hookup
            .unwrap()
            .contains("Bright palette.")
    );

    // The other project lists it for every project, and shows where it fits.
    let b = b.unit();
    let listed = b.service.agent_summaries();
    let shared = listed.iter().find(|s| s.id == "frame-artist").unwrap();
    assert_eq!(shared.origin(), Origin::Installed);
    assert_eq!(shared.name, "Frame artist");
    assert!(shared.installed.as_ref().unwrap().preset && !shared.read_only);
    let page = b.service.agent_page_now("frame-artist").unwrap();
    assert!(page.share.is_none() && page.installed.unwrap().preset);
    assert!(
        page.specialist
            .model_reason
            .contains("polywright-make-image")
    );
    let (fit, lack) = sorted(&page.fits);
    assert!(fit.contains(&Some("shot".to_string())), "{fit:?}");
    assert_eq!(lack, [Some("note".to_string())]);
    // Where it can't land its picture, it is refused with what it lacks.
    b.service.use_shared("frame-artist", Some("note"));
    let why = refused(&b);
    assert!(why.contains("`note` has no piece that takes it"), "{why}");
    assert!(b.rig.store.inner.load_hookups().unwrap().is_empty());
    // On a shot, it becomes this project's own agent, wired to its pieces.
    b.service.use_shared("frame-artist", Some("shot"));
    let page = shown(&b);
    assert!(page.installed.is_none() && page.fits.is_empty());
    let hookups = b.rig.store.inner.load_hookups().unwrap();
    let used = &hookups[0];
    assert_eq!(used.blueprint, "polywright-make-image");
    assert_eq!(used.outputs["image"].to_string(), "shot.frame");
    assert_eq!(
        used.inputs["references"].first().to_string(),
        "shot.characters.sheet"
    );
    let told = InputValue::Text("Bright palette.".to_string());
    assert_eq!(used.with["instructions"], told);
    let listed = b.service.agent_summaries();
    let named: Vec<&_> = listed.iter().filter(|s| s.id == "frame-artist").collect();
    assert_eq!(named.len(), 1);
    assert_eq!(named[0].origin(), Origin::Project);
    let ledger = b.rig.store.inner.load_decisions().unwrap();
    assert!(ledger.iter().any(|d| d.summary.contains("in this project")));
}

#[test]
fn a_name_another_agent_saved_is_asked_about_and_replaced_only_at_the_revision_seen() {
    let a = project();
    a.store
        .inner
        .save_hookup(&artist("Muted palette."))
        .unwrap();
    let b = beside(&a);
    b.store.inner.save_hookup(&artist("Sketchy.")).unwrap();
    let a = a.unit();
    a.service.save_shared("frame-artist", None);
    shown(&a);
    let held = record(&a, "frame-artist").unwrap().digest;
    let b = b.unit();
    // B's own agent of the same id doesn't list A's, and saving asks.
    let listed = b.service.agent_summaries();
    assert_eq!(listed.iter().filter(|s| s.id == "frame-artist").count(), 1);
    b.service.save_shared("frame-artist", None);
    let taken = NameTaken {
        name: "frame-artist".to_string(),
        digest: held.clone(),
        saved: true,
    };
    let asked = AgentPageEvent::NameTaken {
        agent: "frame-artist".to_string(),
        taken,
    };
    assert_eq!(pages(&b), [asked]);
    // A revision the user didn't see is never replaced.
    b.service.save_shared("frame-artist", Some("stale"));
    assert!(refused(&b).contains("changed since you looked"));
    b.service.save_shared("frame-artist", Some(&held));
    assert!(matches!(shown(&b).share, Some(Share::Saved { .. })));
    let saved = record(&b, "frame-artist").unwrap();
    assert_eq!(saved.project, b.rig.project.root.display().to_string());
    assert!(saved.hookup.as_deref().unwrap().contains("Sketchy."));
    // A's agent is no longer what is saved.
    let unsaved = Share::Unsaved {
        name: "frame-artist".to_string(),
    };
    assert_eq!(share(&a, "frame-artist"), unsaved);
    // Removed from the page of the agent it was saved from: that page again.
    b.service
        .uninstall_agent("frame-artist", "frame-artist", &saved.digest);
    assert!(matches!(shown(&b).share, Some(Share::Unsaved { .. })));
    assert!(record(&b, "frame-artist").is_none());
    b.service
        .uninstall_agent("frame-artist", "frame-artist", "gone");
    assert_eq!(refused(&b), NOT_SAVED);
}

#[test]
fn a_preset_is_removed_from_another_project_s_page_and_agents_made_from_it_stay() {
    let a = project();
    a.store
        .inner
        .save_hookup(&artist("Muted palette."))
        .unwrap();
    let b = beside(&a);
    let a = a.unit();
    a.service.save_shared("frame-artist", None);
    shown(&a);
    let digest = record(&a, "frame-artist").unwrap().digest;
    let b = b.unit();
    b.service
        .uninstall_agent("frame-artist", "frame-artist", &digest);
    let removed = AgentPageEvent::Removed {
        agent: "frame-artist".to_string(),
    };
    assert_eq!(pages(&b), [removed]);
    assert!(record(&b, "frame-artist").is_none());
    assert!(b.service.agent_page_now("frame-artist").is_err());
    // Its own project's agent is untouched.
    assert!(a.service.hooked("frame-artist").is_some());
}

#[test]
fn an_agent_for_the_whole_project_is_used_in_another_project_as_it_is() {
    let a = project();
    let mut reviewer = Hookup::for_project("reviewer", "Reviewer", "polywright-make-text");
    let told = InputValue::Text("Review the levels for dead ends.".to_string());
    reviewer
        .with
        .insert("instructions".to_string(), told.clone());
    a.store.inner.save_hookup(&reviewer).unwrap();
    let b = beside(&a);
    let a = a.unit();
    a.service.save_shared("reviewer", None);
    shown(&a);
    let b = b.unit();
    let listed = b.service.agent_summaries();
    let shared = listed.iter().find(|s| s.id == "reviewer").unwrap();
    assert!(shared.read_only);
    let page = b.service.agent_page_now("reviewer").unwrap();
    let whole = Fit {
        kind: None,
        problems: Vec::new(),
    };
    assert_eq!(page.fits, [whole]);
    b.service.use_shared("reviewer", None);
    shown(&b);
    let used = b.service.hooked("reviewer").unwrap();
    assert!(used.for_kind.is_none());
    assert_eq!(used.with["instructions"], told);
}

#[test]
fn an_agent_with_its_own_blueprint_is_installed_under_a_shared_name_and_runs_by_it_elsewhere() {
    let a = project();
    a.backend.inner.keep_blueprints();
    a.store.inner.save_hookup(&checker()).unwrap();
    a.store
        .inner
        .save_agent_manifest("frame-checker", &checker_manifest())
        .unwrap();
    let b = beside(&a);
    let a = a.unit();
    let unsaved = Share::Unsaved {
        name: "frame-checker".to_string(),
    };
    assert_eq!(share(&a, "frame-checker"), unsaved);
    a.service.save_shared("frame-checker", None);
    let Some(Share::Saved { copy, current }) = shown(&a).share else {
        unreachable!()
    };
    assert!(current && copy.saved && !copy.preset);
    assert_eq!(copy.version, "1");
    // Installed under the shared name, beside nothing under the prefix.
    let installed = a.rig.backend.inner.installed_blueprints();
    let names: Vec<&str> = installed.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, ["frame-checker"]);
    let saved = record(&a, "frame-checker").unwrap();
    assert_eq!(saved.digest, installed[0].digest);
    assert!(!saved.is_preset());
    assert_eq!(saved.template().unwrap().blueprint, "frame-checker");
    // Saved again as it is: PolyWright's own copy, replaced unasked.
    a.service.save_shared("frame-checker", None);
    assert!(matches!(shown(&a).share, Some(Share::Saved { .. })));

    // The other project lists the copy as installed, and uses it on a shot.
    let b = b.unit();
    let page = b.service.agent_page_now("frame-checker").unwrap();
    let copy = page.installed.clone().unwrap();
    assert!(copy.saved && !copy.preset);
    let (fit, lack) = sorted(&page.fits);
    assert!(fit.contains(&Some("shot".to_string())), "{fit:?}");
    assert_eq!(lack, [Some("note".to_string())]);
    b.service.use_shared("frame-checker", Some("shot"));
    shown(&b);
    let used = b.service.hooked("frame-checker").unwrap();
    assert_eq!(used.blueprint, "frame-checker");
    let start = b.service.hooked_start(&used).unwrap();
    assert_eq!(start.digest, Some(copy.digest));
    assert!(b.service.installed_agent("frame-checker").is_none());

    // Changed in Leviath since: asked about, and replaced at that revision.
    let edited = checker_manifest()
        .replace(PREFIX, "")
        .replace("version = \"1\"", "version = \"7\"");
    let edited = a.rig.backend.inner.seed_blueprint("frame-checker", &edited);
    // Its page no longer says it is saved: what Leviath has isn't what was.
    a.service.forget_leviath();
    let unsaved = Share::Unsaved {
        name: "frame-checker".to_string(),
    };
    assert_eq!(share(&a, "frame-checker"), unsaved);
    a.service.save_shared("frame-checker", None);
    let taken = NameTaken {
        name: "frame-checker".to_string(),
        digest: edited.digest.clone(),
        saved: false,
    };
    let asked = AgentPageEvent::NameTaken {
        agent: "frame-checker".to_string(),
        taken,
    };
    assert_eq!(pages(&a), [asked]);
    a.service.save_shared("frame-checker", Some(&edited.digest));
    assert!(matches!(shown(&a).share, Some(Share::Saved { .. })));
    // Removed from Leviath on its page.
    let digest = record(&a, "frame-checker").unwrap().digest;
    a.service
        .uninstall_agent("frame-checker", "frame-checker", &digest);
    shown(&a);
    assert!(a.rig.backend.inner.installed_blueprints().is_empty());
}

#[test]
fn an_agent_that_can_t_run_elsewhere_says_why_and_nothing_is_saved() {
    let a = project();
    a.backend.inner.keep_blueprints();
    let helper = format!("{PREFIX}helper");
    let manifest = checker_manifest().replace(
        "blueprint = \"polywright-check\"",
        &format!("blueprint = \"{helper}\""),
    );
    a.store.inner.save_hookup(&checker()).unwrap();
    a.store
        .inner
        .save_agent_manifest("frame-checker", &manifest)
        .unwrap();
    let mut builtin = artist("x");
    builtin.id = "polywright-artist".to_string();
    a.store.inner.save_hookup(&builtin).unwrap();
    let mut used = artist("x");
    used.id = "lint".to_string();
    used.blueprint = "lint".to_string();
    a.store.inner.save_hookup(&used).unwrap();
    let a = a.unit();
    let Share::Cannot(why) = share(&a, "frame-checker") else {
        unreachable!()
    };
    assert!(why.contains(&format!("`{helper}`")), "{why}");
    a.service.save_shared("frame-checker", None);
    assert_eq!(refused(&a), why);
    let Share::Cannot(why) = share(&a, "polywright-artist") else {
        unreachable!()
    };
    assert!(why.contains("PolyWright's own agents"), "{why}");
    // One running an agent for every project is that agent's already.
    assert!(share_of_none(&a, "lint"));
    a.service.save_shared("lint", None);
    assert!(refused(&a).contains("every project lists already"));
    a.service.save_shared("nobody", None);
    assert!(refused(&a).contains("no agent called \"nobody\""));
    // Its blueprint unreadable.
    a.rig
        .store
        .inner
        .save_agent_manifest("frame-checker", "not toml [")
        .unwrap();
    let Share::Cannot(why) = share(&a, "frame-checker") else {
        unreachable!()
    };
    assert!(why.contains("can't be read"), "{why}");
    assert!(a.rig.backend.inner.installed_blueprints().is_empty());
    assert!(a.rig.settings.inner.load().unwrap().saved_agents.is_empty());
}

/// Whether the hooked agent `id` has nothing to save for every project.
fn share_of_none(unit: &Unit, id: &str) -> bool {
    let hookup = unit.service.hooked(id).unwrap();
    unit.service.share_of(&hookup).is_none()
}

#[test]
fn saving_an_own_blueprint_needs_a_leviath_that_keeps_them_and_says_what_failed() {
    let a = project();
    a.store.inner.save_hookup(&checker()).unwrap();
    a.store
        .inner
        .save_agent_manifest("frame-checker", &checker_manifest())
        .unwrap();
    let a = a.unit();
    assert_eq!(
        share(&a, "frame-checker"),
        Share::Cannot(NO_SAVING.to_string())
    );
    a.rig.backend.inner.keep_blueprints();
    let down = || BackendError::Unavailable("down".to_string());
    a.rig
        .backend
        .inner
        .on_blueprints(Err(down()))
        .on_blueprints(Ok(Vec::new()));
    a.service.save_shared("frame-checker", None);
    assert!(refused(&a).contains("couldn't say what it has"));
    a.rig
        .backend
        .inner
        .on_install_blueprint(Err(down()))
        .on_install_blueprint(Ok(()));
    a.service.save_shared("frame-checker", None);
    let why = refused(&a);
    assert!(why.contains("couldn't save \"frame-checker\""), "{why}");
    assert!(record(&a, "frame-checker").is_none());
    // Saved, then gone from Leviath: no longer saved.
    a.service.save_shared("frame-checker", None);
    shown(&a);
    let digest = record(&a, "frame-checker").unwrap().digest;
    a.rig
        .backend
        .inner
        .on_remove_blueprint(Err(down()))
        .on_remove_blueprint(Ok(()));
    a.service
        .uninstall_agent("frame-checker", "frame-checker", &digest);
    assert!(refused(&a).contains("couldn't remove"));
    a.service
        .uninstall_agent("frame-checker", "frame-checker", &digest);
    shown(&a);
    let unsaved = Share::Unsaved {
        name: "frame-checker".to_string(),
    };
    assert_eq!(share(&a, "frame-checker"), unsaved);
}

#[test]
fn a_use_that_can_t_be_hooked_up_is_refused_saying_why() {
    let a = project();
    a.store
        .inner
        .save_hookup(&artist("Muted palette."))
        .unwrap();
    let b = beside(&a);
    let a = a.unit();
    a.service.save_shared("frame-artist", None);
    shown(&a);
    let b = b.unit();
    b.service.use_shared("frame-artist", None);
    assert!(refused(&b).contains("Pick the kind"));
    b.service.use_shared("frame-artist", Some("dragon"));
    assert!(refused(&b).contains("no kind `dragon`"));
    b.service.use_shared("frame-artist", Some("Not A Kind"));
    assert!(!refused(&b).is_empty());
    b.service.use_shared("nobody", Some("shot"));
    assert!(refused(&b).contains("no agent called \"nobody\""));
    b.rig.store.fail.set("save_hookup");
    b.service.use_shared("frame-artist", Some("shot"));
    assert!(refused(&b).contains("couldn't save the agent"));
    b.rig.store.fail.clear("save_hookup");
    // The kinds unreadable: no kind to offer, and none to hook it up to.
    b.rig.store.fail.set("load_kinds");
    assert!(
        b.service
            .agent_page_now("frame-artist")
            .unwrap()
            .fits
            .is_empty()
    );
    b.service.use_shared("frame-artist", Some("shot"));
    assert!(!refused(&b).is_empty());
}

#[test]
fn installed_agents_not_saved_from_polywright_offer_no_hookup_and_unknown_blocks_no_page() {
    let a = project();
    a.backend.inner.keep_blueprints();
    let manifest = blueprints::saved_manifest(
        "lint",
        "1",
        "Lints.",
        &serde_json::json!({
            "stages": [{ "name": "look", "tools": ["read_file"], "model": { "models": ["m1"] } }],
        }),
    )
    .unwrap();
    a.backend.inner.seed_blueprint("lint", &manifest);
    // A preset whose block PolyWright no longer has.
    let mut gone = artist("x");
    gone.blueprint = "polywright-make-gone".to_string();
    let mut settings = UserSettings::default();
    let saved = SavedAgent {
        digest: "g".to_string(),
        project: "/elsewhere".to_string(),
        agent: "gone".to_string(),
        hookup: Some(gone.to_toml()),
        source: String::new(),
    };
    settings.saved_agents.insert("gone".to_string(), saved);
    let a = a.settings(settings).unit();
    // Recorded as saved before agents were hookups: no hookup to start from.
    let lint_digest = blueprints::digest(&manifest);
    let old = SavedAgent {
        digest: lint_digest,
        project: "/elsewhere".to_string(),
        agent: "lint".to_string(),
        hookup: None,
        source: String::new(),
    };
    let mut settings = a.rig.settings.inner.load().unwrap();
    settings.saved_agents.insert("lint".to_string(), old);
    a.rig.settings.inner.save(&settings).unwrap();
    let page = a.service.agent_page_now("lint").unwrap();
    assert!(page.fits.is_empty());
    a.service.use_shared("lint", Some("shot"));
    assert!(refused(&a).contains("no agent called \"lint\""));
    assert!(a.service.agent_summaries().iter().any(|s| s.id == "gone"));
    assert!(a.service.agent_page_now("gone").is_err());
    a.service.use_shared("gone", Some("shot"));
    assert!(refused(&a).contains("no agent called \"gone\""));
}

/// The next page the worker shows `h`.
fn next_page(h: &mut Harness) -> AgentPageEvent {
    match h.next("the page", &|e| matches!(e, Event::AgentPage(_))) {
        Event::AgentPage(page) => page,
        other => unreachable!("{other:?}"),
    }
}

#[test]
fn the_page_saves_and_uses_an_agent_from_its_own_commands() {
    let a = project();
    a.store
        .inner
        .save_hookup(&artist("Muted palette."))
        .unwrap();
    let b = beside(&a);
    let mut h = a.start();
    h.send(Command::AgentPage(AgentPageCommand::Save {
        agent: "frame-artist".to_string(),
        replace: None,
    }));
    assert!(matches!(next_page(&mut h), AgentPageEvent::Loaded(_)));
    h.stop();
    let mut h = b.start();
    h.send(Command::AgentPage(AgentPageCommand::Use {
        agent: "frame-artist".to_string(),
        kind: Some("shot".to_string()),
    }));
    assert!(matches!(next_page(&mut h), AgentPageEvent::Loaded(_)));
    let b = h.stop();
    assert_eq!(b.store.inner.load_hookups().unwrap().len(), 1);
}

#[test]
fn a_preset_saved_over_a_blueprint_installed_in_leviath_removes_it_once_the_user_says() {
    let a = project();
    a.backend.inner.keep_blueprints();
    a.store
        .inner
        .save_hookup(&artist("Muted palette."))
        .unwrap();
    let there = a.backend.inner.seed_blueprint("frame-artist", "[graph]\n");
    let a = a.unit();
    a.service.save_shared("frame-artist", None);
    let asked = AgentPageEvent::NameTaken {
        agent: "frame-artist".to_string(),
        taken: NameTaken {
            name: "frame-artist".to_string(),
            digest: there.digest.clone(),
            saved: false,
        },
    };
    assert_eq!(pages(&a), [asked]);
    a.service.save_shared("frame-artist", Some(&there.digest));
    assert!(matches!(shown(&a).share, Some(Share::Saved { .. })));
    assert!(a.rig.backend.inner.installed_blueprints().is_empty());
    assert!(record(&a, "frame-artist").unwrap().is_preset());
}

#[test]
fn an_agent_for_a_whole_project_that_reads_a_piece_fits_no_project() {
    let a = project();
    let mut reader = Hookup::for_project("reader", "Reader", "polywright-make-text");
    let title = "shot.title"
        .parse::<polywright_core::hookup::PieceRef>()
        .unwrap();
    let pieces = polywright_core::hookup::InputPieces::new(vec![title]).unwrap();
    reader.inputs.insert("context".to_string(), pieces);
    let saved = SavedAgent {
        digest: "r".to_string(),
        project: "/elsewhere".to_string(),
        agent: "reader".to_string(),
        hookup: Some(reader.to_toml()),
        source: String::new(),
    };
    let mut settings = UserSettings::default();
    settings.saved_agents.insert("reader".to_string(), saved);
    let a = a.settings(settings).unit();
    let page = a.service.agent_page_now("reader").unwrap();
    let [fit] = page.fits.as_slice() else {
        unreachable!("{:?}", page.fits)
    };
    assert!(fit.kind.is_none() && !fit.problems.is_empty());
    a.service.use_shared("reader", None);
    assert!(refused(&a).contains("picks no item"));
    assert!(a.rig.store.inner.load_hookups().unwrap().is_empty());
}
