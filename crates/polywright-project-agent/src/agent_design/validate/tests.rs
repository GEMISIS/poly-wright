//! The agent maker's answer, read as a hookup and held to the project:
//! every check refuses with a sentence the maker can act on.

use polywright_core::kind::KindId;
use serde_json::{Value, json};

use super::*;
use crate::agent_design::tests::studio;

/// The frame artist, as the maker answers it.
fn frame_artist() -> Value {
    json!({
        "id": "frame-artist",
        "name": "Frame artist",
        "description": "Draws a frame from its shot and its cast's portraits.",
        "for": "frame",
        "blueprint": "polywright-make-image",
        "inputs": {"task": ["frame.shot"], "references": ["frame.cast.portrait"]},
        "with": {"instructions": "Wide cinematic frames, muted palette, no text."},
        "outputs": {"image": "frame.picture"}
    })
}

/// The piece `said` (`kind.piece`) an agent is asked to make.
fn aim(said: &str) -> Aim {
    let (kind, piece) = said.split_once('.').unwrap();
    Aim {
        kind: KindId::new(kind).unwrap(),
        piece: piece.to_owned(),
        set: None,
        writes: None,
        file: false,
    }
}

/// `answer` read for an agent asked to make `piece` in the studio, under
/// the id and name `named` when a structure proposed it, with an agent
/// "mapper" saved with its graph.
fn read(answer: &Value, piece: &str, named: Option<(&str, &str)>) -> Result<Hookup, Vec<String>> {
    read_for(answer, &aim(piece), named)
}

/// [`read`], for an agent aimed at `aim`.
fn read_for(answer: &Value, aim: &Aim, named: Option<(&str, &str)>) -> Result<Hookup, Vec<String>> {
    let (catalog, registry) = studio();
    let graphs = ["mapper".to_owned()];
    let held = Held {
        catalog: &catalog,
        registry: &registry,
        graphs: &graphs,
        id_problem: &|id| {
            let spaced = id.is_empty() || id.contains(' ');
            spaced.then(|| format!("its id \"{id}\" is not kebab-case."))
        },
    };
    let asked = Asked { aim, named };
    hookup_of(&answer.to_string(), &asked, &held)
}

#[test]
fn a_piece_written_whole_takes_the_block_that_writes_it_and_lands_its_answer() {
    let map = Aim {
        writes: Some(blocks::MAKE_DATA_ID),
        ..aim("level.map")
    };
    let designer = json!({
        "id": "level-designer",
        "name": "Level designer",
        "description": "Lays a level out from its tile set.",
        "for": "level",
        "blueprint": "polywright-make-data",
        "inputs": {},
        "with": {"instructions": "Open levels."},
        "outputs": {"answer": "level.map"}
    });
    let hookup = read_for(&designer, &map, None).unwrap();
    assert_eq!(hookup.outputs["answer"].to_string(), "level.map");
    // The text block writes text, not this map.
    let mut texted = designer.clone();
    texted["blueprint"] = json!("polywright-make-text");
    assert_eq!(
        read_for(&texted, &map, None).unwrap_err(),
        [
            "`level.map` is written whole as data, which `polywright-make-data` writes as its \
          answer: `blueprint` is that block, and `outputs` lands `answer` on the piece"
        ]
    );
    // And a script, the data block.
    let script = Aim {
        writes: Some(blocks::MAKE_TEXT_ID),
        ..aim("beat.script")
    };
    let mut scripted = designer;
    scripted["for"] = json!("beat");
    scripted["outputs"] = json!({"answer": "beat.script"});
    assert_eq!(
        read_for(&scripted, &script, None).unwrap_err(),
        [
            "`beat.script` is written whole as text, which `polywright-make-text` writes as its \
          answer: `blueprint` is that block, and `outputs` lands `answer` on the piece"
        ]
    );
}

/// What is wrong with `answer` for the frame's picture.
fn refused(answer: &Value) -> Vec<String> {
    read(answer, "frame.picture", None).unwrap_err()
}

