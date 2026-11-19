//! Which of the project's items a Project Agent turn sees, in its `focus`
//! context: chosen by structure, never by guessing what is relevant.
//!
//! An item is in focus when the user's latest message
//!
//! - mentions it as `@kind/id`, such as `@shot/opening` ([`mentions`]);
//! - has it attached, such as a picture dropped into the composer;
//! - was saved by the agent since, with save_item or keep_attachment
//!   ([`crate::routing`]);
//! - was written from a panel that shows it: the kinds the panel `edits`,
//!   the items its `items` sources read, and the items whose files its
//!   `file` sources and sinks are bound to;
//! - names its kind, such as "the shots" for a project kind `shot`.
//!
//! Items those first four reach through a ref, one hop out, are in focus
//! too, since they are what keeps the work consistent: the character a shot
//! shows. Each item is one entry of the region, keyed by `kind/id`, with
//! its fields and links as text and its files as stored parts, which go to
//! the model as pictures or clips when it takes them and as their stand-in
//! text when it does not. The region keeps to its budgets of items and of
//! tokens by Leviath's eviction, and to a budget of files; what it left
//! out is said in the `origin` region.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use leviath_core::mime::{Part, sha256_hex};
use leviath_core::region::Volatility::Rewritten;
use leviath_core::region::{EntryContent, Region};
use panel_spec::path::ProjectPath;
use panel_spec::{PanelSpec, Source};
use polywright_backend::{BlobSource, keyed_region};
use polywright_core::conversation::{Message, MessageContent, Role};
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::{ItemFilter, KindCatalog, KindId};
use polywright_core::store::TranscriptRecord;
use serde_json::Value;

use crate::context::{clipped, messages};
use crate::data_parts::out_of_date;
use crate::items::describe;
use crate::service::Service;

/// The region the selected items are in.
pub(crate) const FOCUS: &str = "focus";
/// What `focus` holds, shown under its heading.
const FOCUS_HOLDS: &str = "The items the user's latest message is about, by kind/id, each with \
                           why it is here.";
/// The most items in focus.
pub(crate) const MAX_ITEMS: usize = 12;
/// The most tokens the items in focus take together, their files counted
/// by their stand-ins.
pub(crate) const FOCUS_TOKENS: usize = 3_000;
/// The most bytes of text one item in focus carries.
pub(crate) const ITEM_BYTES: usize = 1024;
/// The most bytes of what an item in focus has out of date, and why, said
/// after it.
pub(crate) const OUT_OF_DATE_BYTES: usize = 512;
/// The most files the items in focus carry together, so one turn can't
/// flood the model with pictures.
pub(crate) const MAX_FILES: usize = 8;
/// The most items one panel or one named kind brings into focus before
/// the budget is even reached.
pub(crate) const PER_SOURCE: usize = 24;
/// What starts the `origin` region's line naming the items focus left out.
pub(crate) const LEFT_OUT: &str = "Left out of focus to keep the context small";

/// Why an item is in focus, the strongest reason first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Why {
    /// The user mentioned it as `@kind/id`.
    Mentioned,
    /// The user attached it.
    Attached,
    /// The file the user asked about from the editor is its part.
    FilePart,
    /// The agent saved it since the user last wrote.
    Saved,
    /// The panel the user asked from shows it.
    Panel,
    /// An item in focus for one of the reasons above links to it.
    Linked,
    /// The user named its kind.
    KindNamed,
}

impl Why {
    /// Why, in words.
    fn words(self) -> &'static str {
        match self {
            Self::Mentioned => "the user mentioned it",
            Self::Attached => "the user attached it",
            Self::FilePart => "the file the user asked about is its part",
            Self::Saved => "you saved it",
            Self::Panel => "the panel the user asked from shows it",
            Self::Linked => "an item in focus links to it",
            Self::KindNamed => "the user named its kind",
        }
    }
}

/// What the user's latest message gives the selection: what it says, what
/// it attached, and the panel it was written from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Asked {
    /// The text.
    pub(crate) text: String,
    /// The attachment items, as keys.
    pub(crate) attached: Vec<ItemKey>,
    /// The panel's id.
    pub(crate) panel: Option<String>,
    /// The items the agent saved since the message, as keys.
    pub(crate) saved: Vec<ItemKey>,
    /// The item whose part is the file the message was asked about from
    /// the editor, when one's is.
    pub(crate) part_of: Option<ItemKey>,
}

