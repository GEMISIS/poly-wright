//! Choosing how a kind's pieces are shown: when a model is asked and
//! with what, what is kept of each answer, and that nothing that goes
//! wrong keeps a kind from being as it was saved.

use std::sync::Arc;
use std::time::Duration;

use panel_spec::arrange::decision::{INSTRUCTIONS, MAX_TOKENS};
use panel_spec::piece::Piece;
use polywright_backend::tools::{PieceArg, PieceType, SetKindArgs};
use polywright_backend::{ReasonerError, TurnItem};
use polywright_context::testing::Seed;
use polywright_core::capability::roles::{self, Role};
use polywright_core::spend::CallFor;
use polywright_core::store::StateStore;
use polywright_core::worker::NoticeLevel;
use polywright_core::{Command, Event};
use polywright_testkit::wait_until;
use serde_json::json;

use super::*;
use crate::tests::kinds::{item, kind, part};
use crate::tests::support::*;

/// A piece of a kind to make.
fn piece(name: &str, holds: PieceType, about: &str) -> PieceArg {
    PieceArg {
        name: name.to_owned(),
        holds,
        description: Some(about.to_owned()),
        ..PieceArg::default()
    }
}

/// A film's beat: a name, a screenplay and a summary to choose for, and a
/// toggle only one component shows.
fn beat() -> SetKindArgs {
    SetKindArgs {
        kind: "beat".to_owned(),
        name: Some("Beat".to_owned()),
        pieces: vec![
            piece("name", PieceType::ShortText, "What it is called"),
            piece("screenplay", PieceType::LongText, "The scene, as a script"),
            piece("summary", PieceType::LongText, "What happens"),
            piece("done", PieceType::Toggle, "Whether it is written"),
        ],
        ..SetKindArgs::default()
    }
}

/// A unit whose project has the kind `args` makes, with its own panel.
fn made(args: &SetKindArgs) -> Unit {
    let unit = Rig::new(Vec::new()).unit();
    unit.service.set_kind(args).unwrap();
    unit
}

/// A model's answer.
fn answer(text: &str) -> Step {
    billed(reply(text), one_call(Some(40)))
}

/// The piece `name` of the kind `id` as the project now has it.
fn kept(unit: &Unit, id: &str, name: &str) -> Piece {
    let kinds = unit.service.store.load_kinds().unwrap();
    let def = kinds.into_iter().find(|def| def.id == kind(id)).unwrap();
    def.piece(name).unwrap()
}

/// The component kept on the piece `name` of `beat`, in words.
fn shown(unit: &Unit, name: &str) -> Option<String> {
    kept(unit, "beat", name)
        .shown
        .map(|shown| shown_words(&shown))
}

/// The question the request at `index` asked.
fn question(unit: &Unit, index: usize) -> String {
    let request = unit.rig.reasoner.decision_requests().remove(index);
    match request.history.as_slice() {
        [TurnItem::User { text, .. }] => text.clone(),
        other => unreachable!("{other:?}"),
    }
}

const DOC: &str =
    r#"{"component": "text.doc", "options": {"format": "screenplay"}, "hint": "Write the scene."}"#;
const AREA: &str = r#"{"component": "text.area", "options": {}, "hint": "Say what happens."}"#;

#[test]
fn a_kind_with_nothing_to_choose_asks_no_model() {
    let unit = made(&SetKindArgs {
        kind: "tag".to_owned(),
        name: Some("Tag".to_owned()),
        pieces: vec![
            piece("name", PieceType::ShortText, ""),
            piece("on", PieceType::Toggle, ""),
        ],
        ..SetKindArgs::default()
    });
    let decided = unit.service.decide_kind(&kind("tag"));
    assert_eq!(decided.pieces, []);
    assert_eq!(unit.rig.reasoner.decision_requests().len(), 0);
    assert_eq!(
        decided.said(),
        "There is nothing to choose for Tag: each of its pieces already has the component that \
         shows it."
    );
    assert_eq!(
        unit.service.calls_of(&CallFor::Decide),
        CallSpend::default()
    );
}

