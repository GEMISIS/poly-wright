//! The agent maker end to end on the scripted backend: an agent one block
//! serves is set up as a hookup and then runs; a hookup that doesn't hold
//! continues the maker's run, twice at most, then is reported in full; an
//! agent no one block serves still goes to the agent creator; and a
//! hooked-up agent is listed, shown, proposed and removed as any agent is.

use polywright_backend::BackendError;

use crate::agent_design::SetUp;
use polywright_backend::fake::FakeBackendCall;
use polywright_backend::tools::{
    CREATE_SPECIALIST, DISPATCH_SPECIALIST, ProposeStructureArgs, ProposedAgent,
};
use polywright_backend::{InputValue, TaskEvent, TaskInput};
use polywright_context::testing::Seed;
use polywright_core::agent_page::{AgentPageCommand, AgentPageEvent};
use polywright_core::capability::{CapabilityStatus, Direction};
use polywright_core::conversation::{ConversationKind, CreatorMode, MessageContent};
use polywright_core::creation::{AgentOutcome, CreationRecord};
use polywright_core::decision::AutonomyLevel;
use polywright_core::hookup::Hookup;
use polywright_core::settings::UserSettings;
use polywright_core::specialist::{AgentSummary, ProjectSpecialist};
use polywright_core::store::StateStore;
use polywright_core::task::TaskStatus;
use polywright_core::{Command, ConversationId, Event, SpecialistProposalId, TaskId};
use polywright_testkit::wait_until;
use serde_json::{Value, json};

use super::following::running_in;
use super::hooked_agents::{
    continued, finish, handed, image_maker, input, landed, meta, saved, wait_continued,
};
use super::kinds::{muse, with_story};
use super::media_lands::{ended, passed};
use super::routing::answer;
use super::support::*;
use crate::agent_design::listed::HOOKED;
use crate::agent_design::{LOST, MAKE_CONTINUES};
use crate::first_step::{StructureProposal, structure_question};
use crate::specialists::{ANSWERED, RETRY};

const MAKER: &str = "agent-maker";
const RUN: &str = "agent-maker-1793005905-57702a5df581";
const IMAGE_BLOCK: &str = "polywright-make-image";

/// What the Project Agent asks for: an agent that draws a shot's frame.
fn asking() -> Value {
    json!({
        "purpose": "Draw each shot's frame in the film's look, from its title and its cast.",
        "read_only": false,
        "consumes": [{"kind": "character", "slot": "sheet"}],
        "produces": [{"kind": "shot", "slot": "frame"}],
    })
}

/// The frame artist, as the maker answers it.
fn frame_artist() -> Value {
    json!({
        "id": "frame-artist",
        "name": "Frame artist",
        "description": "Draws a shot's frame from its title and its cast.",
        "for": "shot",
        "blueprint": IMAGE_BLOCK,
        "inputs": {"context": ["shot.title"], "references": ["shot.characters.sheet"]},
        "with": {"instructions": "Wide cinematic frames, muted palette."},
        "outputs": {"image": "shot.frame"}
    })
}

/// The frame artist wired to a piece the shot lacks and to one of the
/// wrong type.
fn miswired() -> Value {
    let mut answer = frame_artist();
    answer["inputs"] = json!({"context": ["shot.plot"], "references": ["shot.title"]});
    answer
}

/// A rig whose Project Agent takes `steps`, on the story's kinds and items
/// with a text model and a picture model connected, the agent maker in its
/// catalog, and a real lander. The user lets the Project Agent decide.
fn rig_with(steps: Vec<Step>) -> Rig {
    let mut rig = Rig::new(steps)
        .settings(UserSettings {
            autonomy: AutonomyLevel::Autonomous,
            ..UserSettings::default()
        })
        .with_lander();
    rig.catalog = maker_catalog();
    with_story(&rig);
    rig.backend.inner.on_models(Ok(vec![muse(), image_maker()]));
    rig.backend.inner.on_providers(Ok(meta()));
    std::fs::create_dir_all(rig.project.root.join(".polywright")).unwrap();
    std::fs::write(rig.project.root.join(".polywright/project.toml"), "").unwrap();
    rig
}

/// A rig whose Project Agent calls create_specialist with `args`, then
/// says "Made.".
fn creating(args: Value) -> Rig {
    rig_with(vec![
        calls(vec![call("c", CREATE_SPECIALIST, args)]),
        reply("Made."),
    ])
}

/// Start `rig` and ask for the agent: the harness, its conversation and
/// the task that sets the agent up.
fn asked(rig: Rig) -> (Harness, ConversationId, TaskId) {
    let mut h = rig.start();
    let conversation = h.open();
    h.say(
        &conversation,
        "Set up an agent that draws the shots' frames",
    );
    let task = h.task_started();
    (h, conversation, task)
}

/// The maker's run of `task` answers with `hookup`.
fn answers(h: &Harness, task: &TaskId, hookup: &Value) {
    running_in(h, task, RUN, "wire");
    answer(h, task, TaskStatus::Succeeded, &hookup.to_string());
}

/// The create_specialist call's result, once the Project Agent replied.
fn result(h: &mut Harness) -> (String, bool) {
    h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: "Made.".to_string(),
        }
    });
    result_of(&h.requests(2)[1], "c")
}

