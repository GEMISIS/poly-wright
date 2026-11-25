use panel_spec::ErrorCode;
use polywright_core::worker::RunVerdict;

use super::*;

/// The panel `id`, unparsed.
pub(crate) fn hosted(id: &str) -> HostedPanel {
    HostedPanel {
        id: id.to_owned(),
        title: id.to_owned(),
        spec: None,
        errors: Vec::new(),
        saved: None,
        can_update: false,
    }
}

fn ask(run: u64) -> RunAsk {
    RunAsk {
        run,
        command: "command/t".to_owned(),
        title: "T".to_owned(),
        argv: vec!["t".to_owned()],
        before: Vec::new(),
        cwd: None,
        env: Default::default(),
        timeout_s: None,
        scripts: Vec::new(),
        category: "check".to_owned(),
        can_remember: true,
        asked_in: None,
        panel_title: "T".to_owned(),
    }
}

#[test]
fn what_the_host_says_is_kept_until_the_screen_takes_it() {
    let mut panels = Panels::default();
    assert!(!panels.take_changed());
    panels.apply(PanelEvent::Listed(vec![hosted("a"), hosted("b")]));
    assert!(panels.take_changed());
    assert!(!panels.take_changed());
    assert!(panels.failed("a"), "no spec");
    assert!(!panels.failed("zz"));
    assert_eq!(panels.get("b").unwrap().id, "b");
    panels.apply(PanelEvent::Slices {
        panel: "a".to_owned(),
        slices: vec![("k".to_owned(), ModelSlice::Pending)],
        generation: 0,
    });
    assert_eq!(panels.take_slices().len(), 1);
    assert!(panels.take_slices().is_empty());
    // Slices the host no longer keeps live are passed on in order, after
    // what arrived before.
    panels.apply(PanelEvent::Slices {
        panel: "a".to_owned(),
        slices: Vec::new(),
        generation: 3,
    });
    panels.apply(PanelEvent::Untracked {
        panel: "a".to_owned(),
        keys: vec!["k".to_owned()],
    });
    let news = panels.take_slices();
    assert!(
        matches!(
            &news[..],
            [
                (_, SliceNews::Arrived { generation: 3, .. }),
                (_, SliceNews::Untracked(keys)),
            ] if keys == &["k".to_owned()]
        ),
        "{news:?}"
    );
    panels.apply(PanelEvent::Created {
        panel: "a".to_owned(),
        kind: "k".to_owned(),
        key: "k/1".to_owned(),
    });
    assert_eq!(panels.take_created().len(), 1);
    panels.apply(PanelEvent::Picture {
        panel: "a".to_owned(),
        item: "k/1".to_owned(),
        slot: "s".to_owned(),
        picture: Err("x".to_owned()),
        sha256: None,
    });
    assert_eq!(panels.take_pictures().len(), 1);
    panels.apply(PanelEvent::Model(Arc::new(ModelSnapshot::default())));
    assert!(panels.take_model_changed());
    assert!(!panels.take_model_changed());
}

