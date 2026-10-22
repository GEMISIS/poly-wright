//! Models & media, and Project models: which models read and make each kind
//! of content, for every project (the user's own table, in their settings)
//! or for this one (its table, in `.polywright/models.toml`).
//!
//! Both show every rule in effect, grouped by kind of content, each with
//! its content type, whether models read or make it, whether the use is
//! PolyWright's own or its agents', the models in the order they are tried,
//! and where the rule comes from: "Project · you", "Editor · you", or
//! "Automatic" with why in its tooltip. An agents' rule names the project's
//! agents it governs.
//!
//! Edit opens a row: its models with Move up, Move down and Remove; Add
//! model… for the picker ([`picker`]); Pin, which keeps the models in effect
//! as the user's own rule at this level; and Clear, which says what it falls
//! back to. Every change applies at once, as the user's own rule. "Add a
//! rule…" starts a rule for another content type.
//!
//! ```text
//! IMAGES
//! ┌──────────────────────────────────────────────────────────┐
//! │ image/*                              [Automatic]   Edit  │
//! │ Makes · In agents                                        │
//! │ 1 muse-image-1.0                                         │
//! │ Used by Sprite artist                                    │
//! └──────────────────────────────────────────────────────────┘
//! ```

pub(crate) mod picker;
pub(crate) mod rules;

use chrono::Utc;
use eframe::egui::{self, Margin, Ui};
use polywright_core::Command;
use polywright_core::capability::Direction;
use polywright_core::capability::resolve::Scope;
use polywright_core::capability::routing::{RouteRule, RoutingLevel, RuleSource};

use super::{FieldStatus, ProjectCtx, field_status, group, note, refusal, row_divider, wide_row};
use crate::icons::Icon;
use crate::model::routing::RouteKey;
use crate::theme::{Text, Tone, colors, space};
use crate::widgets::{Button, IconButton, Size, segmented, spinner, tag, text_field};
use rules::{Family, Row};

/// What Models & media says above its rules.
pub(crate) const EDITOR_INTRO: &str = "Which models read and make each kind of content, in \
    every project. A project's own rules come first.";

/// What Project models says above its rules.
pub(crate) const PROJECT_INTRO: &str = "Which models read and make each kind of content in \
    this project, saved with its code in .polywright/models.toml. These come before your \
    own. PolyWright records each choice it makes here, with why.";

/// What Models & media says with no rules.
pub(crate) const EDITOR_EMPTY: &str =
    "No rules of your own yet. Add one to use the same models in every project.";

/// What Project models says with no rules.
pub(crate) const PROJECT_EMPTY: &str = "No rules yet. When PolyWright picks a model for some \
    content, it records the choice here, where you can change it.";

/// What the settings say while the tables are read.
pub(crate) const READING: &str = "Reading the rules…";

/// What Pin's tooltip says.
pub(crate) const PIN_NOTE: &str = "Keep these models: nothing automatic changes them.";

/// What a row with no model says.
pub(crate) const NO_MODEL: &str = "No model yet. Add one.";

/// What the new rule form says under a content type that does not read as
/// one.
pub(crate) const NOT_A_TYPE: &str = "Write it as type/subtype, such as image/png or video/*.";

/// The directions the new rule form offers, in order.
const DIRECTIONS: [Direction; 2] = [Direction::Write, Direction::Read];

/// The uses the new rule form offers, in order.
const SCOPES: [Scope; 2] = [Scope::Agent, Scope::InApp];

/// A rule being added: its content type as typed, and the choices.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct NewRule {
    /// The content type, as typed.
    pub(crate) mime: String,
    /// Which of [`DIRECTIONS`].
    pub(crate) direction: usize,
    /// Which of [`SCOPES`].
    pub(crate) scope: usize,
}

/// What the two sections remember between frames.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct MediaUi {
    /// The row open for editing, and its level.
    pub(crate) editing: Option<(RoutingLevel, RouteKey)>,
    /// Whether the picker of models is open on it.
    pub(crate) picking: bool,
    /// A rule being added with no model yet, and its level.
    pub(crate) draft: Option<(RoutingLevel, RouteKey)>,
    /// The new rule form, while it is open.
    pub(crate) adding: Option<NewRule>,
    /// The provider being set up from the picker, by id.
    pub(crate) setting_up: Option<String>,
    /// The key being typed for it. Sent as a secret and cleared at once.
    pub(crate) key: String,
    /// The pass the section was last drawn in: one not drawn the pass
    /// before reads the tables again.
    pub(crate) shown: Option<u64>,
    /// Whether a change was being saved last frame.
    pub(crate) was_saving: bool,
    /// When the last change was saved.
    pub(crate) saved_at: Option<f64>,
}

