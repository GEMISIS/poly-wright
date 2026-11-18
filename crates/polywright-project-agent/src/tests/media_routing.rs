//! Models chosen in code, end to end, on the game project that went wrong:
//! the agent creator's designs repaired and routed, sent back while they
//! have problems, the routing tables, every file landing whatever its type,
//! and spending under each autonomy level.

use polywright_context::testing::Seed;
use std::path::PathBuf;

use polywright_backend::tools::{CREATE_SPECIALIST, DISPATCH_SPECIALIST};
use polywright_core::capability::resolve::Scope;
use polywright_core::capability::{CapabilityStatus, Direction};
use polywright_core::clock::Timestamp;
use polywright_core::conversation::{MessageContent, NoticeTone};
use polywright_core::decision::AutonomyLevel;
use polywright_core::settings::{SettingsStore, UserSettings};
use polywright_core::specialist::{Continuation, ProjectSpecialist};
use polywright_core::store::StateStore;
use polywright_core::task::{TaskDisposition, TaskRecord, TaskResult, TaskStatus};
use polywright_core::{Command, Event, MARKER_DIR, Subject, TaskId};
use serde_json::{Value, json};

use super::routing::answer;

/// The defined role's models, as a stage's `models` lists them.
fn defined() -> Vec<Value> {
    polywright_core::capability::roles::table()
        .entries(polywright_core::capability::roles::Role::Defined)
}
use super::support::*;
use crate::media::tests::{agent, snapshot};
use crate::repair::tests::{game_kind_defs, gameplay_builder, sprite_artist};

fn at(level: AutonomyLevel) -> UserSettings {
    UserSettings {
        autonomy: level,
        ..UserSettings::default()
    }
}

/// A rig for the game project whose Project Agent calls create_specialist
/// with `args`, then says "Done.", under `level`, with Muse Spark and Muse
/// Image set up and Google's Veo known.
pub(super) fn game(args: Value, level: AutonomyLevel) -> Rig {
    let rig = Rig::new(vec![
        calls(vec![call("c", CREATE_SPECIALIST, args)]),
        reply("Done."),
    ])
    .settings(at(level));
    for kind in game_kind_defs() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    let (models, providers, order) = snapshot();
    rig.backend.inner.on_models(Ok(models));
    rig.backend.inner.on_providers(Ok((providers, order)));
    rig
}

pub(super) fn asked(id: &str, consumes: &[&str], produces: &[&str]) -> Value {
    let kinds = |list: &[&str]| list.iter().map(|k| json!({"kind": k})).collect::<Vec<_>>();
    json!({
        "purpose": format!("The game's {id}"),
        "read_only": false,
        "consumes": kinds(consumes),
        "produces": kinds(produces),
    })
}

/// Start `rig`, ask, and answer the agent creator's first task with
/// `draft`.
pub(super) fn designing(rig: Rig, draft: &Value) -> Harness {
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Set up the game's agents");
    let task = h.task_started();
    answer(
        &h,
        &task,
        TaskStatus::Succeeded,
        &super::routing::declared(draft.clone()).to_string(),
    );
    h
}

/// The gameplay builder as the creator would answer it.
fn builder_draft() -> Value {
    let saved = gameplay_builder();
    json!({
        "id": saved.id,
        "name": saved.name,
        "description": saved.description,
        "read_only": false,
        "consumes": saved.consumes,
        "produces": saved.produces,
        "graph": saved.graph,
    })
}

/// Wait for the agents list, then read the saved agent `id`.
pub(super) fn saved(h: &mut Harness, id: &str) -> ProjectSpecialist {
    h.next("the agents", &|e| matches!(e, Event::Agents(_)));
    h.rig
        .store
        .inner
        .load_specialists()
        .unwrap()
        .into_iter()
        .find(|agent| agent.id == id)
        .unwrap_or_else(|| unreachable!("{id} was not saved"))
}

fn stage_model(agent: &ProjectSpecialist, stage: usize) -> Value {
    agent.graph["stages"][stage]["model"].clone()
}

fn region<'a>(graph: &'a Value, name: &str) -> Option<&'a Value> {
    graph["layout"]["regions"]
        .as_array()?
        .iter()
        .find(|region| region["name"] == name)
}

