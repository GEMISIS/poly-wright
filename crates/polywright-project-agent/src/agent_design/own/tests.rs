//! The maker's answer with a blueprint of the agent's own: when an ask
//! needs one, and every check it is held to, each refusing with a sentence
//! the maker can act on.

use polywright_agents::agent_maker::{EXAMPLE, EXAMPLE_PREFIX};
use polywright_core::kind::KindId;
use serde_json::json;

use super::*;
use crate::agent_design::tests::{asking, studio};

const PREFIX: &str = "polywright-studio-abcdef-";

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

/// The example blueprint, named for the studio's frame checker.
fn manifest() -> String {
    EXAMPLE.replace(EXAMPLE_PREFIX, PREFIX)
}

/// The frame checker, as the maker answers it with `manifest`.
fn checker(manifest: &str) -> Value {
    json!({
        "id": "frame-checker",
        "name": "Frame checker",
        "description": "Draws a frame and checks it against the film's rules.",
        "for": "frame",
        "blueprint": format!("{PREFIX}frame-checker"),
        "inputs": {"references": ["frame.cast.portrait"]},
        "with": {"rules": "No text in the frame."},
        "outputs": {"image": "frame.picture"},
        "manifest": manifest,
    })
}

/// `answer` read for an agent asked to make `aims` in the studio, under
/// `named` when it was proposed, Leviath saying `leviath` of it.
fn read_as(
    answer: &Value,
    aims: &[Aim],
    named: Option<(&str, &str)>,
    leviath: &dyn Fn(&ShippedBlueprint) -> Vec<String>,
) -> Result<(Hookup, String), Vec<String>> {
    let (catalog, registry) = studio();
    let graphs = ["mapper".to_owned()];
    let held = Held {
        catalog: &catalog,
        registry: &registry,
        graphs: &graphs,
        id_problem: &|id| {
            id.contains(' ')
                .then(|| format!("its id \"{id}\" is not kebab-case."))
        },
    };
    let workers = ["polywright-make-image", "polywright-check"].map(str::to_owned);
    let machine = Machine {
        prefix: PREFIX,
        workers: &workers,
        leviath,
    };
    let wanted = Wanted { aims, named };
    blueprint_of(&answer.to_string(), &wanted, &held, &machine)
}

/// `answer` read for the frame's picture, Leviath taking it.
fn read(answer: &Value) -> Result<(Hookup, String), Vec<String>> {
    read_as(answer, &[aim("frame.picture")], None, &|_| Vec::new())
}

/// The frame checker with `change` made to its answer.
fn changed(change: &dyn Fn(&mut Value)) -> Value {
    let mut answer = checker(&manifest());
    change(&mut answer);
    answer
}

#[test]
fn several_pieces_of_one_kind_a_block_each_makes_need_a_blueprint() {
    let (catalog, _) = studio();
    let routed = |produces: &[&str]| several(&asking(produces), &catalog, &[]);
    assert_eq!(
        routed(&["frame.picture", "frame.sketch"]),
        Some(vec![aim("frame.picture"), aim("frame.sketch")])
    );
    // Named twice, a piece is one.
    assert_eq!(
        routed(&["frame.picture", "frame.sketch", "frame.picture"]),
        Some(vec![aim("frame.picture"), aim("frame.sketch")])
    );
    // One piece, two kinds, or a piece no block makes: not this.
    assert_eq!(routed(&["frame.picture"]), None);
    assert_eq!(routed(&["frame.picture", "beat.clip"]), None);
    assert_eq!(routed(&["frame.picture", "frame.boards"]), None);
    // Nor one written whole as a block's answer: a worker hands back no file.
    assert_eq!(routed(&["beat.clip", "beat.script"]), None);
    assert_eq!(routed(&[]), None);
    // A piece that is a set (here a theme longer than one request makes)
    // is its set block's alone.
    let ceilings = [Ceiling {
        mime: "audio/*".to_owned(),
        purpose: Some("music".to_owned()),
        seconds: 10.0,
    }];
    let long = asking(&["beat.clip", "beat.theme"]);
    assert_eq!(several(&long, &catalog, &ceilings), None);
    assert!(several(&long, &catalog, &[]).is_some());
}