/// What the user asked of a row this frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Change {
    /// Open or close it.
    Toggle,
    /// Make these models its rule, best first.
    Set(Vec<String>),
    /// Take this level's rule out.
    Clear,
    /// Open or close the picker.
    Pick,
}

/// Draw Models & media (`level` [`RoutingLevel::User`]) or Project models
/// ([`RoutingLevel::Project`]).
pub(crate) fn show(ui: &mut Ui, project: &mut ProjectCtx<'_, '_>, level: RoutingLevel, now: f64) {
    refresh(ui, project);
    let routing = project.routing;
    let saving = routing.saving;
    let media = &mut project.ui_state.media;
    if media.was_saving && !saving && project.setup.refusal.is_none() {
        media.saved_at = Some(now);
    }
    media.was_saving = saving;
    let status = match media.saved_at {
        _ if saving => FieldStatus::Saving,
        Some(at) if now - at < super::SAVED_FOR => FieldStatus::Saved,
        _ => FieldStatus::Idle,
    };
    if let Some(why) = &project.setup.refusal {
        refusal(ui, why);
    }
    let intro = match level {
        RoutingLevel::User => EDITOR_INTRO,
        RoutingLevel::Project => PROJECT_INTRO,
    };
    note(ui, intro);
    if status != FieldStatus::Idle {
        ui.horizontal(|ui| field_status(ui, status));
    }
    ui.add_space(space::S12);
    let Some(view) = routing.view.as_deref() else {
        if routing.loading {
            ui.horizontal(|ui| {
                spinner(ui, 14.0);
                ui.label(Text::Callout.color(READING, colors(ui).text_secondary));
            });
        }
        return;
    };
    let draft = project.ui_state.media.draft.clone();
    let draft = draft.filter(|(at, _)| *at == level).map(|(_, key)| key);
    let rows = rules::rows(view, level, draft.as_ref());
    // A new rule, once saved, is the table's own.
    if rows
        .iter()
        .any(|row| Some(&row.key) == draft.as_ref() && row.own.is_some())
    {
        project.ui_state.media.draft = None;
    }
    if rows.is_empty() {
        let empty = match level {
            RoutingLevel::User => EDITOR_EMPTY,
            RoutingLevel::Project => PROJECT_EMPTY,
        };
        note(ui, empty);
        ui.add_space(space::S12);
    }
    let mut changes: Vec<(RouteKey, Change)> = Vec::new();
    for family in Family::ALL {
        let in_family: Vec<&Row<'_>> = rows
            .iter()
            .filter(|row| Family::of(&row.key.0) == family)
            .collect();
        if in_family.is_empty() {
            continue;
        }
        group(ui, Some(family.title()), |ui| {
            for (i, row) in in_family.iter().enumerate() {
                if i > 0 {
                    row_divider(ui);
                }
                if let Some(change) = rule_row(ui, row, level, project) {
                    changes.push((row.key.clone(), change));
                }
            }
        });
    }
    add_rule(ui, level, project);
    for (key, change) in changes {
        let row = rows.iter().find(|row| row.key == key);
        apply(project, level, row, key, change);
    }
}

/// Ask for the tables, and the agents that use them, when the section was
/// not drawn the pass before: it just opened.
fn refresh(ui: &Ui, project: &mut ProjectCtx<'_, '_>) {
    let pass = ui.ctx().cumulative_pass_nr();
    let media = &mut project.ui_state.media;
    let opened = media.shown.is_none_or(|last| pass > last + 1);
    media.shown = Some(pass);
    if !opened {
        return;
    }
    project.out.outbox.push(Command::LoadRouting);
    if project.agents.list.is_none() && !project.agents.loading {
        project.out.outbox.push(Command::LoadAgents);
    }
}