#[test]
fn refusals_approvals_and_runs_follow_the_list() {
    let mut panels = Panels::default();
    panels.apply(PanelEvent::Listed(vec![hosted("a"), hosted("b")]));
    for n in 0..MAX_REFUSALS + 2 {
        panels.apply(PanelEvent::Refused {
            panel: "a".to_owned(),
            errors: vec![PanelError::new(ErrorCode::OutOfScope, format!("no {n}"))],
        });
    }
    let kept = &panels.refusals["a"];
    assert_eq!(kept.len(), MAX_REFUSALS);
    assert_eq!(
        kept.last().unwrap().message,
        format!("no {}", MAX_REFUSALS + 1)
    );
    panels.dismiss("a");
    assert!(!panels.refusals.contains_key("a"));
    panels.apply(PanelEvent::Approval {
        panel: "a".to_owned(),
        ask: ask(1),
    });
    panels.apply(PanelEvent::Approval {
        panel: "a".to_owned(),
        ask: ask(1),
    });
    panels.apply(PanelEvent::Approval {
        panel: "a".to_owned(),
        ask: ask(2),
    });
    assert_eq!(panels.approvals["a"].len(), 2, "one per run");
    panels.sent(&PanelCommand::Approve {
        panel: "a".to_owned(),
        run: 1,
        verdict: RunVerdict::Once,
    });
    panels.sent(&PanelCommand::Cancel {
        panel: "a".to_owned(),
        run: 9,
    });
    assert!(panels.answering.contains(&("a".to_owned(), 1)));
    panels.apply(PanelEvent::ApprovalClosed {
        panel: "a".to_owned(),
        run: 1,
    });
    assert!(panels.answering.is_empty());
    // A panel asked to be updated is updating until it is listed again,
    // or refused.
    let update = |panel: &str| PanelCommand::Recompile {
        panel: panel.to_owned(),
    };
    panels.sent(&update("a"));
    panels.sent(&update("b"));
    assert!(panels.updating.contains("a") && panels.updating.contains("b"));
    panels.apply(PanelEvent::Refused {
        panel: "a".to_owned(),
        errors: Vec::new(),
    });
    assert!(!panels.updating.contains("a") && panels.updating.contains("b"));
    panels.apply(PanelEvent::Listed(vec![hosted("a"), hosted("b")]));
    assert!(panels.updating.is_empty());
    panels.dismiss("a");
    panels.take_refused();
    panels.apply(PanelEvent::ApprovalClosed {
        panel: "a".to_owned(),
        run: 2,
    });
    assert!(!panels.approvals.contains_key("a"));
    panels.apply(PanelEvent::ApprovalClosed {
        panel: "zz".to_owned(),
        run: 2,
    });
    let running = |going| PanelEvent::Running {
        panel: "b".to_owned(),
        run: 3,
        title: "T".to_owned(),
        going,
    };
    panels.apply(running(true));
    panels.apply(PanelEvent::Running {
        panel: "b".to_owned(),
        run: 7,
        title: "U".to_owned(),
        going: true,
    });
    panels.apply(PanelEvent::Running {
        panel: "b".to_owned(),
        run: 7,
        title: "U".to_owned(),
        going: false,
    });
    assert_eq!(panels.running["b"][&3], "T");
    panels.apply(running(false));
    assert!(panels.running.is_empty());
    panels.apply(running(true));
    panels.apply(PanelEvent::Approval {
        panel: "b".to_owned(),
        ask: ask(4),
    });
    panels.sent(&PanelCommand::Approve {
        panel: "b".to_owned(),
        run: 4,
        verdict: RunVerdict::Deny,
    });
    panels.apply(PanelEvent::Refused {
        panel: "b".to_owned(),
        errors: Vec::new(),
    });
    assert!(panels.take_refused().contains("b"));
    // What the host only has to say is shown where a refusal is, and
    // gives up nothing the panel waits on.
    let note = panel_spec::PanelError::new(
        panel_spec::ErrorCode::SchemaViolation,
        "k/a was copied without its part sprite: a.png is not there",
    )
    .note();
    panels.apply(PanelEvent::Noted {
        panel: "b".to_owned(),
        notes: vec![note.clone()],
    });
    assert!(panels.take_refused().is_empty());
    assert_eq!(panels.refusals["b"], [note]);
    // A panel gone takes what it had.
    panels.apply(PanelEvent::Listed(vec![hosted("a")]));
    assert!(panels.running.is_empty() && panels.approvals.is_empty());
    assert!(panels.answering.is_empty() && panels.refusals.is_empty());
}

#[test]
fn a_job_asked_for_in_the_chat_waits_there_and_on_its_panel_and_one_answer_closes_both() {
    let mut panels = Panels::default();
    let here = ConversationId("conv_1".to_owned());
    let elsewhere = ConversationId("conv_2".to_owned());
    let chat = |run, asked_in: &ConversationId| RunAsk {
        asked_in: Some(asked_in.clone()),
        ..ask(run)
    };
    // A press's approval stays on its panel.
    panels.apply(PanelEvent::Approval {
        panel: "play".to_owned(),
        ask: ask(1),
    });
    panels.apply(PanelEvent::Approval {
        panel: "play".to_owned(),
        ask: chat(5, &here),
    });
    panels.apply(PanelEvent::Approval {
        panel: "checks".to_owned(),
        ask: chat(3, &here),
    });
    // Asked for in another conversation: shown there, and on its panel.
    panels.apply(PanelEvent::Approval {
        panel: "checks".to_owned(),
        ask: chat(8, &elsewhere),
    });
    let shown = |panels: &Panels, open| -> Vec<(String, u64)> {
        panels
            .chat_approvals(open)
            .into_iter()
            .map(|(panel, ask)| (panel.to_owned(), ask.run))
            .collect()
    };
    let at = |panel: &str, run| (panel.to_owned(), run);
    assert_eq!(
        shown(&panels, Some(&here)),
        [at("checks", 3), at("play", 5)]
    );
    assert_eq!(shown(&panels, Some(&elsewhere)), [at("checks", 8)]);
    assert!(shown(&panels, None).is_empty(), "no conversation open");
    assert_eq!(panels.approvals["checks"].len(), 2);
    assert_eq!(panels.approvals["play"].len(), 2);
    // Answered in the chat: the same command the panel sends, answering
    // in both places until the worker closes it, then gone from both.
    panels.sent(&PanelCommand::Approve {
        panel: "play".to_owned(),
        run: 5,
        verdict: RunVerdict::Once,
    });
    assert!(panels.answering.contains(&("play".to_owned(), 5)));
    panels.apply(PanelEvent::ApprovalClosed {
        panel: "play".to_owned(),
        run: 5,
    });
    assert_eq!(panels.chat_approvals(Some(&here)).len(), 1);
    assert_eq!(panels.approvals["play"].len(), 1, "the press's stays");
    // Answered on the panel: gone from the chat as well.
    panels.apply(PanelEvent::ApprovalClosed {
        panel: "checks".to_owned(),
        run: 3,
    });
    assert!(panels.chat_approvals(Some(&here)).is_empty());
    assert_eq!(panels.chat_approvals(Some(&elsewhere)).len(), 1);
}

