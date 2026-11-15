//! A proposal's draft, served by the panel host: resolved against the
//! project's real items, saying what is added when the panel is built, and
//! never acted for.

use panel_spec::slice::{ModelSlice, Mutation, ViewState};
use panel_spec::{Binding, ItemRef, ModelInfo, Source};
use polywright_core::ConversationId;
use polywright_core::Event;
use polywright_core::panel_proposal::{
    FieldSketch, ItemSketch, NeedFirst, PanelProposal, ProposalBrief, ProposalId, ProposalState,
    draft_panel,
};
use polywright_core::worker::{InvokeAsk, PanelCommand, PanelEvent, SliceRequest, slice_key};
use serde_json::Map;

use super::*;
use crate::panel_host::tests::{brand_unit, wait_for};
use crate::tests::support::Unit;

/// The proposal's id.
fn id() -> ProposalId {
    ProposalId("pp_draft".to_owned())
}

/// What the proposal says is made first: a tuning kind, its default item
/// and a Play command.
fn needs() -> Vec<NeedFirst> {
    vec![
        NeedFirst::Kind {
            id: "tuning".to_owned(),
            fields: vec![FieldSketch {
                name: "gravity".to_owned(),
                holds: "number".to_owned(),
                about: "How fast things fall.".to_owned(),
            }],
            why: "the physics numbers are constants".to_owned(),
        },
        NeedFirst::Items {
            kind: "brand_asset".to_owned(),
            items: vec![ItemSketch {
                id: "banner".to_owned(),
                name: "Banner".to_owned(),
            }],
            why: "a banner to show".to_owned(),
        },
        NeedFirst::Command {
            id: "play".to_owned(),
            title: "Play".to_owned(),
            argv: vec!["./game".to_owned()],
            why: "to run it".to_owned(),
        },
        NeedFirst::Task {
            specialist: "coder".to_owned(),
            title: "Read the tuning".to_owned(),
            what: "Load gravity.".to_owned(),
        },
    ]
}

/// The brand project with a proposal whose brief lists [`needs`] and whose
/// draft is `spec`, when given.
fn drafting(spec: Option<&str>) -> Unit {
    let unit = brand_unit();
    let proposal = PanelProposal {
        id: id(),
        words: "A place to tune the game".to_owned(),
        reworks: None,
        origin: None,
        conversation: ConversationId("conv_draft".to_owned()),
        brief: Some(ProposalBrief {
            title: "Tuning".to_owned(),
            panel_id: "tuning".to_owned(),
            purpose: "Tune the game.".to_owned(),
            needs_first: needs(),
            ..ProposalBrief::default()
        }),
        draft: None,
        state: ProposalState::Open,
        made: 0,
        set: false,
        at: chrono::Utc::now(),
    };
    let proposals = &unit.service.panels.proposals;
    proposals.put(proposal);
    if let Some(spec) = spec {
        let file = proposals.draft_file(&id());
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, spec).unwrap();
    }
    unit
}

/// The request for `binding`, with no selections.
fn request(binding: Binding) -> SliceRequest {
    let state = ViewState::default();
    SliceRequest {
        key: slice_key(&binding, &state),
        state: ViewState::default(),
        binding,
    }
}

fn items(kind: &str) -> Binding {
    Binding::new(Source::Items {
        kind: kind.to_owned(),
        filter: Map::new(),
    })
}

fn item(key: &str) -> Binding {
    Binding::new(Source::Item(ItemRef::parse(key)))
}

/// The slices next sent for the panel `panel`.
fn slices(unit: &Unit, panel: &str) -> Vec<ModelSlice> {
    wait_for(unit, "the draft's slices", |event| match event {
        Event::Panel(PanelEvent::Slices {
            panel: about,
            slices,
            ..
        }) if about == panel => Some(slices.iter().map(|(_, slice)| slice.clone()).collect()),
        _ => None,
    })
}

