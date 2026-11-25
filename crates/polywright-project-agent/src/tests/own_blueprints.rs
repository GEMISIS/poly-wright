//! Agents with stages of their own, end to end on the scripted backend:
//! the agent maker answers with a short blueprint whose stages hand work
//! to blocks; PolyWright holds it to its shape and to Leviath's own check,
//! keeps it in the project beside its hookup, installs it under the
//! project's prefix, starts it by name with its block workers installed,
//! and lands the files its run declares. A refused blueprint continues the
//! same run, twice at most, then is reported in full.

use polywright_agents::agent_maker::{EXAMPLE, EXAMPLE_PREFIX};
use polywright_backend::fake::FakeBackendCall;
use polywright_backend::tools::{CREATE_SPECIALIST, DISPATCH_SPECIALIST};
use polywright_backend::{InputValue, TaskInput};
use polywright_context::testing::Seed;
use polywright_core::blueprints;
use polywright_core::conversation::MessageContent;
use polywright_core::decision::AutonomyLevel;
use polywright_core::hookup::Hookup;
use polywright_core::kind::KindDef;
use polywright_core::settings::UserSettings;
use polywright_core::store::StateStore;
use polywright_core::task::TaskStatus;
use polywright_core::{ConversationId, Event, TaskId};
use serde_json::{Value, json};

use super::blueprints::question_about;
use super::following::running_in;
use super::hooked_agents::{finish, handed, image_maker, landed, meta, saved, wait_continued};
use super::kinds::{muse, story_kinds, with_story};
use super::media_lands::ended;
use super::routing::answer;
use super::support::*;
use crate::agent_design::MAKE_CONTINUES;
use crate::specialists::RETRY;

const RUN: &str = "agent-maker-1793005905-57702a5df581";
const AGENT: &str = "frame-checker";
const DRAWN: &str = "frame-checker-1793005905-57702a5df581";

/// What the Project Agent asks for: an agent that draws a shot's frame and
/// holds it to the film's rules.
fn asking() -> Value {
    json!({
        "purpose": "Draw each shot's frame, check it against the film's rules, and draw it again \
                    when it breaks one.",
        "read_only": false,
        "consumes": [{"kind": "character", "slot": "sheet"}],
        "produces": [{"kind": "shot", "slot": "frame"}],
    })
}

/// The example blueprint, named under `prefix`.
fn manifest(prefix: &str) -> String {
    EXAMPLE.replace(EXAMPLE_PREFIX, prefix)
}

/// The frame checker as the maker answers it, named under `prefix`, with
/// its blueprint `manifest`.
fn checker(prefix: &str, manifest: &str) -> Value {
    json!({
        "id": AGENT,
        "name": "Frame checker",
        "description": "Draws a shot's frame, checks it against the film's rules, and draws it \
                        again when the check fails.",
        "for": "shot",
        "blueprint": format!("{prefix}{AGENT}"),
        "inputs": {"references": ["shot.characters.sheet"]},
        "with": {"rules": "No text in the frame.\nThe harbor is always at dusk."},
        "outputs": {"image": "shot.frame"},
        "manifest": manifest,
    })
}

/// A rig whose Project Agent takes `steps`, on the story's kinds and items
/// with a text model and a picture model connected, the agent maker in its
/// catalog, a real lander and a backend that keeps blueprints. The user
/// lets the Project Agent decide.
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
    rig.backend.inner.keep_blueprints();
    std::fs::create_dir_all(rig.project.root.join(".polywright")).unwrap();
    std::fs::write(rig.project.root.join(".polywright/project.toml"), "").unwrap();
    rig
}

/// A rig whose Project Agent asks for `args` and then says "Made.".
fn creating(args: Value) -> Rig {
    rig_with(vec![
        calls(vec![call("c", CREATE_SPECIALIST, args)]),
        reply("Made."),
    ])
}

/// A dispatch of the frame checker on the opening shot.
fn dispatch() -> Value {
    json!({"specialist": AGENT, "title": "Draw the frame", "task": "Draw this shot's frame",
           "target": "shot/opening"})
}

/// Start `rig` and ask for the agent: the harness, its conversation, the
/// maker's task, and the prefix the maker was given.
fn asked(rig: Rig) -> (Harness, ConversationId, TaskId, String) {
    let mut h = rig.start();
    let conversation = h.open();
    h.say(
        &conversation,
        "Set up an agent that draws and checks frames",
    );
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    let prefix = request
        .context
        .iter()
        .find(|(name, _)| name == "prefix")
        .map(|(_, prefix)| prefix.clone())
        .unwrap();
    (h, conversation, task, prefix)
}