#[test]
fn an_answer_says_whether_it_carries_a_blueprint() {
    assert_eq!(
        manifest_in(&checker("[graph]").to_string()).as_deref(),
        Some("[graph]")
    );
    assert_eq!(manifest_in(r#"{"manifest": null}"#), None);
    assert_eq!(manifest_in("not json"), None);
    let aims = [aim("frame.picture"), aim("frame.sketch"), aim("beat.clip")];
    assert_eq!(said(&aims[..1]), "frame.picture");
    assert_eq!(said(&aims), "frame.picture, frame.sketch and beat.clip");
    assert_eq!(said(&[]), "");
    assert_eq!(
        needs_blueprint(&aims[..2]),
        "the agent makes frame.picture and frame.sketch, and a block hands back one file: \
         `manifest` is its own blueprint, written as `own` says, whose stages hand each piece to \
         a block, and `blueprint` is its name"
    );
}

#[test]
fn a_blueprint_that_holds_is_ready_to_save_as_it_was_written() {
    let (hookup, kept) = read(&checker(&manifest())).unwrap();
    assert_eq!(kept, manifest());
    assert_eq!(
        hookup.to_toml(),
        "schema = 2\nid = \"frame-checker\"\nname = \"Frame checker\"\n\
         description = \"Draws a frame and checks it against the film's rules.\"\n\
         blueprint = \"polywright-studio-abcdef-frame-checker\"\nfor = \"frame\"\n\n[inputs]\n\
         references = \"frame.cast.portrait\"\n\n[with]\nrules = \"No text in the frame.\"\n\n\
         [outputs]\nimage = \"frame.picture\"\n"
    );
    // Proposed under an id and a name, it takes them.
    let named = ("frame-checker", "Checked frames");
    let (hookup, _) = read_as(
        &checker(&manifest()),
        &[aim("frame.picture")],
        Some(named),
        &|_| Vec::new(),
    )
    .unwrap();
    assert_eq!(hookup.name, "Checked frames");
    // Its list of references may be filled from every linked kind's
    // pictures, in the order named.
    let both = changed(&|answer| {
        answer["inputs"]["references"] = json!(["frame.cast.portrait", "frame.lead.portrait"]);
    });
    let (hookup, _) = read(&both).unwrap();
    assert_eq!(
        hookup.inputs["references"].to_string(),
        "[frame.cast.portrait, frame.lead.portrait]"
    );
}

#[test]
fn an_answer_that_doesn_t_read_or_names_the_agent_badly_is_refused() {
    let problems = read_as(&json!("nonsense"), &[aim("frame.picture")], None, &|_| {
        Vec::new()
    });
    assert!(
        problems.unwrap_err()[0].starts_with("the answer doesn't read as a hookup ("),
        "the whole answer is one JSON object"
    );
    let badly = changed(&|answer| {
        answer["id"] = json!("frame checker");
        answer["name"] = json!(" ");
        answer["description"] = json!("");
        answer["for"] = json!("beat");
    });
    let problems = read(&badly).unwrap_err();
    assert_eq!(
        problems[..4],
        [
            "its id \"frame checker\" is not kebab-case.".to_owned(),
            "`name` is empty: name the agent in two or three words".to_owned(),
            "`description` is empty: say in one sentence what it makes and from what".to_owned(),
            "`for` is `beat`, but the agent makes frame.picture: `for` is `frame`".to_owned(),
        ]
    );
    let taken = changed(&|answer| answer["id"] = json!("mapper"));
    let problems = read(&taken).unwrap_err();
    assert_eq!(
        problems[0],
        "the project already has an agent \"mapper\", saved with a graph of its own: give this \
         one another id"
    );
}

#[test]
fn a_blueprint_that_isn_t_toml_or_breaks_its_shape_is_refused_whole() {
    let problems = read(&checker("not [toml")).unwrap_err();
    assert_eq!(problems.len(), 1);
    assert!(
        problems[0].starts_with("`manifest` doesn't read as TOML (")
            && problems[0].ends_with(
                "): it is the whole agent.toml, a `[blueprint]` table and a `[graph]` table"
            ),
        "{problems:?}"
    );
    let misnamed = changed(&|answer| answer["blueprint"] = json!("polywright-make-image"));
    assert_eq!(
        read(&misnamed).unwrap_err(),
        [format!(
            "`blueprint` is `polywright-make-image`: it is the name of the agent's own \
             blueprint, `{PREFIX}frame-checker`"
        )]
    );
    let shell = manifest().replace("tools = []", "tools = [\"shell\"]");
    let problems = read(&checker(&shell)).unwrap_err();
    assert!(problems[0].starts_with("the stage `decide` names the tool `shell`"));
}

#[test]
fn a_blueprint_whose_roles_don_t_expand_or_that_leviath_refuses_is_refused() {
    // A stage that also names a role the old way.
    let review = manifest().replacen(
        "model_role = \"fast\"\nmax_revisits = 2",
        "model_role = \"fast\"\nrole = \"fast\"\nmax_revisits = 2",
        1,
    );
    let problems = read(&checker(&review)).unwrap_err();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].starts_with("its stages' roles: "),
        "{problems:?}"
    );
    let refused = read_as(
        &checker(&manifest()),
        &[aim("frame.picture")],
        None,
        &|shipped| vec![format!("Leviath refuses it: {} has no entry", shipped.name)],
    );
    assert_eq!(
        refused.unwrap_err(),
        [format!(
            "Leviath refuses it: {PREFIX}frame-checker has no entry"
        )]
    );
}