#[test]
fn the_sprite_artist_s_broken_draft_keeps_its_authored_models_and_is_saved_under_autonomous() {
    let rig = game(
        asked("sprites", &["sprite"], &["sprite"]),
        AutonomyLevel::Autonomous,
    );
    let mut draft = sprite_artist();
    draft["regions"] = json!([
        {"name": "sprite", "reason": "Reference sprites keep the look consistent.", "on_continue": "keep"},
        {"name": "ghost", "reason": "no such region"}
    ]);
    let mut h = designing(rig, &draft);
    let artist = saved(&mut h, "sprite-artist");
    // The flat regions Leviath refused are in shape.
    assert_eq!(
        region(&artist.graph, "conversation").unwrap()["kind"],
        json!({"kind": "sliding_window", "max_items": 40, "eviction": {"bulk": 20}})
    );
    // A text stage runs on its role's models; an image stage retains the
    // model choices the blueprint authored.
    assert_eq!(
        stage_model(&artist, 0),
        json!({"allow_user_default": false, "models": defined()})
    );
    assert_eq!(
        stage_model(&artist, 1)["models"],
        json!([
            {"model": "muse-image-1.0"}
        ])
    );
    // The region choices are recorded with their reasons: the creator's own
    // and PolyWright's repairs.
    let record = |name: &str| artist.regions.iter().find(|choice| choice.name == name);
    let sprite = record("sprite").expect("the sprite region");
    assert_eq!(
        (sprite.kind.as_str(), sprite.budget.as_str()),
        ("pinned", "10%")
    );
    assert_eq!(sprite.reason, "Reference sprites keep the look consistent.");
    assert_eq!(sprite.on_continue, Some(Continuation::Keep));
    assert!(record("run_output").unwrap().reason.contains("shell"));
    assert!(record("items").unwrap().reason.contains("declared"));
    assert_eq!(artist.route, None);
    assert!(
        artist
            .model_reason
            .contains("render stage runs on muse-image-1.0"),
        "{}",
        artist.model_reason
    );
    let needs: Vec<(&str, Direction)> = artist
        .needs
        .iter()
        .map(|need| (need.mime.as_str(), need.direction))
        .collect();
    // The sprites it reads are the consumed kind's to say: only what it
    // makes is its own need.
    assert_eq!(needs, [("image/*", Direction::Write)]);
    // Nothing is recorded: Leviath holds the models.
    assert!(
        !h.rig
            .project
            .root
            .join(MARKER_DIR)
            .join("models.toml")
            .exists()
    );
    // The creator heard the picks it had to use.
    let request = &h.rig.backend.started()[0];
    let names: Vec<&str> = request
        .context
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    assert!(names.contains(&"resolved_models"), "{names:?}");
    let resolved = &request
        .context
        .iter()
        .find(|(name, _)| name == "resolved_models")
        .unwrap()
        .1;
    assert!(
        resolved.contains("agents make it on muse-image-1.0 (meta, set up)"),
        "{resolved}"
    );
    h.stop();
}

#[test]
fn the_gameplay_builder_gets_picture_regions_and_a_decline_is_said() {
    let rig = game(
        asked("gameplay", &["spell", "sprite"], &["level"]),
        AutonomyLevel::Balanced,
    );
    let mut h = designing(rig, &builder_draft());
    let (proposal, specialist) = match h.next("a proposal", &|e| {
        matches!(e, Event::SpecialistProposed { .. })
    }) {
        Event::SpecialistProposed {
            proposal,
            specialist,
            issues,
        } => {
            assert_eq!(issues, Vec::<String>::new());
            (proposal, specialist)
        }
        other => unreachable!("{other:?}"),
    };
    for kind in ["spell", "sprite"] {
        assert_eq!(
            region(&specialist.graph, kind).unwrap()["accepts"],
            json!(["image/*"]),
            "{kind}"
        );
    }
    // Every stage reads those pictures, on the defined role's models.
    for stage in 0..3 {
        assert_eq!(stage_model(&specialist, stage)["models"], json!(defined()));
    }
    assert_eq!(specialist.model_reason, "");
    h.send(Command::DeclineSpecialist(proposal));
    let notice = h.message("the decline", &|c| {
        matches!(c, MessageContent::Notice { .. })
    });
    assert_eq!(
        notice.content,
        MessageContent::Notice {
            text: "You declined the Gameplay Builder agent, so it wasn't added. Work that needs \
                   it waits until you ask the Project Agent for it again."
                .to_string(),
            tone: NoticeTone::Warning,
        }
    );
    h.stop();
}

#[test]
fn a_design_with_problems_goes_back_twice_then_the_user_is_told() {
    let rig = game(
        asked("sprites", &["sprite"], &["sprite"]),
        AutonomyLevel::Autonomous,
    );
    rig.backend.inner.on_validate_graph(Ok(vec![
        "stages.plan.tools: no tool named paint".to_string(),
    ]));
    let mut h = designing(rig, &sprite_artist());
    for round in 1..=2 {
        let task = h.task_started();
        let notice = h.message("the retry", &|c| matches!(c, MessageContent::Notice { .. }));
        let MessageContent::Notice { text, .. } = notice.content else {
            unreachable!()
        };
        // The user hears the round; the checker's words go to the creator.
        assert!(
            text.contains(&format!("try {round} of 2")) && !text.contains("no tool named paint"),
            "{text}"
        );
        let request = h.rig.backend.started_task(&task);
        assert!(
            request
                .instructions
                .contains("Your last design could not be used")
                && request
                    .instructions
                    .contains("- stages.plan.tools: no tool named paint"),
            "{}",
            request.instructions
        );
        answer(
            &h,
            &task,
            TaskStatus::Succeeded,
            &super::routing::declared(sprite_artist()).to_string(),
        );
    }
    let notice = h.message(
        "the failure",
        &|c| matches!(c, MessageContent::Notice { text, .. } if text.starts_with("The new agent")),
    );
    let MessageContent::Notice { text, .. } = notice.content else {
        unreachable!()
    };
    assert!(
        text.contains(
            "its design still had problems after 3 tries (stages.plan.tools: no tool named paint)"
        ),
        "{text}"
    );
    h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: "Done.".to_string(),
        }
    });
    let (result, is_error) = result_of(&h.requests(2)[1], "c");
    assert!(is_error);
    assert!(
        result.contains("Ask the Project Agent to design it again"),
        "{result}"
    );
    assert!(h.rig.store.inner.load_specialists().unwrap().is_empty());
    h.stop();
}