#[test]
fn each_undecided_piece_is_asked_about_once_and_what_is_chosen_is_kept() {
    let unit = made(&beat());
    let mut first = item("beat/opening");
    first.fields.insert(
        "screenplay".to_owned(),
        json!("INT. STUDIO - NIGHT\n\nAda waits."),
    );
    first
        .fields
        .insert("summary".to_owned(), json!("x".repeat(400)));
    unit.rig.store.inner.save_item(&first).unwrap();
    // Both are long text, asked at once: either answer fits either piece.
    unit.rig.reasoner.decides(answer(DOC));
    unit.rig.reasoner.decides(answer(DOC));

    let decided = unit.service.decide_kind(&kind("beat"));
    assert_eq!(decided.kept(), 2);
    assert_eq!(
        decided.said(),
        "Chose how 2 pieces of Beat are shown: screenplay as text.doc (format: screenplay), \
         summary as text.doc (format: screenplay)."
    );
    assert_eq!(
        shown(&unit, "screenplay").as_deref(),
        Some("text.doc (format: screenplay)")
    );
    assert_eq!(
        kept(&unit, "beat", "screenplay").hint.as_deref(),
        Some("Write the scene.")
    );
    // What only one component shows was never asked about, nor kept.
    assert_eq!(shown(&unit, "done"), None);
    assert_eq!(shown(&unit, "name"), None);

    let requests = unit.rig.reasoner.decision_requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(unit.rig.reasoner.request_count(), 0);
    let request = &requests[0];
    assert_eq!(request.instructions, INSTRUCTIONS);
    assert_eq!(request.models, roles::table().names(Role::Decide));
    assert_eq!(request.effort.as_deref(), Some("low"));
    assert_eq!(request.max_output_tokens, Some(MAX_TOKENS));
    assert!(request.tools.is_empty() && request.context.is_empty());
    let asked = question(&unit, 0);
    assert!(
        asked.starts_with(
            "project: demo.\nkind: beat.\npiece: screenplay (long text). The scene, as a script.\n\
             sample values:\n- INT. STUDIO - NIGHT\n  \n  Ada waits.\n\
             sibling pieces: name, summary, done\n\ncandidates:\n- text.area: "
        ),
        "{asked}"
    );
    // A long value is cut to its bound.
    let asked = question(&unit, 1);
    assert!(
        asked.contains(&format!("- {}...\n", "x".repeat(200))),
        "{asked}"
    );

    // The calls are on the ledger, on their own line.
    let spent = unit.service.calls_of(&CallFor::Decide);
    assert_eq!((spent.calls, spent.priced_micros), (2, 80));

    // Chosen once: asking again costs nothing.
    let again = unit.service.decide_kind(&kind("beat"));
    assert_eq!(again.pieces, []);
    assert_eq!(unit.rig.reasoner.decision_requests().len(), 2);
}

#[test]
fn the_kinds_panels_are_compiled_again_with_what_was_chosen() {
    let unit = made(&beat());
    let doc = |unit: &Unit| {
        let workspace = unit.service.store.load_workspace().unwrap();
        let view = workspace.views.into_iter().find(|view| view.id == "beat");
        view.unwrap().doc.to_string()
    };
    assert!(!doc(&unit).contains("view.text_doc"));
    unit.rig.reasoner.decides(answer(DOC));
    unit.rig.reasoner.decides(answer(AREA));
    let decided = unit.service.decide_kind(&kind("beat"));
    assert_eq!(decided.panels, Vec::<String>::new());
    assert!(doc(&unit).contains("view.text_doc"), "{}", doc(&unit));
}