/// The next list of the project's agents.
fn agents(h: &mut Harness) -> Vec<AgentSummary> {
    match h.next("the agents", &|e| matches!(e, Event::Agents(_))) {
        Event::Agents(list) => list,
        other => unreachable!("{other:?}"),
    }
}

/// The hookups the project has saved.
fn hookups(h: &Harness) -> Vec<Hookup> {
    h.rig.store.inner.load_hookups().unwrap()
}

/// The next answer to an agent's page.
fn page(h: &mut Harness) -> AgentPageEvent {
    match h.next("the agent's page", &|e| matches!(e, Event::AgentPage(_))) {
        Event::AgentPage(event) => event,
        other => unreachable!("{other:?}"),
    }
}

#[test]
fn an_agent_one_block_serves_is_hooked_up_by_the_maker_and_then_runs() {
    let rig = rig_with(vec![
        calls(vec![call("c", CREATE_SPECIALIST, asking())]),
        reply("Made."),
        calls(vec![call(
            "d",
            DISPATCH_SPECIALIST,
            json!({"specialist": "frame-artist", "title": "Draw the frame",
                   "task": "Draw this shot's frame", "target": "shot/opening"}),
        )]),
        reply("Started."),
    ]);
    let (mut h, conversation, task) = asked(rig);
    // The agent maker sets it up, not the agent creator: it is given the
    // project, its kinds as pieces, its agents, the prefix its own
    // blueprints are named with and the request, and nothing else, in
    // that order.
    let request = h.rig.backend.started_task(&task);
    assert_eq!(request.specialist, MAKER);
    assert_eq!(request.title, "Set up an agent");
    let names: Vec<&str> = request.context.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["project", "kinds", "agents", "prefix", "request"]);
    let kinds = &request.context[1].1;
    for line in [
        "shot:",
        "- title: short text.",
        "- characters: links to many character.",
        "- frame: one image file (image/*).",
        "- boards: many image files (image/*).",
        "  Each shot links here through its `characters`: `character<shot.<piece>` is that \
         piece of every one that does.",
    ] {
        assert!(kinds.lines().any(|said| said == line), "{line}\n{kinds}");
    }
    assert_eq!(request.context[2].1, "(no agents yet)");
    assert!(request.context[3].1.starts_with("polywright-demo-"));
    assert_eq!(request.context[4].1, request.instructions);
    assert!(
        request.instructions.starts_with(
            "Set up an agent for this purpose:\nDraw each shot's frame in the film's look, from \
             its title and its cast.\n\nIt makes: shot.frame, on the item it is started on.\nIt \
             works from: character (its sheet)."
        ),
        "{}",
        request.instructions
    );
    assert_eq!(request.graph.get("mcp_servers"), None);

    // Its answer holds: the agent is saved as a hookup, with no graph.
    answers(&h, &task, &frame_artist());
    let list = agents(&mut h);
    let listed = list
        .iter()
        .find(|agent| agent.id == "frame-artist")
        .unwrap();
    assert_eq!(
        (listed.name.as_str(), listed.built_in, listed.read_only),
        ("Frame artist", false, false)
    );
    // What it works with is read from its hookup: it reads the cast's
    // sheets and makes the shot's frame.
    let needs: Vec<(&str, Direction, &str)> = listed
        .needs
        .iter()
        .map(|need| (need.mime.as_str(), need.direction, need.why.as_str()))
        .collect();
    assert_eq!(
        needs,
        [
            ("image/*", Direction::Read, "it reads a character's sheet"),
            ("image/*", Direction::Write, "it makes a shot's frame"),
        ]
    );
    assert_eq!(
        listed.models_note.as_deref(),
        Some("Picked by its block, polywright-make-image, from the models you have connected")
    );
    assert!(
        matches!(&listed.status, Some(CapabilityStatus::Available { route }) if route.model == "muse-image-1.0"),
        "{:?}",
        listed.status
    );
    let (text, is_error) = result(&mut h);
    assert!(!is_error, "{text}");
    assert_eq!(
        text,
        "Saved it as an assumption, as the user's autonomy setting allows: the specialist \
         \"Frame artist\" is saved for this project. Run it with run and the agent \
         \"frame-artist\". It is a hookup of the block polywright-make-image: give it shot \
         items in `items`, and it reads shot.title, shot.characters.sheet and lands what it \
         makes on shot.frame."
    );
    let made = hookups(&h);
    assert_eq!(made.len(), 1);
    assert_eq!(
        made[0].to_toml(),
        "schema = 2\nid = \"frame-artist\"\nname = \"Frame artist\"\n\
         description = \"Draws a shot's frame from its title and its cast.\"\n\
         blueprint = \"polywright-make-image\"\nfor = \"shot\"\n\n[inputs]\n\
         context = \"shot.title\"\nreferences = \"shot.characters.sheet\"\n\n[with]\n\
         instructions = \"Wide cinematic frames, muted palette.\"\n\n[outputs]\n\
         image = \"shot.frame\"\n"
    );
    assert_eq!(h.rig.store.inner.load_specialists().unwrap(), Vec::new());
    assert_eq!(continued(&h), Vec::new());

    // Then it runs: its block is started with the inputs its hookup
    // fills, and what the run hands back lands on the shot's frame.
    h.say(&conversation, "Draw the opening's frame");
    let drawing = h.task_started();
    let request = h.rig.backend.started_task(&drawing);
    assert_eq!(request.specialist, "frame-artist");
    assert_eq!(
        request.inputs,
        vec![
            TaskInput::new("task", InputValue::text("Draw this shot's frame")),
            TaskInput::new(
                "instructions",
                InputValue::text("Wide cinematic frames, muted palette.")
            ),
            TaskInput::new("context", InputValue::text("The opening")),
            TaskInput::new("references", InputValue::files(&["mira.png"])),
        ]
    );
    assert_eq!(
        input(&request, "references"),
        Some(InputValue::files(&["mira.png"]))
    );
    let record = super::following::record(&h, &drawing);
    std::fs::write(record.workdir.join("image.png"), png()).unwrap();
    let run = "make-image-1793005905-57702a5df581";
    let fake = &h.rig.backend.inner;
    fake.on_run_outputs(Ok(handed(run, &[("image", "image/png", "image.png")])));
    fake.on_run_file(Ok(png()));
    finish(&h, &drawing, run, &passed("The harbor at dawn."));
    let record = ended(&mut h, &drawing);
    assert_eq!(record.status, TaskStatus::Succeeded);
    landed(&mut h, &drawing);
    let shot = saved(&h, "shot/opening");
    let frame = shot.parts.iter().find(|part| part.slot == "frame").unwrap();
    let root = h.rig.project.root.clone();
    assert_eq!(
        std::fs::read(root.join(frame.path.as_str())).unwrap(),
        png()
    );
    assert_eq!(
        shot.provenance.unwrap().agent.as_deref(),
        Some("frame-artist")
    );
    h.stop();
}