#[test]
fn a_runs_end_closes_only_its_own_preview_and_answers_keep_their_fingerprint() {
    let mut panels = Panels::default();
    let preview = |run, surface: Option<&str>| PanelEvent::Preview {
        panel: "a".to_owned(),
        run,
        source: "command/game".to_owned(),
        surface: surface.map(str::to_owned),
    };
    let at = ("a".to_owned(), "command/game".to_owned());
    panels.apply(preview(1, Some("s1")));
    // A second run opens its own; the first run's end leaves it alone.
    panels.apply(preview(2, Some("s2")));
    panels.apply(preview(1, None));
    assert_eq!(panels.previews[&at].surface, "s2");
    panels.apply(preview(2, None));
    assert!(panels.previews.is_empty());
    panels.apply(preview(3, None));
    assert!(panels.previews.is_empty());
    // Media answers keep the fingerprint they were asked at.
    panels.apply(PanelEvent::Frame {
        panel: "a".to_owned(),
        item: "k/1".to_owned(),
        slot: "s".to_owned(),
        at_ms: 100,
        sha256: Some("f".to_owned()),
        picture: Err("x".to_owned()),
    });
    panels.apply(PanelEvent::Track {
        panel: "a".to_owned(),
        item: "k/1".to_owned(),
        slot: "s".to_owned(),
        sha256: Some("t".to_owned()),
        track: Err("x".to_owned()),
    });
    let frames = panels.take_frames();
    assert_eq!(frames[0].1.sha256.as_deref(), Some("f"));
    let media = panels.take_media();
    assert!(
        matches!(&media[..], [(_, MediaArrival::Track(asked, _))] if asked.sha256.as_deref() == Some("t"))
    );
}

fn action(item: &str, state: panel_spec::ActionState) -> Action {
    Action {
        key: panel_spec::ActionKey::agent("artist", vec![item.to_owned()], None),
        state,
        title: "artist".to_owned(),
        since_ms: 1,
        said: String::new(),
        output: String::new(),
        step: None,
    }
}

#[test]
fn a_buttons_end_shows_briefly_from_when_it_was_first_seen() {
    use panel_spec::ActionState::{Done, Running};
    let mut panels = Panels::default();
    let told = |actions| PanelEvent::Actions {
        panel: "a".to_owned(),
        actions,
    };
    panels.apply(told(vec![action("sprite/frog", Running)]));
    let first = panels.actions["a"][0].1;
    // Told again unchanged, it keeps when it was first seen.
    panels.apply(told(vec![action("sprite/frog", Running)]));
    assert_eq!(panels.actions["a"][0].1, first);
    panels.apply(told(vec![
        action("sprite/frog", Done),
        action("sprite/beetle", Running),
    ]));
    let ended = panels.actions["a"][0].1;
    let (shown, next) = panels.shown_actions("a", ended);
    assert_eq!(shown.len(), 2);
    assert_eq!(next, Some(BRIEF));
    // Later, only what still goes shows, and nothing is waited for.
    let (shown, next) = panels.shown_actions("a", ended + BRIEF);
    assert_eq!(shown, vec![action("sprite/beetle", Running)]);
    assert_eq!(next, None);
    assert_eq!(panels.shown_actions("zz", ended), (Vec::new(), None));
    // Two ended: the soonest to go is waited for.
    panels.apply(told(vec![
        action("sprite/frog", Done),
        action("sprite/beetle", Done),
    ]));
    let later = panels.actions["a"][1].1;
    let (_, next) = panels.shown_actions("a", later + Duration::from_secs(1));
    assert!(next.unwrap() <= BRIEF - Duration::from_secs(1));
    // A panel no longer listed loses its states.
    panels.apply(PanelEvent::Listed(vec![hosted("b")]));
    assert!(panels.actions.is_empty());
}
