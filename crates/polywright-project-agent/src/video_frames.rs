//! A stage that makes video is handed its frames by the item graph.
//!
//! Leviath sends a video model the pictures its stage reads: the first as
//! the clip's opening frame and, when there are two or more and the model
//! takes one, the last as its closing frame (`carry_pictures`, in its
//! OpenRouter video provider). Which pictures a stage read was the
//! designer's `hide` list, and their order was whatever order the Project
//! Agent listed the items in, so a beat's clip closed on its location's
//! reference picture. Now code decides both, for a task that films: one
//! that fills a part that takes video, or whose graph makes video and
//! nothing else, on a graph with a stage that makes it
//! ([`Service::filming`]):
//!
//! - **Which pictures are frames.** The pictures of the item the clip is
//!   for, then of the items that link to it (a beat's storyboard frames),
//!   in the order their `order` field gives and then by id, then of any
//!   other item the dispatch names that none of the items handed links
//!   to: what the asker handed over to film. The items that link to the
//!   target are handed whether the dispatch names them or not. Every
//!   picture of an item one of those links to (a character, a place, a
//!   post's brand asset) is a reference.
//! - **Where they go.** The frames go, first to last, into a region of
//!   PolyWright's own, [`CLIP_FRAMES`], declared on the graph at launch
//!   ([`hand_frames`]). References keep their kinds' regions.
//! - **What a video stage sees.** [`CLIP_FRAMES`], and no other region
//!   that holds pictures, whatever the design's `hide` says: its planning
//!   stage still reads the references and puts what they show into the
//!   brief, in words. With no frame to hand, the stage films from its
//!   brief alone.
//!
//! Leviath keeps a region's attachments in the order they were attached
//! and writes regions into a request one after another, never interleaved
//! (read at the pinned source: `resolve/attach.rs`, `resolve/regions.rs`,
//! `context/mod.rs`), so with one visible picture region the first and
//! last pictures of the request are the first and last frames. Only the
//! ends matter to a model that takes frames, so more than [`MAX_FRAMES`]
//! are cut from the middle, and the first and the last are counted
//! against a dispatch's attachment limits before anything else.

use polywright_backend::TaskAttachment;
use polywright_core::item::{ItemKey, ItemRecord, PartRef};
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::task::ItemPlan;
use serde_json::{Value, json};

use crate::service::Service;

/// The region a video stage's frames go in, first to last.
pub(crate) const CLIP_FRAMES: &str = "clip_frames";

/// The most frames a clip is handed: the first ones and the last.
pub(crate) const MAX_FRAMES: usize = 8;

/// The regions Leviath never hides from a stage.
const NEVER_HIDDEN: [&str; 4] = [
    "conversation",
    "tool_results",
    "final_output",
    "stage_instructions",
];

/// A file of an item: the item, and the part that holds it.
pub(crate) type ItemFile = (ItemKey, PartRef);

/// A caption as [`Service::attach`] writes it.
fn caption(key: &ItemKey, part: &PartRef) -> String {
    format!("{key}: its {}", part.slot)
}

/// The stages of `graph` that make video, by index: those that route it.
pub(crate) fn video_stages(graph: &Value) -> Vec<usize> {
    let stages = graph["stages"].as_array().into_iter().flatten();
    let routes = |stage: &Value| {
        let routed = stage["output_routing"].as_object();
        routed.is_some_and(|routed| routed.keys().any(|key| key.starts_with("video/")))
    };
    let found = stages.enumerate().filter(|(_, stage)| routes(stage));
    found.map(|(at, _)| at).collect()
}

/// Whether a type pattern takes pictures.
fn pictures(pattern: &str) -> bool {
    pattern.starts_with("image/") || pattern.starts_with("*")
}

/// The region PolyWright declares for the frames.
fn frames_region() -> Value {
    json!({
        "name": CLIP_FRAMES,
        "kind": "pinned",
        "accepts": ["image/*"],
        "budget": "10%",
        "volatility": "stable",
        "description": "The pictures this clip is filmed from, first to last, as PolyWright \
                        hands them: the first opens the clip and the last can close it.",
    })
}