#[test]
fn a_refused_hookup_continues_the_same_run_and_is_corrected() {
    let (mut h, _, task) = asked(creating(asking()));
    h.rig.backend.started_task(&task);
    // A piece the shot lacks, and a line of text for a list of pictures:
    // the same run goes on, told both, in its `refused` region.
    answers(&h, &task, &miswired());
    let told = wait_continued(&h, 1);
    let (text, region) = &told[0];
    assert_eq!(region.as_deref(), Some("refused"));
    assert_eq!(
        text,
        "PolyWright checked the hookup you answered with, and it can't be saved as it is:\n\
         - `shot` has no piece `plot`; it has title, characters, location, frame, boards\n\
         - the input `references` takes a list, each a file (image/*), and `shot.title` is \
         short text\n\nAnswer again with the whole hookup: every line above fixed, the rest as \
         it was."
    );
    let sent = h
        .rig
        .backend
        .calls()
        .into_iter()
        .find_map(|call| match call {
            FakeBackendCall::Continue { run_id, .. } => Some(run_id),
            _ => None,
        });
    assert_eq!(sent.as_deref(), Some(RUN));
    // The same task, running again: no second task, no card of an end,
    // and nothing saved or said to the Project Agent yet.
    let record = super::following::record(&h, &task);
    assert_eq!(record.status, TaskStatus::Running { stage: None });
    assert_eq!(h.rig.backend.started().len(), 1);
    assert_eq!(hookups(&h), Vec::new());
    h.until("its activity to say why", &|seen| {
        seen.iter().any(|event| {
            matches!(event, Event::ActivityUpdated { detail, .. }
                if detail == "Its answer was checked and not kept: answering again")
        })
    });
    // Its second answer holds, and is saved.
    answers(&h, &task, &frame_artist());
    let (text, is_error) = result(&mut h);
    assert!(!is_error, "{text}");
    assert!(text.starts_with("Saved it as an assumption"), "{text}");
    assert_eq!(hookups(&h).len(), 1);
    assert_eq!(continued(&h).len(), 1);
    let finished = h.count(&|e| {
        matches!(e, Event::MessageAdded { message, .. }
            if matches!(message.content, MessageContent::TaskFinished { .. }))
    });
    assert_eq!(finished, 1, "one card for one piece of work");
    h.stop();
}

