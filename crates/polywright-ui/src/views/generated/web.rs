//! A web view or a 3D model in a generated panel (contract §16.8): a
//! native frame where its OS webview goes, which the web host fills in
//! (see [`crate::web`]). Where there is no host (headless tests, the
//! gallery, a platform without a webview) the frame is a placeholder card
//! naming what would show.
//!
//! A web view whose panel declared network origins asks the user about each
//! one first, in place: "This panel wants to load from …", Allow or Don't
//! allow. A 3D model's selected part shows its details under the model:
//! what the panel says about it, Ask about this part, Open file, Open panel.

use std::collections::BTreeMap;

use eframe::egui::{
    self, Align, Layout, Margin, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, vec2,
};
use polywright_a2ui::{Bind, Node, NodeDetail, ViewSize, WebCapabilities};
use polywright_webview::{Player, WebPage, instance_key};

use super::{TreeCtx, playback};
use crate::a2ui_bridge::EditValue;
use crate::icons::{self, Icon};
use crate::theme::{Text, colors, radius, space};
use crate::web::{self, WebAction};
use crate::widgets::{Button, IconButton, Size, fit};

/// What a web view's placeholder is called.
pub(crate) const WEB_VIEW: &str = "Web view";
/// What a 3D model's placeholder is called.
pub(crate) const MODEL: &str = "3D model";
/// What a video's placeholder is called.
pub(crate) const VIDEO: &str = "Video";
/// What a frame says while its page loads.
pub(crate) const LOADING: &str = "Loading…";
/// What a placeholder says about where the view shows.
pub(crate) const ELSEWHERE: &str = "Shown in the PolyWright window where the system web view is \
    available.";
/// What a view whose webview could not be made says.
pub(crate) const COULD_NOT_START: &str = "This view couldn’t start";
/// What the network prompt's buttons say.
pub(crate) const ALLOW: &str = "Allow";
/// What the network prompt's other button says.
pub(crate) const DONT_ALLOW: &str = "Don’t allow";
/// What the details' ask button says.
pub(crate) const ASK_PART: &str = "Ask about this part";

/// The note of every web view in `tree`, in order: why each is one.
pub(crate) fn notes(tree: &Node) -> Vec<String> {
    match tree {
        Node::WebView { note, .. } => vec![note.clone()],
        Node::Row(children) | Node::Column(children) | Node::List(children) => {
            children.iter().flat_map(notes).collect()
        }
        Node::Card(child) => notes(child),
        Node::Tabs { tabs, .. } => tabs.iter().flat_map(|(_, child)| notes(child)).collect(),
        _ => Vec::new(),
    }
}

/// What the network prompt asks about `origin`.
pub(crate) fn wants(origin: &str) -> String {
    let host = origin.strip_prefix("https://").unwrap_or(origin);
    format!("This panel wants to load from {host}")
}

/// A WebView node.
pub(crate) fn web_view(
    ui: &mut Ui,
    id: &str,
    src: &str,
    note: &str,
    capabilities: &WebCapabilities,
    size: ViewSize,
    ctx: &mut TreeCtx<'_, '_>,
) {
    let key = instance_key(ctx.view, id);
    let (live, root, decided, failed) = web::state(ui.ctx(), |web| {
        (
            web.live,
            web.root.clone(),
            web.origins.get(ctx.view).cloned().unwrap_or_default(),
            web.failed.get(&key).cloned(),
        )
    });
    if let Some(origin) = capabilities
        .network
        .iter()
        .find(|origin| !decided.contains_key(*origin))
    {
        ui.push_id(id, |ui| ask_network(ui, ctx.view, origin));
        return;
    }
    let allowed: Vec<String> = decided
        .into_iter()
        .filter_map(|(origin, allow)| allow.then_some(origin))
        .collect();
    let rect = ui
        .push_id(id, |ui| frame(ui, size, &format!("{WEB_VIEW}: {note}")))
        .inner;
    let page = root
        .filter(|_| live)
        .map(|root| WebPage::web_view(ctx.view, id, root, src, capabilities, &allowed));
    match (failed, page) {
        (Some(why), _) | (None, Some(Err(why))) => {
            placeholder(ui, rect, Icon::Warning, COULD_NOT_START, &why);
        }
        (None, Some(Ok(page))) => loading(ui, rect, page),
        (None, None) => placeholder(ui, rect, Icon::Panel, WEB_VIEW, note),
    }
}

