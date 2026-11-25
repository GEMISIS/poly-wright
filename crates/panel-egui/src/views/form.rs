//! `view.field_grid` and `view.item_card`: one item's fields, drawn from
//! its kind's schema (or, for a kind with none, from the item's own
//! values), so any kind renders, including one registered a minute ago.
//!
//! Enums are dropdowns, lists of enums are chips, refs are item pickers,
//! booleans are toggles, bounded numbers are sliders or number fields,
//! multiline text is a text area, and a list of objects is a table of rows
//! (its `rows` module). They are read-only until a pack that
//! takes edits (`ctl.field_edit`) is attached and the item's edit policy
//! permits it; an edit is committed when it settles and reported in the
//! [`ViewResponse`], never written here.

use egui::{Id, Margin, Ui, vec2};
use panel_spec::catalog::{FIELDS_SHOWN, SECTION, SECTION_NEXT};
use panel_spec::length;
use panel_spec::schema::plain::plain;
use panel_spec::slice::{ModelSlice, MutationKind, SliceItem};
use serde_json::{Value, json};

use crate::controls;
use crate::fields::{Field, FieldKind, from_schema, from_values, json_text, lookup};
use crate::media::is_made;
use crate::states;
use crate::view::{ComponentState, FieldEdit, Props, ViewComponent, ViewCx, ViewResponse};
use crate::views::{TITLE_FIELDS, item_title, picture_part, thumbnail};
use control::{Edit, Place};

/// What an unset item reference says.
pub const NONE: &str = "None";
/// What a reference to an item that is gone says after its key.
pub const MISSING: &str = "(missing)";
/// What an item with no fields says.
pub const NO_FIELDS: &str = "No fields";
/// The most fields an item card shows when it is not told which.
pub const CARD_FIELDS: usize = 6;

/// `view.field_grid`: every field of one item as a form.
pub struct FieldGrid;

/// `view.item_card`: one item as a compact card.
pub struct ItemCard;

/// The item a slice is about, if it is about one.
fn item_of(slice: &ModelSlice) -> Option<&SliceItem> {
    match slice {
        ModelSlice::Item { item } | ModelSlice::Asset { item, .. } => Some(item),
        _ => None,
    }
}

impl ViewComponent for FieldGrid {
    fn id(&self) -> &'static str {
        "view.field_grid"
    }

    fn render(
        &self,
        ui: &mut Ui,
        cx: &ViewCx<'_>,
        slice: &ModelSlice,
        props: &Props<'_>,
        state: &mut ComponentState,
    ) -> ViewResponse {
        if states::stateful(ui, cx.theme, slice, cx.empty_hint) {
            return ViewResponse::default();
        }
        let Some(item) = item_of(slice) else {
            states::unsupported(ui, cx.theme, self.id(), slice);
            return ViewResponse::default();
        };
        let mut fields = fields_of(cx, item, props);
        let asked = props.strings("fields");
        pick(&mut fields, &asked);
        // Fields that leave the item's name out say whose they are (live
        // run 9's Tuning tab: the hero's and the enemy's speeds in two
        // cards that looked the same; and a form of a kind with no name,
        // which showed the same blank fields whichever item was picked).
        // A part of an item's area never does: the area names its item
        // once, over all of its parts.
        let named = fields
            .iter()
            .any(|field| TITLE_FIELDS.contains(&field.key.as_str()));
        if !named && props.str(SECTION).is_none() {
            ui.label(
                egui::RichText::new(item_title(item))
                    .size(cx.theme.heading_size)
                    .color(cx.theme.text),
            );
        }
        let area = props.str(SECTION).is_some();
        draw_fields(ui, cx, (item, area), &fields, state)
    }
}