#[test]
fn a_hookup_refused_every_time_ends_in_a_report_of_each_answer() {
    let (mut h, _, task) = asked(creating(asking()));
    h.rig.backend.started_task(&task);
    let mut unknown = frame_artist();
    unknown["inputs"] = json!({"context": ["shot.plot"]});
    let mut unwritten = frame_artist();
    unwritten["with"] = json!({});
    // Three answers, each wrong another way: two continuations, no third.
    answers(&h, &task, &miswired());
    wait_continued(&h, 1);
    answers(&h, &task, &unknown);
    wait_continued(&h, MAKE_CONTINUES);
    answers(&h, &task, &unwritten);
    let (text, is_error) = result(&mut h);
    assert!(is_error, "{text}");
    assert_eq!(
        text,
        format!(
            "The new agent couldn't be set up: its hookup was refused 3 times: the agent maker's \
             first answer, and each answer it gave after it was told what was wrong. It was to \
             make `shot.frame` as a hookup of one block.\n\
             Answer 1 was refused for:\n\
             - `shot` has no piece `plot`; it has title, characters, location, frame, boards\n\
             - the input `references` takes a list, each a file (image/*), and `shot.title` is \
             short text\n\
             Answer 2 was refused for:\n\
             - `shot` has no piece `plot`; it has title, characters, location, frame, boards\n\
             Answer 3 was refused for:\n\
             - `with.instructions` is missing or empty: write the agent's standing instructions \
             for this project in a few sentences (the look, voice or style to keep, what must \
             stay the same from item to item, what the user asked for)\n\
             A hookup that holds names one block (polywright-make-image, \
             polywright-make-sprite, polywright-make-video, polywright-make-music, \
             polywright-make-speech, polywright-make-sound) as its `blueprint`, is `for` the \
             kind `shot`, lands the block's file on `shot.frame`, fills each input it wires \
             from a piece of that kind written `kind.piece`, `kind.link.piece` or \
             `kind<other.piece` whose type the input takes (each input a list of one or \
             more such pieces, several only for an input that takes a list, put together in \
             order), and says how the agent works in `with.instructions`.\n{RETRY}"
        )
    );
    // The user hears the same, and nothing was saved or started again.
    let notices = notices(&h.all());
    assert!(
        notices.iter().any(|notice| notice
            .starts_with("The new agent couldn't be set up: its hookup was refused 3 times")),
        "{notices:?}"
    );
    assert_eq!(continued(&h).len(), MAKE_CONTINUES);
    assert_eq!(h.rig.backend.started().len(), 1);
    assert_eq!(hookups(&h), Vec::new());
    assert_eq!(h.rig.store.inner.load_specialists().unwrap(), Vec::new());
    h.stop();
}

#[test]
fn a_makers_run_that_fails_stops_or_cant_be_continued_says_so() {
    // Its run failed before any answer.
    let (mut h, _, task) = asked(creating(asking()));
    h.rig.backend.started_task(&task);
    let failed = TaskStatus::Failed {
        message: "The model refused.".to_string(),
    };
    answer(&h, &task, failed, "");
    let (text, is_error) = result(&mut h);
    assert!(is_error);
    assert_eq!(
        text,
        format!(
            "The agent maker's run failed: The model refused, so there is no new agent. {RETRY}"
        )
    );
    h.stop();

    // Leviath won't take the run up again: its task fails saying so, and
    // whoever asked hears what its one answer had wrong.
    let rig = creating(asking());
    let refusal = BackendError::Rejected("the run has not finished".to_string());
    rig.backend.inner.on_continue_run(Err(refusal));
    let (mut h, _, task) = asked(rig);
    h.rig.backend.started_task(&task);
    let mut unknown = frame_artist();
    unknown["inputs"] = json!({"context": ["shot.plot"]});
    answers(&h, &task, &unknown);
    let record = ended(&mut h, &task);
    assert_eq!(
        record.status,
        TaskStatus::Failed {
            message: "Its answer was checked and not kept, and PolyWright couldn't continue its \
                      run to have it answer again: the backend refused the request: the run has \
                      not finished"
                .to_string()
        }
    );
    let (text, is_error) = result(&mut h);
    assert!(is_error);
    assert_eq!(
        text,
        format!(
            "The agent maker's run failed: Its answer was checked and not kept, and PolyWright \
             couldn't continue its run to have it answer again: the backend refused the request: \
             the run has not finished, so there is no new agent. Its last answer was refused \
             for: `shot` has no piece `plot`; it has title, characters, location, frame, boards. \
             {RETRY}"
        )
    );
    h.stop();

    // The user stopped it.
    let (mut h, _, task) = asked(creating(asking()));
    h.rig.backend.started_task(&task);
    h.send(Command::StopTask(task.clone()));
    // Its run ends only once the stop has reached the backend.
    let backend = h.rig.backend.clone();
    let cancelled = FakeBackendCall::Cancel(task.clone());
    wait_until("the stop to reach the backend", &mut || {
        backend.calls().contains(&cancelled)
    });
    h.rig.backend.emit(
        &task,
        TaskEvent::Finished {
            task: task.clone(),
            status: TaskStatus::Cancelled,
            result: None,
        },
    );
    let (text, is_error) = result(&mut h);
    assert!(is_error);
    assert!(
        text.starts_with("The agent maker's run was stopped before it gave a hookup"),
        "{text}"
    );
    assert_eq!(hookups(&h), Vec::new());
    h.stop();
}

#[test]
fn an_agent_no_block_serves_is_refused_and_nothing_starts() {
    // A set of stills with no contract, and a kind the project lacks: no
    // block makes either, and the call says why.
    let boards = json!({"purpose": "Draw a shot's boards", "read_only": false,
                        "produces": [{"kind": "shot", "slot": "boards"}]});
    let unknown = json!({"purpose": "Draw posters", "read_only": false,
                         "produces": [{"kind": "poster"}]});
    let said = [
        "shot.boards keeps many files, and a block hands back one: only a part kept as \
         image@1 is made as a set, a picture a piece",
        "it names poster, which the project's kinds lack",
    ];
    for (args, why) in [boards, unknown].into_iter().zip(said) {
        let mut h = creating(args).start();
        let conversation = h.open();
        h.say(&conversation, "Make one");
        let (text, is_error) = result(&mut h);
        assert!(is_error, "{text}");
        assert_eq!(
            text,
            format!(
                "No agent can be set up for this: {why}. Call create_specialist again with a \
                 clearer purpose, or carry on with the specialists you have."
            )
        );
        assert!(h.rig.backend.started().is_empty());
        h.stop();
    }
}