#[test]
fn an_answer_that_is_not_a_design_is_asked_for_again() {
    let rig = game(
        asked("sprites", &["sprite"], &["sprite"]),
        AutonomyLevel::Autonomous,
    );
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Set up the game's agents");
    let task = h.task_started();
    answer(&h, &task, TaskStatus::Succeeded, "not json");
    let task = h.task_started();
    answer(
        &h,
        &task,
        TaskStatus::Succeeded,
        &super::routing::declared(sprite_artist()).to_string(),
    );
    let artist = saved(&mut h, "sprite-artist");
    assert_eq!(
        stage_model(&artist, 1)["models"],
        json!([
            {"model": "muse-image-1.0"}
        ])
    );
    h.stop();
}

#[test]
fn a_stage_that_needs_google_offers_to_connect_it_and_its_runs_wait() {
    let mut draft = sprite_artist();
    draft["id"] = json!("clip-maker");
    let render = &mut draft["graph"]["stages"][1];
    render["output_routing"] = json!({"video/*": "frames"});
    render["output"]["artifacts"][0]["mime_type"] = json!("video/*");
    render["model"]["models"] = json!([{"provider": "google", "model": "veo-3.1-fast"}]);
    let rig = game(asked("clips", &["sprite"], &[]), AutonomyLevel::Autonomous);
    rig.backend.inner.on_validate_graph(Ok(vec![
        "source.raw.stages.render.model: unresolvable: provider 'google' is not set up".to_string(),
        "stage 'render' names google/veo-3.1-fast on a provider that is not set up".to_string(),
    ]));
    let mut h = designing(rig, &draft);
    let event = h.next("the offer", &|e| {
        matches!(e, Event::CapabilityNeeded { .. })
    });
    let Event::CapabilityNeeded {
        for_what, status, ..
    } = event
    else {
        unreachable!()
    };
    assert_eq!(for_what, "Sprite Artist (render stage)");
    let CapabilityStatus::NeedsProvider { offer } = status else {
        unreachable!("{status:?}")
    };
    assert_eq!(offer.provider.id, "google");
    // Saved by its bare name: the provider is Leviath's to pick.
    let clips = saved(&mut h, "clip-maker");
    assert_eq!(
        stage_model(&clips, 1)["models"],
        json!([{"model": "veo-3.1-fast"}])
    );
    h.stop();
}

/// A finished coder task in `workspace`'s project.
fn coder_task(name: &str) -> TaskRecord {
    TaskRecord {
        id: TaskId(name.to_string()),
        conversation: None,
        specialist: "coder".to_string(),
        title: "Build the level".to_string(),
        instructions: "Build it".to_string(),
        constraints: Vec::new(),
        workdir: PathBuf::from("/w"),
        branch: None,
        base: None,
        created_at: Timestamp::now(),
        status: TaskStatus::Succeeded,
        run_id: None,
        result: Some(TaskResult {
            summary: "Built it.".to_string(),
            ..TaskResult::default()
        }),
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
        runs_as: None,
        inputs: Default::default(),
        refused: Default::default(),
        never_launched: false,
    }
}

#[test]
fn every_file_a_task_writes_lands_whatever_its_folder_or_type() {
    let rig = Rig::new(Vec::new()).with_lander();
    for kind in game_kind_defs() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    let artist = agent("sprite-artist", &["sprite"], &["sprite"], "muse-image-1.0");
    rig.store.inner.save_specialist(&artist).unwrap();
    rig.backend.inner.on_models(Ok(snapshot().0));
    let lander = rig.fs_lander.clone().unwrap();
    let unit = rig.unit();
    let workspace =
        polywright_core::landing::Lander::open(lander.as_ref(), &TaskId("t1".into())).unwrap();
    let write = |path: &str, bytes: &[u8]| {
        let file = workspace.dir.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, bytes).unwrap();
    };
    write("art/sprites/hero.ppm", b"P3\n2 2\n255\n0 0 0 255 255 255\n");
    write("art/sprites/hero.txt", b"..@@..\n.@@@@.\n");
    write("art/sprites/fake-frames-1.png", b"@@@");
    write("art/sprites/README.md", b"How the sprites are drawn.\n");
    write("art/sprites/.keep", b"");
    write("src/main.cpp", b"int main() { return 0; }\n");
    let mut task = coder_task("t1");
    unit.service.settle(&mut task);
    let root = &unit.rig.project.root;
    for path in [
        "art/sprites/hero.ppm",
        "art/sprites/hero.txt",
        "art/sprites/fake-frames-1.png",
        "art/sprites/README.md",
        "art/sprites/.keep",
        "src/main.cpp",
    ] {
        assert!(root.join(path).exists(), "{path} lands");
    }
    let notes = &task.result.as_ref().unwrap().notes;
    assert_eq!(notes, &Vec::<String>::new());
    let warned = unit
        .events()
        .into_iter()
        .any(|event| matches!(event, Event::Notice { text, .. } if text.contains("kept")));
    assert!(!warned, "nothing is said to be held back");
}