/// Add the frames' region to `layout` when it has regions and lacks it.
fn declare(layout: &mut Value) {
    if let Some(regions) = layout.get_mut("regions").and_then(Value::as_array_mut)
        && !regions.iter().any(|region| region["name"] == CLIP_FRAMES)
    {
        regions.push(frames_region());
    }
}

/// Hand `graph`'s video stages their frames: declare [`CLIP_FRAMES`] on
/// the graph (and on a video stage's own layout), and hide from each
/// video stage every other region it sees that holds pictures: one that
/// takes them, one a picture among `attachments` goes in, and one a stage
/// routes the pictures it makes to.
pub(crate) fn hand_frames(graph: &mut Value, attachments: &[TaskAttachment]) {
    let mut held: Vec<String> = Vec::new();
    let mut known: Vec<String> = Vec::new();
    let regions = graph["layout"]["regions"].as_array().into_iter().flatten();
    for region in regions {
        known.extend(region["name"].as_str().map(str::to_owned));
        let accepts = region["accepts"].as_array().into_iter().flatten();
        if accepts.filter_map(Value::as_str).any(pictures) {
            held.extend(region["name"].as_str().map(str::to_owned));
        }
    }
    let attached = attachments.iter().filter(|file| pictures(&file.mime));
    held.extend(attached.filter_map(|file| file.region.clone()));
    for stage in graph["stages"].as_array().into_iter().flatten() {
        let routed = stage["output_routing"].as_object().into_iter().flatten();
        let made = routed.filter(|(pattern, _)| pictures(pattern));
        held.extend(made.filter_map(|(_, region)| region.as_str().map(str::to_owned)));
    }
    // Only a region the layout has can be hidden, and never Leviath's own.
    held.retain(|name| known.contains(name));
    held.retain(|name| name != CLIP_FRAMES && !NEVER_HIDDEN.contains(&name.as_str()));
    declare(&mut graph["layout"]);
    for at in video_stages(graph) {
        let stage = &mut graph["stages"][at];
        let hidden = stage["hide"].as_array().into_iter().flatten();
        let mut hide: Vec<String> = hidden
            .filter_map(Value::as_str)
            .filter(|name| *name != CLIP_FRAMES)
            .map(str::to_owned)
            .collect();
        // A stage with a layout of its own sees only the regions that
        // layout declares, and may hide only those.
        let own: Option<Vec<String>> = stage["layout"]["regions"].as_array().map(|regions| {
            let names = regions.iter().filter_map(|region| region["name"].as_str());
            names.map(str::to_owned).collect()
        });
        for name in &held {
            let seen = own.as_ref().is_none_or(|own| own.contains(name));
            if seen && !hide.contains(name) {
                hide.push(name.clone());
            }
        }
        stage["hide"] = json!(hide);
        if let Some(own) = stage.get_mut("layout") {
            declare(own);
        }
    }
    crate::regions::fit_budgets(graph);
}

/// A task that films: the item its clip is for, when it fills one, and
/// the items that link to it, in the order they are filmed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Filming {
    /// The item the clip is for.
    pub(crate) target: Option<ItemKey>,
    /// The items that link to it, of the kinds its agent works from.
    pub(crate) parts: Vec<ItemKey>,
}

/// Where `item` comes among the items that link to one target: by its
/// `order` field when it holds a whole number, then by id.
fn order(item: &ItemRecord) -> (i64, String) {
    let at = item.fields.get("order").and_then(Value::as_i64);
    (at.unwrap_or(i64::MAX), item.id.0.clone())
}

impl Filming {
    /// The items whose pictures are frames whoever names them: the
    /// target, then the items that link to it.
    pub(crate) fn items(&self) -> impl Iterator<Item = &ItemKey> {
        self.target.iter().chain(&self.parts)
    }