#[test]
fn a_map_and_a_tile_set_whose_sheet_a_field_shares_its_name_with_go_to_the_maker() {
    // A level's map, and a tile set whose sheet a field of its kind
    // shares a name with: the maker hooks each up, told how to name it.
    let wanted = [
        (
            "level",
            "map",
            "It is written whole, as `polywright-make-data`'s answer",
        ),
        (
            "tileset",
            "tiles",
            "It makes: tileset.tiles:file, on the item",
        ),
    ];
    for (kind, slot, told) in wanted {
        let rig = creating(json!({"purpose": "Make it", "read_only": false,
                                  "produces": [{"kind": kind, "slot": slot}]}));
        for kind in super::wrong_files::hop_kinds() {
            rig.store.inner.save_kind(&kind).unwrap();
        }
        let (h, _, task) = asked(rig);
        let request = h.rig.backend.started_task(&task);
        assert_eq!(request.specialist, MAKER, "{kind}.{slot}");
        let request_text = request
            .inputs
            .iter()
            .find(|input| input.name == "request")
            .map(|input| format!("{:?}", input.value))
            .or_else(|| {
                let mut context = request.context.iter();
                context
                    .find(|(name, _)| name == "request")
                    .map(|(_, text)| text.clone())
            })
            .unwrap_or_default();
        assert!(request_text.contains(told), "{request_text}");
        h.stop();
    }
}

/// An ask for an agent that makes `kind`'s `slot`, among `kinds`, with
/// `settings`: the request its setup starts with.
fn set_up_for(
    (kind, slot): (&str, &str),
    kinds: &[polywright_core::kind::KindDef],
    settings: UserSettings,
) -> (Harness, TaskId) {
    let args = json!({"purpose": "Make it in the project's look", "read_only": false,
                      "produces": [{"kind": kind, "slot": slot}]});
    let steps = vec![
        calls(vec![call("c", CREATE_SPECIALIST, args)]),
        reply("Made."),
    ];
    let mut rig = Rig::new(steps)
        .settings(UserSettings {
            autonomy: AutonomyLevel::Autonomous,
            ..settings
        })
        .with_lander();
    rig.catalog = maker_catalog();
    with_story(&rig);
    let models = vec![muse(), image_maker(), super::media_lands::lyria()];
    rig.backend.inner.on_models(Ok(models));
    rig.backend.inner.on_providers(Ok(meta()));
    std::fs::create_dir_all(rig.project.root.join(".polywright")).unwrap();
    std::fs::write(rig.project.root.join(".polywright/project.toml"), "").unwrap();
    for kind in kinds {
        rig.store.inner.save_kind(kind).unwrap();
    }
    let (h, _, task) = asked(rig);
    (h, task)
}

/// A tile set whose sheet is named apart from its tiles, a deck of
/// cards, and a level whose music asks 60 s.
fn set_kinds() -> Vec<polywright_core::kind::KindDef> {
    let texts = [
        "id = \"atlas\"\nname = \"Atlas\"\n[[parts]]\nname = \"sheet\"\naccepts = \
         [\"image/*\"]\ncontract = \"tile_sheet@1\"\nspec = { tile_size = 16 }\n",
        "id = \"deck\"\nname = \"Deck\"\n[[parts]]\nname = \"cards\"\naccepts = \
         [\"image/*\"]\nmany = true\ncontract = \"image@1\"\nspec = { width = 64, height = \
         96, pieces = [{ name = \"ace\" }, { name = \"king\" }] }\n",
        "id = \"stage\"\nname = \"Stage\"\n[[parts]]\nname = \"music\"\naccepts = \
         [\"audio/*\"]\ncontract = \"audio@1\"\npurpose = \"music\"\nspec = { seconds = 60 }\n",
    ];
    let mut kinds = super::wrong_files::hop_kinds();
    kinds.extend(texts.iter().map(|text| toml::from_str(text).unwrap()));
    kinds
}

/// The settings of a machine whose music model was seen to make 30.8 s
/// of the 60 asked.
fn music_seen_short() -> UserSettings {
    use polywright_core::capability::limits::{Limits, note_take};
    let mut limits = Limits::new();
    let now = polywright_core::clock::Timestamp::now();
    note_take(&mut limits, "lyria-3-clip-preview", (60.0, 30.8), now);
    UserSettings {
        limits,
        ..UserSettings::default()
    }
}

#[test]
fn a_sprite_sheet_a_tile_set_many_pictures_and_long_music_are_set_up_on_their_set_blocks() {
    let kinds = set_kinds();
    for ((kind, slot), block) in [
        (("creature", "sprite"), "polywright-make-frames"),
        (("atlas", "sheet"), "polywright-make-pieces"),
        (("deck", "cards"), "polywright-make-pieces"),
    ] {
        let (h, task) = set_up_for((kind, slot), &kinds, UserSettings::default());
        let request = h.rig.backend.started_task(&task);
        assert_eq!(request.specialist, MAKER, "{kind}.{slot}");
        let told = format!(
            "It makes a set, which its block hands out a worker an item: its \
             `blueprint` is `{block}`."
        );
        assert!(
            request.instructions.contains(&told),
            "{}",
            request.instructions
        );
        h.stop();
    }
    // Music longer than its model makes in one request is made by the long
    // music block, in segments.
    let (h, task) = set_up_for(("stage", "music"), &kinds, music_seen_short());
    let request = h.rig.backend.started_task(&task);
    assert_eq!(request.specialist, MAKER);
    assert!(
        request
            .instructions
            .contains("`blueprint` is `polywright-make-long-music`"),
        "{}",
        request.instructions
    );
    h.stop();
}