/// The frame artist with `change` made to its answer.
fn changed(change: &dyn Fn(&mut Value)) -> Value {
    let mut answer = frame_artist();
    change(&mut answer);
    answer
}

#[test]
fn a_hookup_that_holds_is_ready_to_save() {
    let hookup = read(&frame_artist(), "frame.picture", None).unwrap();
    assert_eq!(
        hookup.to_toml(),
        "schema = 2\nid = \"frame-artist\"\nname = \"Frame artist\"\n\
         description = \"Draws a frame from its shot and its cast's portraits.\"\n\
         blueprint = \"polywright-make-image\"\nfor = \"frame\"\n\n[inputs]\n\
         references = \"frame.cast.portrait\"\ntask = \"frame.shot\"\n\n[with]\n\
         instructions = \"Wide cinematic frames, muted palette, no text.\"\n\n[outputs]\n\
         image = \"frame.picture\"\n"
    );
    // The frames of a beat fill a clip maker's frames, in their order.
    let clip = json!({
        "id": "clip-maker", "name": "Clip maker", "description": "Films a beat from its frames.",
        "for": "beat", "blueprint": "polywright-make-video",
        "inputs": {"task": ["beat.summary"], "frames": ["beat<frame.picture"]},
        "with": {"instructions": "Slow, steady camera.", "seconds": 6, "context": null},
        "outputs": {"video": "beat.clip"}
    });
    let hookup = read(&clip, "beat.clip", None).unwrap();
    assert_eq!(hookup.inputs["frames"].to_string(), "beat<frame.picture");
    assert_eq!(hookup.with["seconds"], InputValue::Int(6));
    // A null fixes nothing.
    assert_eq!(hookup.with.get("context"), None);
}

#[test]
fn a_list_input_may_name_several_pieces_and_one_value_only_one() {
    // The cast's portraits, the lead's, and the frame's own sketch: one
    // list of references, in the order named.
    let answer = changed(&|answer| {
        answer["inputs"]["references"] =
            json!(["frame.cast.portrait", "frame.lead.portrait", "frame.sketch"]);
    });
    let hookup = read(&answer, "frame.picture", None).unwrap();
    assert!(
        hookup.to_toml().contains(
            "references = [\n    \"frame.cast.portrait\",\n    \"frame.lead.portrait\",\n    \
             \"frame.sketch\",\n]\n"
        ),
        "{}",
        hookup.to_toml()
    );
    // A list of one is the one piece.
    let answer = changed(&|answer| answer["inputs"]["task"] = json!(["frame.shot"]));
    let hookup = read(&answer, "frame.picture", None).unwrap();
    assert_eq!(hookup.inputs["task"].to_string(), "frame.shot");
    // The answer always writes a list: a bare piece is not one.
    let bare = changed(&|answer| answer["inputs"]["task"] = json!("frame.shot"));
    let problems = refused(&bare);
    assert!(
        problems[0].starts_with("the answer doesn't read as a hookup (invalid type: string"),
        "{problems:?}"
    );
    // Text takes one piece; an empty list or a piece misspelt in a list
    // is said for its input.
    let answer = changed(&|answer| {
        answer["inputs"]["task"] = json!(["frame.shot", "frame.beat.summary"]);
        answer["inputs"]["references"] = json!(["frame.cast.portrait", "frame cast"]);
        answer["inputs"]["context"] = json!([]);
    });
    assert_eq!(
        refused(&answer),
        [
            "the input `context`: an input's list of pieces is empty: name at least one piece, \
             such as frame.shot, or leave the input out",
            "the input `references`: `frame cast` doesn't name a piece: write kind.piece, such \
             as frame.shot; kind.link.piece for a piece one link away, such as \
             frame.beat.summary; or kind<other.piece for that piece of every item of another \
             kind that links to this one, such as beat<frame.image; end any of them in :file \
             to name the file piece where a field of its kind has the same name, such as \
             tileset.tiles:file",
            "the input `task` takes text, one value, so it is filled from one piece, and \
             `[frame.shot, frame.beat.summary]` names 2: keep one; only an input that takes a \
             list (of files, paths, text or records) is filled from several",
        ]
    );
}