impl Asked {
    /// The latest message the user wrote in `records`; empty when there is
    /// none.
    pub(crate) fn latest(records: &[TranscriptRecord]) -> Self {
        let latest = messages(records)
            .into_iter()
            .rev()
            .find(|message| message.role == Role::User && text_of(message).is_some());
        let Some(message) = latest else {
            return Self::default();
        };
        let attached = message
            .attachments
            .iter()
            .map(|attachment| ItemKey {
                kind: KindId::new(polywright_core::kind::ATTACHMENT)
                    .expect("a core kind's id is valid"),
                id: attachment.item.clone(),
            })
            .collect();
        let part_of = message
            .file
            .as_ref()
            .and_then(|file| file.part.as_ref())
            .and_then(|part| ItemKey::parse(&part.item).ok());
        Self {
            text: text_of(&message).unwrap_or_default(),
            attached,
            panel: message.panel,
            saved: Vec::new(),
            part_of,
        }
    }
}

/// The text of a message the user wrote.
fn text_of(message: &Message) -> Option<String> {
    match &message.content {
        MessageContent::Text { text } => Some(text.clone()),
        _ => None,
    }
}

/// The items `text` mentions as `@kind/id`, in order, each once. An `@`
/// inside a word, as in an email address, mentions nothing.
pub(crate) fn mentions(text: &str) -> Vec<ItemKey> {
    let mut found: Vec<ItemKey> = Vec::new();
    let mut previous = ' ';
    for (at, c) in text.char_indices() {
        let starts = c == '@' && !(previous.is_alphanumeric() || previous == '_');
        previous = c;
        if !starts {
            continue;
        }
        let rest = text.get(at + 1..).unwrap_or_default();
        let end = rest
            .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '/')))
            .unwrap_or(rest.len());
        let word = rest.get(..end).unwrap_or_default().trim_end_matches('/');
        if let Ok(key) = ItemKey::parse(word)
            && !found.contains(&key)
        {
            found.push(key);
        }
    }
    found
}

/// The project's own kinds `text` names, by id or by name, singular or
/// plural ("shot", "shots", "Storyboard frames" for a kind named
/// "Storyboard frame"). Core kinds are common words, so they never count.
pub(crate) fn named_kinds(text: &str, catalog: &KindCatalog) -> Vec<KindId> {
    let lower = format!(" {} ", words(text).join(" "));
    catalog
        .kinds()
        .into_iter()
        .filter(|kind| !KindCatalog::is_core(kind.id.as_str()))
        .filter(|kind| {
            let id = kind.id.as_str().replace(['-', '_'], " ");
            let name = words(&kind.name).join(" ");
            [id, name].iter().any(|said| {
                lower.contains(&format!(" {said} ")) || lower.contains(&format!(" {said}s "))
            })
        })
        .map(|kind| kind.id.clone())
        .collect()
}

/// The words of `text`, lowercase.
fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// The kinds the panel spec `document` shows, each with the field values
/// its items must have (none for all of them): every items binding's, then
/// every selection's kind. What an items binding's links must point at is
/// left out: that follows what is picked.
pub(crate) fn panel_kinds(
    document: &Value,
) -> Vec<(String, Option<serde_json::Map<String, Value>>)> {
    let Ok(spec) = serde_json::from_value::<PanelSpec>(document.clone()) else {
        return Vec::new();
    };
    let bindings = spec
        .header
        .iter()
        .chain(&spec.components)
        .filter_map(|instance| instance.bind.as_ref())
        .chain(spec.bindings.values());
    let items = bindings.filter_map(|binding| match &binding.source {
        Source::Items { kind, filter } => {
            // What a link must point at (`{beat: $beat}`) is the pick's
            // to say: any item the fields let through may be shown.
            let mut values = filter.clone();
            values.retain(|_, want| panel_spec::binding::pointed_at(want).is_none());
            Some((kind.clone(), (!values.is_empty()).then_some(values)))
        }
        _ => None,
    });
    let selected = spec
        .selections
        .values()
        .filter_map(|selection| Some((selection.kind.clone()?, None)));
    items.chain(selected).collect()
}