#[test]
fn a_sprite_sheet_s_agent_is_a_hookup_of_the_frames_block_and_no_other() {
    let (h, task) = set_up_for(
        ("creature", "sprite"),
        &set_kinds(),
        UserSettings::default(),
    );
    h.rig.backend.started_task(&task);
    let animator = |blueprint: &str, output: &str| {
        json!({
            "id": "animator",
            "name": "Animator",
            "description": "Animates a creature's sprite.",
            "for": "creature",
            "blueprint": blueprint,
            "inputs": {},
            "with": {"instructions": "Crisp pixel art, two-tone outlines."},
            "outputs": {output: "creature.sprite"}
        })
    };
    // The picture block makes one picture, not a sheet of frames.
    answers(&h, &task, &animator(IMAGE_BLOCK, "image"));
    let told = wait_continued(&h, 1);
    assert!(
        told[0].0.contains(
            "- `creature.sprite` is a set, which only `polywright-make-frames` makes, a worker an \
             item: `blueprint` is that block"
        ),
        "{}",
        told[0].0
    );
    answers(&h, &task, &animator("polywright-make-frames", "key_pose"));
    wait_until("the agent to be saved", &mut || !hookups(&h).is_empty());
    let made = hookups(&h);
    assert_eq!(made[0].blueprint, "polywright-make-frames");
    assert_eq!(made[0].outputs["key_pose"].to_string(), "creature.sprite");
    h.stop();
}

#[test]
fn a_set_block_for_a_piece_of_one_file_is_refused() {
    let (h, task) = asked_task(creating(asking()));
    let mut answer = frame_artist();
    answer["blueprint"] = json!("polywright-make-pieces");
    answer["outputs"] = json!({"pieces": "shot.frame"});
    answer["inputs"] = json!({});
    answers(&h, &task, &answer);
    let told = wait_continued(&h, 1);
    assert!(
        told[0].0.contains(
            "- `polywright-make-pieces` doesn't hand back the one file `shot.frame` keeps: use \
             one of polywright-make-image, \
             polywright-make-sprite, polywright-make-video, polywright-make-music, \
             polywright-make-speech, polywright-make-sound"
        ),
        "{}",
        told[0].0
    );
    h.stop();
}

/// [`asked`], its harness and the task that sets the agent up.
fn asked_task(rig: Rig) -> (Harness, TaskId) {
    let (h, _, task) = asked(rig);
    h.rig.backend.started_task(&task);
    (h, task)
}

/// A unit on the story's kinds with the agent maker in its catalog, the
/// Project Agent's conversation `home` open and a project being set up.
fn setting_up() -> (Unit, ConversationId) {
    let mut rig = Rig::new(Vec::new());
    rig.catalog = maker_catalog();
    with_story(&rig);
    rig.backend.inner.on_models(Ok(vec![muse(), image_maker()]));
    rig.backend.inner.on_providers(Ok(meta()));
    let unit = rig.unit();
    let home = ConversationId("conv_home".to_string());
    let interview = ConversationId("c".into());
    let mut record = CreationRecord::started(CreatorMode::NewProject, "Story", &interview, "p");
    record.agent = Some(home.clone());
    unit.service.begin_record(record);
    let fresh = unit.service.fresh(&home, ConversationKind::ProjectAgent);
    unit.service
        .state()
        .conversations
        .insert(home.clone(), fresh);
    (unit, home)
}

/// An agent a structure proposes, which makes `slot` of a shot.
fn proposed((id, name): (&str, &str), slot: &str) -> ProposedAgent {
    serde_json::from_value(json!({
        "id": id,
        "name": name,
        "purpose": "Draws it from its title.",
        "why": "it draws",
        "produces": [{"kind": "shot", "slot": slot}],
    }))
    .unwrap()
}

/// Finish `task` of `unit` with `summary`.
fn finished(unit: &Unit, task: &TaskId, summary: &str) {
    unit.rig.backend.emit(
        task,
        TaskEvent::Finished {
            task: task.clone(),
            status: TaskStatus::Succeeded,
            result: Some(polywright_core::task::TaskResult {
                summary: summary.to_string(),
                ..Default::default()
            }),
        },
    );
}