/// An old settings file's rule: `audio/*` made by Lyria, as the demo wrote.
fn lyria_rule() -> polywright_core::capability::routing::RetiredRule {
    polywright_core::capability::routing::RetiredRule {
        mime: "audio/*".to_string(),
        models: vec!["google/lyria-002".to_string()],
        purpose: None,
    }
}

/// Lyria and another audio maker, both set up, the other first in order.
fn audio_snapshot() -> crate::capabilities::Snapshot {
    use polywright_core::capability::{ModelInfo, ProviderAuth, ProviderInfo};
    let maker = |provider: &str, id: &str| ModelInfo {
        provider: provider.to_string(),
        model: id.to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string()],
        output_types: vec!["audio/*".to_string()],
        supports_tools: false,
        context_window: None,
        configured: true,
        pricing: None,
    };
    let provider = |id: &str| ProviderInfo {
        id: id.to_string(),
        name: id.to_string(),
        auth: ProviderAuth::ApiKey,
        configured: true,
    };
    (
        vec![maker("google", "lyria-002"), maker("acme", "clip-1")],
        vec![provider("google"), provider("acme")],
        vec!["acme".to_string(), "google".to_string()],
    )
}

#[test]
fn an_old_audio_rule_no_longer_routes_and_its_notice_shows_once() {
    use polywright_core::capability::routing::{self, Retired, UnfitModel};
    let rig = Rig::new(Vec::new());
    rig.settings
        .inner
        .save(&UserSettings {
            routing: Retired {
                rules: vec![lyria_rule()],
                unfit: vec![UnfitModel {
                    model: "lyria-002".to_string(),
                    purpose: "speech".to_string(),
                    reason: "it sings".to_string(),
                    decided_at: Timestamp::now(),
                    until: None,
                }],
            },
            ..UserSettings::default()
        })
        .unwrap();
    let marker = rig.project.root.join(MARKER_DIR);
    std::fs::create_dir_all(&marker).unwrap();
    std::fs::write(
        marker.join(routing::RETIRED_FILE),
        "[[rules]]\nmime = \"image/*\"\nmodels = [\"gpt-image-2\"]\nsource = \"auto\"\n\n\
         [[unfit]]\nmodel = \"tunesmith-1\"\npurpose = \"music\"\nreason = \"400\"\n\
         decided_at = \"2027-01-15T08:00:00Z\"\n",
    )
    .unwrap();
    let mut h = rig.start();
    h.send(Command::LoadSetup);
    let said = match h.next("the notice", &|e| {
        matches!(e, Event::Notice { text, .. } if text.starts_with(crate::model_routing::RETIRED))
    }) {
        Event::Notice { text, .. } => text,
        other => unreachable!("{other:?}"),
    };
    assert!(
        said.contains("audio/* -> google/lyria-002 (yours)"),
        "{said}"
    );
    assert!(
        said.contains("image/* -> gpt-image-2 (this project's)"),
        "{said}"
    );
    assert!(said.ends_with(crate::model_routing::RETIRED_NEXT), "{said}");
    // The rules are gone from both places; the marks moved to their own file.
    assert!(h.rig.settings.inner.load().unwrap().routing.is_empty());
    assert!(!marker.join(routing::RETIRED_FILE).exists());
    let marks = routing::load(&marker).unwrap();
    assert!(marks.is_unfit("tunesmith-1", "music"));
    assert!(marks.is_unfit("lyria-002", "speech"));
    // A second look finds nothing to say.
    let unit = h.stop().unit();
    unit.service.retire_routing();
    let again = unit
        .events()
        .into_iter()
        .any(|e| matches!(e, Event::Notice { text, .. } if text.starts_with(crate::model_routing::RETIRED)));
    assert!(!again);
}

#[test]
fn an_old_rule_does_not_change_what_a_stage_runs_on() {
    let rig = Rig::new(Vec::new());
    rig.settings
        .inner
        .save(&UserSettings {
            routing: polywright_core::capability::routing::Retired {
                rules: vec![lyria_rule()],
                unfit: Vec::new(),
            },
            ..UserSettings::default()
        })
        .unwrap();
    let unit = rig.unit();
    let score = polywright_core::capability::resolve::StageNeed {
        stage: "score".to_string(),
        writes: vec!["audio/*".to_string()],
        ..Default::default()
    };
    let routed = unit
        .service
        .route_stages(&[score], Scope::Agent, &audio_snapshot());
    assert_eq!(routed[0].pick.name().as_deref(), Some("clip-1"));
    // Nothing is recorded for the project either.
    let marker = unit.rig.project.root.join(MARKER_DIR);
    assert!(!marker.join("models.toml").exists());
}

