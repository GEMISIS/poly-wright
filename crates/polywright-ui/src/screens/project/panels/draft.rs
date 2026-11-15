//! A proposal's draft, drawn as a panel is, to be looked at
//! ([`polywright_core::panel_proposal`]).
//!
//! The open proposal's draft spec becomes a page among the panels' pages,
//! under an id no panel has ([`draft_panel`]), so its slices, pictures and
//! sounds reach it as a panel's do. Its view is look-only
//! ([`panel_egui::PanelView::set_look_only`]): tabs, selections, scrolling
//! and zoom work, what would edit or start something is drawn off, and of
//! what its frame asks only the reads are sent on (its bindings, its
//! pictures and sounds), never a submission, an agent or a run.

use std::sync::Arc;

use eframe::egui::Ui;
use polywright_core::Command;
use polywright_core::panel_proposal::draft_panel;

use super::{PanelViews, UiHost};
use crate::model::proposals::OpenProposal;
use crate::screens::project::Ctx;

impl PanelViews {
    /// Keep the draft page in step with the open proposal `open`: made
    /// when its draft first passes the check, made again (in the same
    /// place, with the same view state) each time the draft changes, and
    /// dropped when no proposal is open or it has no draft that reads.
    /// The id its page is under, when it has one.
    pub(crate) fn sync_draft(&mut self, open: Option<&OpenProposal>) -> Option<String> {
        let wanted = open.map(|open| (draft_panel(&open.id), open.drafts));
        if self.draft != wanted {
            let before = self.draft.take().map(|(id, _)| id);
            let kept = before
                .and_then(|id| self.pages.remove(&id).map(|page| (id, page)))
                .filter(|(id, _)| wanted.as_ref().is_some_and(|(now, _)| now == id))
                .map(|(_, page)| page.view.view_state().clone());
            let spec = open
                .and_then(|open| open.draft.as_deref())
                .and_then(|text| panel_spec::yaml::parse_panel(text).ok());
            if let (Some((id, _)), Some(spec)) = (&wanted, spec) {
                let mut page = self.page(id, &Arc::new(spec), kept);
                page.view.set_look_only(true);
                self.pages.insert(id.clone(), page);
            }
            self.draft = wanted;
        }
        let (id, _) = self.draft.as_ref()?;
        self.pages.contains_key(id).then(|| id.clone())
    }
}

/// Draw the draft whose page is under `id`: its view, with only what it
/// reads asked of the worker.
pub(crate) fn body(ui: &mut Ui, ctx: &mut Ctx<'_>, id: &str) {
    let model = Arc::clone(&ctx.model.panels.model);
    let pages = &mut ctx.panels.pages;
    let page = pages
        .get_mut(id)
        .expect("a draft is drawn under the id its page was just put in step under");
    let dark = ui.visuals().dark_mode;
    if page.dark != Some(dark) {
        page.view
            .set_theme(crate::theme::panel::panel_theme_for(ui.visuals()));
        page.dark = Some(dark);
    }
    let place = crate::sound::Place::Panel(id.to_owned());
    let host = UiHost {
        panel: id,
        cache: &page.cache,
        pictures: &page.pictures,
        media: &page.media,
        frames: &page.frames,
        web_live: false,
        live: &ctx.panels.live,
        model: &model,
        // Nothing runs for a draft, so no button of its has work going.
        actions: &[],
        tasks: &ctx.model.tasks.records,
        sound: crate::sound::here(ui.ctx(), &place),
    };
    // What its frame asks beyond reading is left where it is: the view
    // dropped what would act, and the rest (a state to save, an item to
    // open) is not a draft's.
    let _ = page.view.show(ui, &host);
    ctx.outbox
        .extend(page.cache.take_wanted(id).map(Command::Panel));
    ctx.outbox.extend(
        page.pictures
            .take_wanted(id)
            .into_iter()
            .chain(page.media.take_wanted())
            .chain(page.frames.take_wanted())
            .map(Command::Panel),
    );
}
