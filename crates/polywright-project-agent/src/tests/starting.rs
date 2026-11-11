//! Setting a project up with its kinds, workflow and agents: a story
//! project and a game, proposed, accepted, saved, their agents designed and
//! their panels planned from them, and the proposals that can't be set up.
//! The fixtures may use any domain's words; what PolyWright ships may not.

use polywright_backend::tools::{CHECK_CAPABILITY, PROPOSE_PROJECT, ProposedAgent};
use polywright_backend::{BackendError, TaskRequest, TurnItem};
use polywright_core::capability::{CapabilityStatus, ModelInfo, ProviderInfo};
use polywright_core::conversation::{Answer, CreatorMode};
use polywright_core::setup::BackendStatus;
use polywright_core::store::{ItemStore, StateStore};
use polywright_core::task::{TaskRecord, TaskStatus};
use polywright_core::worker::InvokeAsk;
use polywright_core::{Command, Event, TaskId};
use serde_json::{Value, json};

use super::creator::{accept_proposal, creator_rig, project_agent_opened, start_creator};
use super::designer::with_designer;
use super::kinds::{artist_graph, brush, muse};
use super::routing::{acme, answer, needed};
use super::support::*;
use crate::panels::PANEL_DESIGNER;
use crate::starting::{AGENTS_HEADING, FIX_PROPOSAL, NOTHING_CAN};

/// A model on `acme`, not set up, that speaks.
fn voice() -> ModelInfo {
    ModelInfo {
        provider: "acme".to_string(),
        model: "voice-1".to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string()],
        output_types: vec!["audio/wav".to_string()],
        supports_tools: false,
        context_window: None,
        configured: false,
        pricing: None,
    }
}

/// Queue the catalog: Muse, a model that draws, and one that speaks on a
/// provider not set up.
fn catalog_once(rig: &Rig) {
    rig.backend
        .inner
        .on_models(Ok(vec![muse(), brush(), voice()]));
    let providers: Vec<ProviderInfo> = vec![acme(false)];
    rig.backend.inner.on_providers(Ok((providers, Vec::new())));
}

/// A story project's proposal: characters, shots, clips, lines and a
/// timeline; agents that draw, draft, render and voice them; and a command
/// that exports the cut.
fn story() -> Value {
    json!({
        "name": "Reel",
        "description": "Short films for a channel.",
        "kind": "short films",
        "tools": ["ffmpeg"],
        "rationale": "The user wants to make them here.",
        "autonomy": "guide_me",
        "starting_setup": "",
        "kinds": [
            {"id": "character", "name": "Character",
             "parts": [{"name": "sheet", "accepts": "image/*", "contract": "image@1", "spec": {"width": 64, "height": 64}}], "folder": "art/characters"},
            {"id": "shot", "name": "Shot", "description": "One framed moment.",
             "fields": [{"name": "title", "type": "string", "description": "Its title."},
                        {"name": "seconds", "type": "number", "default": "4", "minimum": 0.0, "unit": "seconds"}],
             "parts": [{"name": "frame", "accepts": "image/*", "contract": "image@1", "spec": {"width": 64, "height": 64}}],
             "refs": [{"name": "characters", "kind": "character", "many": true}],
             "folder": "/art/shots/"},
            {"id": "clip", "name": "Clip",
             "parts": [{"name": "video", "accepts": "video/*", "description": "The clip.", "contract": "video@1", "spec": {"width": 1920, "height": 1080}}],
             "refs": [{"name": "shot", "kind": "shot"}], "folder": "clips"},
            {"id": "line", "name": "Line", "parts": [{"name": "audio", "accepts": "audio/wav", "contract": "audio@1", "spec": {}}]},
            {"id": "timeline", "name": "Timeline",
             "fields": [{"name": "order", "type": "list"},
                        {"name": "notes", "type": "string", "multiline": true},
                        {"name": "beats", "type": "list", "multiline": true}],
             "parts": [{"name": "cut", "accepts": "video/mp4, video/quicktime", "contract": "video@1", "spec": {"width": 1920, "height": 1080}}],
             "refs": [{"name": "clips", "kind": "clip", "many": true}], "folder": "cuts"}
        ],
        "workflow": [
            {"step": "write the lines", "to": ["line"], "by": "project_agent"},
            {"step": "draw each shot", "from": ["character"], "to": ["shot"], "by": "agent",
             "who": "storyboard-artist"},
            {"step": "draft each clip", "from": ["shot"], "to": ["clip"], "by": "agent",
             "who": "drafter"},
            {"step": "render the clips", "from": ["clip"], "to": ["clip"], "by": "agent",
             "who": "renderer"},
            {"step": "voice the lines", "from": ["line"], "to": ["line"], "by": "agent",
             "who": "narrator"},
            {"step": "cut the timeline", "from": ["clip"], "to": ["timeline"], "by": "user"},
            {"step": "export the cut", "from": ["timeline"], "to": ["timeline"], "by": "command",
             "who": "ffmpeg"}
        ],
        "agents": [
            {"id": "storyboard-artist", "name": "Storyboard artist",
             "purpose": "Draws each shot's frame.", "consumes": [{"kind": "character"}],
             "produces": [{"kind": "shot", "slot": "frame"}], "read_only": true,
             "why": "Meta's models can't draw."},
            {"id": "drafter", "name": "Drafter", "purpose": "Drafts each clip.",
             "consumes": [{"kind": "shot"}], "produces": [{"kind": "clip", "slot": "video"}],
             "why": "Meta's models can't make video."},
            {"id": "renderer", "name": "Renderer", "purpose": "Renders the final clips.",
             "consumes": [{"kind": "clip"}], "produces": [{"kind": "clip"}],
             "why": "Meta's models can't make video."},
            {"id": "narrator", "name": "Narrator", "purpose": "Voices the lines.",
             "produces": [{"kind": "line", "slot": "audio"}], "why": "It speaks."}
        ]
    })
}