/// Whether `record` passes `query`: every field it names matches as a
/// panel's item filter matches it ([`ItemFilter::takes`]), a field the
/// record leaves out having its kind's default in `catalog`; `id` is the
/// item's id. No query keeps every item.
pub(crate) fn matches(
    record: &ItemRecord,
    query: Option<&serde_json::Map<String, Value>>,
    catalog: &KindCatalog,
) -> bool {
    query.is_none_or(|query| {
        query.iter().all(|(field, want)| {
            let id = Value::String(record.id.0.clone());
            let got = match field.as_str() {
                "id" => Some(&id),
                _ => catalog.field_value(record.kind.as_str(), &record.fields, field),
            };
            ItemFilter::takes(want, got)
        })
    })
}

/// The `focus` region and where its files' bytes are.
#[derive(Debug, Default)]
pub(crate) struct Focus {
    /// The region; `None` when no item is in focus.
    pub(crate) region: Option<Region>,
    /// Each file in it, by SHA-256: where it is in the project.
    pub(crate) paths: BTreeMap<String, ProjectPath>,
    /// What it left out to stay within its budget, as a line for the
    /// `origin` region; `None` when it left nothing out.
    pub(crate) left_out: Option<String>,
}

/// One item's entry in focus: its key, what it holds, and its files, by
/// SHA-256 with where each is.
type FocusEntry = (String, EntryContent, Vec<(String, ProjectPath)>);

impl Service {
    /// The items in focus for `asked`, as the `focus` region, strongest
    /// first. The region keeps to [`MAX_ITEMS`] and [`FOCUS_TOKENS`] by
    /// Leviath's eviction: written weakest first, the weakest are the least
    /// recently written and go first. Files whose bytes `sent` already
    /// carries (what the user attached, which goes with their message) go
    /// as text only, so no picture is sent twice.
    pub(crate) fn focus(&self, asked: &Asked, sent: &BTreeSet<String>) -> Focus {
        let chosen = self.focus_items(asked);
        if chosen.is_empty() {
            return Focus::default();
        }
        let mut files = 0;
        let catalog = self.model().catalog().unwrap_or_default();
        let entries: Vec<FocusEntry> = chosen
            .iter()
            .map(|(item, why)| {
                let mut text = String::new();
                describe(&mut text, item, "");
                let mut text = clipped(
                    &format!("{} ({})", text.trim_end(), why.words()),
                    ITEM_BYTES,
                );
                // A part out of date as a panel shows it, and why: clipped on
                // its own, so however long it is, why the item is in focus
                // stays.
                let shown = self.model().slice_item(item, &catalog);
                let words = out_of_date(&shown);
                if !words.is_empty() {
                    let words = clipped(&words.join("; "), OUT_OF_DATE_BYTES);
                    text = format!("{text}\n{words}");
                }
                let mut parts = vec![Part::text(text)];
                let mut shown = Vec::new();
                for part in &item.parts {
                    let sha = &part.blob.sha256;
                    if files >= MAX_FILES
                        || sent.contains(sha)
                        || part.is_orphaned(&self.project.root)
                    {
                        continue;
                    }
                    files += 1;
                    shown.push((sha.clone(), part.path.clone()));
                    parts.push(Part::stored(part.blob.clone()).named(part.path.as_str()));
                }
                (
                    item.key().to_string(),
                    EntryContent::from_parts(parts),
                    shown,
                )
            })
            .collect();
        let mut region = keyed_region(FOCUS, FOCUS_HOLDS, Rewritten, FOCUS_TOKENS, Some(MAX_ITEMS));
        for (key, content, _) in entries.iter().rev() {
            // An item larger than the whole region is left out, and nothing
            // is evicted for it: `origin` names it.
            let _ = region.upsert_by_key(key, content.clone(), content.tokens(None));
        }
        region.content.reverse();
        let (kept, left): (Vec<&FocusEntry>, Vec<&FocusEntry>) = entries
            .iter()
            .partition(|(key, _, _)| region.get_by_key(key).is_some());
        let paths = kept
            .into_iter()
            .flat_map(|(_, _, shown)| shown.iter().cloned())
            .collect();
        let left: Vec<&str> = left.iter().map(|(key, _, _)| key.as_str()).collect();
        Focus {
            region: Some(region),
            paths,
            left_out: (!left.is_empty()).then(|| format!("{LEFT_OUT}: {}.", left.join(", "))),
        }
    }