#[test]
fn an_accepted_structures_agents_are_each_set_up_or_said_to_be_unserved() {
    let (unit, home) = setting_up();
    let proposal = StructureProposal {
        args: ProposeStructureArgs {
            summary: "Shots, drawn.".into(),
            agents: vec![
                proposed(("painter", "Painter"), "frame"),
                proposed(("board-artist", "Board artist"), "boards"),
            ],
            ..ProposeStructureArgs::default()
        },
    };
    let question = structure_question(&proposal, "Story");
    unit.service
        .structure_accepted(&home, "s", &question, proposal, "Create it");
    // The painter makes one picture: the agent maker hooks it up. The
    // board artist makes a set of stills no block makes: it is not set up,
    // and the setup says why.
    let started = unit.rig.backend.wait_started(1);
    let making = started.iter().find(|r| r.specialist == MAKER).cloned();
    let making = making.expect("the maker starts");
    assert_eq!(started.len(), 1);
    assert_eq!(making.title, "Set up the Painter agent");
    assert!(
        making.instructions.ends_with(
            "It makes: shot.frame, on the item it is started on.\nIt works from: nothing was \
             named: wire the pieces of `kinds` its work needs.\n\nIts id is \"painter\" and its \
             name \"Painter\": the project's panels and plans name it so. Use both exactly."
        ),
        "{}",
        making.instructions
    );
    unit.events();
    let record = unit.service.creation_record().unwrap();
    assert_eq!(
        record.agents["board-artist"].outcome,
        AgentOutcome::Failed(
            "it couldn't be set up: No block can do what it is for: shot.boards keeps many \
             files, and a block hands back one: only a part kept as image@1 is made as a set, a \
             picture a piece."
                .to_owned()
        )
    );
    // The painter waits in the project's setup, and can't run yet.
    assert!(unit.service.not_ready("painter").is_some());

    // The maker answers under another id and name: the painter keeps the
    // ones the structure gave it. Accepted with the structure, it is saved
    // with no second question, and counts as made.
    let mut hookup = frame_artist();
    hookup["id"] = json!("someone-else");
    hookup["name"] = json!("Someone else");
    finished(&unit, &making.task, &hookup.to_string());
    wait_until("the painter to be saved", &mut || {
        unit.service.hooked("painter").is_some()
    });
    let events = unit.events();
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, Event::SpecialistProposed { .. })),
        "no second question"
    );
    let painter = unit.service.hooked("painter").unwrap();
    assert_eq!(painter.name, "Painter");
    assert_eq!(painter.outputs["image"].to_string(), "shot.frame");
    assert!(unit.service.not_ready("painter").is_none());
    let record = unit.service.creation_record().unwrap();
    assert_eq!(record.agents["painter"].outcome, AgentOutcome::Made);
    // It is one of the project's agents wherever they are listed: what a
    // later structure may name.
    let agents = unit.service.makers();
    assert!(agents.iter().any(|agent| agent.id == "painter"));
    assert!(
        unit.service
            .button_agents()
            .contains(&"painter".to_string())
    );
    let again = ProposeStructureArgs {
        summary: "s".into(),
        agents: vec![proposed(("painter", "Painter"), "frame")],
        ..ProposeStructureArgs::default()
    };
    assert_eq!(
        unit.service.structure_problems(&again),
        ["the agent painter exists already; propose only agents the project lacks"]
    );
}

/// The user is asked before anything changes.
fn guide_me() -> UserSettings {
    UserSettings {
        autonomy: AutonomyLevel::GuideMe,
        ..UserSettings::default()
    }
}

/// The command that loads the page of the agent `id`.
fn load_page(id: &str) -> Command {
    Command::AgentPage(AgentPageCommand::Load(id.to_string()))
}

/// The next proposal, and the agent it would save as its card shows it.
fn proposal(h: &mut Harness) -> (SpecialistProposalId, ProjectSpecialist) {
    match h.next("the proposal", &|e| {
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
    }
}

#[test]
fn a_hooked_agent_is_proposed_kept_accepted_shown_and_removed_as_any_agent_is() {
    let rig = rig_with(vec![
        calls(vec![call("c", CREATE_SPECIALIST, asking())]),
        reply("It waits for your answer."),
        reply("Noted."),
    ])
    .settings(guide_me());
    let (mut h, conversation, task) = asked(rig);
    answers(&h, &task, &frame_artist());
    // The user is asked first: the card shows what it reads and makes,
    // and nothing is saved yet.
    let (proposal, shown) = proposal(&mut h);
    assert_eq!(shown.id, "frame-artist");
    assert_eq!(shown.graph, Value::Null);
    assert_eq!(
        shown.model_reason,
        "Picked by its block, polywright-make-image, from the models you have connected."
    );
    h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: "It waits for your answer.".to_string(),
        }
    });
    assert_eq!(hookups(&h), Vec::new());

    // Kept across a close, it is still the hookup that accepting saves.
    let rig = h.stop();
    let mut h = rig.start();
    assert_eq!(h.open(), conversation);
    h.send(Command::AcceptSpecialist(proposal));
    h.next("the decision", &|e| matches!(e, Event::DecisionRecorded(_)));
    h.message("the reply", &|c| {
        *c == MessageContent::Text {
            text: "Noted.".to_string(),
        }
    });
    let made = hookups(&h);
    let ids: Vec<&str> = made.iter().map(|hookup| hookup.id.as_str()).collect();
    assert_eq!(ids, ["frame-artist"]);
    assert_eq!(made[0].blueprint, IMAGE_BLOCK);
    assert_eq!(h.rig.store.inner.load_specialists().unwrap(), Vec::new());
    let told = format!("{:?}", h.rig.reasoner.requests().last().unwrap());
    assert!(told.contains(ANSWERED), "{told}");

    // Its page: what its hookup reads and makes, the graph of the block it
    // runs, and nothing to change there.
    h.send(load_page("frame-artist"));
    let loaded = match page(&mut h) {
        AgentPageEvent::Loaded(loaded) => *loaded,
        other => unreachable!("{other:?}"),
    };
    assert_eq!(
        (loaded.built_in, loaded.can_save, loaded.stages.len()),
        (false, false, 0)
    );
    assert_eq!(loaded.specialist.name, "Frame artist");
    assert_eq!(
        loaded.summary.models_note.as_deref(),
        Some("Picked by its block, polywright-make-image, from the models you have connected")
    );
    let graph = &loaded.specialist.graph;
    assert!(graph["stages"].is_array(), "{graph:?}");
    h.send(Command::AgentPage(AgentPageCommand::Save {
        agent: Box::new(loaded.specialist.clone()),
        summary: "Darker".to_string(),
    }));
    assert_eq!(
        page(&mut h),
        AgentPageEvent::Refused {
            agent: "frame-artist".to_string(),
            problems: vec![HOOKED.to_string()],
        }
    );
    assert_eq!(hookups(&h), made);

    // Removed, it is gone from the project and from the list.
    h.send(Command::RemoveSpecialist("frame-artist".to_string()));
    let list = agents(&mut h);
    assert!(list.iter().all(|agent| agent.id != "frame-artist"));
    assert_eq!(hookups(&h), Vec::new());
    h.stop();
}