#[test]
fn a_draft_resolves_against_the_real_items_and_says_what_is_added_when_built() {
    let unit = drafting(None);
    let service = &unit.service;
    let draft = draft_panel(&id());
    let asked = vec![
        // What the project has: its real items.
        request(items("brand_asset")),
        request(item("brand_asset/logo")),
        // What the proposal makes first: a kind, an item of it, an item of
        // a kind there is, and a command.
        request(items("tuning")),
        request(item("tuning/default")),
        request(item("brand_asset/banner")),
        request(item("command/play")),
        // What neither has says so, as on any panel.
        request(items("nowhere")),
        request(item("brand_asset/missing")),
    ];
    service.panel(PanelCommand::Resolve {
        panel: draft.clone(),
        requests: asked.clone(),
    });
    let got = slices(&unit, &draft);
    assert!(
        matches!(&got[0], ModelSlice::Collection { items } if items.len() == 2),
        "{got:?}"
    );
    assert!(matches!(&got[1], ModelSlice::Item { item } if item.key == "brand_asset/logo"));
    for needed in &got[2..6] {
        assert_eq!(
            needed,
            &ModelSlice::Empty {
                hint: ADDED_WHEN_BUILT.to_owned()
            }
        );
    }
    for missing in &got[6..] {
        assert!(
            matches!(missing, ModelSlice::Empty { hint } if hint != ADDED_WHEN_BUILT),
            "{missing:?}"
        );
    }
    // On a panel of the project's, the same bindings say there is none.
    service.panel(PanelCommand::Resolve {
        panel: "brand-assets".to_owned(),
        requests: asked[2..3].to_vec(),
    });
    let plain = slices(&unit, "brand-assets");
    assert!(
        matches!(&plain[0], ModelSlice::Empty { hint } if hint != ADDED_WHEN_BUILT),
        "{plain:?}"
    );
    // A draft of a proposal that is gone, or that has no brief, is a panel
    // like any other to the host: nothing is added for it.
    assert_eq!(service.proposal_drafted("brand-assets"), None);
    let gone = draft_panel(&ProposalId("pp_gone".to_owned()));
    let slice = ModelSlice::Empty {
        hint: "there is no kind".to_owned(),
    };
    assert_eq!(
        service.draft_placeholder(&gone, &items("tuning"), slice.clone()),
        slice
    );
    // A selection's item is what the user picks, never a need.
    let picked = item("$asset");
    assert_eq!(
        service.draft_placeholder(&draft, &picked, slice.clone()),
        slice
    );
}

#[test]
fn a_draft_s_named_bindings_are_its_spec_s() {
    let spec = "panel_id: tuning\ntitle: Tuning\nlayout: main\nbindings:\n  assets: { items: \
        [brand_asset] }\ncomponents:\n  - slot: main\n    component: view.table\n    bind: \
        assets\n";
    let unit = drafting(Some(spec));
    let service = &unit.service;
    let draft = draft_panel(&id());
    let named = service.named(&draft);
    assert_eq!(named.keys().collect::<Vec<_>>(), ["assets"]);
    // A panel's own are its hosted spec's, and a draft with no spec yet,
    // or one that no longer parses, has none.
    assert_eq!(service.draft_named("brand-assets"), None);
    let none = draft_panel(&ProposalId("pp_none".to_owned()));
    assert_eq!(service.draft_named(&none), Some(Default::default()));
    std::fs::write(service.panels.proposals.draft_file(&id()), "- not a panel").unwrap();
    assert_eq!(service.named(&draft), Default::default());
}

#[test]
fn nothing_is_done_for_a_draft_but_looking() {
    let unit = drafting(None);
    let service = &unit.service;
    let draft = draft_panel(&id());
    let acts = |panel: &str| -> Vec<PanelCommand> {
        let panel = panel.to_owned();
        vec![
            PanelCommand::Refresh {
                panel: panel.clone(),
                requests: Vec::new(),
            },
            PanelCommand::Submit {
                panel: panel.clone(),
                component: "main".to_owned(),
                pack: "ctl.field_edit".to_owned(),
                mutations: vec![Mutation::DeleteItem {
                    item: "brand_asset/logo".to_owned(),
                }],
            },
            PanelCommand::Invoke {
                panel: panel.clone(),
                ask: InvokeAsk {
                    agent: "coder".to_owned(),
                    prompt: "Go".to_owned(),
                    ..InvokeAsk::default()
                },
            },
            PanelCommand::Run {
                panel: panel.clone(),
                command: "command/build".to_owned(),
            },
            PanelCommand::Stop {
                panel: panel.clone(),
                action: panel_spec::ActionKey::command("command/build"),
            },
            PanelCommand::AskFix {
                panel: panel.clone(),
                errors: Vec::new(),
            },
            PanelCommand::EditPrompt {
                panel: panel.clone(),
                instance: "main".to_owned(),
                pack: 0,
                template: "Go".to_owned(),
            },
            PanelCommand::SaveViewState {
                panel: panel.clone(),
                state: ViewState::default(),
            },
            PanelCommand::Preview {
                panel,
                command: "command/play".to_owned(),
                source: "command/play".to_owned(),
            },
        ]
    };
    for command in acts(&draft) {
        assert_eq!(acting(&command), Some(draft.as_str()), "{command:?}");
        assert!(refused_for_draft(&command), "{command:?}");
        // Sent all the same, it is dropped: nothing is deleted, asked of
        // an agent, run or kept.
        service.panel(command);
    }
    // The same for a panel of the project's is the panel's to do.
    for command in acts("brand-assets") {
        assert!(!refused_for_draft(&command), "{command:?}");
    }
    // Looking is always allowed, and a request about no panel is no
    // draft's.
    let resolve = PanelCommand::Resolve {
        panel: draft.clone(),
        requests: Vec::new(),
    };
    assert_eq!(acting(&resolve), None);
    assert!(!refused_for_draft(&resolve));
    let events = unit.events();
    assert!(
        service.model().item_exists("brand_asset/logo"),
        "nothing was deleted"
    );
    assert!(unit.rig.backend.calls().is_empty(), "no agent was asked");
    let acted = events.iter().any(|event| {
        matches!(
            event,
            Event::Panel(PanelEvent::Refused { .. } | PanelEvent::Approval { .. })
        )
    });
    assert!(!acted, "{events:?}");
}
