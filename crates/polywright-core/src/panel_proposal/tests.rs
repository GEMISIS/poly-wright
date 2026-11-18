//! A proposal's record: what it is called, how its needs read, and that it
//! is kept as it was written.

use crate::clock::Timestamp;

use super::*;

fn proposal(words: &str) -> PanelProposal {
    PanelProposal {
        id: ProposalId("pp_1".to_owned()),
        words: words.to_owned(),
        reworks: None,
        origin: None,
        conversation: ConversationId("conv_p".to_owned()),
        brief: None,
        draft: None,
        state: ProposalState::Open,
        made: 0,
        set: false,
        left: Vec::new(),
        at: Timestamp::now(),
    }
}

#[test]
fn a_proposal_is_called_by_its_title_or_the_start_of_what_was_asked() {
    assert!(ProposalId::generate().0.starts_with("pp_"));
    // Its draft is drawn under an id no panel can have.
    let id = ProposalId("pp_1".to_owned());
    assert_eq!(draft_panel(&id), "draft:pp_1");
    assert!(!crate::panel::valid_panel_id(&draft_panel(&id)));
    assert_eq!(proposal_of_draft("draft:pp_1"), Some(id));
    assert_eq!(proposal_of_draft("gameplay"), None);
    // No brief yet: the first line of the user's words, cut when long.
    let short = proposal("  A gameplay panel \nwhere I can work on the game");
    assert_eq!(short.title(), "A gameplay panel");
    let long =
        proposal("Make a panel that lets me build out and architect the gameplay and such as I go");
    let title = long.title();
    assert_eq!(title.chars().count(), TITLE_CHARS + 1, "{title}");
    assert!(title.ends_with('…'), "{title}");
    assert_eq!(proposal("").title(), "");
    // Once the proposer wrote it, its title; a blank one says nothing.
    let titled = PanelProposal {
        brief: Some(ProposalBrief {
            title: " Gameplay ".to_owned(),
            ..ProposalBrief::default()
        }),
        ..short.clone()
    };
    assert_eq!(titled.title(), "Gameplay");
    let blank = PanelProposal {
        brief: Some(ProposalBrief::default()),
        ..short
    };
    assert_eq!(blank.title(), "A gameplay panel");
}

#[test]
fn each_need_reads_as_a_line() {
    let needs = [
        (
            NeedFirst::Kind {
                id: "tuning".to_owned(),
                fields: vec![
                    FieldSketch {
                        name: "gravity".to_owned(),
                        holds: "number".to_owned(),
                        about: "How fast the player falls.".to_owned(),
                    },
                    FieldSketch {
                        name: "jump_speed".to_owned(),
                        holds: "number".to_owned(),
                        about: "How hard a jump pushes.".to_owned(),
                    },
                ],
                why: "the physics numbers are constants in the code".to_owned(),
            },
            "A new kind, tuning (gravity, jump_speed): the physics numbers are constants in \
             the code",
        ),
        (
            NeedFirst::Items {
                kind: "level".to_owned(),
                items: vec![
                    ItemSketch {
                        id: "meadow".to_owned(),
                        name: "Meadow".to_owned(),
                        ..ItemSketch::default()
                    },
                    ItemSketch {
                        id: "cave".to_owned(),
                        name: "Cave".to_owned(),
                        ..ItemSketch::default()
                    },
                ],
                why: "there is no level to lay out".to_owned(),
            },
            "New level items (Meadow; Cave): there is no level to lay out",
        ),
        (
            NeedFirst::Command {
                id: "build".to_owned(),
                title: "Build".to_owned(),
                argv: vec!["cmake".to_owned(), "--build".to_owned(), "build".to_owned()],
                why: "the panel builds before it plays".to_owned(),
            },
            "A Build command (`cmake --build build`): the panel builds before it plays",
        ),
        (
            NeedFirst::LiveView {
                command: "command/run".to_owned(),
                why: "the game is played in the panel".to_owned(),
            },
            "A live view of command/run: the game is played in the panel",
        ),
        (
            NeedFirst::Task {
                specialist: "game-coder".to_owned(),
                title: "Read the tuning values".to_owned(),
                what: "Load gravity and jump speed from the tuning item.".to_owned(),
                reads: Vec::new(),
            },
            "Read the tuning values, by game-coder: Load gravity and jump speed from the tuning \
             item.",
        ),
    ];
    for (need, said) in needs {
        assert_eq!(need.said(), said);
    }
}