impl ViewComponent for ItemCard {
    fn id(&self) -> &'static str {
        "view.item_card"
    }

    fn render(
        &self,
        ui: &mut Ui,
        cx: &ViewCx<'_>,
        slice: &ModelSlice,
        props: &Props<'_>,
        state: &mut ComponentState,
    ) -> ViewResponse {
        if states::stateful(ui, cx.theme, slice, cx.empty_hint) {
            return ViewResponse::default();
        }
        let Some(item) = item_of(slice) else {
            states::unsupported(ui, cx.theme, self.id(), slice);
            return ViewResponse::default();
        };
        let mut fields = fields_of(cx, item, props);
        let asked = props.strings("fields");
        if asked.is_empty() {
            // The title is the header already; the rest, a few of them.
            fields.retain(|field| item.fields.get(&field.key) != Some(&json!(item_title(item))));
            fields.truncate(CARD_FIELDS);
        } else {
            pick(&mut fields, &asked);
        }
        // A card that carries an item's area on is headed by the area.
        if props.str(SECTION) != Some(SECTION_NEXT) {
            card_head(ui, cx, item);
        }
        let area = props.str(SECTION).is_some();
        draw_fields(ui, cx, (item, area), &fields, state)
    }
}

/// What heads an item's card: its picture when it has one, its title, and
/// under it its kind, key and (when it isn't authored) how it may change.
fn card_head(ui: &mut Ui, cx: &ViewCx<'_>, item: &SliceItem) {
    let theme = cx.theme;
    ui.horizontal_top(|ui| {
        // An item with no picture has no placeholder for one: its
        // title says what it is (live run 10's level card drew a "P").
        if picture_part(item, "").is_some() {
            thumbnail(ui, cx, item, "", vec2(72.0, 72.0));
        }
        ui.vertical(|ui| {
            ui.label(
                egui::RichText::new(item_title(item))
                    .size(theme.heading_size)
                    .color(theme.text),
            );
            let mut caption = format!("{} · {}", item.kind, item.key);
            if item.policy != panel_spec::EditPolicy::Authored {
                caption.push_str(&format!(" · {}", item.policy.name()));
            }
            ui.label(
                egui::RichText::new(caption)
                    .size(theme.caption_size)
                    .color(theme.text_tertiary),
            );
        });
    });
    ui.add_space(theme.field_gap);
}

/// The fields of `item`: its kind's schema, or its own values' shape, each
/// drawn as the component its piece chose where `props` say one
/// ([`FIELDS_SHOWN`]).
fn fields_of(cx: &ViewCx<'_>, item: &SliceItem, props: &Props<'_>) -> Vec<Field> {
    let mut fields = match cx.host.kind_schema(&item.kind) {
        Some(schema) => from_schema(&schema),
        None => from_values(&item.fields),
    };
    crate::fields::choose(&mut fields, props.value(FIELDS_SHOWN));
    fields
}

/// Keep only the fields named, in the order named.
fn pick(fields: &mut Vec<Field>, names: &[String]) {
    if names.is_empty() {
        return;
    }
    let mut all = std::mem::take(fields);
    for name in names {
        if let Some(at) = all.iter().position(|field| &field.key == name) {
            fields.push(all.remove(at));
        }
    }
}

/// Where a field that can't be edited now is fixed.
pub(crate) const LOCKED_FIX: &str = "Fix its binding from the item's card to edit it here";

/// Draw `fields` of `item`, read-only or as inputs, and report the edits.
/// As a part of an item's `area`, prose takes a line of the form to
/// itself ([`is_wide`]).
fn draw_fields(
    ui: &mut Ui,
    cx: &ViewCx<'_>,
    (item, area): (&SliceItem, bool),
    fields: &[Field],
    state: &mut ComponentState,
) -> ViewResponse {
    if fields.is_empty() {
        states::empty(ui, cx.theme, NO_FIELDS);
        return ViewResponse::default();
    }
    // A link is relinked, not set: a derived item's links may change
    // where its fields may not.
    let editable = [MutationKind::SetField, MutationKind::AddLink]
        .map(|kind| cx.needs.edits && item.policy.permits(kind));
    sync_drafts(state, item);
    let mut out = ViewResponse::default();
    let mut grid = Grid {
        cx,
        item,
        editable,
        state,
        out: &mut out,
    };
    let gap = cx.theme.group_gap;
    let width = ui.available_width();
    let across = field_columns(width, gap, fields.len());
    let column = (width - gap * (across - 1) as f32) / across as f32;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = cx.theme.field_gap;
        for row in lines(fields, across, area) {
            if across == 1 || is_wide(row[0], area) {
                grid.field(ui, row[0]);
                continue;
            }
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for field in row {
                    let layout = egui::Layout::top_down(egui::Align::Min);
                    ui.allocate_ui_with_layout(vec2(column, 0.0), layout, |ui| {
                        ui.set_width(column);
                        ui.spacing_mut().item_spacing.y = cx.theme.field_gap;
                        grid.field(ui, field);
                    });
                }
            });
        }
    });
    out
}