#[test]
fn what_the_project_settles_is_set_and_what_is_left_out_is_wired() {
    // Proposed under an id and a name, it has them whatever it answered;
    // the piece its file lands on is the one it was asked to make.
    let answer = changed(&|answer| {
        answer["id"] = json!("mapper");
        answer["name"] = json!("  ");
        answer["outputs"] = json!({});
    });
    let named = Some(("frame-artist", "Frame artist"));
    let hookup = read(&answer, "frame.picture", named).unwrap();
    assert_eq!(
        (hookup.id.as_str(), hookup.name.as_str()),
        ("frame-artist", "Frame artist")
    );
    assert_eq!(hookup.outputs["image"].to_string(), "frame.picture");
    // An input the answer left out takes the kind's piece of its name.
    let kinds = ["id = \"sting\"\nname = \"Sting\"\n\
         fields = { type = \"object\", properties = { context = { type = \"string\" } } }\n\
         [[parts]]\nname = \"sound\"\naccepts = [\"audio/*\"]\ncontract = \"audio@1\"\n\
         purpose = \"fanfare\"\n"];
    let kinds = kinds.iter().map(|text| toml::from_str(text).unwrap());
    let (catalog, problems) = KindCatalog::with_project(kinds.collect());
    assert_eq!(problems, Vec::new());
    let held = Held {
        catalog: &catalog,
        registry: &MimeRegistry::builtin(),
        graphs: &[],
        id_problem: &|_| None,
    };
    let aim = aim("sting.sound");
    let asked = Asked {
        aim: &aim,
        named: None,
    };
    let answer = json!({
        "id": "stinger", "name": "Stinger", "description": "Makes a sting.", "for": "sting",
        "blueprint": "polywright-make-sound", "inputs": {},
        "with": {"instructions": "Short and bright."}, "outputs": {}
    });
    let hookup = hookup_of(&answer.to_string(), &asked, &held).unwrap();
    assert_eq!(hookup.inputs["context"].to_string(), "sting.context");
    assert_eq!(hookup.outputs["audio"].to_string(), "sting.sound");
    // No block is made for a fanfare, so none is the wrong one.
}

#[test]
fn an_answer_that_is_no_hookup_says_what_one_holds() {
    let (catalog, registry) = studio();
    let held = Held {
        catalog: &catalog,
        registry: &registry,
        graphs: &[],
        id_problem: &|_| None,
    };
    let aim = aim("frame.picture");
    let asked = Asked {
        aim: &aim,
        named: None,
    };
    let problems = hookup_of("Here is the hookup you asked for.", &asked, &held).unwrap_err();
    assert_eq!(problems.len(), 1);
    assert!(
        problems[0].starts_with("the answer doesn't read as a hookup (expected value at line 1"),
        "{problems:?}"
    );
    assert!(
        problems[0].ends_with(
            "answer with one JSON object holding id, name, description, for, blueprint, inputs, \
             with and outputs"
        ),
        "{problems:?}"
    );
}

#[test]
fn an_id_a_name_and_a_description_it_cant_be_saved_under_are_refused() {
    let unnamed = changed(&|answer| {
        answer["id"] = json!("frame artist");
        answer["name"] = json!(" ");
        answer["description"] = json!("");
    });
    assert_eq!(
        refused(&unnamed),
        [
            "its id \"frame artist\" is not kebab-case.",
            "`name` is empty: name the agent in two or three words",
            "`description` is empty: say in one sentence what it makes and from what",
        ]
    );
    // An agent saved with its graph keeps its file.
    let taken = changed(&|answer| answer["id"] = json!("mapper"));
    assert_eq!(
        refused(&taken),
        [
            "the project already has an agent \"mapper\", saved with a graph of its own: give this \
          one another id"
        ]
    );
}

