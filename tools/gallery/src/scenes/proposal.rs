//! A panel proposal's window: the step that asks what a new panel is for,
//! a proposal the proposer is still working out, and one with its draft
//! drawn from the project's real items beside its conversation; and a set
//! of panels proposed together, each a tab of the one window.

use polywright_core::clock::Timestamp;
use polywright_core::conversation::{Message, MessageContent, Role};
use polywright_core::panel_proposal::{
    Draft, FieldSketch, Limit, Main, NeedFirst, PanelProposal, ProposalBrief, ProposalId,
    ProposalState, Section,
};
use polywright_core::worker::ProposalEvent;
use polywright_core::{ConversationId, Event, MessageId, TurnId};

use super::Scene;
use super::kit;
use super::panels::BRAND;
use crate::stage::Stage;
use crate::studio;

/// The scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::script("proposal-asking", asking),
        Scene::script("proposal-working", |stage| open(stage, false, false)),
        Scene::script("proposal-drafted", |stage| open(stage, true, false)),
        Scene::script("proposal-set", |stage| open(stage, true, true)),
    ]
}

/// The draft: the brand assets, a picture and its fields, with a request
/// box for the maker.
const DRAFT: &str = r#"
panel_id: brand-studio
title: "Brand studio"
layout:
  split:
    direction: horizontal
    ratio: 0.3
    a: assets
    b: { split: { direction: vertical, ratio: 0.6, a: preview, b: { split: { direction: horizontal, a: details, b: ask } } } }
selections:
  asset: { kind: brand_asset, default: first }
components:
  - slot: assets
    component: view.table
    bind: { items: [brand_asset] }
    props: { columns: [title, type] }
    controllers: [{ pack: ctl.select, into: asset }, { pack: ctl.create, kind: brand_asset, select: asset }]
  - slot: preview
    component: view.image_canvas
    bind: { item: $asset, asset: content }
    controllers: [ctl.navigate]
  - slot: details
    component: view.field_grid
    bind: { item: $asset }
    controllers: [ctl.field_edit]
  - slot: ask
    component: view.agent_status
    bind: { item: "agent/brand-asset-maker" }
    controllers: [{ pack: ctl.invoke, agent: brand-asset-maker, item: $asset, input: { placeholder: "Describe the change you want" }, prompt: "For {{item.title}}: {{input}}", label: "Send" }]
"#;

fn said(role: Role, text: &str) -> Message {
    Message {
        id: MessageId::generate(),
        role,
        author: None,
        panel: None,
        attachments: Vec::new(),
        file: None,
        at: Timestamp::now(),
        content: MessageContent::Text {
            text: text.to_owned(),
        },
    }
}

/// New panel, pressed: the step that asks what the panel is for.
fn asking(stage: &mut Stage) {
    kit::open(stage, studio::model(), &[BRAND]);
    stage.click("New panel");
    stage.settle();
}

/// A proposal's window: the proposer still working, or, `drafted`, its
/// proposal written and its draft drawn; as a `set`, with a second panel
/// proposed beside it.
fn open(stage: &mut Stage, drafted: bool, set: bool) {
    kit::open(stage, studio::model(), &[BRAND]);
    let conversation = ConversationId("conv_proposal".to_owned());
    let brief = ProposalBrief {
        title: "Brand studio".to_owned(),
        panel_id: "brand-studio".to_owned(),
        purpose: "Pick a brand asset, see it large, tune its details, and ask the maker for a \
            change in your own words."
            .to_owned(),
        main: Some(Main {
            component: "view.image_canvas".to_owned(),
            what: "the asset's picture".to_owned(),
        }),
        sections: vec![
            Section {
                name: "Assets".to_owned(),
                shows: "Every brand asset, by title and type.".to_owned(),
                controls: vec!["Pick one".to_owned(), "New asset".to_owned()],
            },
            Section {
                name: "Picture and details".to_owned(),
                shows: "The picked asset's picture, with its fields beside it.".to_owned(),
                controls: vec!["Zoom and pan".to_owned(), "Edit each field".to_owned()],
            },
            Section {
                name: "Ask the maker".to_owned(),
                shows: "The Brand Asset Maker's status.".to_owned(),
                controls: vec!["A request box for the picked asset".to_owned()],
            },
        ],
        needs_first: vec![NeedFirst::Kind {
            id: "palette".to_owned(),
            fields: vec![FieldSketch {
                name: "colors".to_owned(),
                holds: "text".to_owned(),
                about: "The brand's colors, as hex values.".to_owned(),
            }],
            why: "so the maker keeps to the brand's colors".to_owned(),
        }],
        cant_do_yet: vec![Limit {
            what: "Compare two versions side by side".to_owned(),
            why: "no component shows two pictures of one item".to_owned(),
        }],
        assumptions: vec!["The first asset is the one to open with.".to_owned()],
    };
    let proposal = PanelProposal {
        id: ProposalId("pp_gallery".to_owned()),
        words: "A place to work on the brand's pictures".to_owned(),
        reworks: None,
        origin: None,
        conversation: conversation.clone(),
        brief: drafted.then_some(brief),
        draft: drafted.then(|| Draft {
            revision: 1,
            hash: "gallery".to_owned(),
        }),
        state: ProposalState::Open,
        made: 0,
        set,
        left: Vec::new(),
        at: Timestamp::now(),
    };
    // The set's second panel: the brand's approvals, not yet drafted.
    let second = PanelProposal {
        id: ProposalId("pp_gallery_approvals".to_owned()),
        brief: Some(ProposalBrief {
            title: "Approvals".to_owned(),
            panel_id: "approvals".to_owned(),
            purpose: "See which assets wait for approval, and approve them.".to_owned(),
            main: None,
            sections: Vec::new(),
            needs_first: Vec::new(),
            cant_do_yet: Vec::new(),
            assumptions: Vec::new(),
        }),
        draft: None,
        ..proposal.clone()
    };
    let mut listed = vec![proposal.clone()];
    listed.extend(set.then_some(second));
    let mut messages = vec![said(Role::User, &proposal.words)];
    if drafted {
        messages.push(said(
            Role::Agent,
            "I put the picked asset's picture in the middle, its details under it, and a box \
             to ask the maker for a change. Should the list show which assets are approved?",
        ));
    }
    stage.emit(Event::Proposal(ProposalEvent::Listed(listed)));
    stage.emit(Event::Proposal(ProposalEvent::Opened {
        proposal: proposal.id.clone(),
        conversation: conversation.clone(),
        messages,
        draft: drafted.then(|| DRAFT.to_owned()),
    }));
    if !drafted {
        stage.emit(Event::TurnStarted {
            conversation,
            turn: TurnId("turn_gallery".to_owned()),
        });
    }
    stage.serve();
}