/// What the creator checks before proposing the story.
fn story_check() -> Value {
    json!({"needs": [
        {"mime": "image/png", "direction": "write"},
        {"mime": "video/*", "direction": "write", "why": "it drafts clips"},
        {"mime": "audio/wav", "direction": "write"}
    ]})
}

/// The started tasks of `specialist`, by their requests.
fn of(h: &Harness, specialist: &str) -> Vec<TaskRequest> {
    h.rig
        .backend
        .started()
        .into_iter()
        .filter(|request| request.specialist == specialist)
        .collect()
}

/// The context `name` of `request`.
fn input(request: &TaskRequest, name: &str) -> String {
    request
        .context
        .iter()
        .find(|(known, _)| known == name)
        .map(|(_, text)| text.clone())
        .unwrap_or_else(|| panic!("no {name}"))
}

/// The story, accepted: the creator checks what models can make, proposes
/// it, and the user accepts. Returns the harness once its four agent
/// creators have started (the panel designer waits for the agents), with
/// the proposal's question.
fn accepted_story() -> (Harness, String) {
    let rig = with_designer(creator_rig(vec![
        calls(vec![call("cap", CHECK_CAPABILITY, story_check())]),
        calls(vec![call("p", PROPOSE_PROJECT, story())]),
    ]));
    catalog_once(&rig);
    catalog_once(&rig);
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "Short films, made here");
    // Nothing known makes video, so the scout is asked to find a provider;
    // Acme AI makes the audio, so it is offered.
    let (_, status) = needed(&mut h);
    assert!(matches!(status, CapabilityStatus::Unknown));
    let (_, status) = needed(&mut h);
    assert!(matches!(status, CapabilityStatus::NeedsProvider { .. }));
    let question = h.question();
    h.send(Command::AnswerQuestion {
        conversation: creator,
        question: question.id,
        answer: Answer::Option(0),
    });
    project_agent_opened(&mut h);
    h.rig.backend.wait_started(4);
    (h, question.prompt)
}