    /// `files`, the task's in the order it would attach them, with the
    /// frames first: the pictures of the target, of the items that link
    /// to it, and of each of `named` (the items the dispatch names) that
    /// none of `shown` (what the items handed link to) is. More
    /// than [`MAX_FRAMES`] are cut from the middle. The first frame and
    /// the last lead, so a dispatch's limits never cut the clip's ends,
    /// and [`place`] puts the last back at the end. And the frames, first
    /// to last.
    pub(crate) fn arrange(
        &self,
        files: Vec<ItemFile>,
        named: &[ItemKey],
        shown: &[ItemKey],
    ) -> (Vec<ItemFile>, Vec<ItemFile>) {
        let own: Vec<&ItemKey> = self.items().collect();
        let handed = named
            .iter()
            .filter(|key| !own.contains(key) && !shown.contains(key));
        let of: Vec<&ItemKey> = own.iter().copied().chain(handed).collect();
        let picture = |part: &PartRef| part.blob.mime_type.as_str().starts_with("image/");
        let mut frames: Vec<ItemFile> = Vec::new();
        for key in of {
            let items = files
                .iter()
                .filter(|(item, part)| item == key && picture(part));
            frames.extend(items.cloned());
        }
        if frames.len() > MAX_FRAMES {
            let last = frames.split_off(frames.len() - 1);
            frames.truncate(MAX_FRAMES - 1);
            frames.extend(last);
        }
        let mut leading = frames.clone();
        if leading.len() > 2 {
            let last = leading.remove(leading.len() - 1);
            leading.insert(1, last);
        }
        let rest = files.into_iter().filter(|file| !frames.contains(file));
        leading.extend(rest.collect::<Vec<_>>());
        (leading, frames)
    }
}

/// Put the attachments among `attached` that are `frames` (first to last)
/// in [`CLIP_FRAMES`], in the frames' order: [`Filming::arrange`] led with
/// the last frame second, which goes back to the end when it was attached.
pub(crate) fn place(attached: &mut Vec<TaskAttachment>, frames: &[ItemFile]) {
    let is = |file: &TaskAttachment, (key, part): &ItemFile| {
        file.sha256.as_deref() == Some(part.blob.sha256.as_str())
            && file.caption.as_deref() == Some(caption(key, part).as_str())
    };
    let mut at: Vec<usize> = Vec::new();
    for (index, file) in attached.iter_mut().enumerate() {
        if frames.iter().any(|frame| is(file, frame)) {
            file.region = Some(CLIP_FRAMES.to_owned());
            at.push(index);
        }
    }
    let (Some(&second), Some(&end), Some(last)) = (at.get(1), at.last(), frames.last()) else {
        return;
    };
    if at.len() > 2 && is(&attached[second], last) {
        let moved = attached.remove(second);
        attached.insert(end, moved);
    }
}

impl Service {
    /// What the task of the project's `agent` on `graph` films, `plan`
    /// its item plan when it makes items: `None` unless the graph has
    /// regions and a stage that makes video, and the task fills a part
    /// that takes video or, when the part it fills names no type (or it
    /// fills none), its graph makes video and nothing else.
    pub(crate) fn filming(
        &self,
        agent: Option<&ProjectSpecialist>,
        plan: Option<&ItemPlan>,
        graph: &Value,
    ) -> Option<Filming> {
        let agent = agent?;
        let laid_out = graph["layout"]["regions"].is_array();
        if video_stages(graph).is_empty() || !laid_out {
            return None;
        }
        let (catalog, registry) = self.kinds().ok()?;
        let video = |family: &String| family.starts_with("video/");
        let wanted = plan.map(|plan| crate::outputs::expected(plan, &catalog, &registry));
        let wanted = wanted.unwrap_or_default();
        let films = match wanted.is_empty() {
            true => {
                let makes = crate::made::makes(graph, &registry);
                !makes.is_empty() && makes.iter().all(video)
            }
            false => wanted.iter().any(video),
        };
        if !films {
            return None;
        }
        let target = plan.and_then(|plan| plan.target.clone());
        let mut parts: Vec<ItemRecord> = Vec::new();
        let consumed = agent.consumes.iter().filter(|_| target.is_some());
        for consumed in consumed {
            let items = self.store.load_items(&consumed.kind).unwrap_or_default();
            for item in items {
                let links = item.refs.iter().any(|link| Some(link.key()) == target);
                let known = parts.iter().any(|part| part.key() == item.key());
                if links && !known && Some(item.key()) != target {
                    parts.push(item);
                }
            }
        }
        parts.sort_by_key(order);
        Some(Filming {
            target,
            parts: parts.iter().map(ItemRecord::key).collect(),
        })
    }
}

#[cfg(test)]
mod tests;