#[test]
fn its_hookup_is_held_to_the_kinds_and_the_pieces_it_was_asked_to_make() {
    let wired = changed(&|answer| {
        answer["inputs"] =
            json!({"references": ["frame.cast"], "spec": ["frame.picture"], "rules": ["frame..x"]});
        answer["with"] = json!({"note": "darker", "task": null});
        answer["outputs"] = json!({"image": "frame.sketch", "poster": "nope"});
    });
    let problems = read_as(&wired, &[aim("frame.picture")], None, &|_| Vec::new()).unwrap_err();
    for said in [
        "`spec` is an input PolyWright fills itself on every run: leave it out",
        "`note` is an input PolyWright fills itself on every run: leave it out",
        "the input `rules`: `frame..x` doesn't name a piece",
        "the output `poster`: `nope` doesn't name a piece",
        "`image` lands on `frame.sketch`, which the agent wasn't asked to make: it makes \
         frame.picture",
        "nothing lands on `frame.picture`: declare the file that makes it in the blueprint's \
         output stage, and land it there in `outputs`",
    ] {
        assert!(
            problems.iter().any(|problem| problem.starts_with(said)),
            "{said}\n{problems:#?}"
        );
    }
}

#[test]
fn a_report_says_each_answer_s_problems_and_what_holds() {
    let refused = vec![
        vec!["one".to_owned(), "two".to_owned()],
        vec!["three".to_owned()],
    ];
    let workers = ["polywright-make-image".to_owned()];
    assert_eq!(
        report_text(
            &[aim("frame.picture"), aim("frame.sketch")],
            &refused,
            &workers
        ),
        "its answer was refused 2 times: the agent maker's first answer, and each answer it gave \
         after it was told what was wrong. It was to make frame.picture and frame.sketch with a \
         blueprint of its own.\nAnswer 1 was refused for:\n- one\n- two\nAnswer 2 was refused \
         for:\n- three\nA blueprint that holds is named the project's prefix followed by the \
         agent's id, has 1 to 5 stages that each name a role and no model, hands work only to \
         polywright-make-image from fan-out stages that set `max_items` and `max_attempts`, runs \
         no shell and writes no file, takes text and paths as its inputs, declares each file it \
         makes in an output stage, and lands one on each of frame.picture and frame.sketch."
    );
}