#[test]
fn a_story_project_keeps_its_kinds_designs_its_agents_and_plans_editors_from_them() {
    let (mut h, prompt) = accepted_story();

    // The creator heard which content a model the user can reach makes.
    let checked = &h.requests(2)[1];
    let (words, failed) = result_of(checked, "cap");
    assert!(!failed);
    assert!(words.contains("- write image/png: brush-1, which the user has set up, can"));
    assert!(words.contains("- write video/* (it drafts clips): nothing PolyWright knows of can."));
    assert!(words.contains("but Acme AI has one. PolyWright is offering to connect it"));
    assert!(words.ends_with(NOTHING_CAN), "{words}");

    // The question says what it keeps, how its work flows, its agents, and
    // which of them can't run yet.
    for part in [
        "What it keeps:\n- Character: sheet (image/*)\n- Shot: frame (image/*); links characters",
        "- Line: audio (audio/wav)\n- Timeline: cut (video/mp4, video/quicktime); links clips",
        "How the work flows:\n- write the lines:  -> line, by the Project Agent\n- draw each \
         shot: character -> shot, by the agent storyboard-artist",
        "- cut the timeline: clip -> timeline, by the user\n- export the cut: timeline -> \
         timeline, by a command: ffmpeg",
        "Its agents:\n- Storyboard artist: Draws each shot's frame.",
        "Can't run yet:\n- Drafter: no model you've set up can write video/* (it makes a \
         clip's video); nothing PolyWright knows of can yet.",
        "- Narrator: no model you've set up can write audio/wav (it makes a line's audio); \
         Acme AI has a model that can, once you connect it.",
        "Each of its agents is designed for it",
    ] {
        assert!(prompt.contains(part), "{part}\n\n{prompt}");
    }
    assert!(
        !prompt.contains("- Storyboard artist: no model"),
        "{prompt}"
    );

    // Its kinds are saved first, with their folders.
    let saved = h.rig.store.inner.load_kinds().unwrap();
    let mut kinds: Vec<String> = saved.iter().map(|kind| kind.id.to_string()).collect();
    kinds.sort();
    assert_eq!(kinds, ["character", "clip", "line", "shot", "timeline"]);
    // Prose is edited in a tall box; a list is not prose, whatever it says.
    let timeline = saved
        .iter()
        .find(|kind| kind.id.as_str() == "timeline")
        .unwrap();
    assert_eq!(
        timeline.fields,
        Some(json!({"type": "object", "properties": {
            "order": {"type": "array", "items": {"type": "string"}},
            "notes": {"type": "string", "format": "textarea"},
            "beats": {"type": "array", "items": {"type": "string"}}
        }, "x-order": ["notes", "order", "beats"]}))
    );
    let shot = saved
        .into_iter()
        .find(|kind| kind.id.as_str() == "shot")
        .unwrap();
    assert_eq!(
        shot.fields,
        Some(json!({"type": "object", "properties": {
            "title": {"type": "string", "description": "Its title."},
            "seconds": {"type": "number", "default": 4, "minimum": 0, "format": "unit:seconds"}
        }, "x-order": ["title", "seconds"]}))
    );
    assert_eq!(shot.layout.unwrap().folder, "art/shots");
    let root = h.rig.project.root.clone();
    for folder in ["art/characters", "art/shots", "clips", "cuts"] {
        assert!(root.join(folder).is_dir(), "{folder}");
    }
    let record = h.rig.store.inner.load_creation().unwrap().unwrap();
    assert!(record.workflow.unwrap().contains("- export the cut"));

    // One agent creator task per agent, each with what it consumes and
    // produces and the id the panels name it by.
    let creators = of(&h, "agent-creator");
    assert_eq!(creators.len(), 4);
    let artist = creators
        .iter()
        .find(|request| request.title == "Design the Storyboard artist agent")
        .unwrap();
    for part in [
        "Draws each shot's frame.\n\nWhy it needs an agent of its own: Meta's models can't draw.",
        "It only reads: yes",
        "Kinds it consumes: character.\nKinds it produces: shot (its frame).",
        "Give it the id \"storyboard-artist\" and the name \"Storyboard artist\"",
    ] {
        assert!(
            artist.instructions.contains(part),
            "{}",
            artist.instructions
        );
    }
    assert!(input(artist, "kinds").contains("- shot (Shot): One framed moment."));
    // Each hears the media its kinds say it makes, whether or not a model
    // the user has set up makes it yet: a brief that says "nothing beyond
    // text" designs an agent with no media stage.
    assert!(
        artist
            .instructions
            .contains("Content its model must handle: write image/* (it makes a shot's frame)."),
        "{}",
        artist.instructions
    );
    let narrator = creators
        .iter()
        .find(|request| request.title == "Design the Narrator agent")
        .unwrap();
    assert!(
        narrator
            .instructions
            .contains("Content its model must handle: write audio/wav (it makes a line's audio)."),
        "{}",
        narrator.instructions
    );

    // The panel designer waits for the agents: one it planned a button for
    // before it was saved would be rejected.
    h.sync();
    assert!(of(&h, PANEL_DESIGNER).is_empty());
    let artist = designing(&h, "Storyboard artist");
    h.rig.backend.inner.on_models(Ok(vec![muse(), brush()]));
    answer(
        &h,
        &artist,
        TaskStatus::Succeeded,
        &artist_draft("frame-maker"),
    );
    let (proposal, _, _) = proposed(&mut h);
    h.sync();
    assert!(of(&h, PANEL_DESIGNER).is_empty(), "a design awaits the OK");
    h.send(Command::AcceptSpecialist(proposal));
    for name in ["Drafter", "Renderer", "Narrator"] {
        let failed = TaskStatus::Failed {
            message: "no".to_string(),
        };
        answer(&h, &designing(&h, name), failed, "");
    }
    h.rig.backend.wait_started(5);

    // Once they are made or could not be, it plans from the kinds, the
    // agents and the workflow, with room for an editor per stage.
    let designer = &of(&h, PANEL_DESIGNER)[0];
    let kinds = input(designer, "kinds");
    assert!(kinds.contains("- shot fields: {"), "{kinds}");
    assert!(kinds.contains(AGENTS_HEADING), "{kinds}");
    // The agent it plans buttons for is saved, no longer being set up.
    assert!(
        kinds.contains(
            "- storyboard-artist (Storyboard artist): consumes character; produces shot (its \
             frame)"
        ),
        "{kinds}"
    );
    assert!(!kinds.contains("(being set up)"), "{kinds}");
    let workflow = input(designer, "workflow");
    assert!(workflow.contains("- export the cut: timeline -> timeline, by a command: ffmpeg"));
    // The agents in the workflow stand as they do now: the one made plainly,
    // the ones that failed as not available, with the steps they were to do.
    assert!(
        workflow.contains(
            "- storyboard-artist (Storyboard artist): consumes character; produces shot (its \
             frame): Draws each shot's frame."
        ),
        "{workflow}"
    );
    assert!(
        workflow.contains(
            "- drafter (Drafter): consumes shot; produces clip (its video) (not available: its \
             setup failed): Drafts each clip."
        ),
        "{workflow}"
    );
    assert!(
        workflow.contains(
            "- draft each clip: shot -> clip, by the agent drafter (not available: its setup \
             failed)"
        ),
        "{workflow}"
    );
    assert!(
        workflow.contains("- draw each shot: character -> shot, by the agent storyboard-artist\n"),
        "{workflow}"
    );
    assert!(!workflow.contains("being set up"), "{workflow}");
    assert!(input(designer, "scope").contains("at most 6"));
    h.stop();
}