#[test]
fn a_blueprint_that_is_no_block_is_refused_with_the_blocks_there_are() {
    let whole = changed(&|answer| {
        answer["blueprint"] = json!("polywright-check");
        answer["name"] = json!("");
        // Nothing past the block is read without one.
        answer["inputs"] = json!({"task": ["no piece"]});
    });
    assert_eq!(
        refused(&whole),
        [
            "`name` is empty: name the agent in two or three words",
            "`polywright-check` is no block an agent can be: `blueprint` is one of \
             polywright-make-image, polywright-make-sprite, polywright-make-video, \
             polywright-make-music, polywright-make-speech, polywright-make-sound",
        ]
    );
}

/// An agent that makes a set is held to its set block alone, and its
/// report names that block.
#[test]
fn a_set_names_only_its_set_block() {
    let sheet = Aim {
        set: Some(blocks::MAKE_FRAMES_ID),
        ..aim("creature.sprite")
    };
    let report = report_text(&sheet, &[vec!["wrong".to_owned()]]);
    assert!(
        report.contains("names one block (polywright-make-frames) as its `blueprint`"),
        "{report}"
    );
}

#[test]
fn a_hookup_for_another_kind_is_refused() {
    let other = changed(&|answer| {
        answer["for"] = json!("beat");
        answer["inputs"] = json!({"task": ["beat.summary"]});
    });
    assert_eq!(
        refused(&other),
        [
            "`for` is `beat`, but the agent makes `frame.picture`: `for` is `frame`",
            "`beat.summary` starts at `beat`, but this agent is for `frame`: start it with \
             `frame.`",
        ]
    );
    let unreadable = changed(&|answer| answer["for"] = json!("Frame!"));
    assert_eq!(
        refused(&unreadable),
        ["`for` is `Frame!`, but the agent makes `frame.picture`: `for` is `frame`"]
    );
}

#[test]
fn an_input_no_piece_can_fill_is_refused_saying_what_is_valid() {
    let wired = changed(&|answer| {
        answer["inputs"] = json!({
            "task": ["frame shot"],
            "context": ["frame.plot"],
            "references": ["frame.shot"],
            "pose": ["frame.shot"],
            "spec": ["frame.shot"],
            "note": ["frame.shot"],
        });
    });
    let problems = refused(&wired);
    assert_eq!(problems.len(), 6, "{problems:?}");
    for said in [
        "`note` is an input PolyWright fills itself on every run: leave it out",
        "`spec` is an input PolyWright fills itself on every run: leave it out",
        "the input `references` takes a list, each a file (image/*), and `frame.shot` is short \
         text",
    ] {
        assert!(
            problems.iter().any(|problem| problem == said),
            "{said}\n{problems:?}"
        );
    }
    let starts = |start: &str| problems.iter().any(|problem| problem.starts_with(start));
    assert!(starts(
        "the input `task`: `frame shot` doesn't name a piece: write kind.piece"
    ));
    assert!(starts("`frame` has no piece `plot`; it has "));
    assert!(starts(
        "`polywright-make-image` takes no input `pose`; it takes task, "
    ));
}

#[test]
fn a_hookup_without_instructions_or_with_a_model_is_refused() {
    let instructions = "`with.instructions` is missing or empty: write the agent's standing \
        instructions for this project in a few sentences (the look, voice or style to keep, \
        what must stay the same from item to item, what the user asked for)";
    for with in [
        json!({}),
        json!({"instructions": "  "}),
        json!({"instructions": 3}),
    ] {
        let problems = refused(&changed(&|answer| answer["with"] = with.clone()));
        assert_eq!(problems[0], instructions, "{with}");
    }
    let fixed = changed(&|answer| {
        answer["with"]["model"] = json!("muse-image-1.0");
        answer["with"]["spec"] = json!("1280x720");
    });
    assert_eq!(
        refused(&fixed),
        [
            "`with` sets `model`, and a block picks its own models: leave it out",
            "`spec` is an input PolyWright fills itself on every run: leave it out",
        ]
    );
}

