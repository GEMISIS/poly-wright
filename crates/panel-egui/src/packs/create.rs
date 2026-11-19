//! `ctl.create`: a "New" button (`New brand asset`) for a kind.
//!
//! With `link: $selection.link`, on the part bound to the same, it makes
//! the item under an id of its own, then links the picked item to it
//! ([`Linking`]). A link that holds one item is that part's way out of its
//! empty state: the button shows only while the picked item links to
//! nothing there. A link to many takes one more each time, so the button
//! stays.
//!
//! With `links: {link: $selection}`, on a list of the items that point at
//! the picked one (`items: [frame, {beat: $beat}]`), the item it makes
//! points at it too, by a link of its own. It shows while something is
//! picked.
//!
//! It emits one `CreateItem` (the store runs its duplicate check), with
//! the kind's defaults and a name of its own ([`starting_fields`]), and
//! remembers that the result should be selected into the pack's `select`
//! selection: the host calls [`crate::PanelView::item_created`] once it
//! confirms what was made.

use egui::Ui;
use panel_spec::ItemRef;
use panel_spec::schema::start::{Names, start};
use panel_spec::slice::{ModelSlice, Mutation, MutationKind, ViewState};
use serde_json::{Map, Value};

use crate::controls::{self, ButtonStyle};
use crate::fields::humanize;
use crate::pack::{ControllerPack, PackCx, PackOutput, PendingCreate, refusal};
use crate::packs::reason;

/// `ctl.create`.
pub struct Create;

/// Whether an item called `label` takes the name `name`: it is called it,
/// or it and more after a mark that is no letter or digit (`Level 1:
/// Pondside Hop` takes `Level 1`; `Level 10` doesn't), ignoring case.
fn calls(label: &str, name: &str) -> bool {
    let label = label.to_lowercase();
    label
        .strip_prefix(&name.to_lowercase())
        .is_some_and(|rest| {
            rest.chars()
                .next()
                .is_none_or(|next| !next.is_alphanumeric())
        })
}

/// What a new item of `kind` starts with, by its fields `schema`: what
/// the shared rule gives it ([`panel_spec::schema::start`]): each field's
/// `default`, so a sound starts at its default length, not at its
/// slider's least; each field it must hold, at a value that fits; and,
/// when the kind is named by a `title` or `name` with no default, a name
/// of its own: `Sound effect 2`, the first number no item in `taken` (the
/// kind's items' labels) is called ([`calls`]), or `sound_effect_2` where
/// the name's own rules refuse the first. The worker makes its ordinals
/// its own too, from the items there are. Nothing for a kind whose schema
/// isn't known. Or why no item can start, in a line for the button: the
/// kind then says how one does.
pub fn starting_fields(
    kind: &str,
    schema: Option<&Value>,
    taken: &[String],
) -> Result<Map<String, Value>, String> {
    let Some(schema) = schema else {
        return Ok(Map::new());
    };
    let named = |_: &str, name: &str| taken.iter().any(|label| calls(label, name));
    let names = Names {
        noun: kind,
        always: true,
        taken: &named,
    };
    start(schema, &names).map_err(|error| {
        let field = error.pointer.trim_start_matches('/');
        let what = humanize(kind).to_lowercase();
        format!(
            "A {what} can't be made here: its {field:?} {}",
            error.message
        )
    })
}

/// What a button whose `link` is not `$selection.link` says.
pub const NO_LINK: &str = "This button's link names no link of a picked item";

/// What a button one of whose `links` is not `$selection` says.
pub const NO_PICK: &str = "This button's links name no picked item";

/// What a button links the item it makes to. Nothing, for a plain New
/// button.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Links {
    /// The picked item, by key, and its link the new item goes in (the
    /// button's `link`).
    from: Option<(String, String)>,
    /// Whether that link holds one item only: the button adds the one it
    /// lacks, and says so.
    lacks: bool,
    /// The new item's own links, each with the picked item, by key, it
    /// points at (the button's `links`).
    to: Vec<(String, String)>,
}

/// What a button works on now.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Linking {
    /// Nothing to add: nothing is picked, or the picked item's link holds
    /// the one item it takes.
    Hidden,
    /// What it links the item it makes to.
    Links(Links),
    /// Its `link` is not `$selection.link`, or one of its `links` not
    /// `$selection`: what it says of it.
    Unreadable(&'static str),
}

/// Whether `kind`'s link `link` takes many items, as the kind's view
/// schema says it (a list of refs).
fn takes_many(cx: &PackCx<'_>, kind: &str, link: &str) -> bool {
    let schema = cx.host.kind_schema(kind);
    let properties = schema.as_ref().and_then(|schema| schema.get("properties"));
    let property = properties.and_then(|properties| properties.get(link));
    let said = property.and_then(|property| property.get("type"));
    said.and_then(Value::as_str) == Some("array")
}

/// What the button `cx` attaches works on, with the picks in `state`.
fn linking(cx: &PackCx<'_>, state: &ViewState) -> Linking {
    let mut links = Links::default();
    if let Some(text) = cx.attached.param_str("link") {
        let ItemRef::Linked { selection, link } = ItemRef::parse(text) else {
            return Linking::Unreadable(NO_LINK);
        };
        let picked = state.selected(&selection).first();
        let Some(from) = picked.and_then(|key| cx.scope.item(key)) else {
            return Linking::Hidden;
        };
        // A link to many always takes one more.
        links.lacks = !takes_many(cx, &from.kind, &link);
        if links.lacks && from.refs.get(&link).is_some_and(|to| !to.is_empty()) {
            return Linking::Hidden;
        }
        links.from = Some((from.key, link));
    }
    for (link, text) in cx.attached.param_map("links") {
        let ItemRef::Selection(selection) = ItemRef::parse(text) else {
            return Linking::Unreadable(NO_PICK);
        };
        let Some(to) = state.selected(&selection).first() else {
            return Linking::Hidden;
        };
        links.to.push((link.to_owned(), to.clone()));
    }
    Linking::Links(links)
}