#[test]
fn retiring_tables_that_cannot_be_read_or_moved_is_warned_about() {
    use polywright_core::capability::routing;
    // A project table that doesn't read stays, with a warning.
    let rig = Rig::new(Vec::new());
    let marker = rig.project.root.join(MARKER_DIR);
    std::fs::create_dir_all(&marker).unwrap();
    std::fs::write(marker.join(routing::RETIRED_FILE), "rules = 1").unwrap();
    let unit = rig.unit();
    unit.service.retire_routing();
    assert!(marker.join(routing::RETIRED_FILE).exists());
    let warned = |events: &[Event], words: &str| {
        events
            .iter()
            .any(|e| matches!(e, Event::Notice { text, .. } if text.contains(words)))
    };
    assert!(warned(&unit.events(), "is not a routing table"));
    // Marks that can't be moved keep the old file; settings that can't be
    // saved are warned about.
    std::fs::write(
        marker.join(routing::RETIRED_FILE),
        "[[rules]]\nmime = \"a/b\"\n",
    )
    .unwrap();
    std::fs::write(marker.join(routing::UNFIT_FILE), "unfit = 3").unwrap();
    unit.rig
        .settings
        .inner
        .save(&UserSettings {
            routing: polywright_core::capability::routing::Retired {
                rules: vec![lyria_rule()],
                unfit: vec![polywright_core::capability::routing::UnfitModel {
                    model: "lyria-002".to_string(),
                    purpose: "speech".to_string(),
                    reason: "it sings".to_string(),
                    decided_at: Timestamp::now(),
                    until: None,
                }],
            },
            ..UserSettings::default()
        })
        .unwrap();
    unit.rig.settings.fail.set("save");
    unit.service.retire_routing();
    let events = unit.events();
    assert!(warned(&events, "Could not save your settings"));
    assert!(warned(&events, "is not a list of unfit models"));
    assert!(marker.join(routing::RETIRED_FILE).exists());
    // Without project state, nothing in the folder is touched.
    let rig = Rig::new(Vec::new()).without_state();
    let marker = rig.project.root.join(MARKER_DIR);
    std::fs::create_dir_all(&marker).unwrap();
    std::fs::write(
        marker.join(routing::RETIRED_FILE),
        "[[rules]]\nmime = \"a/b\"\n",
    )
    .unwrap();
    let unit = rig.unit();
    unit.service.retire_routing();
    assert!(marker.join(routing::RETIRED_FILE).exists());
    assert_eq!(unit.service.unfit_marks(), routing::UnfitMarks::default());
    assert_eq!(
        unit.service.change_unfit(&mut |_| {}),
        Err(crate::calls::NO_STATE.to_string())
    );
}

#[test]
fn find_a_model_from_settings_opens_a_capability_request() {
    use polywright_core::capability::ContentNeed;
    let rig = game(json!({}), AutonomyLevel::Balanced);
    let mut h = rig.start();
    let need = ContentNeed {
        mime: "audio/*".to_string(),
        direction: Direction::Write,
        why: String::new(),
        purpose: Some("sound_effect".to_string()),
    };
    h.send(Command::FindModel(need.clone()));
    match h.next("the request", &|e| {
        matches!(e, Event::CapabilityNeeded { .. })
    }) {
        Event::CapabilityNeeded {
            for_what,
            needs,
            status,
            ..
        } => {
            assert_eq!(for_what, crate::model_routing::FROM_SETTINGS);
            assert_eq!(needs, vec![need.clone()]);
            assert_eq!(status, CapabilityStatus::Unknown);
        }
        other => unreachable!("{other:?}"),
    }
    // Video, which Google makes, offers Google.
    let video = ContentNeed {
        mime: "video/*".to_string(),
        purpose: None,
        ..need.clone()
    };
    h.send(Command::FindModel(video));
    match h.next("the offer", &|e| {
        matches!(e, Event::CapabilityNeeded { .. })
    }) {
        Event::CapabilityNeeded { status, .. } => assert!(
            matches!(&status, CapabilityStatus::NeedsProvider { offer } if offer.provider.id == "google"),
            "{status:?}"
        ),
        other => unreachable!("{other:?}"),
    }
    // A catalog that can't be read is refused.
    h.rig
        .backend
        .inner
        .on_models(Err(polywright_backend::BackendError::Transport(
            "reset".into(),
        )));
    for _ in 0..2 {
        h.send(Command::FindModel(need.clone()));
    }
    assert!(
        h.refused(&Subject::Settings)
            .starts_with("Could not read which models")
    );
    h.stop();
}

#[test]
fn a_media_agent_s_run_asks_under_balanced_and_runs_under_autonomous() {
    for (level, asks) in [
        (AutonomyLevel::Balanced, true),
        (AutonomyLevel::Autonomous, false),
    ] {
        let rig = Rig::new(vec![
            calls(vec![call(
                "d",
                DISPATCH_SPECIALIST,
                json!({
                    "specialist": "sprite-artist",
                    "title": "Draw the hero",
                    "task": "Draw the hero's idle frames"
                }),
            )]),
            reply("Asked."),
        ])
        .settings(at(level));
        for kind in game_kind_defs() {
            rig.store.inner.save_kind(&kind).unwrap();
        }
        let artist = agent("sprite-artist", &["sprite"], &["sprite"], "muse-image-1.0");
        rig.store.inner.save_specialist(&artist).unwrap();
        rig.backend.inner.on_models(Ok(snapshot().0));
        let mut h = rig.start();
        let conversation = h.open();
        h.say(&conversation, "Draw the hero");
        match asks {
            true => {
                let question = h.question();
                assert!(
                    question.prompt.contains("Draw the hero"),
                    "{}",
                    question.prompt
                );
            }
            false => {
                h.task_started();
            }
        }
        h.stop();
    }
}