#[test]
fn only_the_blocks_file_lands_and_only_on_the_piece_asked_for() {
    let elsewhere = changed(&|answer| {
        answer["outputs"] = json!({"image": "frame.sketch", "report": "frame.shot"});
    });
    assert_eq!(
        refused(&elsewhere),
        [
            "the agent makes `frame.picture`, so `image` lands there, not on `frame.sketch`",
            "`report` is nothing `polywright-make-image` hands back to land, and only that lands \
             on a piece: `outputs` names only image",
        ]
    );
    let unwritten = changed(&|answer| answer["outputs"] = json!({"image": "the picture"}));
    assert_eq!(
        refused(&unwritten),
        ["the agent makes `frame.picture`, so `image` lands there, not on `the picture`"]
    );
    // A block whose file the piece doesn't take is said by the check.
    let sound = changed(&|answer| {
        answer["blueprint"] = json!("polywright-make-music");
        answer["inputs"] = json!({});
        answer["outputs"] = json!({});
    });
    let problems = refused(&sound);
    assert!(
        problems[0].starts_with("the artifact `audio` is audio/*, and `frame.picture` is "),
        "{problems:?}"
    );
}

#[test]
fn a_block_made_for_something_else_than_the_piece_is_refused() {
    let line = |blueprint: &str| {
        json!({
            "id": "voice", "name": "Voice", "description": "Speaks a line.", "for": "line",
            "blueprint": blueprint, "inputs": {"task": ["line.words"]},
            "with": {"instructions": "Warm and unhurried."}, "outputs": {}
        })
    };
    assert!(read(&line("polywright-make-speech"), "line.voice", None).is_ok());
    assert_eq!(
        read(&line("polywright-make-music"), "line.voice", None).unwrap_err(),
        [
            "`line.voice` is made for speech, which `polywright-make-speech` makes; \
          `polywright-make-music` makes music: use `polywright-make-speech`"
        ]
    );
    assert_eq!(
        read(&line("polywright-make-sound"), "line.voice", None).unwrap_err(),
        [
            "`line.voice` is made for speech, which `polywright-make-speech` makes; \
          `polywright-make-sound` makes sound effect: use `polywright-make-speech`"
        ]
    );
    let sprite = changed(&|answer| answer["blueprint"] = json!("polywright-make-sprite"));
    assert_eq!(
        refused(&sprite),
        [
            "`frame.picture` is made for illustration, which `polywright-make-image` makes; \
          `polywright-make-sprite` makes sprite: use `polywright-make-image`"
        ]
    );
    // A piece that says nothing of what it is for takes either.
    let sketch = changed(&|answer| {
        answer["blueprint"] = json!("polywright-make-sprite");
        answer["outputs"] = json!({});
    });
    assert!(read(&sketch, "frame.sketch", None).is_ok());
}

#[test]
fn a_refusal_and_the_last_report_say_every_problem_and_what_holds() {
    let problems = ["first".to_owned(), "second".to_owned()];
    assert_eq!(
        refusal_text(&problems),
        "PolyWright checked the hookup you answered with, and it can't be saved as it is:\n\
         - first\n- second\n\nAnswer again with the whole hookup: every line above fixed, the \
         rest as it was."
    );
    let refused = [problems.to_vec(), vec!["third".to_owned()]];
    assert_eq!(
        report_text(&aim("frame.picture"), &refused),
        "its hookup was refused 2 times: the agent maker's first answer, and each answer it \
         gave after it was told what was wrong. It was to make `frame.picture` as a hookup of \
         one block.\n\
         Answer 1 was refused for:\n- first\n- second\n\
         Answer 2 was refused for:\n- third\n\
         A hookup that holds names one block (polywright-make-image, polywright-make-sprite, \
         polywright-make-video, polywright-make-music, polywright-make-speech, \
         polywright-make-sound) as its `blueprint`, is `for` the kind `frame`, lands the \
         block's file on `frame.picture`, fills each input it wires from a piece of that kind \
         written `kind.piece`, `kind.link.piece` or `kind<other.piece` whose type the input \
         takes (each input a list of one or more such pieces, several only for an input that \
         takes a list, put together in order), and says how the agent works in `with.instructions`."
    );
}