#[test]
fn an_answer_that_cannot_be_used_keeps_the_general_component_and_is_not_paid_for_twice() {
    let unit = made(&beat());
    unit.rig.reasoner.decides(answer("I would use a document."));
    unit.rig
        .reasoner
        .decides(answer(r#"{"component": "image"}"#));
    let decided = unit.service.decide_kind(&kind("beat"));
    assert_eq!(decided.kept(), 2);
    assert!(
        decided
            .pieces
            .iter()
            .all(|(_, outcome)| matches!(outcome, Outcome::General(_)))
    );
    assert_eq!(
        decided.said(),
        "The model's answer for screenplay, summary of Beat couldn't be used, so the general \
         component shows them. Ask the Project Agent to change it."
    );
    assert_eq!(shown(&unit, "screenplay").as_deref(), Some("text.area"));
    assert_eq!(shown(&unit, "summary").as_deref(), Some("text.area"));
    assert_eq!(kept(&unit, "beat", "summary").hint, None);
    assert_eq!(unit.service.calls_of(&CallFor::Decide).calls, 2);
    unit.service.decide_kind(&kind("beat"));
    assert_eq!(unit.rig.reasoner.decision_requests().len(), 2);
}

#[test]
fn a_model_that_cannot_be_asked_leaves_the_piece_to_be_chosen_later() {
    let unit = made(&beat());
    let failed = billed(
        fails(ReasonerError::Protocol("no provider".to_owned())),
        one_call(None),
    );
    unit.rig.reasoner.decides(failed);
    // Nothing scripted for the second: it fails as well, with no call.
    let decided = unit.service.decide_kind(&kind("beat"));
    assert_eq!(decided.kept(), 0);
    let said = decided.said();
    assert!(
        said.starts_with(
            "Nothing was chosen for screenplay, summary of Beat (the model couldn't be asked: "
        ),
        "{said}"
    );
    assert!(
        said.ends_with("The general component shows them until you choose again."),
        "{said}"
    );
    assert_eq!(shown(&unit, "screenplay"), None);
    // The failed call that reached a provider is still counted.
    let spent = unit.service.calls_of(&CallFor::Decide);
    assert_eq!((spent.calls, spent.unpriced), (1, true));

    // Asked again later, it is chosen; a hint the piece has is kept.
    let mut hinted = beat();
    hinted.pieces = vec![PieceArg {
        hint: Some("Sluglines first.".to_owned()),
        ..piece("screenplay", PieceType::LongText, "The scene, as a script")
    }];
    unit.service.set_kind(&hinted).unwrap();
    unit.rig.reasoner.decides(answer(DOC));
    unit.rig.reasoner.decides(answer(DOC));
    let decided = unit.service.decide_kind(&kind("beat"));
    assert_eq!(decided.kept(), 2);
    assert_eq!(
        kept(&unit, "beat", "screenplay").hint.as_deref(),
        Some("Sluglines first.")
    );
}

#[test]
fn one_piece_chosen_and_one_not_are_both_said() {
    let unit = made(&SetKindArgs {
        pieces: vec![piece("screenplay", PieceType::LongText, "")],
        ..beat()
    });
    unit.rig.reasoner.decides(answer(DOC));
    let decided = unit.service.decide_kind(&kind("beat"));
    assert_eq!(
        decided.said(),
        "Chose how 1 piece of Beat is shown: screenplay as text.doc (format: screenplay)."
    );
    let one = Decided {
        kind: "Beat".to_owned(),
        pieces: vec![
            ("a".to_owned(), Outcome::General("no JSON".to_owned())),
            ("b".to_owned(), Outcome::Unanswered("too slow".to_owned())),
        ],
        problem: None,
        panels: vec!["The panel \"beat\" was left as it was: no.".to_owned()],
    };
    assert_eq!(
        one.said(),
        "The model's answer for a of Beat couldn't be used, so the general component shows it. \
         Ask the Project Agent to change it. Nothing was chosen for b of Beat (too slow). The \
         general component shows it until you choose again. The panel \"beat\" was left as it \
         was: no."
    );
    assert_eq!(
        shown_words(&Shown {
            component: "grid".to_owned(),
            options: json!({"paint": true}).as_object().cloned().unwrap(),
        }),
        "grid (paint: true)"
    );
}

#[test]
fn many_pieces_are_asked_about_at_once_but_no_more_than_the_bound() {
    let pieces: Vec<PieceArg> = (0..AT_ONCE + 1)
        .map(|n| piece(&format!("text{n}"), PieceType::LongText, ""))
        .collect();
    let unit = made(&SetKindArgs { pieces, ..beat() });
    for _ in 0..=AT_ONCE {
        unit.rig.reasoner.decides(gated(answer(AREA)));
    }
    let service = Arc::clone(&unit.service);
    let deciding = std::thread::spawn(move || service.decide_kind(&kind("beat")));
    let asked = || unit.rig.reasoner.decision_requests().len();
    wait_until("the questions to be out", &mut || asked() >= AT_ONCE);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(asked(), AT_ONCE);
    for _ in 0..=AT_ONCE {
        unit.rig.reasoner.release();
    }
    let decided = deciding.join().unwrap();
    assert_eq!(decided.kept(), AT_ONCE + 1);
    assert_eq!(asked(), AT_ONCE + 1);
    // In the kind's order, whichever answered first.
    let names: Vec<&str> = decided
        .pieces
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    assert_eq!(names[0], "text0");
    assert_eq!(names[AT_ONCE], format!("text{AT_ONCE}"));
}

#[test]
fn a_slow_answer_is_stopped_and_one_that_comes_in_the_grace_is_used() {
    let unit = made(&beat());
    // Stopped, it answers: used. The other never answers.
    let mut stopped = answer(DOC);
    stopped.gate = Gate::Cancel;
    unit.rig.reasoner.decides(stopped);
    unit.rig.reasoner.decides(gated(answer(DOC)));
    let short = Duration::from_millis(40);
    let decided = unit
        .service
        .decide_kinds_within(&[kind("beat")], short, Duration::from_millis(200))
        .remove(0);
    let outcomes: Vec<bool> = decided
        .pieces
        .iter()
        .map(|(_, outcome)| matches!(outcome, Outcome::Chosen(_)))
        .collect();
    assert_eq!(outcomes.iter().filter(|chosen| **chosen).count(), 1);
    let said = decided.said();
    assert!(said.contains("(the model took too long)"), "{said}");
    // The call nobody answered counts as made, at a cost nobody said.
    let spent = unit.service.calls_of(&CallFor::Decide);
    assert_eq!(
        (spent.calls, spent.unpriced, spent.priced_micros),
        (2, true, 40)
    );
    unit.rig.reasoner.release();
}

#[test]
fn a_files_samples_are_its_name_and_type() {
    let unit = made(&SetKindArgs {
        pieces: vec![
            PieceArg {
                accepts: vec!["image/*".to_owned()],
                contract: Some("sprite_animation@1".to_owned()),
                spec: json!({"frame_size": "32x32", "states": [{"name": "idle", "frames": 2}]})
                    .as_object()
                    .cloned()
                    .unwrap(),
                ..piece("art", PieceType::File, "The drawn frame")
            },
            piece("weights", PieceType::Data, ""),
            piece("name", PieceType::ShortText, ""),
        ],
        ..beat()
    });
    let mut first = item("beat/opening");
    first
        .parts
        .push(part("art", "art/opening.png", "image/png", &png()));
    first.fields.insert("art".to_owned(), json!("not this"));
    unit.rig.store.inner.save_item(&first).unwrap();
    unit.rig.store.inner.save_item(&item("beat/empty")).unwrap();
    unit.rig
        .reasoner
        .decides(answer(r#"{"component": "image"}"#));
    let decided = unit.service.decide_kind(&kind("beat"));
    assert_eq!(decided.kept(), 1);
    let asked = question(&unit, 0);
    assert!(
        asked.contains("piece: art (image file held to sprite_animation@1). The drawn frame.\nsample values:\n- opening.png (image/png)\nsibling"),
        "{asked}"
    );
    assert_eq!(shown(&unit, "art").as_deref(), Some("image"));

    // A value that is no text is a sample as JSON; none is left out.
    let weights = kept(&unit, "beat", "weights");
    let mut two = item("beat/two");
    two.fields.insert("weights".to_owned(), json!({"a": 1}));
    two.fields.insert("name".to_owned(), json!(null));
    let items = [item("beat/none"), two];
    assert_eq!(samples(&weights, &items), [r#"{"a":1}"#]);
    let name = kept(&unit, "beat", "name");
    assert_eq!(samples(&name, &items), Vec::<String>::new());
}

#[test]
fn a_kind_that_cannot_be_read_or_kept_is_said_and_left_as_it_was() {
    let unit = made(&beat());
    let gone = unit.service.decide_kind(&kind("scene"));
    assert_eq!(
        gone.said(),
        "Nothing was chosen for scene: the project has no kind scene. Its pieces are shown as \
         they were."
    );
    unit.rig.store.fail.set("load_kinds");
    let unread = unit.service.decide_kind(&kind("beat"));
    assert!(
        unread
            .problem
            .unwrap()
            .starts_with("this project's kinds couldn't be read ("),
    );
    unit.rig.store.fail.clear("load_kinds");

    // The kind can't be written when the answers come: nothing is kept.
    unit.rig.store.fail.set("save_kind");
    unit.rig.reasoner.decides(answer(DOC));
    unit.rig.reasoner.decides(answer(DOC));
    let unkept = unit.service.decide_kind(&kind("beat"));
    assert!(
        unkept
            .problem
            .unwrap()
            .starts_with("what was chosen couldn't be kept ("),
    );
    unit.rig.store.fail.clear("save_kind");
    assert_eq!(shown(&unit, "screenplay"), None);
    assert_eq!(unit.rig.reasoner.decision_requests().len(), 2);
}

/// Start choosing for `beat` with both answers held back, run `meanwhile`
/// once the questions are out, then let the answers come.
fn decided_after(unit: &Unit, meanwhile: impl FnOnce(&Unit)) -> Decided {
    unit.rig.reasoner.decides(gated(answer(DOC)));
    unit.rig.reasoner.decides(gated(answer(DOC)));
    let service = Arc::clone(&unit.service);
    let deciding = std::thread::spawn(move || service.decide_kind(&kind("beat")));
    wait_until("the questions to be out", &mut || {
        unit.rig.reasoner.decision_requests().len() == 2
    });
    meanwhile(unit);
    unit.rig.reasoner.release();
    unit.rig.reasoner.release();
    deciding.join().unwrap()
}

#[test]
fn what_changed_while_the_model_was_asked_is_never_written_over() {
    // Someone chose for one piece meanwhile: theirs stays.
    let unit = made(&beat());
    let decided = decided_after(&unit, |unit| {
        let mut chosen = beat();
        chosen.pieces = vec![PieceArg {
            component: Some("text.code".to_owned()),
            ..piece("screenplay", PieceType::LongText, "The scene, as a script")
        }];
        unit.service.set_kind(&chosen).unwrap();
    });
    assert_eq!(decided.problem, None);
    assert_eq!(shown(&unit, "screenplay").as_deref(), Some("text.code"));
    assert_eq!(
        shown(&unit, "summary").as_deref(),
        Some("text.doc (format: screenplay)")
    );

    // Both were chosen meanwhile: nothing is written.
    let unit = made(&beat());
    let decided = decided_after(&unit, |unit| {
        let mut chosen = beat();
        chosen.pieces = ["screenplay", "summary"]
            .into_iter()
            .map(|name| PieceArg {
                component: Some("text.code".to_owned()),
                ..piece(name, PieceType::LongText, "")
            })
            .collect();
        unit.service.set_kind(&chosen).unwrap();
    });
    assert_eq!(decided.problem, None);
    assert_eq!(shown(&unit, "summary").as_deref(), Some("text.code"));

    // A piece taken out meanwhile is skipped.
    let unit = made(&beat());
    let decided = decided_after(&unit, |unit| {
        let without = SetKindArgs {
            pieces: Vec::new(),
            remove: vec!["summary".to_owned()],
            ..beat()
        };
        unit.service.set_kind(&without).unwrap();
    });
    assert_eq!(decided.problem, None);
    assert_eq!(
        shown(&unit, "screenplay").as_deref(),
        Some("text.doc (format: screenplay)")
    );

    // The kind itself is gone, or can't be read: said, nothing kept.
    let unit = made(&beat());
    let decided = decided_after(&unit, |unit| {
        unit.rig.store.inner.remove_kind(&kind("beat")).unwrap();
    });
    assert_eq!(
        decided.problem.as_deref(),
        Some("the project no longer has the kind beat")
    );
    let unit = made(&beat());
    let decided = decided_after(&unit, |unit| unit.rig.store.fail.set("load_kinds"));
    assert!(
        decided
            .problem
            .unwrap()
            .starts_with("this project's kinds couldn't be read")
    );
}

#[test]
fn a_project_with_no_manifest_is_called_by_its_folder() {
    let unit = made(&beat());
    unit.rig.store.fail.set("load_manifest");
    unit.service.decide_kind(&kind("beat"));
    let asked = question(&unit, 0);
    assert!(asked.starts_with("project: demo.\nkind: beat."), "{asked}");

    // With one, its description says what the project is.
    let mut manifest = unit.service.manifest();
    unit.rig.store.fail.clear("load_manifest");
    assert_eq!(manifest.take(), None);
    let mut manifest = unit.service.manifest().unwrap();
    manifest.name = "movie-demo".to_owned();
    manifest.description = "A little sci-fi movie".to_owned();
    unit.rig.store.inner.save_manifest(&manifest).unwrap();
    unit.service.decide_kind(&kind("beat"));
    let asked = question(&unit, 2);
    assert!(
        asked.starts_with("project: movie-demo. A little sci-fi movie.\n"),
        "{asked}"
    );
}

#[test]
fn the_command_chooses_in_the_background_and_says_how_it_went() {
    let unit = made(&beat());
    unit.events();
    unit.rig.reasoner.decides(answer(DOC));
    unit.rig.reasoner.decides(answer(AREA));
    unit.service.handle(Command::DecideKind("beat".to_owned()));
    let notices = |events: Vec<Event>| -> Vec<(NoticeLevel, String)> {
        events
            .into_iter()
            .filter_map(|event| match event {
                Event::Notice { level, text } => Some((level, text)),
                _ => None,
            })
            .collect()
    };
    assert_eq!(
        notices(unit.events()),
        [(
            NoticeLevel::Info,
            "Chose how 2 pieces of Beat are shown: screenplay as text.doc (format: screenplay), \
             summary as text.area."
                .to_owned()
        )]
    );

    // Nothing left to choose is information too; a problem is a warning.
    unit.service.decide_command("beat");
    unit.service.decide_command("No Such Kind");
    let said = notices(unit.events());
    assert_eq!(said[0].0, NoticeLevel::Info);
    assert_eq!(said[1].0, NoticeLevel::Warning);
    assert!(
        said[1]
            .1
            .starts_with("Nothing was chosen for No Such Kind: ")
    );

    // So is a model that couldn't be asked.
    let unit = made(&beat());
    unit.events();
    unit.service.decide_command("beat");
    let said = notices(unit.events());
    assert_eq!(said.len(), 1);
    assert_eq!(said[0].0, NoticeLevel::Warning);
}

#[test]
fn kinds_saved_together_are_asked_about_together_and_none_after_the_time_is_up() {
    let unit = made(&beat());
    unit.service
        .set_kind(&SetKindArgs {
            kind: "note".to_owned(),
            name: Some("Note".to_owned()),
            pieces: vec![piece("body", PieceType::LongText, "")],
            ..SetKindArgs::default()
        })
        .unwrap();
    // No time at all: nothing is sent, and nothing is kept.
    let kinds = [kind("beat"), kind("scene"), kind("note")];
    let none = unit
        .service
        .decide_kinds_within(&kinds, Duration::ZERO, Duration::ZERO);
    assert_eq!(unit.rig.reasoner.decision_requests().len(), 0);
    assert_eq!(none[0].kept() + none[2].kept(), 0);
    assert_eq!(
        none[2].pieces,
        [(
            "body".to_owned(),
            Outcome::Unanswered("the model took too long".to_owned())
        )]
    );

    for _ in 0..3 {
        unit.rig.reasoner.decides(answer(AREA));
    }
    let all = unit.service.decide_kinds(&kinds);
    assert_eq!(unit.rig.reasoner.decision_requests().len(), 3);
    let kept: Vec<usize> = all.iter().map(Decided::kept).collect();
    assert_eq!(kept, [2, 0, 1]);
    assert_eq!(all[0].kind, "Beat");
    assert_eq!(
        all[1].problem.as_deref(),
        Some("the project has no kind scene")
    );
    assert_eq!(all[2].kind, "Note");
    assert_eq!(
        kept_piece(&unit, "note", "body"),
        Some("text.area".to_owned())
    );
    assert_eq!(unit.service.decide_kinds(&[]), []);
}

/// The component kept on the piece `name` of the kind `id`, in words.
fn kept_piece(unit: &Unit, id: &str, name: &str) -> Option<String> {
    kept(unit, id, name).shown.map(|shown| shown_words(&shown))
}

#[test]
fn only_what_the_model_said_is_read_as_its_answer() {
    let unit = made(&SetKindArgs {
        pieces: vec![piece("screenplay", PieceType::LongText, "")],
        ..beat()
    });
    // An empty value is no sample.
    let mut blank = item("beat/blank");
    blank.fields.insert("screenplay".to_owned(), json!("  "));
    unit.rig.store.inner.save_item(&blank).unwrap();
    // A tool call is not an answer, whatever its arguments say.
    let called = calls(vec![call("c1", "choose", json!({"component": "text.doc"}))]);
    unit.rig.reasoner.decides(called);
    let decided = unit.service.decide_kind(&kind("beat"));
    assert_eq!(
        decided.pieces,
        [(
            "screenplay".to_owned(),
            Outcome::General("the answer holds no JSON object".to_owned())
        )]
    );
    assert!(question(&unit, 0).contains("sample values: (none yet)\n"));
}