/// The maker's run of `task` answers with `answer`.
fn answers(h: &Harness, task: &TaskId, answer_with: &Value) {
    running_in(h, task, RUN, "wire");
    answer(h, task, TaskStatus::Succeeded, &answer_with.to_string());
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

/// The hookups the project has saved.
fn hookups(h: &Harness) -> Vec<Hookup> {
    h.rig.store.inner.load_hookups().unwrap()
}

/// The blueprint `name` as the backend has it installed, by its digest.
fn installed(h: &Harness, name: &str) -> Option<String> {
    let installed = h.rig.backend.inner.installed_blueprints().into_iter();
    installed
        .filter(|blueprint| blueprint.name == name)
        .map(|blueprint| blueprint.digest)
        .next()
}

/// How often the backend was asked to update the blueprint `name`.
fn updates(h: &Harness, name: &str) -> usize {
    let calls = h.rig.backend.calls().into_iter();
    calls
        .filter(|call| matches!(call, FakeBackendCall::UpdateBlueprint { name: updated, .. } if updated == name))
        .count()
}

#[test]
fn an_agent_with_stages_of_its_own_is_kept_installed_started_by_name_and_lands() {
    let rig = rig_with(vec![
        calls(vec![call("c", CREATE_SPECIALIST, asking())]),
        reply("Made."),
        calls(vec![call("d", DISPATCH_SPECIALIST, dispatch())]),
        reply("Started."),
    ]);
    let (mut h, conversation, task, prefix) = asked(rig);
    // The maker is told how a blueprint of its own is written, and the
    // prefix its name starts with: the project's name and a digest.
    assert!(prefix.starts_with("polywright-demo-"), "{prefix}");
    assert_eq!(prefix.len(), "polywright-demo-".len() + 7, "{prefix}");
    let request = h.rig.backend.started_task(&task);
    let names: Vec<&str> = request.context.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["project", "kinds", "agents", "prefix", "request"]);
    assert_eq!(
        h.rig
            .store
            .inner
            .load_manifest()
            .unwrap()
            .unwrap()
            .agent_prefix,
        None
    );

    // It answers with a blueprint that draws, checks and draws again: it
    // holds, and is kept beside its hookup, as it was written.
    let written = manifest(&prefix);
    answers(&h, &task, &checker(&prefix, &written));
    let (text, is_error) = result(&mut h);
    assert!(!is_error, "{text}");
    assert!(text.starts_with("Saved it as an assumption"), "{text}");
    let made = hookups(&h);
    assert_eq!(made.len(), 1);
    let name = format!("{prefix}{AGENT}");
    assert_eq!(made[0].blueprint, name);
    assert_eq!(
        made[0]
            .outputs
            .get("image")
            .map(ToString::to_string)
            .as_deref(),
        Some("shot.frame")
    );
    let kept = h.rig.store.inner.load_agent_manifest(AGENT).unwrap();
    assert_eq!(kept.as_deref(), Some(written.as_str()));
    let manifest = h.rig.store.inner.load_manifest().unwrap().unwrap();
    assert_eq!(manifest.agent_prefix.as_deref(), Some(prefix.as_str()));
    // Nothing is installed until it runs.
    assert_eq!(installed(&h, &name), None);

    // It runs: its blocks are installed, then it is, and it starts by its
    // name at that revision. The fake refuses what Leviath's resolver
    // would, with what is installed: its workers resolved.
    h.say(&conversation, "Draw the opening's frame");
    let drawing = h.task_started();
    let request = h.rig.backend.started_task(&drawing);
    let digest = installed(&h, &name).unwrap();
    let named = request.blueprint.clone().unwrap();
    assert_eq!(
        (named.name.as_str(), named.digest.as_str()),
        (name.as_str(), digest.as_str())
    );
    for block in ["polywright-make-image", "polywright-check"] {
        assert!(installed(&h, block).is_some(), "{block}");
    }
    let record = super::following::record(&h, &drawing);
    assert_eq!(
        record.runs_as,
        Some(blueprints::by_name_words(&name, &digest))
    );
    assert_eq!(
        request.inputs,
        vec![
            TaskInput::new("task", InputValue::text("Draw this shot's frame")),
            TaskInput::new(
                "rules",
                InputValue::text("No text in the frame.\nThe harbor is always at dusk.")
            ),
            TaskInput::new(
                "references",
                InputValue::List(vec![InputValue::Path("art/mira.png".to_string())])
            ),
        ]
    );
    // Its stages run on PolyWright's roles, as rendered here.
    assert!(request.graph["stages"][0].get("model_role").is_none());
    assert!(request.graph["stages"][0]["model"]["models"].is_array());

    // What its root run declares lands on the shot's frame.
    std::fs::write(record.workdir.join("frame.png"), png()).unwrap();
    let fake = &h.rig.backend.inner;
    fake.on_run_outputs(Ok(handed(DRAWN, &[("image", "image/png", "frame.png")])));
    fake.on_run_file(Ok(png()));
    finish(
        &h,
        &drawing,
        DRAWN,
        "{\"summary\": \"The harbor at dusk.\"}",
    );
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
    assert_eq!(shot.provenance.unwrap().agent.as_deref(), Some(AGENT));
    h.stop();
}