/// The task of the agent creator designing `name`.
fn designing(h: &Harness, name: &str) -> TaskId {
    let title = format!("Design the {name} agent");
    let records: Vec<TaskRecord> = h.rig.store.inner.load_tasks().unwrap();
    records
        .into_iter()
        .find(|record| record.title == title)
        .unwrap()
        .id
}

/// Wait for the next proposed specialist; returns its proposal, its id and
/// what is wrong with it.
fn proposed(h: &mut Harness) -> (polywright_core::SpecialistProposalId, String, Vec<String>) {
    match h.next("a proposal", &|e| {
        matches!(e, Event::SpecialistProposed { .. })
    }) {
        Event::SpecialistProposed {
            proposal,
            specialist,
            issues,
        } => (proposal, specialist.id, issues),
        other => unreachable!("{other:?}"),
    }
}

/// The storyboard artist's design: it draws on the model that draws.
fn artist_draft(id: &str) -> String {
    super::routing::declared(json!({
        "id": id,
        "name": "Storyboard artist",
        "description": "Draws frames.",
        "read_only": false,
        "model_reason": "It draws.",
        "consumes": [{"kind": "character"}],
        "produces": [{"kind": "shot", "slot": "frame"}],
        "graph": artist_graph()
    }))
    .to_string()
}