/// One rule: its content type, direction and use, where it comes from, its
/// models and the agents that use it; open, its editor.
fn rule_row(
    ui: &mut Ui,
    row: &Row<'_>,
    level: RoutingLevel,
    project: &mut ProjectCtx<'_, '_>,
) -> Option<Change> {
    let p = colors(ui);
    let key = &row.key;
    let named = rules::key_text(key);
    let open = project.ui_state.media.editing.as_ref() == Some(&(level, key.clone()));
    let mut change = None;
    egui::Frame::NONE
        .inner_margin(Margin::symmetric(space::S16 as i8, space::S12 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = space::S4;
            egui::containers::Sides::new()
                .shrink_left()
                .spacing(space::S12)
                .show(
                    ui,
                    |ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = space::S2;
                            ui.label(Text::Mono.color(key.0.trim(), p.text));
                            let what = format!(
                                "{} · {}",
                                rules::direction_text(key.1),
                                rules::scope_text(key.2)
                            );
                            ui.label(Text::Caption.color(what, p.text_tertiary));
                        });
                    },
                    |ui| {
                        let label = if open { "Done" } else { "Edit" };
                        let edit = Button::ghost(label)
                            .size(Size::Small)
                            .name(format!("{label} {named}"))
                            .show(ui);
                        if edit.clicked() {
                            change = Some(Change::Toggle);
                        }
                        source_badge(ui, row);
                    },
                );
            models_line(ui, &row.models());
            let agents = project.agents.list.as_deref().unwrap_or_default();
            let users = rules::used_by(agents, key);
            if !users.is_empty() {
                let words = format!("Used by {}", users.join(", "));
                ui.label(Text::Caption.color(words, p.text_secondary));
            }
            if row.overridden(level) {
                let words = "This project's own rule comes first.";
                ui.label(Text::Caption.color(words, p.warning));
            }
            if open {
                ui.add_space(space::S8);
                if let Some(edited) = editor(ui, row, level, project) {
                    change = Some(edited);
                }
            }
        });
    change
}

/// Where the rule in effect comes from, as a tag; an automatic one says
/// why in its tooltip.
fn source_badge(ui: &mut Ui, row: &Row<'_>) {
    let Some(effective) = row.effective else {
        tag(ui, "New", Tone::Info);
        return;
    };
    let tone = match effective.rule.source {
        RuleSource::User => Tone::Info,
        RuleSource::Auto => Tone::Neutral,
    };
    tag(ui, rules::source_text(effective), tone).on_hover_text(rules::source_detail(effective));
}

/// The models in effect, in the order they are tried.
fn models_line(ui: &mut Ui, models: &[String]) {
    let p = colors(ui);
    if models.is_empty() {
        ui.label(Text::Caption.color(NO_MODEL, p.text_tertiary));
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(space::S8, space::S4);
        for (i, model) in models.iter().enumerate() {
            ui.label(Text::Caption.color(format!("{}", i + 1), p.text_tertiary));
            tag(ui, model, Tone::Neutral);
        }
    });
}

/// An open row: its models with their order, Add model…, Pin and Clear, and
/// the picker under them.
fn editor(
    ui: &mut Ui,
    row: &Row<'_>,
    level: RoutingLevel,
    project: &mut ProjectCtx<'_, '_>,
) -> Option<Change> {
    let p = colors(ui);
    let models = row.models();
    let mut change = None;
    if !models.is_empty() {
        ui.label(Text::Label.color("Tried in this order", p.text_tertiary));
    }
    for (i, model) in models.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.label(Text::Caption.color(format!("{}", i + 1), p.text_tertiary));
            ui.label(Text::Mono.color(model, p.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut moved = models.clone();
                if IconButton::new(Icon::Close, format!("Remove {model}"))
                    .show(ui)
                    .clicked()
                {
                    moved.remove(i);
                    change = Some(Change::Set(moved));
                    return;
                }
                let down = IconButton::new(Icon::ArrowDown, format!("Move {model} down"))
                    .enabled(i + 1 < models.len())
                    .show(ui);
                let up = IconButton::new(Icon::ArrowUp, format!("Move {model} up"))
                    .enabled(i > 0)
                    .show(ui);
                if down.clicked() {
                    moved.swap(i, i + 1);
                    change = Some(Change::Set(moved));
                } else if up.clicked() {
                    moved.swap(i - 1, i);
                    change = Some(Change::Set(moved));
                }
            });
        });
    }
    ui.add_space(space::S4);
    let named = rules::key_text(&row.key);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        let picking = project.ui_state.media.picking;
        let add = Button::secondary(if picking {
            "Close list"
        } else {
            "Add model…"
        })
        .icon(if picking {
            Icon::ChevronDown
        } else {
            Icon::Plus
        })
        .size(Size::Small)
        .name(format!("Add a model for {named}"))
        .show(ui);
        if add.clicked() {
            change = Some(Change::Pick);
        }
        if !row.pinned() && !models.is_empty() {
            let pin = Button::secondary("Pin")
                .size(Size::Small)
                .name(format!("Pin {named}"))
                .show(ui)
                .on_hover_text(PIN_NOTE);
            if pin.clicked() {
                change = Some(Change::Set(models.clone()));
            }
        }
        if row.own.is_some()
            && Button::ghost("Clear")
                .size(Size::Small)
                .name(format!("Clear {named}"))
                .show(ui)
                .clicked()
        {
            change = Some(Change::Clear);
        }
    });
    if let Some(view) = project
        .routing
        .view
        .as_deref()
        .filter(|_| row.own.is_some())
    {
        let fallback = rules::fallback(view, level, &row.key);
        let words = rules::fallback_text(fallback.as_ref());
        ui.label(Text::Caption.color(words, p.text_tertiary));
    }
    if project.ui_state.media.picking
        && let Some(added) = picker::show(ui, &row.key, &models, project)
    {
        change = Some(Change::Set(added));
    }
    change
}