#[test]
fn a_blueprint_that_breaks_its_shape_continues_the_same_run_and_is_corrected() {
    let (mut h, _, task, prefix) = asked(creating(asking()));
    // A stage that runs the shell and names its models, a worker that is
    // no block, and a name under another prefix: told all at once.
    let broken = manifest(&prefix)
        .replace("tools = []", "tools = [\"shell\"]")
        .replace(
            "blueprint = \"polywright-check\"",
            "blueprint = \"tidy-reviewer\"",
        )
        .replace(
            &format!("name = \"{prefix}{AGENT}\""),
            "name = \"frame-checker\"",
        );
    answers(&h, &task, &checker(&prefix, &broken));
    let told = wait_continued(&h, 1);
    let (text, region) = &told[0];
    assert_eq!(region.as_deref(), Some("refused"));
    assert!(
        text.starts_with(
            "PolyWright checked the hookup you answered with, and it can't be saved as it is:"
        ),
        "{text}"
    );
    for said in [
        format!(
            "`[blueprint] name` is `frame-checker`: it is `prefix` followed by the agent's id, \
             `{prefix}{AGENT}`"
        ),
        "the stage `check` hands work to `tidy-reviewer`".to_string(),
        "the stage `decide` names the tool `shell`".to_string(),
    ] {
        assert!(text.contains(&said), "{said}\n{text}");
    }
    assert_eq!(hookups(&h), Vec::new());
    // Corrected, it holds, and is kept.
    answers(&h, &task, &checker(&prefix, &manifest(&prefix)));
    let (text, is_error) = result(&mut h);
    assert!(!is_error, "{text}");
    assert_eq!(hookups(&h).len(), 1);
    assert_eq!(h.rig.backend.started().len(), 1);
    h.stop();
}

#[test]
fn a_blueprint_refused_every_time_ends_in_a_report_of_each_answer() {
    let (mut h, _, task, prefix) = asked(creating(asking()));
    let uncapped = manifest(&prefix).replacen("max_items = 1\n", "", 1);
    let six = format!(
        "{}\n[[graph.stages]]\nname = \"more\"\nmodel_role = \"fast\"\n\n[[graph.stages]]\nname = \
         \"again\"\nmodel_role = \"fast\"\n",
        manifest(&prefix)
    );
    answers(&h, &task, &checker(&prefix, &uncapped));
    wait_continued(&h, 1);
    answers(&h, &task, &checker(&prefix, "not [toml"));
    wait_continued(&h, MAKE_CONTINUES);
    answers(&h, &task, &checker(&prefix, &six));
    let (text, is_error) = result(&mut h);
    assert!(is_error, "{text}");
    assert!(
        text.starts_with(
            "The new agent couldn't be set up: its answer was refused 3 times: the agent maker's \
             first answer, and each answer it gave after it was told what was wrong. It was to \
             make shot.frame with a blueprint of its own.\nAnswer 1 was refused for:\n- the \
             fan-out of the stage `draw` sets no `max_items`: set it, so the work it hands out is \
             capped\nAnswer 2 was refused for:\n- `manifest` doesn't read as TOML ("
        ),
        "{text}"
    );
    assert!(
        text.contains(
            "Answer 3 was refused for:\n- it has 6 stages: an agent's own blueprint has 1 to 5"
        ),
        "{text}"
    );
    assert!(
        text.contains(
            "hands work only to polywright-make-image, polywright-make-sprite, polywright-check"
        ),
        "{text}"
    );
    assert!(text.ends_with(RETRY), "{text}");
    assert_eq!(hookups(&h), Vec::new());
    assert_eq!(h.rig.store.inner.load_agent_manifest(AGENT).unwrap(), None);
    h.stop();
}