/// A Model3D node, with its selected part's details under it.
pub(crate) fn model_3d(
    ui: &mut Ui,
    id: &str,
    file: &str,
    size: ViewSize,
    toolbar: bool,
    details: &BTreeMap<String, NodeDetail>,
    ctx: &mut TreeCtx<'_, '_>,
) {
    let key = instance_key(ctx.view, id);
    let (live, root, failed, selected) = web::state(ui.ctx(), |web| {
        (
            web.live,
            web.root.clone(),
            web.failed.get(&key).cloned(),
            web.selected.get(&key).cloned(),
        )
    });
    let name = file.rsplit('/').next().unwrap_or(file);
    let rect = ui
        .push_id(id, |ui| frame(ui, size, &format!("{MODEL}: {file}")))
        .inner;
    match (failed, root.filter(|_| live)) {
        (Some(why), _) => placeholder(ui, rect, Icon::Warning, COULD_NOT_START, &why),
        (None, Some(root)) => {
            let page = WebPage::model_3d(ctx.view, id, root, file, toolbar);
            loading(ui, rect, page);
        }
        (None, None) => placeholder(ui, rect, Icon::Panel, MODEL, name),
    }
    if let Some(part) = selected {
        ui.push_id(id, |ui| {
            part_details(ui, &key, file, &part, details.get(&part), ctx.view)
        });
    }
}

/// One Video.
pub(crate) struct VideoNode<'a> {
    /// Its id, stable across renders.
    pub(crate) id: &'a str,
    /// What it plays, and how.
    pub(crate) player: Player<'a>,
    /// How tall it is.
    pub(crate) size: ViewSize,
    /// Its playback, two ways, by bound name.
    pub(crate) bind: &'a BTreeMap<String, Bind>,
}

/// A Video node: PolyWright's own player page, or its placeholder where
/// there is no webview.
pub(crate) fn video(ui: &mut Ui, video: &VideoNode<'_>, ctx: &mut TreeCtx<'_, '_>) {
    let key = instance_key(ctx.view, video.id);
    let (live, root, failed) = web::state(ui.ctx(), |web| {
        (web.live, web.root.clone(), web.failed.get(&key).cloned())
    });
    let file = video.player.file;
    let name = file.rsplit('/').next().unwrap_or(file);
    let rect = ui
        .push_id(video.id, |ui| {
            frame(ui, video.size, &format!("{VIDEO}: {file}"))
        })
        .inner;
    match (failed, root.filter(|_| live)) {
        (Some(why), _) => placeholder(ui, rect, Icon::Warning, COULD_NOT_START, &why),
        (None, Some(root)) => {
            let page = WebPage::video(ctx.view, video.id, root, &video.player);
            loading(ui, rect, page);
            sync(ui, &key, video.bind, ctx);
        }
        (None, None) => placeholder(ui, rect, Icon::File, VIDEO, name),
    }
}

/// Sync the player `key`'s playback with the panel's `bind`: what it said
/// goes into the data, and what the controls changed is queued for it.
fn sync(ui: &Ui, key: &str, bind: &BTreeMap<String, Bind>, ctx: &mut TreeCtx<'_, '_>) {
    if bind.is_empty() {
        return;
    }
    let step = web::state(ui.ctx(), |web| {
        let report = web.reports.remove(key);
        let synced = web.synced.entry(key.to_owned()).or_default();
        let step = playback::sync(bind, synced, report.as_ref());
        let control = step.control.clone();
        web.controls
            .extend(control.map(|control| (key.to_owned(), control)));
        step
    });
    for (target, value) in step.edits {
        super::write(ctx, Some(target), EditValue::Json(value));
    }
}

/// Allocate the view's frame: the width there is, `size` tall, drawn as an
/// inset card behind where the webview goes. Named `label` for screen
/// readers.
fn frame(ui: &mut Ui, size: ViewSize, label: &str) -> Rect {
    let p = colors(ui);
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(vec2(width, size.height(width)), Sense::hover());
    let label = label.to_owned();
    response.widget_info(|| WidgetInfo::labeled(Role::Image, true, label.clone()));
    ui.painter().rect(
        rect,
        radius::CARD,
        p.inset,
        Stroke::new(1.0, p.hairline),
        StrokeKind::Inside,
    );
    rect
}

/// A frame whose page is on its way: the webview covers it, but for its
/// hairline, once it shows.
fn loading(ui: &mut Ui, rect: Rect, page: WebPage) {
    let p = colors(ui);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        LOADING,
        Text::Callout.font(),
        p.text_tertiary,
    );
    // Inside the frame's hairline, which stays visible around the page.
    web::show(ui, page, rect.shrink(1.0));
}