    /// The items in focus for `asked`, each once, for its strongest reason,
    /// strongest first.
    fn focus_items(&self, asked: &Asked) -> Vec<(ItemRecord, Why)> {
        let mut chosen: Vec<(ItemRecord, Why)> = Vec::new();
        let add = |item: ItemRecord, why: Why, chosen: &mut Vec<(ItemRecord, Why)>| {
            if !chosen.iter().any(|(had, _)| had.key() == item.key()) {
                chosen.push((item, why));
            }
        };
        for key in mentions(&asked.text) {
            self.load(&key)
                .into_iter()
                .for_each(|item| add(item, Why::Mentioned, &mut chosen));
        }
        for key in &asked.attached {
            self.load(key)
                .into_iter()
                .for_each(|item| add(item, Why::Attached, &mut chosen));
        }
        let part_of = asked.part_of.as_ref().and_then(|key| self.load(key));
        part_of
            .into_iter()
            .for_each(|item| add(item, Why::FilePart, &mut chosen));
        for key in &asked.saved {
            self.load(key)
                .into_iter()
                .for_each(|item| add(item, Why::Saved, &mut chosen));
        }
        for item in self.panel_items(asked.panel.as_deref()) {
            add(item, Why::Panel, &mut chosen);
        }
        let linked: Vec<ItemKey> = chosen
            .iter()
            .flat_map(|(item, _)| item.refs.iter().map(|link| link.key()))
            .collect();
        for key in linked {
            self.load(&key)
                .into_iter()
                .for_each(|item| add(item, Why::Linked, &mut chosen));
        }
        if let Ok((catalog, _)) = self.kinds() {
            for kind in named_kinds(&asked.text, &catalog) {
                for item in self.of_kind(&kind, None) {
                    add(item, Why::KindNamed, &mut chosen);
                }
            }
        }
        chosen
    }

    /// The item `key`, when it has a record that can be read.
    fn load(&self, key: &ItemKey) -> Option<ItemRecord> {
        self.store.load_item(key).ok().flatten()
    }

    /// The first [`PER_SOURCE`] items of `kind` that pass `query`.
    fn of_kind(
        &self,
        kind: &KindId,
        query: Option<&serde_json::Map<String, Value>>,
    ) -> Vec<ItemRecord> {
        let mut items = self.store.load_items(kind).unwrap_or_default();
        let catalog = self.kinds().map(|(catalog, _)| catalog).unwrap_or_default();
        items.retain(|item| matches(item, query, &catalog));
        items.truncate(PER_SOURCE);
        items
    }

    /// The items the panel `panel` shows: the kinds it edits and its items
    /// sources read, then the items whose files it is bound to.
    fn panel_items(&self, panel: Option<&str>) -> Vec<ItemRecord> {
        let Some(panel) = panel else {
            return Vec::new();
        };
        let workspace = self.store.load_workspace().unwrap_or_default();
        let Some(view) = workspace.views.iter().find(|view| view.id == panel) else {
            return Vec::new();
        };
        let items: Vec<ItemRecord> = panel_kinds(&view.doc)
            .into_iter()
            .filter_map(|(kind, query)| Some((KindId::new(&kind).ok()?, query)))
            .flat_map(|(kind, query)| self.of_kind(&kind, query.as_ref()))
            .collect();
        items
    }

    /// Where a request's stored parts get their bytes: the project file a
    /// part in focus was recorded from (in `paths`, while it still holds
    /// those bytes), or else the blob cache, which holds what the user
    /// attached.
    pub(crate) fn blob_source(&self, paths: BTreeMap<String, ProjectPath>) -> BlobSource {
        let root = self.project.root.clone();
        let store = Arc::clone(&self.store);
        BlobSource::new(move |blob| {
            let from_file = paths
                .get(&blob.sha256)
                .and_then(|path| std::fs::read(root.join(path.as_str())).ok())
                .filter(|bytes| sha256_hex(bytes) == blob.sha256);
            from_file
                .or_else(|| store.load_blob(&blob.sha256).ok().flatten())
                .map(Arc::from)
        })
    }
}

#[cfg(test)]
mod tests;