#[test]
fn a_blueprint_that_can_t_be_kept_saves_nothing_and_says_so() {
    let (mut h, _, task, prefix) = asked(creating(asking()));
    h.rig.store.fail.set("save_agent_manifest");
    answers(&h, &task, &checker(&prefix, &manifest(&prefix)));
    let (text, is_error) = result(&mut h);
    assert!(is_error, "{text}");
    assert!(
        text.starts_with("Could not save the new specialist: "),
        "{text}"
    );
    assert_eq!(hookups(&h), Vec::new());
    h.stop();
}

/// The story's shot, with a poster beside its frame.
fn with_poster(rig: &Rig) {
    let mut shot: KindDef = story_kinds().remove(2);
    let mut poster = shot.parts[0].clone();
    poster.name = "poster".to_string();
    shot.parts.push(poster);
    rig.store.inner.save_kind(&shot).unwrap();
}

#[test]
fn an_agent_that_makes_two_pieces_a_block_each_makes_gets_a_blueprint_of_its_own() {
    let mut args = asking();
    args["produces"] =
        json!([{"kind": "shot", "slot": "frame"}, {"kind": "shot", "slot": "poster"}]);
    let rig = creating(args);
    with_poster(&rig);
    // The project already has an agent with a blueprint of its own.
    let sketcher = format!("{OURS}sketcher");
    let helper = Hookup::new(
        "sketcher",
        "Sketcher",
        &sketcher,
        super::kinds::kind("shot"),
    );
    rig.store.inner.save_hookup(&helper).unwrap();
    let helper = manifest(OURS).replace(&format!("{OURS}{AGENT}"), &sketcher);
    rig.store
        .inner
        .save_agent_manifest("sketcher", &helper)
        .unwrap();
    let (mut h, _, task, prefix) = asked(rig);
    // The maker sets it up, told it needs a blueprint, and which agents a
    // stage may hand work to.
    let request = h.rig.backend.started_task(&task);
    assert_eq!(request.specialist, "agent-maker");
    let agents = &request.context[2].1;
    assert!(
        agents.ends_with(&format!(
            "Agents with blueprints of their own, which a stage may hand work to by these names: \
             {sketcher}."
        )),
        "{agents}"
    );
    assert!(
        request.instructions.contains(
            "It makes: shot.frame and shot.poster, on the item it is started on. One block hands \
             back one file, so it needs a blueprint of its own"
        ),
        "{}",
        request.instructions
    );
    // A hookup of one block can't make both.
    let mut one = checker(&prefix, "");
    one["manifest"] = Value::Null;
    one["blueprint"] = json!("polywright-make-image");
    answers(&h, &task, &one);
    let told = wait_continued(&h, 1);
    assert!(
        told[0].0.contains(
            "the agent makes shot.frame and shot.poster, and a block hands back one file: \
             `manifest` is its own blueprint"
        ),
        "{}",
        told[0].0
    );
    // A blueprint that lands only the frame is refused for the poster;
    // one that lands both holds.
    answers(&h, &task, &checker(&prefix, &manifest(&prefix)));
    let told = wait_continued(&h, 2);
    assert!(
        told[1].0.contains(
            "nothing lands on `shot.poster`: declare the file that makes it in the blueprint's \
             output stage, and land it there in `outputs`"
        ),
        "{}",
        told[1].0
    );
    let both = manifest(&prefix)
        .replace("max_items = 1\nmax_attempts = 2\non_worker_failure = \"continue\"\n\n[[graph.stages]]\nname = \"check\"",
                 "max_items = 2\nmax_attempts = 2\non_worker_failure = \"continue\"\n\n[[graph.stages]]\nname = \"check\"")
        .replace(
            "artifacts = [{ name = \"image\", mime_type = \"image/*\", required = true, description = \"The checked frame.\" }]",
            "artifacts = [{ name = \"image\", mime_type = \"image/*\", required = true, description = \"The checked frame.\" }, { name = \"poster\", mime_type = \"image/*\", required = true, description = \"The poster.\" }]",
        );
    let mut answer_with = checker(&prefix, &both);
    answer_with["outputs"] = json!({"image": "shot.frame", "poster": "shot.poster"});
    answers(&h, &task, &answer_with);
    let (text, is_error) = result(&mut h);
    assert!(!is_error, "{text}");
    let made = hookups(&h);
    assert_eq!(made[0].outputs.len(), 2);
    h.stop();
}