/// A frame with `title` and `detail` in it, under `icon`.
fn placeholder(ui: &mut Ui, rect: Rect, icon: Icon, title: &str, detail: &str) {
    let p = colors(ui);
    let center = rect.center();
    let tint = match icon {
        Icon::Warning => p.warning,
        _ => p.text_tertiary,
    };
    icons::paint(
        ui.painter(),
        Rect::from_center_size(center - vec2(0.0, 30.0), vec2(20.0, 20.0)),
        icon,
        tint,
    );
    ui.painter().text(
        center - vec2(0.0, 6.0),
        egui::Align2::CENTER_CENTER,
        title,
        Text::BodyStrong.font(),
        p.text,
    );
    let room = (rect.width() - 2.0 * space::S24).max(0.0);
    let (line, _) = fit::line(ui, detail, Text::Callout.font(), room);
    let at = center + vec2(-line.size().x / 2.0, 6.0);
    ui.painter().galley(at, line, p.text_secondary);
    let (hint, _) = fit::line(ui, ELSEWHERE, Text::Caption.font(), room);
    let at = center + vec2(-hint.size().x / 2.0, 28.0);
    ui.painter().galley(at, hint, p.text_tertiary);
}

/// The prompt for a network origin the panel declared: Allow or Don't
/// allow, kept for this project.
fn ask_network(ui: &mut Ui, panel: &str, origin: &str) {
    let p = colors(ui);
    egui::Frame::NONE
        .fill(p.raised)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(radius::CARD)
        .inner_margin(Margin::same(space::S16 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = space::S12;
                icons::show(ui, Icon::External, 18.0, p.accent_text);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = space::S4;
                    ui.add(egui::Label::new(Text::BodyStrong.color(wants(origin), p.text)).wrap());
                    let why = "It loads from the internet only if you allow it. You can change \
                               this later by asking the Project Agent.";
                    ui.add(egui::Label::new(Text::Callout.color(why, p.text_secondary)).wrap());
                    ui.add_space(space::S4);
                    ui.horizontal(|ui| {
                        let allow = Button::primary(ALLOW).size(Size::Small).show(ui).clicked();
                        let deny = Button::secondary(DONT_ALLOW)
                            .size(Size::Small)
                            .show(ui)
                            .clicked();
                        if allow || deny {
                            let decision = (panel.to_owned(), origin.to_owned(), allow);
                            web::state(ui.ctx(), |web| {
                                web.origins
                                    .entry(panel.to_owned())
                                    .or_default()
                                    .insert(origin.to_owned(), allow);
                                web.decided.push(decision);
                            });
                        }
                    });
                });
            });
        });
}

/// The selected part of a 3D model: its name, what the panel says about it,
/// and what to do with it.
fn part_details(
    ui: &mut Ui,
    key: &str,
    file: &str,
    part: &str,
    detail: Option<&NodeDetail>,
    panel: &str,
) {
    let p = colors(ui);
    ui.add_space(space::S8);
    egui::Frame::NONE
        .fill(p.raised)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(radius::CARD)
        .inner_margin(Margin::symmetric(space::S16 as i8, space::S12 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(Text::BodyStrong.color(part, p.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if IconButton::new(Icon::Close, "Clear the selection")
                        .size(Size::Small)
                        .show(ui)
                        .clicked()
                    {
                        web::state(ui.ctx(), |web| web.selected.remove(key));
                    }
                });
            });
            let text = detail.and_then(|detail| detail.text.as_deref());
            if let Some(text) = text {
                ui.add(egui::Label::new(Text::Callout.color(text, p.text_secondary)).wrap());
            }
            ui.add_space(space::S4);
            let mut actions = Vec::new();
            ui.horizontal_wrapped(|ui| {
                if Button::secondary(ASK_PART)
                    .icon(Icon::Sparkle)
                    .size(Size::Small)
                    .show(ui)
                    .clicked()
                {
                    actions.push(WebAction::AskAboutPart {
                        panel: panel.to_owned(),
                        file: file.to_owned(),
                        part: part.to_owned(),
                        detail: text.map(str::to_owned),
                    });
                }
                if let Some(path) = detail.and_then(|detail| detail.file.as_ref())
                    && Button::ghost("Open file")
                        .size(Size::Small)
                        .show(ui)
                        .clicked()
                {
                    actions.push(WebAction::OpenFile(path.clone()));
                }
                if let Some(id) = detail.and_then(|detail| detail.panel.as_ref())
                    && Button::ghost("Open panel")
                        .size(Size::Small)
                        .show(ui)
                        .clicked()
                {
                    actions.push(WebAction::OpenPanel(id.clone()));
                }
            });
            web::state(ui.ctx(), |web| web.actions.extend(actions));
        });
}