#[test]
fn the_project_agent_and_every_agent_run_hear_the_media_section() {
    let rig = Rig::new(vec![
        calls(vec![call(
            "d",
            DISPATCH_SPECIALIST,
            json!({
                "specialist": "sprite-artist",
                "title": "Draw the hero",
                "task": "Draw the hero's idle frames"
            }),
        )]),
        reply("Started."),
    ])
    .settings(at(AutonomyLevel::Autonomous));
    for kind in game_kind_defs() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    let artist = agent("sprite-artist", &["sprite"], &["sprite"], "muse-image-1.0");
    rig.store.inner.save_specialist(&artist).unwrap();
    let (models, providers, order) = snapshot();
    rig.backend.inner.on_models(Ok(models));
    rig.backend.inner.on_providers(Ok((providers, order)));
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Draw the hero");
    h.task_started();
    let request = &h.requests(1)[0];
    let media = request
        .context
        .iter()
        .find(|region| region.name.as_str() == "media")
        .expect("a media region");
    let text = format!("{media:?}");
    assert!(text.contains("image/*"), "{text}");
    // The project's agent gets the section as an input of its own.
    let started = &h.rig.backend.wait_started(1)[0];
    assert!(
        started.graph["inputs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|input| input["name"] == "media")
    );
    let given = started
        .context
        .iter()
        .find(|(name, _)| name == "media")
        .map(|(_, text)| text.clone())
        .unwrap();
    assert!(given.contains("Never make media"), "{given}");
    h.stop();
}

/// A caller for an agent the project starts with, in `conversation`.
fn starting_caller(conversation: &polywright_core::ConversationId) -> crate::tasks::Caller {
    let agent: polywright_backend::tools::ProposedAgent = serde_json::from_value(json!({
        "id": "sprite-artist",
        "name": "Sprite Artist",
        "purpose": "Draws the sprites",
        "why": "the game needs art",
        "produces": [{"kind": "sprite"}],
    }))
    .unwrap();
    crate::tasks::Caller {
        conversation: conversation.clone(),
        call: "proposal".to_string(),
        after: crate::tasks::After::Starting(Box::new(agent)),
    }
}

fn creator_record(status: TaskStatus) -> TaskRecord {
    TaskRecord {
        specialist: "agent-creator".to_string(),
        status,
        ..coder_task("design")
    }
}

#[test]
fn a_starting_agent_whose_design_keeps_failing_is_named_in_its_notice() {
    let rig = game(json!({}), AutonomyLevel::Autonomous);
    let unit = rig.unit();
    let conversation = polywright_core::ConversationId("conv_start".to_string());
    let caller = starting_caller(&conversation);
    unit.service.state().conversations.insert(
        conversation.clone(),
        crate::conversation::Conversation::default(),
    );
    let agent = match &caller.after {
        crate::tasks::After::Starting(agent) => agent.create_args(),
        _ => unreachable!(),
    };
    let broken = TaskResult {
        summary: "not a design".to_string(),
        ..TaskResult::default()
    };
    let record = creator_record(TaskStatus::Succeeded);
    for _ in 0..3 {
        unit.service.designed(
            &caller,
            (&agent, Some("sprite-artist")),
            (&record, false),
            &broken,
        );
    }
    // Twice it went back, with the agent's own brief; then the user heard.
    let started = unit.rig.backend.wait_started(2);
    assert!(
        started[0]
            .instructions
            .contains("Give it the id \"sprite-artist\"")
    );
    let transcript = unit.rig.store.transcript(&conversation);
    let notices: Vec<String> = transcript
        .iter()
        .filter_map(|record| match record {
            polywright_core::store::TranscriptRecord::Message { message } => match &message.content
            {
                MessageContent::Notice { text, .. } => Some(text.clone()),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert!(
        notices
            .last()
            .unwrap()
            .starts_with("The Sprite Artist agent couldn't be set up: its design still had problems after 3 tries"),
        "{notices:?}"
    );
}

#[test]
fn a_design_that_cannot_go_back_says_so_at_once() {
    // Without project state no task can start, so the first problem is the
    // last.
    let rig = Rig::new(Vec::new()).without_state();
    let unit = rig.unit();
    let conversation = polywright_core::ConversationId("conv_start".to_string());
    let caller = starting_caller(&conversation);
    unit.service.state().conversations.insert(
        conversation.clone(),
        crate::conversation::Conversation::default(),
    );
    let agent = match &caller.after {
        crate::tasks::After::Starting(agent) => agent.create_args(),
        _ => unreachable!(),
    };
    let broken = TaskResult {
        summary: "not a design".to_string(),
        ..TaskResult::default()
    };
    unit.service.designed(
        &caller,
        (&agent, Some("sprite-artist")),
        (&creator_record(TaskStatus::Succeeded), false),
        &broken,
    );
    assert!(unit.rig.backend.started().is_empty());
}

#[test]
fn a_check_that_fails_is_not_sent_back() {
    let rig = game(
        asked("sprites", &["sprite"], &["sprite"]),
        AutonomyLevel::Autonomous,
    );
    rig.backend
        .inner
        .on_validate_graph(Err(polywright_backend::BackendError::Transport(
            "reset".into(),
        )));
    let mut h = designing(rig, &sprite_artist());
    let notice = h.message("the failure", &|c| {
        matches!(c, MessageContent::Notice { .. })
    });
    let MessageContent::Notice { text, .. } = notice.content else {
        unreachable!()
    };
    assert!(
        text.starts_with("Could not check the design with the task runner"),
        "{text}"
    );
    h.stop();
}

#[test]
fn a_held_dispatch_waits_again_for_its_next_stage_or_says_why_it_cannot_run() {
    // An agent that reads binary meshes, then speaks: two stages, two
    // providers.
    let graph = json!({
        "entry": "inspect",
        "edges": [{"from": "inspect", "to": "speak"}],
        "layout": {"regions": [
            {"name": "task", "kind": "pinned"},
            {"name": "meshes", "accepts": ["model/gltf-binary"]}
        ]},
        "stages": [
            {"name": "inspect", "tools": ["read_file"], "layout": {"regions": [{"name": "meshes", "accepts": ["model/gltf-binary"]}]}, "model": {"models": [{"provider": "acme", "model": "mesh-1"}]}},
            {"name": "speak", "mode": "output", "require_output": true, "allow_complete": true, "tools": ["submit_output"],
             "model": {"models": [{"provider": "voices", "model": "voice-1"}]},
             "output_routing": {"audio/*": "task"}}
        ]
    });
    let reader = |on: bool| polywright_core::capability::ModelInfo {
        provider: "acme".to_string(),
        model: "mesh-1".to_string(),
        display_name: None,
        input_types: vec!["model/*".to_string()],
        output_types: vec!["text/*".to_string()],
        supports_tools: true,
        context_window: None,
        configured: on,
        pricing: None,
    };
    let voice = polywright_core::capability::ModelInfo {
        provider: "voices".to_string(),
        model: "voice-1".to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string()],
        output_types: vec!["audio/*".to_string()],
        supports_tools: true,
        context_window: None,
        configured: false,
        pricing: None,
    };
    for kinds_fail in [false, true] {
        let rig = Rig::new(vec![
            calls(vec![call(
                "d",
                DISPATCH_SPECIALIST,
                json!({
                    "specialist": "narrator",
                    "title": "Narrate the mesh report",
                    "task": "Read the meshes and narrate"
                }),
            )]),
            reply("Waiting."),
            reply("Told them."),
        ])
        .settings(at(AutonomyLevel::Autonomous));
        let mut narrator = agent("narrator", &[], &[], "muse-spark-1.3");
        narrator.graph = graph.clone();
        narrator.needs = vec![polywright_core::capability::ContentNeed {
            purpose: None,
            mime: "model/gltf-binary".to_string(),
            direction: Direction::Read,
            why: "it reads the meshes".to_string(),
        }];
        rig.store.inner.save_specialist(&narrator).unwrap();
        let providers = vec![
            super::routing::acme(false),
            polywright_core::capability::ProviderInfo {
                id: "voices".to_string(),
                name: "Voices".to_string(),
                auth: polywright_core::capability::ProviderAuth::ApiKey,
                configured: false,
            },
        ];
        // The Project Agent's first turn reads the catalog for its models.
        rig.backend
            .inner
            .on_models(Ok(vec![reader(false), voice.clone()]))
            .on_models(Ok(vec![reader(false), voice.clone()]))
            .on_models(Ok(vec![reader(true), voice.clone()]));
        rig.backend.inner.on_providers(Ok((
            providers,
            vec!["acme".to_string(), "voices".to_string()],
        )));
        let mut h = rig.start();
        let conversation = h.open();
        h.say(&conversation, "Narrate");
        let (request, status) = super::routing::needed(&mut h);
        let CapabilityStatus::NeedsProvider { offer } = status else {
            unreachable!("{status:?}")
        };
        assert_eq!(offer.provider.id, "acme");
        if kinds_fail {
            h.rig.store.fail.set("load_kinds");
        }
        h.send(Command::ConnectProvider {
            request,
            how: polywright_core::capability::ConnectHow::ApiKey {
                provider: "acme".to_string(),
                get_key_url: None,
                steps: Vec::new(),
            },
            key: Some(polywright_core::Secret::new("sk-acme".to_string())),
        });
        match kinds_fail {
            false => {
                let (_, status) = super::routing::needed(&mut h);
                let CapabilityStatus::NeedsProvider { offer } = status else {
                    unreachable!("{status:?}")
                };
                assert_eq!(offer.provider.id, "voices");
            }
            true => {
                // Its call heard it was held; why it cannot run comes later.
                let (text, is_error) = call_result(&mut h, "Waiting.", "d");
                assert!(!is_error);
                assert!(text.starts_with("Held: "), "{text}");
                h.message(
                    "the reply",
                    &|c| matches!(c, MessageContent::Text { text: t } if t == "Told them."),
                );
                let request = h.rig.reasoner.requests().last().unwrap().clone();
                let polywright_backend::TurnItem::User { text, .. } = last_item(&request) else {
                    unreachable!("{request:?}")
                };
                assert!(
                    text.starts_with(
                        "About “Narrate the mesh report”, which waited for a model: PolyWright \
                         couldn't read this project's kinds"
                    ),
                    "{text}"
                );
            }
        }
        h.stop();
    }
}

#[test]
fn a_write_fence_still_holds_with_no_result() {
    let rig = Rig::new(Vec::new()).with_lander();
    for kind in game_kind_defs() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    rig.backend.inner.on_models(Ok(snapshot().0));
    let lander = rig.fs_lander.clone().unwrap();
    let unit = rig.unit();
    let workspace =
        polywright_core::landing::Lander::open(lander.as_ref(), &TaskId("t3".into())).unwrap();
    std::fs::create_dir_all(workspace.dir.join("art/sprites")).unwrap();
    std::fs::create_dir_all(workspace.dir.join("src")).unwrap();
    std::fs::write(workspace.dir.join("art/sprites/hero.txt"), b"@@").unwrap();
    std::fs::write(workspace.dir.join("src/a.cpp"), b"a").unwrap();
    std::fs::write(workspace.dir.join("src/b.cpp"), b"b").unwrap();
    let mut task = coder_task("t3");
    task.result = None;
    task.landing = Some(polywright_core::task::TaskLanding {
        fence: Some(vec![
            "art/sprites/hero.txt".to_string(),
            "src/a.cpp".to_string(),
        ]),
        ..Default::default()
    });
    unit.service.settle(&mut task);
    let root = &unit.rig.project.root;
    assert!(root.join("src/a.cpp").exists());
    assert!(!root.join("src/b.cpp").exists(), "outside the fence");
    assert!(root.join("art/sprites/hero.txt").exists(), "inside it");
}

#[test]
fn the_creator_hears_the_media_section_and_a_broken_unfit_file_is_warned_about() {
    let rig = Rig::new(Vec::new());
    for kind in game_kind_defs() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    let (models, providers, order) = snapshot();
    rig.backend.inner.on_models(Ok(models));
    rig.backend.inner.on_providers(Ok((providers, order)));
    // Two agents make sprites' pictures; they are named once.
    let artist = agent("sprite-artist", &[], &["sprite", "spell"], "muse-image-1.0");
    rig.store.inner.save_specialist(&artist).unwrap();
    let unit = rig.unit();
    let text = unit.service.resolved_models();
    assert!(text.contains("Made by sprite-artist."), "{text}");
    assert!(!text.contains("Routing rules"), "{text}");
    // Unfit marks that don't read are warned about, and routing goes on.
    let marker = unit.rig.project.root.join(MARKER_DIR);
    std::fs::create_dir_all(&marker).unwrap();
    std::fs::write(
        marker.join(polywright_core::capability::routing::UNFIT_FILE),
        "unfit = 1",
    )
    .unwrap();
    let render = polywright_core::capability::resolve::StageNeed {
        stage: "render".to_string(),
        reads: vec!["video/*".to_string()],
        ..Default::default()
    };
    let snapshot = snapshot();
    let routed = unit
        .service
        .route_stages(&[render.clone(), render], Scope::Agent, &snapshot);
    assert_eq!(routed.len(), 2);
    let warnings = unit
        .events()
        .into_iter()
        .filter(|event| matches!(event, Event::Notice { text, .. } if text.contains("is not a list of unfit models")))
        .count();
    assert!(warnings >= 1);
    // A project whose kinds can't be read names no agents.
    unit.rig.store.fail.set("load_kinds");
    assert_eq!(unit.service.maker_line(&[]), "");
}

/// The reply `text`, then the result of the call `id`.
fn call_result(h: &mut Harness, text: &str, id: &str) -> (String, bool) {
    h.message(
        "the reply",
        &|c| matches!(c, MessageContent::Text { text: t } if t == text),
    );
    let requests = h.requests(2);
    result_of(requests.last().unwrap(), id)
}

#[cfg(unix)]
#[test]
fn an_old_project_table_that_cant_be_removed_is_warned_about_and_kept() {
    use polywright_core::capability::routing;
    use std::os::unix::fs::PermissionsExt;
    let rig = Rig::new(Vec::new());
    let marker = rig.project.root.join(MARKER_DIR);
    std::fs::create_dir_all(&marker).unwrap();
    std::fs::write(
        marker.join(routing::RETIRED_FILE),
        "[[rules]]\nmime = \"image/*\"\nmodels = [\"gpt-image-2\"]\nsource = \"auto\"\n",
    )
    .unwrap();
    let unit = rig.unit();
    // No marks to move, and a folder nothing can be removed from.
    std::fs::set_permissions(&marker, std::fs::Permissions::from_mode(0o555)).unwrap();
    unit.service.retire_routing();
    std::fs::set_permissions(&marker, std::fs::Permissions::from_mode(0o755)).unwrap();
    let warned = unit.events().into_iter().any(
        |e| matches!(e, Event::Notice { text, .. } if text.contains("Couldn't remove models.toml")),
    );
    assert!(warned);
    assert!(marker.join(routing::RETIRED_FILE).exists());
}