/// A rig whose Project Agent dispatches the frame checker `times` times,
/// with the agent saved under `prefix` in the project.
fn saved_rig(prefix: &str, times: usize) -> Rig {
    let mut steps = Vec::new();
    for _ in 0..times {
        steps.push(calls(vec![call("d", DISPATCH_SPECIALIST, dispatch())]));
        steps.push(reply("Started."));
    }
    let rig = rig_with(steps);
    let store = &rig.store.inner;
    let mut kept = store.load_manifest().unwrap().unwrap();
    kept.agent_prefix = Some(prefix.to_string());
    store.save_manifest(&kept).unwrap();
    let mut hookup = Hookup::new(
        AGENT,
        "Frame checker",
        &format!("{prefix}{AGENT}"),
        super::kinds::kind("shot"),
    );
    hookup
        .outputs
        .insert("image".to_string(), "shot.frame".parse().unwrap());
    store.save_hookup(&hookup).unwrap();
    store.save_agent_manifest(AGENT, &manifest(prefix)).unwrap();
    rig
}

const OURS: &str = "polywright-demo-3fa9c1-";
const THEIRS: &str = "polywright-other-0b77e2-";

#[test]
fn two_projects_with_an_agent_of_the_same_id_install_it_under_two_names() {
    // Another project installed its frame checker on this machine.
    let rig = saved_rig(OURS, 1);
    let other = crate::own_blueprint::render(&manifest(THEIRS), (AGENT, "Frame checker")).unwrap();
    let theirs = rig
        .backend
        .inner
        .seed_blueprint(&other.name, &other.manifest);
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Draw the opening's frame");
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    let ours = format!("{OURS}{AGENT}");
    assert_eq!(request.blueprint.unwrap().name, ours);
    assert!(installed(&h, &ours).is_some());
    // Theirs is as it was.
    assert_eq!(installed(&h, &other.name), Some(theirs.digest));
    assert_eq!(updates(&h, &other.name), 0);
    h.stop();
}

#[test]
fn a_changed_blueprint_is_installed_again_by_its_digest_without_a_question() {
    let rig = saved_rig(OURS, 2);
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Draw the opening's frame");
    let first = h.task_started();
    let before = h.rig.backend.started_task(&first).blueprint.unwrap();
    h.turn_finished();
    // The project's file changes: its next run installs it again, pinned
    // to the revision PolyWright wrote, and asks nothing.
    let changed = manifest(OURS).replace("max_attempts = 2", "max_attempts = 3");
    h.rig
        .store
        .inner
        .save_agent_manifest(AGENT, &changed)
        .unwrap();
    h.say(&conversation, "Once more");
    let started = h.rig.backend.wait_started(2);
    let after = started[1].blueprint.clone().unwrap();
    assert_eq!(after.name, before.name);
    assert_ne!(after.digest, before.digest);
    assert_eq!(installed(&h, &after.name), Some(after.digest.clone()));
    let calls = h.rig.backend.calls();
    let pinned = calls.iter().any(|call| {
        matches!(call, FakeBackendCall::UpdateBlueprint { name, digest, .. }
            if *name == after.name && *digest == before.digest)
    });
    assert!(pinned, "{calls:?}");
    assert_eq!(h.count(&|e| matches!(e, Event::TaskNeedsInput { .. })), 0);
    h.stop();
}

#[test]
fn a_copy_changed_outside_polywright_is_left_alone_and_asked_about() {
    let rig = saved_rig(OURS, 2);
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Draw the opening's frame");
    let first = h.task_started();
    h.rig.backend.started_task(&first);
    h.turn_finished();
    // Someone edits the installed agent and the check block in Leviath.
    let name = format!("{OURS}{AGENT}");
    let theirs = crate::own_blueprint::render(
        &manifest(OURS).replace("max_attempts = 2", "max_attempts = 5"),
        (AGENT, "Frame checker"),
    )
    .unwrap();
    let edited = h.rig.backend.inner.seed_blueprint(&name, &theirs.manifest);
    let check = h.rig.backend.inner.seed_blueprint(
        "polywright-check",
        &format!("{}# mine\n", blueprints::MANIFEST_HEADER),
    );
    h.say(&conversation, "Once more");
    // Its next run asks before replacing it, and replaces neither.
    let (_, prompt, _) = question_about(&mut h, &name);
    assert!(prompt.contains("Frame checker"), "{prompt}");
    assert_eq!(updates(&h, &name), 0);
    assert_eq!(updates(&h, "polywright-check"), 0);
    assert_eq!(installed(&h, &name), Some(edited.digest));
    assert_eq!(installed(&h, "polywright-check"), Some(check.digest));
    h.stop();
}
