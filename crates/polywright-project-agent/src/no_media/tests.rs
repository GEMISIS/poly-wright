//! A media model that answered without its media, told in PolyWright's
//! words.

use polywright_core::task::{FileEdit, ItemPlan, TaskLanding};

use super::*;
use crate::model_hint::{CHECK_MODELS, with_model_hint};
use crate::tests::records;
use crate::tests::support::Rig;

/// Leviath's failure for a picture stage whose model answered with words,
/// as it sends it.
pub(crate) const SAID: &str = "[no-media] stage 'edit' makes image, and 3 replies in a row \
    carried none. The last one held text: \"I cannot edit that picture.\" (27 characters). A \
    media model is not asked a fourth time: every reply is a paid generation. Check that the \
    stage's model makes image on the provider it ran on (`lev models show <model>`).";

/// Leviath's failure for a stage that makes `medium`, whose last reply
/// held `held`.
fn leviath(medium: &str, held: &str) -> String {
    format!(
        "[no-media] stage 'make' makes {medium}, and 3 replies in a row carried none. The last \
         one held {held}. A media model is not asked a fourth time: every reply is a paid \
         generation. Check that the stage's model makes {medium} on the provider it ran on \
         (`lev models show <model>`)."
    )
}

#[test]
fn the_model_s_last_words_are_read_out_of_leviath_s_failure() {
    assert_eq!(
        last_reply(SAID),
        LastReply::Said("I cannot edit that picture.".to_owned())
    );
    // A quote may hold quotes and brackets of its own.
    let tricky = r#"text: "He said "no" (twice) " (and left)." (37 characters)"#;
    assert_eq!(
        last_reply(&leviath("image", tricky)),
        LastReply::Said(r#"He said "no" (twice) " (and left)."#.to_owned())
    );
    // A long one comes cut, and is kept as it came.
    let long = format!("{}...", "a".repeat(500));
    let cut = format!("text: \"{long}\" (900 characters)");
    assert_eq!(last_reply(&leviath("audio", &cut)), LastReply::Said(long));
    assert_eq!(
        last_reply(&leviath("video", "application/json (2 bytes)")),
        LastReply::Held("application/json (2 bytes)".to_owned())
    );
    assert_eq!(
        last_reply(&leviath("image", "nothing at all")),
        LastReply::Nothing
    );
    // What it can't read says nothing of the last reply.
    for unread in [
        leviath("image", "text: \"never closed"),
        leviath("image", "something odd"),
        "the tests failed".to_owned(),
    ] {
        assert_eq!(last_reply(&unread), LastReply::Unknown, "{unread}");
    }
}

#[test]
fn a_last_reply_that_held_parts_and_words_is_read_as_both() {
    let both = r#"application/json (2 bytes), text: "No. I won't. (Sorry.)" (21 characters)"#;
    let message = leviath("image", both);
    assert_eq!(
        last_reply(&message),
        LastReply::HeldAndSaid(
            "application/json (2 bytes)".to_owned(),
            "No. I won't. (Sorry.)".to_owned()
        )
    );
    assert_eq!(
        no_media_words(None, "image", &message),
        "The model answered 3 times in a row with words and no picture, so PolyWright didn't \
         ask it again: each answer is paid for. Its last answer held application/json (2 \
         bytes). It said: \u{201c}No. I won't. (Sorry.)\u{201d}"
    );
    // Words it can't read beside the parts leave the parts.
    let unread = leviath("image", "application/json (2 bytes), text: \"never closed");
    assert_eq!(
        last_reply(&unread),
        LastReply::Held("application/json (2 bytes)".to_owned())
    );
}

#[test]
fn the_failure_names_the_model_the_medium_and_the_count_and_quotes_it() {
    let words = no_media_words(Some("gpt-image-1"), "image", SAID);
    assert_eq!(
        words,
        "gpt-image-1 answered 3 times in a row with words and no picture, so PolyWright didn't \
         ask it again: each answer is paid for. It said: \u{201c}I cannot edit that \
         picture.\u{201d}"
    );
    for (medium, noun) in [
        ("audio", "sound"),
        ("video", "video"),
        ("model", "model file"),
    ] {
        let held = no_media_words(None, medium, &leviath(medium, "nothing at all"));
        assert_eq!(
            held,
            format!(
                "The model answered 3 times in a row with no {noun}, so PolyWright didn't ask \
                 it again: each answer is paid for. Its last answer was empty."
            )
        );
    }
    let parts = no_media_words(None, "", &leviath("", "application/json (2 bytes)"));
    assert!(
        parts.contains("with no media") && parts.ends_with("held only application/json (2 bytes)."),
        "{parts}"
    );
    // Unread, it says what is known, and never Leviath's own advice.
    let once = SAID.replace("3 replies", "1 replies");
    let unread = no_media_words(Some("m"), "image", &once.replace("The last one", "Its"));
    assert_eq!(
        unread,
        "m answered once with no picture, so PolyWright didn't ask it again: each answer is \
         paid for."
    );
    let vague = no_media_words(Some("m"), "image", "[no-media] it sent none");
    assert!(
        vague.starts_with("m answered again and again with no picture"),
        "{vague}"
    );
    for words in [words, held_all(), parts, unread, vague] {
        assert!(!words.contains("lev "), "{words}");
        assert!(!words.contains("stage '"), "{words}");
        assert!(!words.contains(CHECK_MODELS), "{words}");
    }
}

/// The words for every medium's empty answer, together.
fn held_all() -> String {
    ["image", "audio", "video"]
        .map(|medium| no_media_words(None, medium, &leviath(medium, "nothing at all")))
        .join(" ")
}

#[test]
fn only_leviath_s_sentence_after_the_tag_counts() {
    assert!(carries_no_media(SAID));
    assert!(carries_no_media(&format!("the run failed: {SAID}")));
    // The same characters anywhere else are some other failure's words.
    let grep = "Command failed: grep \"[no-media]\" notes.txt found nothing";
    let named = "could not read [no-media] stage 'x' notes.txt";
    let later = "[no-media] stage 'x' failed. Then 3 replies in a row carried none.";
    for other in [grep, named, later, "[no-media] it sent none"] {
        assert!(!carries_no_media(other), "{other}");
        assert_eq!(failed_stage(other), None);
    }
    // A false tag before Leviath's sentence leaves the real one found.
    let both = format!("grep \"[no-media]\" said: {SAID}");
    assert_eq!(failed_stage(&both), Some("edit"));
    // Neither the hint nor the refusal's learning treats the command as
    // anything but itself.
    let hinted = with_model_hint(failed(grep.to_owned()));
    assert_eq!(hinted, failed(grep.to_owned()));
    assert_eq!(crate::media_refusal::refusal(grep), None);
}

#[test]
fn the_medium_is_what_the_task_makes_else_what_leviath_names() {
    let mut record = records::task(1, failed(SAID.to_owned()), &[]);
    // Nothing kept: Leviath's words say.
    assert_eq!(made_medium(&record, SAID), "image");
    assert_eq!(made_medium(&record, "makes image without the tag"), "");
    // Leviath's sentence with no family named names no medium, nor stage.
    let unnamed = "[no-media] stage 'x', and 3 replies in a row carried none.";
    assert_eq!(made_medium(&record, unnamed), "");
    assert_eq!(failed_stage(unnamed), None);
    assert_eq!(replies("3 replies in a row without the tag"), None);
    // A plan that makes one medium says it; one that makes two doesn't.
    let plan = |makes: &[&str]| TaskLanding {
        items: Some(ItemPlan {
            makes: makes.iter().map(|made| made.to_string()).collect(),
            ..ItemPlan::default()
        }),
        ..TaskLanding::default()
    };
    record.landing = Some(plan(&["audio/*"]));
    assert_eq!(made_medium(&record, SAID), "audio");
    record.landing = Some(plan(&["audio/*", "video/*"]));
    assert_eq!(made_medium(&record, SAID), "image");
    // The Media editor's file says first.
    record.landing = Some(TaskLanding {
        edit: Some(FileEdit {
            path: "sounds/theme.wav".to_owned(),
            mime: "audio/wav".to_owned(),
            handed: None,
        }),
        ..plan(&["video/*"])
    });
    assert_eq!(made_medium(&record, SAID), "audio");
}

#[test]
fn a_task_with_no_graph_to_read_or_no_stage_names_no_model() {
    let unit = Rig::new(Vec::new()).unit();
    let mut record = records::task(1, failed(SAID.to_owned()), &[]);
    // A built-in that is not the Media editor: nothing to read.
    assert_eq!(unit.service.answered_by(&record, Some("edit")), None);
    // A file the Media editor can't change any more names no model.
    record.landing = Some(TaskLanding {
        edit: Some(FileEdit {
            path: "gone.png".to_owned(),
            mime: "image/png".to_owned(),
            handed: None,
        }),
        ..TaskLanding::default()
    });
    assert_eq!(unit.service.answered_by(&record, Some("edit")), None);
    assert_eq!(unit.service.answered_by(&record, None), None);
}