/// The id of the item `key` (`kind/id`).
fn id_of(key: &str) -> &str {
    key.split_once('/').map_or(key, |(_, id)| id)
}

/// An id for the item of `kind` made with `links` that none of `taken`
/// (keys of its kind) has, so the links that follow can name it:
/// `physics-tuning` for the picked `physics`'s `tuning`, then
/// `physics-tuning-2`; `opening-frame` for a frame that points at the
/// picked `opening`. `None` for an item linked to nothing, which the store
/// names.
fn linked_id(kind: &str, links: &Links, taken: &[String]) -> Option<String> {
    let base = match (&links.from, links.to.first()) {
        (Some((from, link)), _) => format!("{}-{link}", id_of(from)),
        (None, Some((_, to))) => format!("{}-{kind}", id_of(to)),
        (None, None) => return None,
    };
    // Only what an item's id may hold.
    let plain = |c: char| match c.is_ascii_alphanumeric() || c == '-' || c == '_' {
        true => c,
        false => '-',
    };
    let base: String = base.chars().map(plain).collect();
    let free = |id: &String| !taken.contains(&format!("{kind}/{id}"));
    let numbered = (2..).map(|n| format!("{base}-{n}"));
    std::iter::once(base.clone()).chain(numbered).find(free)
}

impl ControllerPack for Create {
    fn id(&self) -> &'static str {
        "ctl.create"
    }

    fn has_affordances(&self, _cx: &PackCx<'_>, _slice: &ModelSlice) -> bool {
        true
    }

    fn affordances(
        &self,
        ui: &mut Ui,
        cx: &PackCx<'_>,
        state: &mut ViewState,
        _slice: &ModelSlice,
    ) -> PackOutput {
        let mut out = PackOutput::default();
        let Some(kind) = cx.attached.param_str("kind") else {
            reason(ui, cx, "This button names no kind");
            return out;
        };
        let links = match linking(cx, state) {
            Linking::Hidden => return out,
            Linking::Links(links) => links,
            Linking::Unreadable(why) => {
                reason(ui, cx, why);
                return out;
            }
        };
        let label = cx.attached.param_str("label").map_or_else(
            || match &links.from {
                Some((_, link)) if links.lacks => format!("Add {}", humanize(link).to_lowercase()),
                _ => format!("New {}", humanize(kind).to_lowercase()),
            },
            str::to_owned,
        );
        let refused = refusal(
            cx.host.kind_policy(kind),
            MutationKind::CreateItem,
            &humanize(kind),
        );
        // What it would make, before it is pressed: never an item the
        // kind's own rules refuse. A kind no item can start for says why
        // on the button instead of failing when pressed.
        let picks = cx.host.pickable(kind, &serde_json::Map::new());
        let started = match refused {
            Some(why) => Err((why, None)),
            None => {
                let schema = cx.host.kind_schema(kind);
                let taken: Vec<String> = picks.iter().map(|pick| pick.label.clone()).collect();
                // Said to the person in plain words, with the reason in
                // the kind's own terms on hover.
                starting_fields(kind, schema.as_ref(), &taken).map_err(|why| {
                    let what = humanize(kind).to_lowercase();
                    let plain = format!(
                        "A {what} can't be made yet: its setup needs a fix. Ask the Project \
                         Agent to fix this panel."
                    );
                    (plain, Some(why))
                })
            }
        };
        ui.horizontal_wrapped(|ui| {
            let press = controls::button(ui, &label, ButtonStyle::Primary, started.is_ok());
            let fields = match started {
                Ok(fields) => fields,
                Err((why, detail)) => {
                    let said = ui.label(
                        egui::RichText::new(why)
                            .size(cx.theme.caption_size)
                            .color(cx.theme.text_tertiary),
                    );
                    if let Some(detail) = detail {
                        said.on_hover_text(detail);
                    }
                    return;
                }
            };
            if press.clicked() {
                // An item linked to a picked one is made under an id of its
                // own, so the links that follow can name it: the picked
                // item's to it, then its own to what is picked.
                let keys: Vec<String> = picks.iter().map(|pick| pick.key.clone()).collect();
                let id = linked_id(kind, &links, &keys);
                let made = format!("{kind}/{}", id.as_deref().unwrap_or_default());
                out.mutations.push(Mutation::CreateItem {
                    kind: kind.to_owned(),
                    id,
                    fields,
                });
                let held = links.from.map(|(from, link)| Mutation::AddLink {
                    from,
                    link,
                    to: made.clone(),
                });
                let own = links.to.into_iter().map(|(link, to)| Mutation::AddLink {
                    from: made.clone(),
                    link,
                    to,
                });
                out.mutations.extend(held.into_iter().chain(own));
                out.pending_create = Some(PendingCreate {
                    kind: kind.to_owned(),
                    select: cx.attached.param_str("select").map(str::to_owned),
                });
            }
        });
        out
    }
}

#[cfg(test)]
mod tests;
