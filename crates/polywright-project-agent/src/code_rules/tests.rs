//! Tests for the rules a change to the code is held to.

use polywright_core::ConversationId;
use polywright_core::TaskId;
use polywright_core::clock::Timestamp;
use polywright_core::panel_proposal::{
    NeedFirst, PanelProposal, ProposalBrief, ProposalId, ProposalState,
};
use polywright_core::task::TaskStatus;

use super::*;
use crate::laid_out::tests::{keep, record, rig, write};
use crate::proposals::needs::MAKES;

/// A proposal whose next need is a coder's task that makes the code read
/// the level there is and one there is not.
fn proposal() -> PanelProposal {
    let need = NeedFirst::Task {
        specialist: "coder".to_owned(),
        title: "Read the level".to_owned(),
        what: "Load it.".to_owned(),
        reads: vec!["level/frozen-spring".to_owned(), "level/other".to_owned()],
    };
    let made_here = NeedFirst::Command {
        id: "play".to_owned(),
        title: "Play".to_owned(),
        argv: vec!["./game".to_owned()],
        why: "to run it".to_owned(),
    };
    PanelProposal {
        id: ProposalId("pp_rules".to_owned()),
        words: "A place to tune the level".to_owned(),
        reworks: None,
        origin: None,
        conversation: ConversationId("conv_rules".to_owned()),
        brief: Some(ProposalBrief {
            needs_first: vec![need, made_here],
            ..ProposalBrief::default()
        }),
        draft: None,
        state: ProposalState::Open,
        made: 0,
        set: false,
        left: Vec::new(),
        at: Timestamp::now(),
    }
}

#[test]
fn a_need_s_items_are_bound_once_the_code_has_their_values_file_or_constant() {
    let (unit, dir) = rig(None);
    let service = &unit.service;
    service.panels.proposals.put(proposal());
    let mut making = record();
    making.constraints = vec![format!("{MAKES}pp_rules.")];
    // Nothing written: neither is bound.
    let said = |unbound: &str| vec![format!("{unbound} are not bound to the code. {UNBOUND}")];
    assert_eq!(
        service.code_refusals(&making),
        said("level/frozen-spring, level/other")
    );
    // Its values file, where the task was told: the level is bound.
    write(
        &unit,
        &dir,
        &[("data/level/frozen-spring.json", br#"{"gravity": 9}"#)],
    );
    assert_eq!(keep(&unit, TaskStatus::Succeeded), Vec::<String>::new());
    assert_eq!(service.code_refusals(&making), said("level/other"));
    // A task that makes no need, a need that is PolyWright's own to make,
    // and a proposal that is gone answer for no item.
    assert_eq!(service.code_refusals(&record()), Vec::<String>::new());
    service
        .panels
        .proposals
        .change(&ProposalId("pp_rules".to_owned()), |kept| kept.made = 1);
    assert_eq!(service.code_refusals(&making), Vec::<String>::new());
    // One with no brief has no need to answer for either.
    service
        .panels
        .proposals
        .change(&ProposalId("pp_rules".to_owned()), |kept| kept.brief = None);
    assert_eq!(service.code_refusals(&making), Vec::<String>::new());
    service
        .panels
        .proposals
        .remove(&ProposalId("pp_rules".to_owned()));
    assert_eq!(service.code_refusals(&making), Vec::<String>::new());
    // And a task with no working copy changed nothing.
    let mut elsewhere = record();
    elsewhere.id = TaskId("task_none".to_owned());
    assert_eq!(service.code_refusals(&elsewhere), Vec::<String>::new());
}

#[test]
fn a_marked_constant_binds_a_need_s_item_too() {
    let (unit, dir) = rig(None);
    let service = &unit.service;
    service.panels.proposals.put(proposal());
    let mut making = record();
    making.constraints = vec![format!("{MAKES}pp_rules.")];
    write(
        &unit,
        &dir,
        &[(
            "scripts/level.gd",
            b"const GRAVITY := 9.8 # polywright: level/frozen-spring.gravity\n",
        )],
    );
    assert_eq!(keep(&unit, TaskStatus::Succeeded), Vec::<String>::new());
    assert_eq!(
        service.code_refusals(&making),
        [format!("level/other are not bound to the code. {UNBOUND}")]
    );
}