#[test]
fn the_story_s_agents_are_saved_under_their_proposed_ids_or_say_why_not() {
    let (mut h, _) = accepted_story();

    // A design that can run is proposed under the id the proposal gave it,
    // and accepting it saves it.
    let artist = designing(&h, "Storyboard artist");
    h.rig.backend.inner.on_models(Ok(vec![muse(), brush()]));
    answer(
        &h,
        &artist,
        TaskStatus::Succeeded,
        &artist_draft("frame-maker"),
    );
    let (proposal, id, issues) = proposed(&mut h);
    assert_eq!(id, "storyboard-artist");
    assert!(issues.is_empty(), "{issues:?}");
    h.send(Command::AcceptSpecialist(proposal));
    h.next(
        "the agents",
        &|e| matches!(e, Event::Agents(list) if list.iter().any(|a| a.id == "storyboard-artist")),
    );
    let saved = h.rig.store.inner.load_specialists().unwrap();
    assert_eq!(saved[0].id, "storyboard-artist");

    // One whose creator failed says so in the Project Agent's conversation.
    let drafter = designing(&h, "Drafter");
    let failed = TaskStatus::Failed {
        message: "no".to_string(),
    };
    answer(&h, &drafter, failed, "");
    let notice = h.notice_message();
    assert!(
        notice.starts_with("The Drafter agent couldn't be set up: The agent creator"),
        "{notice}"
    );

    // One the user declines is left out, and the conversation says so.
    let renderer = designing(&h, "Renderer");
    h.rig.backend.inner.on_models(Ok(vec![muse(), brush()]));
    answer(&h, &renderer, TaskStatus::Succeeded, &artist_draft("x"));
    let (proposal, id, issues) = proposed(&mut h);
    assert_eq!((id.as_str(), issues.len()), ("renderer", 0));
    h.send(Command::DeclineSpecialist(proposal));
    let notice = h.notice_message();
    assert!(
        notice.starts_with("You declined the Storyboard artist agent, so it wasn't added."),
        "{notice}"
    );
    h.sync();
    assert_eq!(h.rig.store.inner.load_specialists().unwrap().len(), 1);

    // None of them answered the proposal's call again.
    let creator = h
        .rig
        .store
        .inner
        .load_creation()
        .unwrap()
        .unwrap()
        .interview;
    let results = crate::context::history(&h.rig.store.transcript(&creator))
        .into_iter()
        .filter(|item| matches!(item, TurnItem::ToolResult { id, .. } if id == "p"))
        .count();
    assert_eq!(results, 1);
    h.stop();
}

/// A game that exists already: its sprites are drawn, its levels are data.
fn game() -> Value {
    json!({
        "name": "Dungeon",
        "description": "A small dungeon crawler.",
        "kind": "a game",
        "tools": ["godot"],
        "rationale": "Its sprites and levels are here.",
        "autonomy": "autonomous",
        "starting_setup": "",
        "kinds": [
            {"id": "sprite", "name": "Sprite", "extends": "file",
             "parts": [{"name": "content", "accepts": "image/png", "contract": "image@1", "spec": {"width": 64, "height": 64}}], "folder": "art/sprites"},
            {"id": "level", "name": "Level", "parts": [{"name": "map", "accepts": "application/json", "contract": "data@1", "spec": {"schema": {"type": "object"}}}],
             "refs": [{"name": "sprites", "kind": "sprite", "many": true}], "folder": "levels"},
            {"id": "room", "name": "Room", "fields": [{"name": "name", "type": "string"}]}
        ],
        "workflow": [
            {"step": "draw sprites", "from": ["level"], "to": ["sprite"], "by": "agent", "who": "sprite-artist"},
            {"step": "lay out levels", "from": ["sprite"], "to": ["level"], "by": "project_agent"}
        ],
        "agents": [
            {"id": "sprite-artist", "name": "Sprite artist", "purpose": "Draws sprites for a level.",
             "consumes": [{"kind": "level"}], "produces": [{"kind": "sprite"}], "why": "It draws."}
        ]
    })
}