#[test]
fn a_proposal_is_read_back_as_it_was_kept_and_a_bare_one_fills_in() {
    let whole = PanelProposal {
        reworks: Some("gameplay-workshop".to_owned()),
        origin: Some(ConversationId("conv_main".to_owned())),
        brief: Some(ProposalBrief {
            title: "Gameplay".to_owned(),
            panel_id: "gameplay-workshop".to_owned(),
            purpose: "Play, tune and extend the game.".to_owned(),
            main: Some(Main {
                component: "view.preview_frame".to_owned(),
                what: "the game, running".to_owned(),
            }),
            sections: vec![Section {
                name: "Ask the coder".to_owned(),
                shows: "The game coder's status.".to_owned(),
                controls: vec!["A request box".to_owned()],
            }],
            needs_first: vec![NeedFirst::LiveView {
                command: "command/run".to_owned(),
                why: "to play it here".to_owned(),
            }],
            cant_do_yet: vec![Limit {
                what: "Step through frames".to_owned(),
                why: "the live view only plays".to_owned(),
            }],
            assumptions: vec!["Fiona is the mage to tune first.".to_owned()],
        }),
        draft: Some(Draft {
            revision: 2,
            hash: "abc".to_owned(),
        }),
        state: ProposalState::Parked,
        ..proposal("a gameplay panel")
    };
    let text = serde_json::to_string(&whole).unwrap();
    assert!(text.contains(r#""need":"live_view""#), "{text}");
    assert!(text.contains(r#""state":"parked""#), "{text}");
    assert_eq!(serde_json::from_str::<PanelProposal>(&text).unwrap(), whole);
    // One being built says which task builds it.
    let building = PanelProposal {
        state: ProposalState::Building {
            task: crate::TaskId("task_b".to_owned()),
        },
        ..whole.clone()
    };
    let text = serde_json::to_string(&building).unwrap();
    assert!(
        text.contains(r#""state":{"building":{"task":"task_b"}}"#),
        "{text}"
    );
    assert_eq!(
        serde_json::from_str::<PanelProposal>(&text).unwrap(),
        building
    );
    // One of a set says so, and one waiting its turn to be built.
    let queued = PanelProposal {
        state: ProposalState::Queued,
        set: true,
        ..whole.clone()
    };
    let text = serde_json::to_string(&queued).unwrap();
    assert!(text.contains(r#""state":"queued""#), "{text}");
    assert!(text.contains(r#""set":true"#), "{text}");
    assert_eq!(
        serde_json::from_str::<PanelProposal>(&text).unwrap(),
        queued
    );
    assert!(!serde_json::to_string(&whole).unwrap().contains("\"set\""));
    // One kept before it had a brief, a draft or a state.
    let bare = r#"{"id": "pp_1", "words": "a panel", "conversation": "conv_p",
        "at": "2026-11-14T00:00:00Z"}"#;
    let read: PanelProposal = serde_json::from_str(bare).unwrap();
    assert_eq!(read.state, ProposalState::Open);
    assert!(!read.set);
    assert_eq!((read.brief, read.draft, read.reworks), (None, None, None));
    // A brief the proposer wrote with only what it must.
    let brief: ProposalBrief =
        serde_json::from_str(r#"{"title": "T", "panel_id": "t", "purpose": "P", "sections": []}"#)
            .unwrap();
    assert!(brief.sections.is_empty() && brief.needs_first.is_empty());
    assert_eq!(
        serde_json::to_value(&brief).unwrap()["sections"],
        serde_json::json!([])
    );
}

#[test]
fn an_item_is_said_with_its_values_and_a_field_knows_when_it_is_a_link() {
    let plain = ItemSketch {
        id: "moon".to_owned(),
        name: "Moon".to_owned(),
        ..ItemSketch::default()
    };
    assert_eq!(plain.said(), "Moon");
    // One written before items had values still loads, and is written
    // back as it was.
    let old: ItemSketch = serde_json::from_str(r#"{"id":"moon","name":"Moon"}"#).unwrap();
    assert_eq!(old, plain);
    assert_eq!(
        serde_json::to_string(&plain).unwrap(),
        r#"{"id":"moon","name":"Moon"}"#
    );
    let valued = ItemSketch {
        id: "default".to_owned(),
        name: "Default".to_owned(),
        fields: serde_json::json!({"gravity": 0.5, "mode": "hard"})
            .as_object()
            .cloned()
            .unwrap(),
        links: serde_json::json!({"stage": "stage/first"})
            .as_object()
            .cloned()
            .unwrap(),
    };
    assert_eq!(
        valued.said(),
        "Default: gravity 0.5, mode \"hard\", stage stage/first"
    );
    let need = NeedFirst::Items {
        kind: "tuning".to_owned(),
        items: vec![valued, plain],
        why: "today's values".to_owned(),
    };
    assert_eq!(
        need.said(),
        "New tuning items (Default: gravity 0.5, mode \"hard\", stage stage/first; Moon): \
         today's values"
    );
    // A link is a key or a list of keys; anything else points at nothing.
    let odd = ItemSketch {
        links: serde_json::json!({"a": ["x/1", 4], "b": 4})
            .as_object()
            .cloned()
            .unwrap(),
        ..ItemSketch::default()
    };
    assert_eq!(
        odd.linked(),
        [
            ("a".to_owned(), vec!["x/1".to_owned()]),
            ("b".to_owned(), Vec::new())
        ]
    );
    let holds = |holds: &str| FieldSketch {
        name: "it".to_owned(),
        holds: holds.to_owned(),
        about: String::new(),
    };
    assert_eq!(holds("number").link(), None);
    assert_eq!(holds("link:tuning").link(), Some(("tuning", false)));
    assert_eq!(holds(" links: tuning ").link(), Some(("tuning", true)));
}
