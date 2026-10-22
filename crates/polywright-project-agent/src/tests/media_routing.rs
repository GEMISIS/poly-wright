//! Models chosen in code, end to end, on the game project that went wrong:
//! the agent creator's designs repaired and routed, sent back while they
//! have problems, the routing tables, media held back at landing, and
//! spending under each autonomy level.

use std::path::PathBuf;

use chrono::Utc;
use polywright_backend::tools::{CREATE_SPECIALIST, DISPATCH_SPECIALIST};
use polywright_core::capability::resolve::Scope;
use polywright_core::capability::routing::{RouteRule, RoutingLevel, RuleSource};
use polywright_core::capability::{CapabilityStatus, Direction};
use polywright_core::conversation::{MessageContent, NoticeTone};
use polywright_core::decision::AutonomyLevel;
use polywright_core::settings::{SettingsStore, UserSettings};
use polywright_core::specialist::{Continuation, ProjectSpecialist};
use polywright_core::store::{ItemStore, StateStore};
use polywright_core::task::{TaskDisposition, TaskRecord, TaskResult, TaskStatus};
use polywright_core::{Command, Event, MARKER_DIR, Subject, TaskId};
use serde_json::{Value, json};

use super::routing::answer;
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
fn game(args: Value, level: AutonomyLevel) -> Rig {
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

fn asked(id: &str, consumes: &[&str], produces: &[&str]) -> Value {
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
fn designing(rig: Rig, draft: &Value) -> Harness {
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Set up the game's agents");
    let task = h.task_started();
    answer(&h, &task, TaskStatus::Succeeded, &draft.to_string());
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
fn saved(h: &mut Harness, id: &str) -> ProjectSpecialist {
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
fn the_sprite_artist_s_broken_draft_is_repaired_routed_and_saved_under_autonomous() {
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
    // Text and reading pictures stay on Muse Spark; drawing goes to Meta's
    // own image model. Meta's own API comes first for both, the bare name
    // behind it as the fallback.
    assert_eq!(
        stage_model(&artist, 0),
        json!({"allow_user_default": false, "models": [
            {"provider": "meta", "model": "muse-spark-1.3"},
            {"model": "muse-spark-1.3"}
        ]})
    );
    assert_eq!(
        stage_model(&artist, 1)["models"],
        json!([
            {"provider": "meta", "model": "muse-image-1.0"},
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
            .contains("render runs on Meta's muse-image-1.0, through Meta's own API first"),
        "{}",
        artist.model_reason
    );
    let needs: Vec<(&str, Direction)> = artist
        .needs
        .iter()
        .map(|need| (need.mime.as_str(), need.direction))
        .collect();
    assert_eq!(
        needs,
        [("image/*", Direction::Read), ("image/*", Direction::Write)]
    );
    // The choice is recorded in the project's routing table for the user.
    let table =
        polywright_core::capability::routing::load(&h.rig.project.root.join(MARKER_DIR)).unwrap();
    assert_eq!(table.rules.len(), 2, "{table:?}");
    let made = table
        .find("image/*", Direction::Write, Scope::Agent)
        .unwrap();
    assert_eq!(
        (made.models.clone(), made.source),
        (
            vec![
                "meta/muse-image-1.0".to_string(),
                "muse-image-1.0".to_string()
            ],
            RuleSource::Auto
        )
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
    // Every stage reads those pictures, which Muse Spark does.
    for stage in 0..3 {
        assert_eq!(
            stage_model(&specialist, stage)["models"],
            json!([
                {"provider": "meta", "model": "muse-spark-1.3"},
                {"model": "muse-spark-1.3"}
            ])
        );
    }
    assert!(
        specialist.model_reason.contains("Muse Spark"),
        "{}",
        specialist.model_reason
    );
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
        assert!(
            text.contains(&format!("try {round} of 2")) && text.contains("no tool named paint"),
            "{text}"
        );
        let request = h.rig.backend.started().pop().unwrap();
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
            &sprite_artist().to_string(),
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
        &sprite_artist().to_string(),
    );
    let artist = saved(&mut h, "sprite-artist");
    assert_eq!(
        stage_model(&artist, 1)["models"],
        json!([
            {"provider": "meta", "model": "muse-image-1.0"},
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
    let clips = saved(&mut h, "clip-maker");
    assert_eq!(
        stage_model(&clips, 1)["models"],
        json!([{"provider": "google", "model": "veo-3.1-fast"}])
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
        created_at: Utc::now(),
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
    }
}

#[test]
fn a_coder_s_hand_written_sprite_is_held_back_and_the_note_names_the_artist() {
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
    write("src/main.cpp", b"int main() { return 0; }\n");
    let mut task = coder_task("t1");
    unit.service.settle(&mut task);
    let root = &unit.rig.project.root;
    assert!(root.join("src/main.cpp").exists(), "code lands");
    assert!(
        !root.join("art/sprites/hero.ppm").exists(),
        "the sprite is held back"
    );
    assert!(
        !root.join("art/sprites/hero.txt").exists(),
        "so is the ASCII art"
    );
    let notes = &task.result.as_ref().unwrap().notes;
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert_eq!(
        notes[0],
        "art/sprites/hero.ppm wasn't kept: sprite files are image/* made by a model, and \
         coder's models can't make that. sprite files are made by sprite-artist \
         (muse-image-1.0); dispatch it instead."
    );
    let notice = unit.events().into_iter().find_map(|event| match event {
        Event::Notice { text, .. } if text.contains("wasn't kept") => Some(text),
        _ => None,
    });
    assert!(
        notice
            .unwrap()
            .starts_with("“Build the level”: art/sprites/hero.ppm")
    );
}

#[test]
fn a_folder_keeper_lands_and_the_note_names_the_artist_being_set_up() {
    let rig = Rig::new(Vec::new()).with_lander();
    for kind in game_kind_defs() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    rig.backend.inner.on_models(Ok(snapshot().0));
    let lander = rig.fs_lander.clone().unwrap();
    let unit = rig.unit();
    let starting = polywright_backend::tools::ProposedAgent {
        id: "sprite-artist".to_string(),
        name: "Sprite Artist".to_string(),
        purpose: "Makes the sprites.".to_string(),
        consumes: Vec::new(),
        produces: vec![polywright_core::kind::KindRef {
            kind: polywright_core::kind::KindId::new("sprite").unwrap(),
            slot: None,
        }],
        read_only: false,
        why: "Pictures.".to_string(),
    };
    unit.service
        .state()
        .starting_agents
        .insert(starting.id.clone(), starting);
    let workspace =
        polywright_core::landing::Lander::open(lander.as_ref(), &TaskId("t3".into())).unwrap();
    std::fs::create_dir_all(workspace.dir.join("art/sprites")).unwrap();
    std::fs::write(workspace.dir.join("art/sprites/.keep"), b"").unwrap();
    std::fs::write(
        workspace.dir.join("art/sprites/hero.ppm"),
        b"P3\n1 1\n255\n0 0 0\n",
    )
    .unwrap();
    let mut task = coder_task("t3");
    unit.service.settle(&mut task);
    let root = &unit.rig.project.root;
    assert!(
        root.join("art/sprites/.keep").exists(),
        "the folder is kept"
    );
    assert!(!root.join("art/sprites/hero.ppm").exists());
    let notes = &task.result.as_ref().unwrap().notes;
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        notes[0].ends_with(
            "sprite files are made by sprite-artist (being set up); dispatch it instead."
        ),
        "{notes:?}"
    );
}

#[test]
fn a_picture_from_a_model_that_makes_pictures_lands_unless_its_bytes_lie() {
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
        polywright_core::landing::Lander::open(lander.as_ref(), &TaskId("t2".into())).unwrap();
    let png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0];
    std::fs::create_dir_all(workspace.dir.join("art/sprites")).unwrap();
    std::fs::write(workspace.dir.join("art/sprites/hero-frames-1.png"), png).unwrap();
    std::fs::write(workspace.dir.join("art/sprites/fake-frames-1.png"), b"@@@").unwrap();
    let mut task = coder_task("t2");
    task.specialist = "sprite-artist".to_string();
    unit.service.settle(&mut task);
    let root = &unit.rig.project.root;
    assert!(root.join("art/sprites/hero-frames-1.png").exists());
    assert!(!root.join("art/sprites/fake-frames-1.png").exists());
    let notes = &task.result.as_ref().unwrap().notes;
    assert!(
        notes[0].starts_with(
            "art/sprites/fake-frames-1.png wasn't kept: it is named as image/png but its bytes \
             aren't."
        ),
        "{notes:?}"
    );
}

fn video_rule(models: &[&str], scope: Scope) -> RouteRule {
    RouteRule {
        mime: " video/* ".to_string(),
        direction: Direction::Write,
        scope,
        models: models.iter().map(|m| m.to_string()).collect(),
        source: RuleSource::Auto,
        reason: "set in a test".to_string(),
        decided_at: Utc::now(),
    }
}

fn routing(h: &mut Harness) -> polywright_core::capability::routing::RoutingView {
    match h.next("the routing", &|e| matches!(e, Event::Routing(_))) {
        Event::Routing(view) => *view,
        other => unreachable!("{other:?}"),
    }
}

#[test]
fn the_routing_settings_connect_a_provider_leviath_supports() {
    use polywright_core::Secret;
    use polywright_core::capability::{ConnectHow, ConnectOutcome};
    use polywright_core::decision::Door;
    let rig = game(json!({}), AutonomyLevel::Balanced);
    rig.backend
        .inner
        .on_connect(Ok(ConnectOutcome::Done))
        .on_connect(Ok(ConnectOutcome::OpenInBrowser {
            url: "https://example.com/sign-in".to_string(),
        }))
        .on_connect(Err(polywright_backend::BackendError::Rejected(
            "That key was not accepted.".to_string(),
        )));
    let mut h = rig.start();
    let connected = |h: &mut Harness| match h.next("the connection", &|e| {
        matches!(e, Event::ProviderConnected(_))
    }) {
        Event::ProviderConnected(outcome) => outcome,
        other => unreachable!("{other:?}"),
    };
    h.send(Command::ConnectRouteProvider {
        how: ConnectHow::ApiKey {
            provider: "google".to_string(),
            get_key_url: None,
        },
        key: Some(Secret::new("g-key".to_string())),
    });
    let recorded = match h.next("the decision", &|e| matches!(e, Event::DecisionRecorded(_))) {
        Event::DecisionRecorded(record) => record,
        other => unreachable!("{other:?}"),
    };
    assert_eq!(recorded.door, Door::OneWay);
    assert_eq!(connected(&mut h), ConnectOutcome::Done);
    h.send(Command::ConnectRouteProvider {
        how: ConnectHow::SignIn {
            provider: "openai".to_string(),
        },
        key: None,
    });
    assert_eq!(
        connected(&mut h),
        ConnectOutcome::OpenInBrowser {
            url: "https://example.com/sign-in".to_string()
        }
    );
    h.send(Command::ConnectRouteProvider {
        how: ConnectHow::SignIn {
            provider: "openai".to_string(),
        },
        key: None,
    });
    let refused = h.refused(&Subject::Settings);
    assert_eq!(
        refused,
        "Couldn't connect openai: That key was not accepted."
    );
    // An endpoint or a script is never connected from Settings.
    h.send(Command::ConnectRouteProvider {
        how: ConnectHow::Endpoint {
            name: "gateway".to_string(),
            base_url: "https://example.com/v1".to_string(),
            models: Vec::new(),
            needs_key: false,
        },
        key: None,
    });
    assert_eq!(
        h.refused(&Subject::Settings),
        crate::model_routing::ONLY_KNOWN
    );
    h.stop();
}

#[test]
fn the_routing_tables_are_read_set_and_cleared_at_both_levels() {
    let rig = game(json!({}), AutonomyLevel::Balanced);
    let mut h = rig.start();
    h.send(Command::LoadRouting);
    assert_eq!(routing(&mut h), Default::default());
    h.send(Command::SetRouteRule {
        level: RoutingLevel::Project,
        rule: video_rule(&["google/veo-3.1-fast", " "], Scope::Agent),
    });
    let view = routing(&mut h);
    let rule = &view.project.rules[0];
    assert_eq!(
        (rule.mime.as_str(), rule.source, rule.models.clone()),
        (
            "video/*",
            RuleSource::User,
            vec!["google/veo-3.1-fast".to_string()]
        )
    );
    assert_eq!(view.effective[0].level, RoutingLevel::Project);
    // PolyWright's own work names Muse models only.
    h.send(Command::SetRouteRule {
        level: RoutingLevel::User,
        rule: video_rule(&["google/veo-3.1-fast"], Scope::InApp),
    });
    let refused = h.refused(&Subject::Settings);
    assert!(refused.contains("Meta's Muse models only"), "{refused}");
    h.send(Command::SetRouteRule {
        level: RoutingLevel::User,
        rule: video_rule(&["muse-spark-1.3"], Scope::InApp),
    });
    let view = routing(&mut h);
    assert_eq!(view.user.rules.len(), 1);
    assert_eq!(h.rig.settings.inner.load().unwrap().routing, view.user);
    h.send(Command::ClearRouteRule {
        level: RoutingLevel::Project,
        mime: "video/*".to_string(),
        direction: Direction::Write,
        scope: Scope::Agent,
    });
    assert!(routing(&mut h).project.rules.is_empty());
    h.send(Command::ListRouteCandidates {
        mime: "image/png".to_string(),
        direction: Direction::Write,
        scope: Scope::Agent,
    });
    match h.next("the candidates", &|e| {
        matches!(e, Event::RouteCandidates { .. })
    }) {
        Event::RouteCandidates {
            models, providers, ..
        } => {
            let ids: Vec<&str> = models.iter().map(|m| m.model.as_str()).collect();
            assert_eq!(ids, ["muse-image-1.0"]);
            assert_eq!(providers.len(), 1);
            assert_eq!(providers[0].id, "meta");
        }
        other => unreachable!("{other:?}"),
    }
    // A user table that can't be saved, and a catalog that can't be read,
    // are refused.
    h.rig.settings.fail.set("save");
    h.send(Command::ClearRouteRule {
        level: RoutingLevel::User,
        mime: "video/*".to_string(),
        direction: Direction::Write,
        scope: Scope::InApp,
    });
    assert!(
        h.refused(&Subject::Settings)
            .starts_with("Could not save your settings")
    );
    // The queued answer is used once more before the failure.
    h.rig
        .backend
        .inner
        .on_models(Err(polywright_backend::BackendError::Transport(
            "reset".into(),
        )));
    for _ in 0..2 {
        h.send(Command::ListRouteCandidates {
            mime: "image/png".to_string(),
            direction: Direction::Write,
            scope: Scope::Agent,
        });
    }
    assert!(
        h.refused(&Subject::Settings)
            .starts_with("Could not read which models")
    );
    h.stop();
}

#[test]
fn a_project_table_needs_project_state_and_a_readable_file() {
    let rig = Rig::new(Vec::new()).without_state();
    let mut h = rig.start();
    h.send(Command::SetRouteRule {
        level: RoutingLevel::Project,
        rule: video_rule(&["google/veo-3.1-fast"], Scope::Agent),
    });
    assert_eq!(h.refused(&Subject::Settings), crate::calls::NO_STATE);
    h.stop();
    let rig = Rig::new(Vec::new());
    let marker = rig.project.root.join(MARKER_DIR);
    std::fs::create_dir_all(&marker).unwrap();
    std::fs::write(marker.join("models.toml"), "rules = 1").unwrap();
    let unit = rig.unit();
    let (project, _) = unit.service.routing_tables();
    assert!(project.rules.is_empty());
    assert!(unit.events().iter().any(|event| matches!(event, Event::Notice { text, .. } if text.contains("is not a routing table"))));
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
    let mut artist = agent("sprite-artist", &["sprite"], &["sprite"], "muse-image-1.0");
    artist.graph["layout"] = json!({"regions": [{"name": "task", "kind": "pinned"}]});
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
    let started = &h.rig.backend.started()[0];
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
        unit.service
            .designed(&caller, (&agent, Some("sprite-artist")), &record, &broken);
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
        &creator_record(TaskStatus::Succeeded),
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
    // An agent that reads meshes, then speaks: two stages, two providers.
    let graph = json!({
        "layout": {"regions": [{"name": "task", "kind": "pinned"}]},
        "stages": [
            {"name": "inspect", "tools": ["read_file"], "model": {"models": [{"model": "muse-spark-1.3"}]}},
            {"name": "speak", "mode": "output", "tools": ["submit_output"],
             "model": {"models": [{"model": "muse-spark-1.3"}]},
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
        configured: on,
        pricing: None,
    };
    let voice = polywright_core::capability::ModelInfo {
        provider: "voices".to_string(),
        model: "voice-1".to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string()],
        output_types: vec!["audio/*".to_string()],
        supports_tools: false,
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
        ])
        .settings(at(AutonomyLevel::Autonomous));
        let mut narrator = agent("narrator", &[], &[], "muse-spark-1.3");
        narrator.graph = graph.clone();
        narrator.needs = vec![polywright_core::capability::ContentNeed {
            mime: "model/obj".to_string(),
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
        rig.backend
            .inner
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
                let (text, is_error) = call_result(&mut h, "Waiting.", "d");
                assert!(is_error);
                assert!(
                    text.starts_with("PolyWright couldn't read this project's kinds"),
                    "{text}"
                );
            }
        }
        h.stop();
    }
}

#[test]
fn a_refusal_lands_the_rest_inside_the_fence_even_with_no_result() {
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
    assert!(!root.join("art/sprites/hero.txt").exists());
}

#[test]
fn the_creator_hears_the_user_s_rules_and_a_broken_table_is_warned_about() {
    let rig = Rig::new(Vec::new());
    for kind in game_kind_defs() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    let (models, providers, order) = snapshot();
    rig.backend.inner.on_models(Ok(models));
    rig.backend.inner.on_providers(Ok((providers, order)));
    let mut rule = video_rule(&["muse-image-1.0"], Scope::Agent);
    rule.mime = "image/*".to_string();
    rule.source = RuleSource::User;
    rig.settings
        .inner
        .save(&UserSettings {
            routing: polywright_core::capability::routing::MediaRouting { rules: vec![rule] },
            ..UserSettings::default()
        })
        .unwrap();
    // Two agents make sprites' pictures; they are named once.
    let artist = agent("sprite-artist", &[], &["sprite", "spell"], "muse-image-1.0");
    rig.store.inner.save_specialist(&artist).unwrap();
    let unit = rig.unit();
    let text = unit.service.resolved_models();
    assert!(
        text.contains("- a stage that makes image/* runs on muse-image-1.0 (the user chose it)"),
        "{text}"
    );
    assert!(text.contains("Made by sprite-artist."), "{text}");
    // A project table that doesn't read is warned about, and a fresh pick is
    // not recorded over it.
    let marker = unit.rig.project.root.join(MARKER_DIR);
    std::fs::create_dir_all(&marker).unwrap();
    std::fs::write(marker.join("models.toml"), "rules = 1").unwrap();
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
    assert!(routed[0].record.is_some(), "{routed:?}");
    assert!(unit.service.store.exists());
    let warnings = unit
        .events()
        .into_iter()
        .filter(|event| matches!(event, Event::Notice { text, .. } if text.contains("is not a routing table")))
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

#[test]
fn a_launch_puts_meta_first_for_muse_when_meta_serves_it() {
    let graph = || {
        json!({"stages": [{"name": "plan", "model": {
            "models": [{"model": "muse-spark-1.3"}], "allow_user_default": false
        }}]})
    };
    let pinned = json!([
        {"provider": "meta", "model": "muse-spark-1.3"},
        {"model": "muse-spark-1.3"}
    ]);
    // Meta is set up and serves Muse Spark: Meta first, the bare name behind.
    let rig = Rig::new(Vec::new());
    let (models, providers, order) = crate::media::tests::snapshot();
    rig.backend.inner.on_models(Ok(models));
    rig.backend.inner.on_providers(Ok((providers, order)));
    let unit = rig.unit();
    let mut with_meta = graph();
    unit.service.meta_first(&mut with_meta);
    assert_eq!(with_meta["stages"][0]["model"]["models"], pinned);
    drop(unit);
    // Only a gateway serves it: the bare name alone.
    let rig = Rig::new(Vec::new());
    let (mut models, providers, order) = crate::media::tests::snapshot();
    models.retain(|model| model.provider != "meta");
    rig.backend.inner.on_models(Ok(models));
    rig.backend.inner.on_providers(Ok((providers, order)));
    let unit = rig.unit();
    let mut without = graph();
    unit.service.meta_first(&mut without);
    assert_eq!(without, graph());
    drop(unit);
    // What the task runner offers can't be read: the graph is left as it is.
    let rig = Rig::new(Vec::new());
    rig.backend
        .inner
        .on_models(Err(polywright_backend::BackendError::Transport(
            "reset".to_owned(),
        )));
    let unit = rig.unit();
    let mut unread = graph();
    unit.service.meta_first(&mut unread);
    assert_eq!(unread, graph());
}
