//! What the camera measured as cut off, held to in the verdict whatever
//! the vision model made of it.
//!
//! The vision model is told each measured cut beside its screenshot and
//! asked to report it as blocking, which gives its writer the model's own
//! words on what to change. It may not: live run 9's look filed a diagram
//! that opened with its right side hidden as polish, and the panel landed
//! with it. So a cut that blocks sends the panel back by the measure
//! alone ([`hold`]): each is put first among the problems, in the
//! measure's words, with what to do, also when the look wasn't judged.
//! The one cut accepted as it is (a chart wider than the whole panel at
//! its smallest readable size) is kept with the panel's polish, its
//! summary says so, and a finding asking to rearrange it is kept as
//! polish with why.

use panel_spec::PanelSpec;

use super::critique::{WHOLE_PANEL, components};
use crate::look_desk::{Action, Judged, LookFinding, LookVerdict};

/// A cut measured on a drawn panel (`panel_egui::cutoff::Cut`), as the
/// look reads it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Measured {
    /// The component it is in, by its id on the panel (its slot), or the
    /// slots of a pane holding several.
    pub component: String,
    /// What is cut, in a sentence (`panel_egui::cutoff::Cut::words`).
    pub words: String,
    /// What its writer can do about it, when the measure knows.
    pub fix: Option<String>,
    /// Whether it sends the panel back: false for the one cut accepted as
    /// it is.
    pub blocks: bool,
}

/// What a writer is told to do about a cut the measure says nothing more
/// of.
pub(crate) const ROOM: &str = "Give it its own full-width row, the rest under it. More of a \
    split helps only where what sits beside it has width to spare: `ratio` is `a`'s share, so \
    smaller when it is `b`.";

/// What a cut accepted as it is asks of its writer.
pub(crate) const NOTHING_TO_DO: &str =
    "Nothing: no layout of the panel shows it whole at a readable size.";

/// Why a finding asking to rearrange a component whose cut is accepted
/// can't be done.
pub(crate) const UNSHOWABLE: &str = "no layout of the panel shows it whole at a readable size";

impl super::Shots {
    /// What was measured as cut off in every shot, in order.
    pub(super) fn measured(&self) -> Vec<&Measured> {
        self.shots()
            .into_iter()
            .flat_map(|(_, shot)| shot.cut.iter())
            .collect()
    }
}

/// One cut of each component among `cuts`, in order: of a component's
/// cuts, the first that carries its own fix, else its first.
fn one_each<'a>(cuts: impl Iterator<Item = &'a Measured>) -> Vec<&'a Measured> {
    let mut kept: Vec<&Measured> = Vec::new();
    for cut in cuts {
        match kept.iter_mut().find(|one| one.component == cut.component) {
            Some(one) if one.fix.is_none() && cut.fix.is_some() => *one = cut,
            Some(_) => {}
            None => kept.push(cut),
        }
    }
    kept
}

/// `verdict` on `spec` held to what was `measured`. Each component a cut
/// blocks gets one problem from the measure ([`one_each`]), before the
/// vision model's own, whatever those say: the verdict is then a repair,
/// an unjudged one included. Each accepted cut is kept with its polish and
/// said in its summary, and a blocking finding asking to rearrange its
/// component is kept as polish, with why: no layout shows it whole. A
/// repair left with no problems is good; an unjudged verdict with none
/// stays unjudged.
pub(crate) fn hold(
    mut verdict: LookVerdict,
    measured: &[&Measured],
    spec: &PanelSpec,
) -> LookVerdict {
    let named = components(spec);
    let slot = |cut: &Measured| match named.contains(&cut.component) {
        true => cut.component.clone(),
        false => WHOLE_PANEL.to_owned(),
    };
    let found = |cut: &Measured, fix: &str| LookFinding {
        component: slot(cut),
        action: Action::Rearrange,
        pack: None,
        problem: cut.words.clone(),
        fix: fix.to_owned(),
        not_doable: None,
    };
    let accepted = one_each(measured.iter().copied().filter(|cut| !cut.blocks));
    let unshowable: Vec<String> = accepted.iter().map(|cut| slot(cut)).collect();
    let (theirs, undoable): (Vec<LookFinding>, Vec<LookFinding>) =
        std::mem::take(&mut verdict.problems)
            .into_iter()
            .partition(|problem| {
                problem.action != Action::Rearrange || !unshowable.contains(&problem.component)
            });
    verdict.problems = one_each(measured.iter().copied().filter(|cut| cut.blocks))
        .into_iter()
        .map(|cut| found(cut, cut.fix.as_deref().unwrap_or(ROOM)))
        .chain(theirs)
        .collect();
    verdict
        .polish
        .extend(undoable.into_iter().map(|problem| LookFinding {
            not_doable: Some(UNSHOWABLE.to_owned()),
            ..problem
        }));
    for cut in accepted {
        verdict.polish.push(found(cut, NOTHING_TO_DO));
        verdict.summary = format!("{} {}", verdict.summary.trim(), cut.words)
            .trim()
            .to_owned();
    }
    verdict.judged = match (verdict.problems.is_empty(), verdict.judged) {
        (false, _) => Judged::Repair,
        (true, Judged::Repair) => Judged::Good,
        (true, judged) => judged,
    };
    verdict
}

#[cfg(test)]
mod tests;