/// Whether `field` takes a line of the form to itself, however wide the
/// form: a table of rows needs the room for its columns, and in an
/// item's `area` prose reads across the form, not down a third of it
/// beside nothing (a form a panel places by itself keeps its columns).
fn is_wide(field: &Field, area: bool) -> bool {
    matches!(field.kind, FieldKind::Rows(_)) || (area && field.multiline)
}

/// `fields` in lines of up to `across`, each wide one ([`is_wide`], in an
/// item's `area` or not) on a line of its own, in order.
fn lines(fields: &[Field], across: usize, area: bool) -> Vec<Vec<&Field>> {
    let mut out = Vec::new();
    let mut line = Vec::new();
    for field in fields {
        if is_wide(field, area) {
            if !line.is_empty() {
                out.push(std::mem::take(&mut line));
            }
            out.push(vec![field]);
            continue;
        }
        line.push(field);
        if line.len() == across {
            out.push(std::mem::take(&mut line));
        }
    }
    if !line.is_empty() {
        out.push(line);
    }
    out
}

/// The narrowest a column of fields gets: a label, a slider and its
/// number side by side still fit (live run 11's Music & SFX fields, 600
/// points wide, took one column of 320 and left Duration below the fold).
pub const MIN_FIELD_COLUMN: f32 = 280.0;
/// The most columns fields are laid out in.
pub const MAX_FIELD_COLUMNS: usize = 3;

/// How many columns `count` fields take `width` wide with `gap` between:
/// side by side when each column keeps [`MIN_FIELD_COLUMN`], so a wide,
/// short pane shows them all (live run 10's Level Editor had its last
/// fields below the fold); one when narrow.
pub fn field_columns(width: f32, gap: f32, count: usize) -> usize {
    let fit = ((width + gap) / (MIN_FIELD_COLUMN + gap)).floor() as usize;
    fit.clamp(1, MAX_FIELD_COLUMNS).min(count.max(1))
}

/// Drop the drafts when the item moved on (the host applied an edit, or
/// someone else changed it): what the item says is what is shown.
fn sync_drafts(state: &mut ComponentState, item: &SliceItem) {
    let here = json!({"key": item.key, "version": item.version});
    if state.get("base") != Some(&here) {
        *state = json!({"base": here, "draft": {}, "sent": {}});
    }
}

/// What `item` holds for `field`: its value, or for a link (see
/// [`FieldKind::Item`]) the key it points at (the keys, for a link to
/// many); else its default (a spec value its kind gives every item), else
/// null.
fn stored(item: &SliceItem, field: &Field) -> Value {
    match &field.kind {
        FieldKind::Item {
            link: true, many, ..
        } => {
            let keys = item.refs.get(&field.key).cloned().unwrap_or_default();
            match many {
                true => json!(keys),
                false => keys.first().map_or(Value::Null, |key| json!(key)),
            }
        }
        _ => field
            .held(lookup(&item.fields, &field.pointer))
            .cloned()
            .unwrap_or(Value::Null),
    }
}

/// What a [`FieldKind::Item`] says of the items it points at.
struct Link<'a> {
    /// The kind.
    kind: &'a str,
    /// Whether it holds many.
    many: &'a bool,
    /// Whether it is one of the item's links.
    link: &'a bool,
    /// Which of the kind's items it takes.
    filter: &'a serde_json::Map<String, Value>,
    /// What is wrong with its `where`, when it no longer fits.
    problem: Option<&'a str>,
}

/// One form's drawing context.
struct Grid<'a> {
    cx: &'a ViewCx<'a>,
    item: &'a SliceItem,
    /// Whether its fields, then its links, may be edited.
    editable: [bool; 2],
    state: &'a mut ComponentState,
    out: &'a mut ViewResponse,
}

/// What is said after a field's problem: its value is held until it fits.
pub const HELD: &str = "It isn't saved until that's fixed.";