#[test]
fn a_hooked_agent_whose_block_has_no_model_yet_is_saved_and_said_to_wait() {
    // Only a text model is connected: no model makes pictures.
    let rig = creating(asking());
    rig.backend.inner.on_models(Ok(vec![muse()]));
    let (mut h, _, task) = asked(rig);
    answers(&h, &task, &frame_artist());
    let (text, is_error) = result(&mut h);
    assert!(!is_error, "{text}");
    assert!(
        text.contains("lands what it makes on shot.frame. It can't run yet: "),
        "{text}"
    );
    let notices = notices(&h.all());
    let waits = |notice: &String| notice.starts_with("The Frame artist agent can't run yet: ");
    assert!(notices.iter().any(waits), "{notices:?}");
    assert_eq!(hookups(&h).len(), 1);
    h.stop();
}

#[test]
fn a_maker_that_cant_start_holds_nothing_and_unread_kinds_go_to_the_creator() {
    let (unit, home) = setting_up();
    // No copy of the project can be made: the painter can't be set up,
    // is said to have failed, and nothing waits for a maker's answer.
    unit.rig.lander.fail("open");
    let proposal = StructureProposal {
        args: ProposeStructureArgs {
            summary: "Shots, drawn.".into(),
            agents: vec![proposed(("painter", "Painter"), "frame")],
            ..ProposeStructureArgs::default()
        },
    };
    let question = structure_question(&proposal, "Story");
    unit.service
        .structure_accepted(&home, "s", &question, proposal, "Create it");
    unit.events();
    assert!(unit.rig.backend.started().is_empty());
    assert!(unit.service.state().agent_makes.is_empty());
    let record = unit.service.creation_record().unwrap();
    assert!(
        matches!(&record.agents["painter"].outcome, AgentOutcome::Failed(why)
            if why.starts_with("it couldn't be set up: ")),
        "{:?}",
        record.agents["painter"].outcome
    );
    // Kinds that can't be read set no agent up, saying so.
    let asked: polywright_backend::tools::CreateSpecialistArgs =
        serde_json::from_value(asking()).unwrap();
    assert!(matches!(unit.service.set_up(&asked, None), SetUp::Maker(_)));
    unit.rig.store.fail.set("load_kinds");
    let refused = match unit.service.set_up(&asked, None) {
        SetUp::Refused(why) => why,
        other => format!("{other:?}"),
    };
    assert!(
        refused.starts_with("the project's kinds can't be read: "),
        "{refused}"
    );
}

#[test]
fn a_makers_task_polywright_holds_no_ask_for_says_it_was_lost() {
    let (unit, home) = setting_up();
    let proposal = StructureProposal {
        args: ProposeStructureArgs {
            summary: "Shots, drawn.".into(),
            agents: vec![proposed(("painter", "Painter"), "frame")],
            ..ProposeStructureArgs::default()
        },
    };
    let question = structure_question(&proposal, "Story");
    unit.service
        .structure_accepted(&home, "s", &question, proposal, "Create it");
    let making = unit.rig.backend.wait_started(1).remove(0);
    assert_eq!(making.specialist, MAKER);
    unit.events();
    // What it was asked to be is no longer held when its answer comes.
    unit.service.state().agent_makes.clear();
    finished(&unit, &making.task, &frame_artist().to_string());
    wait_until("the painter to fail", &mut || {
        unit.service.state().failed_agents.contains_key("painter")
    });
    assert_eq!(unit.service.hooked("painter"), None);
    let failed = unit.service.state().failed_agents.get("painter").cloned();
    let (name, why) = failed.unwrap();
    assert_eq!(name, "Painter");
    assert!(why.starts_with(LOST), "{why}");
}