#[test]
fn a_game_that_exists_keeps_its_kinds_where_its_files_are_and_its_panels_edit_them() {
    let rig = Rig::new(vec![
        calls(vec![call("p", PROPOSE_PROJECT, game())]),
        reply("Added nothing."),
    ])
    .without_state();
    std::fs::create_dir_all(rig.project.root.join("art/sprites")).unwrap();
    // The catalog can't be read: the question just says nothing of it.
    rig.backend
        .inner
        .on_models(Err(BackendError::Unavailable("down".to_string())));
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::ExistingProject);
    let question = h.question();
    assert!(
        question
            .prompt
            .contains("What it keeps:\n- Sprite: content (image/png)")
    );
    assert!(
        question.prompt.contains("\n- Room\n"),
        "{}",
        question.prompt
    );
    assert!(!question.prompt.contains("Can't run yet"));
    h.send(Command::AnswerQuestion {
        conversation: creator,
        question: question.id,
        answer: Answer::Option(0),
    });
    project_agent_opened(&mut h);

    // Its kinds are saved, and no folder is made in a project that exists.
    let kinds = h.rig.store.inner.load_kinds().unwrap();
    assert_eq!(kinds.len(), 3);
    assert!(!h.rig.project.root.join("levels").exists());
    let creators = h.rig.backend.wait_started(1);
    assert!(
        creators[0]
            .instructions
            .contains("Kinds it consumes: level.\nKinds it produces: sprite.")
    );

    // The Project Agent never makes the panels: only the panel designer
    // does, and this build has none.
    h.sync();
    assert_eq!(h.rig.reasoner.request_count(), 1);
    h.stop();
}

#[test]
fn a_proposal_whose_kinds_agents_or_workflow_don_t_fit_is_sent_back() {
    let bad = json!({
        "name": "Mess",
        "description": "d",
        "kind": "k",
        "rationale": "r",
        "kinds": [
            {"id": "Bad Id", "name": "Bad"},
            {"id": "scene", "name": "Scene", "fields": [
                {"name": "title", "type": "string"}, {"name": "title", "type": "boolean"}]},
            {"id": "take", "name": "Take", "fields": [{"name": " ", "type": "integer"}]},
            {"id": "shot", "name": "Shot", "refs": [{"name": "cast", "kind": "Nope!"}]},
            {"id": "level", "name": "Level", "extends": "Not One"},
            {"id": "clip", "name": "Clip", "parts": [{"name": "video", "accepts": "nonsense"}]},
            {"id": "page", "name": "Page", "extends": " ", "folder": " / ",
             "parts": [{"name": "text", "accepts": "text/markdown", "contract": "text@1", "spec": {}}]}
        ],
        "workflow": [
            {"step": "haunt", "from": ["ghost"], "to": ["page"], "by": "agent", "who": "nobody"},
            {"step": "run it", "by": "command"},
            {"step": "read it", "from": ["page"], "by": "user"}
        ],
        "agents": [
            {"id": "coder", "name": "Coder", "purpose": "p", "why": "w"},
            {"id": "maker", "name": "Maker", "purpose": "p", "why": "w",
             "consumes": [{"kind": "ghost"}], "produces": [{"kind": "page", "slot": "nope"}]},
            {"id": "maker", "name": "Maker", "purpose": "p", "why": "w",
             "produces": [{"kind": "page", "slot": "text"}]}
        ]
    });
    let rig = creator_rig(vec![
        calls(vec![call("p", PROPOSE_PROJECT, bad)]),
        reply("I'll fix it."),
    ]);
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A mess");
    let (text, failed) = result_of(&h.requests(2)[1], "p");
    assert!(failed);
    assert!(text.starts_with(FIX_PROPOSAL), "{text}");
    for part in [
        "- The kind \"Bad Id\": \"Bad Id\" can't name a kind",
        "- The kind \"scene\": it has two fields named \"title\"",
        "- The kind \"take\": one of its fields has no name",
        "- The kind \"shot\": \"Nope!\" can't name a kind",
        "- The kind \"level\": \"Not One\" can't name a kind",
        "- the kind \"clip\" can't be used: its part \"video\": \"nonsense\" is not a mime pattern",
        "- The agent \"coder\": its id \"coder\" is a built-in specialist's.",
        "- The agent \"maker\" names ghost, which none of the kinds has.",
        "- The agent \"maker\" names page.nope, which none of the kinds has.",
        "- Two agents are called \"maker\".",
        "- The step \"haunt\" names the kind \"ghost\", which isn't one of the kinds.",
        "- The step \"haunt\" needs `who`",
        "- The step \"run it\" needs `who`",
    ] {
        assert!(text.contains(part), "{part}\n\n{text}");
    }
    assert!(!text.contains("\"page\""), "{text}");
    assert!(!text.contains("\"read it\""), "{text}");
    assert_eq!(h.rig.store.inner.load_manifest().unwrap(), None);
    h.stop();
}