impl Grid<'_> {
    /// The value to show for `field`: the draft if the user is editing it.
    fn current(&self, field: &Field) -> Value {
        self.state
            .get("draft")
            .and_then(|draft| draft.get(&field.pointer))
            .cloned()
            .unwrap_or_else(|| stored(self.item, field))
    }

    /// Whether the user may edit `field`.
    fn may_edit(&self, field: &Field) -> bool {
        let named = self
            .cx
            .needs
            .edit_fields
            .as_ref()
            .is_none_or(|names| names.contains(&field.key));
        let link = matches!(field.kind, FieldKind::Item { link: true, .. });
        self.editable[usize::from(link)]
            && named
            && !self.item.locked.contains_key(&field.key)
            && !matches!(field.kind, FieldKind::Unsupported | FieldKind::Object(_))
    }

    /// What is wrong with `value`, typed into `field`, in words for the
    /// person typing ([`plain`]): text or a number its own rules refuse,
    /// and a date, a color or a web address that is none
    /// ([`crate::values::problem`]).
    /// `None` when it fits, when the field has no schema, and for nothing
    /// (a field left empty is not a value) or any other kind of field,
    /// whose control only offers what fits.
    fn problem(field: &Field, value: &Value) -> Option<String> {
        // A date, a color or a web address that is none says how one is
        // written.
        if let Some(why) = crate::values::problem(&field.kind, value) {
            return Some(why);
        }
        let typed = matches!(
            field.kind,
            FieldKind::Text | FieldKind::Number | FieldKind::Integer
        );
        let schema = field
            .schema
            .as_ref()
            .filter(|_| typed && !value.is_null())?;
        plain(schema, value)
    }

    /// Remember the draft; when `commit`, report it as an edit. A value
    /// its field's own rules refuse stays a draft: the field says what is
    /// wrong ([`Self::problem`]), and nothing is sent to be refused.
    fn edited(&mut self, field: &Field, value: Value, commit: bool) {
        let commit = commit && Self::problem(field, &value).is_none();
        let original = stored(self.item, field);
        self.state["draft"][&field.pointer] = value.clone();
        // What was sent for this version of the item is not sent again, so
        // a settle that lasts two frames makes one edit.
        let sent = self
            .state
            .get("sent")
            .and_then(|sent| sent.get(&field.pointer))
            == Some(&value);
        if commit && value != original && !sent {
            self.state["sent"][&field.pointer] = value.clone();
            self.out.edits.push(FieldEdit {
                item: self.item.key.clone(),
                path: field.pointer.clone(),
                value,
            });
        }
    }

    /// One field: an input when editable, else its label and value.
    fn field(&mut self, ui: &mut Ui, field: &Field) {
        let theme = self.cx.theme;
        if let FieldKind::Object(children) = &field.kind
            && !children.is_empty()
        {
            ui.label(egui::RichText::new(&field.label).strong().color(theme.text));
            egui::Frame::NONE
                .inner_margin(Margin {
                    left: 12,
                    ..Margin::ZERO
                })
                .show(ui, |ui| {
                    for child in children {
                        self.field(ui, child);
                    }
                });
            return;
        }
        let current = self.current(field);
        if self.may_edit(field) {
            self.input(ui, field, &current);
            // What is typed and doesn't fit is said here, in words, and
            // held: never an error over the panel for a mistyped value.
            if let Some(why) = Self::problem(field, &current) {
                // Only what was typed here is held back: a value the item
                // already holds is saved, wrong as it is.
                let said = match current == stored(self.item, field) {
                    true => why,
                    false => format!("{why} {HELD}"),
                };
                ui.label(
                    egui::RichText::new(said)
                        .size(theme.caption_size)
                        .color(theme.error),
                );
            }
        } else {
            self.read_only(ui, field, &current);
            // A stored date, color or web address that is none is shown
            // as it is, and says what is wrong: never dropped.
            if let Some(why) = crate::values::problem(&field.kind, &current) {
                ui.label(
                    egui::RichText::new(why)
                        .size(theme.caption_size)
                        .color(theme.error),
                );
            }
        }
        // A field that can't be edited now says why, and where it is fixed.
        if let Some(why) = self.item.locked.get(&field.key) {
            ui.label(
                egui::RichText::new(format!("{why}. {LOCKED_FIX}"))
                    .size(theme.caption_size)
                    .color(theme.error),
            );
        }
        // A length its sound or video doesn't run says so, beside the
        // value (live run 11's track asked 16 seconds and got 30.7; only
        // the task's notes said).
        if let Some(note) = self.length_note(field) {
            ui.label(
                egui::RichText::new(note)
                    .size(theme.caption_size)
                    .color(theme.warn),
            );
        }
        if let Some(help) = &field.help {
            ui.label(
                egui::RichText::new(help)
                    .size(theme.caption_size)
                    .color(theme.text_secondary),
            );
        }
    }

    /// What to say of `field`, a length (in seconds or milliseconds), when
    /// the item's sound or video runs off it (outside the band the part's
    /// contract admits); `None` when it matches, when the item has none
    /// made or the host can't measure it yet.
    fn length_note(&self, field: &Field) -> Option<String> {
        let unit = field.unit.as_deref().and_then(length::unit_ms)?;
        let wanted = stored(self.item, field).as_f64()?;
        let part = self.item.parts.iter().find(|part| {
            is_made(part)
                && part
                    .mime
                    .as_deref()
                    .is_some_and(|mime| mime.starts_with("audio/") || mime.starts_with("video/"))
        })?;
        // The exact file chosen, not what the bare slot means.
        let address = self.item.address_of_part(part);
        let runs = self.cx.host.duration_ms(&self.item.key, &address)? as f64;
        if length::matches(wanted, unit, runs) {
            return None;
        }
        let what = match part
            .mime
            .as_deref()
            .is_some_and(|mime| mime.starts_with("audio/"))
        {
            true => "audio",
            false => "video",
        };
        let word = if unit == 1.0 { "ms" } else { "s" };
        let runs = length::in_unit(runs, unit);
        let name = &field.label;
        let (least, most) = length::band_in_unit(wanted, unit);
        Some(format!(
            "The {what} runs {runs} {word}, not the {wanted} {word} {name} asks for \
             ({least} to {most} {word} is close enough): make it again, or set {name} to {runs}."
        ))
    }

    /// A label over the value as text; a structured value nothing here
    /// edits (an object, a list of anything but plain rows) as a tree
    /// that opens level by level, never as a line of brackets.
    fn read_only(&self, ui: &mut Ui, field: &Field, value: &Value) {
        let theme = self.cx.theme;
        let loose = matches!(field.kind, FieldKind::Unsupported | FieldKind::Object(_));
        if loose && tree::is_tree(value) {
            let id = self.cx.id.with(&field.pointer).with("tree");
            tree::show(ui, theme, id, &field.label, value, 0);
            return;
        }
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = theme.label_gap;
            ui.label(
                egui::RichText::new(&field.label)
                    .size(theme.caption_size)
                    .color(theme.text_secondary),
            );
            // A date reads in words, a color by its swatch, a web address
            // as a link.
            if values::read(ui, theme, field, value) {
                return;
            }
            let shown = self.shown(field, value);
            let text = if shown.is_empty() {
                "-".to_owned()
            } else {
                shown
            };
            ui.add(egui::Label::new(egui::RichText::new(text).color(theme.text)).wrap());
        });
    }

    /// The value as a person reads it.
    fn shown(&self, field: &Field, value: &Value) -> String {
        match (&field.kind, value) {
            (_, Value::Bool(on)) => (if *on { "Yes" } else { "No" }).to_owned(),
            (FieldKind::Item { kind, filter, .. }, value) => {
                let names = self.cx.host.pickable(kind, filter);
                let label = |key: &Value| {
                    names
                        .iter()
                        .find(|pick| Some(pick.key.as_str()) == key.as_str())
                        .map_or_else(|| json_text(key), |pick| pick.label.clone())
                };
                match value {
                    Value::Array(keys) => keys.iter().map(label).collect::<Vec<_>>().join(", "),
                    one => label(one),
                }
            }
            // A number in its unit, as a table shows it (live run 12's
            // sound effect's Length read a bare 0.4).
            (_, Value::Number(number)) => match (field.unit.as_deref(), number.as_u64()) {
                (Some("bytes"), Some(bytes)) => crate::views::table::human_size(bytes),
                (Some(unit), _) => format!("{} {unit}", json_text(value)),
                (None, _) => json_text(value),
            },
            (FieldKind::Rows(columns), value) => match rows::rows_of(value) {
                Some(rows) => rows::summary(field, columns, rows),
                None => json_text(value),
            },
            (_, value) => json_text(value),
        }
    }

    /// An input for `field`, reporting an edit when it settles.
    fn input(&mut self, ui: &mut Ui, field: &Field, current: &Value) {
        let id = self.cx.id.with(&field.pointer);
        match &field.kind {
            FieldKind::Item {
                kind,
                many,
                link,
                filter,
                problem,
            } => {
                let link = Link {
                    kind,
                    many,
                    link,
                    filter,
                    problem: problem.as_deref(),
                };
                self.item(ui, field, id, link, current);
            }
            FieldKind::Rows(columns) => self.rows(ui, field, id, columns, current),
            FieldKind::Object(_) | FieldKind::Unsupported => self.read_only(ui, field, current),
            _ => {
                let edit = control::control(ui, field, id, Place::Form, current);
                self.apply(field, edit);
            }
        }
    }

    /// Report what a control did to `field`: remembered, and committed
    /// when it settled.
    fn apply(&mut self, field: &Field, edit: Option<Edit>) {
        if let Some(edit) = edit {
            self.edited(field, edit.value, edit.commit);
        }
    }

    /// An item picker. A link draws what it holds apart from what it can
    /// add, offering only the items it takes ([`picker`]). Any other ref
    /// is a dropdown for one (with None) and chips for many; a key it
    /// holds that no item has shows as missing, never as None, and with
    /// nothing to pick from, one is typed and many are a list.
    fn item(&mut self, ui: &mut Ui, field: &Field, id: Id, link: Link<'_>, current: &Value) {
        let Link {
            kind,
            many,
            link,
            filter,
            problem,
        } = link;
        let picks = self.cx.host.pickable(kind, filter);
        let theme = self.cx.theme;
        if *link {
            // A link's value is what it points at: its keys, for a link to
            // many ([`stored`]).
            let keys = current.as_array().map(Vec::as_slice).unwrap_or_default();
            let host = self.cx.host;
            let note = |key: &str| host.pick_misfit(kind, filter, key);
            let choices = picker::Choices {
                picks: &picks,
                note: &note,
                problem,
            };
            // Its own search for each item it is shown for.
            let id = id.with(&self.item.key);
            let picked = match (many, current) {
                (true, _) => picker::many(ui, theme, field, id, &choices, keys),
                (false, Value::Null) => picker::one(ui, theme, field, id, &choices, None),
                (false, one) => picker::one(ui, theme, field, id, &choices, Some(one)),
            };
            if let Some(value) = picked {
                self.edited(field, value, true);
            }
            return;
        }
        if picks.is_empty() {
            let edit = match many {
                true => control::strings(ui, field, id, Place::Form, current),
                false => control::text(ui, field, id, Place::Form, current),
            };
            self.apply(field, edit);
            return;
        }
        let held: Vec<Value> = match (many, current) {
            (true, Value::Array(keys)) => keys.clone(),
            (false, Value::Null) | (true, _) => Vec::new(),
            (false, one) => vec![one.clone()],
        };
        let mut options: Vec<Value> = picks.iter().map(|pick| json!(pick.key)).collect();
        let mut labels: Vec<String> = picks.iter().map(|pick| pick.label.clone()).collect();
        let gone: Vec<Value> = held
            .iter()
            .filter(|value| !options.contains(value))
            .cloned()
            .collect();
        for value in gone {
            labels.push(format!("{} {MISSING}", json_text(&value)));
            options.push(value);
        }
        if *many {
            let edit = control::chips(ui, field, id, Place::Form, (&labels, &options), &held);
            self.apply(field, edit);
            return;
        }
        let mut shown = vec![NONE.to_owned()];
        shown.extend(labels);
        let mut selected = Some(
            held.first()
                .and_then(|now| options.iter().position(|option| option == now))
                .map_or(0, |at| at + 1),
        );
        if controls::select(ui, id, &field.label, &shown, &mut selected).changed()
            && let Some(at) = selected
        {
            let value = at
                .checked_sub(1)
                .map_or(Value::Null, |at| options[at].clone());
            self.edited(field, value, true);
        }
    }
}

mod control;
mod picker;
mod rows;
mod tree;
mod values;

#[cfg(test)]
mod tests;