/// Make `change` to the row for `key` at `level`.
fn apply(
    project: &mut ProjectCtx<'_, '_>,
    level: RoutingLevel,
    row: Option<&Row<'_>>,
    key: RouteKey,
    change: Change,
) {
    let media = &mut project.ui_state.media;
    let own = row.is_some_and(|row| row.own.is_some());
    match change {
        Change::Toggle if media.editing.as_ref() == Some(&(level, key.clone())) => {
            media.editing = None;
            media.picking = false;
            media.setting_up = None;
            if !own {
                media.draft = None;
            }
        }
        Change::Toggle => {
            media.editing = Some((level, key));
            media.picking = false;
            media.setting_up = None;
        }
        Change::Pick => {
            media.picking = !media.picking;
            if media.picking {
                list(project, &key);
            }
        }
        Change::Set(models) if models.is_empty() => {
            if own {
                clear(project, level, key);
            }
        }
        Change::Set(models) => {
            let (mime, direction, scope) = key;
            let rule = RouteRule {
                purpose: None,
                mime,
                direction,
                scope,
                models,
                source: RuleSource::User,
                reason: String::new(),
                decided_at: Utc::now(),
            };
            project
                .out
                .outbox
                .push(Command::SetRouteRule { level, rule });
        }
        Change::Clear => clear(project, level, key),
    }
}

/// Take `level`'s rule for `key` out.
fn clear(
    project: &mut ProjectCtx<'_, '_>,
    level: RoutingLevel,
    (mime, direction, scope): RouteKey,
) {
    project.out.outbox.push(Command::ClearRouteRule {
        level,
        mime,
        direction,
        scope,
    });
}

/// Ask for every model that could handle `key`'s content. PolyWright's own
/// use lists them all too, so the ones it can't use show why.
pub(crate) fn list(project: &mut ProjectCtx<'_, '_>, key: &RouteKey) {
    project.out.outbox.push(Command::ListRouteCandidates {
        mime: key.0.trim().to_string(),
        direction: key.1,
        scope: Scope::Agent,
    });
}

/// "Add a rule…", and the form for a new rule: its content type, direction
/// and use, then Choose models….
fn add_rule(ui: &mut Ui, level: RoutingLevel, project: &mut ProjectCtx<'_, '_>) {
    let p = colors(ui);
    let media = &mut project.ui_state.media;
    let Some(adding) = media.adding.as_mut() else {
        let open = Button::secondary("Add a rule…")
            .icon(Icon::Plus)
            .size(Size::Small)
            .show(ui)
            .clicked();
        if open {
            media.adding = Some(NewRule::default());
        }
        return;
    };
    let mut choose = false;
    let mut cancel = false;
    let ok = rules::mime_ok(&adding.mime);
    group(ui, Some("New rule"), |ui| {
        wide_row(ui, "Content type", |ui| {
            text_field(ui, &mut adding.mime, "Content type", "image/png or video/*");
            if !adding.mime.trim().is_empty() && !ok {
                ui.label(Text::Caption.color(NOT_A_TYPE, p.warning));
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                segmented(ui, &mut adding.direction, &["Makes", "Reads"], "Direction");
                segmented(
                    ui,
                    &mut adding.scope,
                    &["In agents", "In PolyWright"],
                    "Use",
                );
            });
            ui.horizontal(|ui| {
                choose = Button::primary("Choose models…")
                    .size(Size::Small)
                    .enabled(ok)
                    .show(ui)
                    .clicked();
                cancel = Button::ghost("Cancel").size(Size::Small).show(ui).clicked();
            });
        });
    });
    if cancel {
        media.adding = None;
    } else if choose {
        let key = (
            adding.mime.trim().to_string(),
            DIRECTIONS[adding.direction],
            SCOPES[adding.scope],
        );
        media.adding = None;
        media.draft = Some((level, key.clone()));
        media.editing = Some((level, key.clone()));
        media.picking = true;
        media.setting_up = None;
        list(project, &key);
    }
}