#[test]
fn agents_that_can_t_be_designed_and_folders_that_can_t_be_made_are_warned_about() {
    let rig = Rig::with(
        vec![
            calls(vec![call("p", PROPOSE_PROJECT, game())]),
            reply("Nothing."),
        ],
        Vec::new(),
        BackendStatus::NotInstalled {
            hint: "brew install leviath".to_string(),
        },
    )
    .without_state();
    // A file where a kind's folder goes.
    std::fs::create_dir_all(rig.project.root.join("art")).unwrap();
    std::fs::write(rig.project.root.join("art/sprites"), "not a folder").unwrap();
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A game");
    accept_proposal(&mut h, &creator);
    let folder = h.notice();
    assert!(
        folder.starts_with("Couldn't make the folder art/sprites: "),
        "{folder}"
    );
    let agent = h.notice();
    assert!(
        agent.starts_with("The Sprite artist agent couldn't be designed: ")
            && agent.ends_with("Ask the Project Agent to design it when you're ready."),
        "{agent}"
    );
    project_agent_opened(&mut h);
    h.stop();
}

#[test]
fn a_panel_that_starts_an_agent_still_being_set_up_says_so() {
    let unit = Rig::new(Vec::new()).unit();
    unit.service.open_conversation();
    let agent: ProposedAgent = serde_json::from_value(json!({
        "id": "sprite-artist", "name": "Sprite artist", "purpose": "p", "why": "w"
    }))
    .unwrap();
    unit.service
        .state()
        .starting_agents
        .insert(agent.id.clone(), agent);
    let ask = |agent: &str| InvokeAsk {
        agent: agent.to_owned(),
        prompt: String::new(),
        items: Vec::new(),
        region: None,
        halo: None,
        ..InvokeAsk::default()
    };
    let waiting = unit
        .service
        .invoke_once("board", "Board", &ask("sprite-artist"));
    assert_eq!(
        waiting.unwrap_err().said,
        "The Sprite artist agent is still being set up: it is being designed, or waits for you \
         to accept it. Try again once it's added."
    );
    let unknown = unit.service.invoke_once("board", "Board", &ask("nobody"));
    assert!(
        unknown
            .unwrap_err()
            .said
            .starts_with("There is no specialist called \"nobody\"")
    );
}

#[test]
fn kinds_that_can_t_be_saved_leave_the_project_unmade() {
    let rig = creator_rig(vec![
        calls(vec![call("p", PROPOSE_PROJECT, game())]),
        reply("Let me try again."),
    ]);
    rig.store.fail.set("save_kind");
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A game");
    accept_proposal(&mut h, &creator);
    let (text, failed) = result_of(&h.requests(2)[1], "p");
    assert!(failed);
    assert!(text.starts_with("Could not create .polywright/"), "{text}");
    assert!(h.rig.store.inner.load_kinds().unwrap().is_empty());
    h.stop();
}
