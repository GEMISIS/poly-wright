//! What every agent knows about media.
//!
//! **The models and media section** ([`Service::media_text`]): for each
//! media type the project's kinds keep, which model makes it and which
//! reads it (the resolver's pick under the routing tables, or the provider
//! to connect, or nothing), and which of the project's agents make and use
//! it, with the rule that media is never written as text or code. It is
//! built from Leviath's catalog in code, small and stable, and given to
//! the Project Agent (its `media` region), the agent creator, the panel
//! designer and every specialist run (their `media` input).
//!
//!
//! Nothing here gates landing: every file a task creates or changes lands,
//! whatever its path, folder or type. Fake media is prevented upstream, by
//! this section, [`MEDIA_RULE`] in every agent's instructions, the Project
//! Agent's routing rule and its dispatch to the agents that make media.

use std::fmt::Write as _;

use leviath_core::mime::MimeRegistry;
use polywright_core::capability::resolve::{Catalog, Scope, StageNeed, StagePick};
use polywright_core::capability::routing::{self, RuleSource};
use polywright_core::capability::{ConnectHow, ContentNeed, Direction, guide, overlaps, purposes};
use polywright_core::kind::{KindCatalog, KindRef};
use polywright_core::specialist::{ProjectSpecialist, needs_a_model};

use crate::capabilities::Snapshot;
use crate::repair::push_new;
use crate::service::Service;

/// The input and region the section goes to.
pub(crate) const MEDIA: &str = "media";

/// The rule every agent is given with the section.
pub(crate) const MEDIA_RULE: &str = "Never make media (pictures, audio, video, 3D models) as \
    text or code: no ASCII art, no hand-written PPM or SVG standing in for a sprite, no script \
    that draws one. When a kind's slot takes media, the file comes from a model that makes that \
    type: dispatch the agent that makes it, or have one created. Text formats are fine only where \
    the slot takes text.";

/// The families a model makes or reads as media, rather than as text or
/// data: a panel's document or a manifest is not media.
pub(crate) const MEDIA_FAMILIES: [&str; 4] = ["image", "audio", "video", "model"];

/// Whether `pattern` is media: a type or family of [`MEDIA_FAMILIES`] that
/// `registry` does not call text.
pub(crate) fn is_media(pattern: &str, registry: &MimeRegistry) -> bool {
    let family = pattern.split('/').next().unwrap_or_default().trim();
    MEDIA_FAMILIES.contains(&family.to_ascii_lowercase().as_str())
        && needs_a_model(pattern, registry)
}

/// One media type the project's kinds keep.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MediaUse {
    /// The mime pattern, such as `image/*`.
    pub(crate) mime: String,
    /// Each kind's slot that takes it, as `sprite's frames`.
    pub(crate) slots: Vec<String>,
    /// The project's agents that make it.
    pub(crate) makers: Vec<String>,
    /// The project's agents that work from it.
    pub(crate) users: Vec<String>,
    /// What it is for, when a slot or its kind's words say (`music`): the
    /// model that makes it must be made for that.
    pub(crate) purpose: Option<String>,
}

/// Every media type `kinds` keep, with the agents in `agents` that make and
/// use each.
pub(crate) fn media_uses(
    kinds: &KindCatalog,
    registry: &MimeRegistry,
    agents: &[ProjectSpecialist],
) -> Vec<MediaUse> {
    let mut uses: Vec<MediaUse> = Vec::new();
    for kind in kinds.kinds() {
        for slot in &kind.parts {
            for mime in slot.accepts.iter().filter(|mime| is_media(mime, registry)) {
                let words = format!("{} {} {}", kind.name, kind.description, slot.description);
                let purpose = slot
                    .purpose
                    .clone()
                    .or_else(|| purposes::infer(mime, &words));
                let same = |known: &MediaUse| known.mime == *mime && known.purpose == purpose;
                let at = match uses.iter().position(same) {
                    Some(at) => at,
                    None => {
                        uses.push(MediaUse {
                            mime: mime.clone(),
                            slots: Vec::new(),
                            makers: Vec::new(),
                            users: Vec::new(),
                            purpose: purpose.clone(),
                        });
                        uses.len() - 1
                    }
                };
                let entry = &mut uses[at];
                entry.slots.push(format!("{}'s {}", kind.id, slot.name));
                let names = |side: fn(&ProjectSpecialist) -> &[KindRef]| {
                    agents
                        .iter()
                        .filter(|agent| {
                            side(agent).iter().any(|named| {
                                named.kind == kind.id
                                    && named.slot.as_ref().is_none_or(|name| *name == slot.name)
                            })
                        })
                        .map(|agent| agent.id.clone())
                        .collect::<Vec<_>>()
                };
                for maker in names(|agent| &agent.produces) {
                    push_new(&mut entry.makers, maker);
                }
                for user in names(|agent| &agent.consumes) {
                    push_new(&mut entry.users, user);
                }
            }
        }
    }
    uses
}

/// Where a stage on `pick` runs, in words: "on muse-image-1.0 (meta, set
/// up)", the provider to connect, or that nothing does.
fn pick_words(pick: &StagePick) -> String {
    let name = pick.name().unwrap_or_default();
    match pick {
        StagePick::Model { route, .. } => format!("on {name} ({}, set up)", route.provider),
        StagePick::Connect { offer } => {
            let key = match &offer.how {
                ConnectHow::ApiKey {
                    get_key_url: Some(url),
                    ..
                } => format!(", key from {url}"),
                _ => guide(&offer.provider.id)
                    .map(|guide| format!(", key from {}", guide.key_url))
                    .unwrap_or_default(),
            };
            match name.is_empty() {
                true => format!("once {} is connected{key}", offer.provider.name),
                false => format!("on {name} once {} is connected{key}", offer.provider.name),
            }
        }
        StagePick::Offload { .. } | StagePick::Unknown { .. } => "with nothing Leviath offers \
            yet; the provider scout can find or write a provider for one"
            .to_string(),
    }
}

/// The section's text for `uses`, as `snapshot` and the routing tables say.
pub(crate) fn section(
    uses: &[MediaUse],
    snapshot: &Snapshot,
    tables: (&routing::MediaRouting, &routing::MediaRouting),
) -> String {
    let (models, providers, order) = snapshot;
    let catalog = Catalog {
        models,
        providers,
        order,
    };
    let mut text = String::from(
        "Models and media, from what Leviath offers. Use these capabilities as evidence when \
         declaring each stage's ordered model choices; PolyWright checks the choices but does not \
         select or rewrite them:\n",
    );
    for one in uses {
        let need = |direction: Direction| StageNeed {
            purpose: one
                .purpose
                .clone()
                .filter(|_| direction == Direction::Write),
            stage: one.mime.clone(),
            reads: match direction {
                Direction::Read => vec![one.mime.clone()],
                Direction::Write => Vec::new(),
            },
            writes: match direction {
                Direction::Read => Vec::new(),
                Direction::Write => vec![one.mime.clone()],
            },
            tools: false,
            clarity: Default::default(),
        };
        let made = routing::resolve_routed(&need(Direction::Write), &catalog, Scope::Agent, tables);
        let read = routing::resolve_routed(&need(Direction::Read), &catalog, Scope::InApp, tables);
        let reader = match &read.pick {
            StagePick::Model { .. } => format!("PolyWright reads it {}", pick_words(&read.pick)),
            _ => "PolyWright can't read it itself; an agent does".to_string(),
        };
        let for_what = one
            .purpose
            .as_ref()
            .map(|purpose| format!(", for {purpose}"))
            .unwrap_or_default();
        let _ = write!(
            text,
            "- {} ({}{for_what}): agents make it {}; {reader}.",
            one.mime,
            one.slots.join(", "),
            pick_words(&made.pick),
        );
        let _ = match one.makers.is_empty() {
            true => write!(
                text,
                " No agent makes it yet: create one with create_specialist."
            ),
            false => write!(text, " Made by {}.", one.makers.join(", ")),
        };
        if !one.users.is_empty() {
            let _ = write!(text, " Used by {}.", one.users.join(", "));
        }
        text.push('\n');
    }
    let _ = write!(
        text,
        "Text is read and written on Muse Spark.\n{MEDIA_RULE}"
    );
    text
}

impl Service {
    /// Give `launch` the section as its `media` input, when its graph takes
    /// one and the project's kinds keep media.
    pub(crate) fn media_input(&self, launch: &mut crate::tasks::Launch) {
        let takes = launch.definition.graph["inputs"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|input| input["name"] == MEDIA);
        if let Some(text) = self.media_text().filter(|_| takes) {
            launch.context.push((MEDIA.to_string(), text));
        }
    }

    /// Which of the project's agents make what `needs` writes and work from
    /// what it reads, by their kinds, in a sentence; empty when none do.
    pub(crate) fn maker_line(&self, needs: &[ContentNeed]) -> String {
        let Ok((kinds, registry)) = self.kinds() else {
            return String::new();
        };
        let uses = media_uses(&kinds, &registry, &self.project_specialists());
        let mut words = Vec::new();
        for need in needs {
            let fits = uses.iter().filter(|one| overlaps(&one.mime, &need.mime));
            let (agents, verb): (Vec<&String>, &str) = match need.direction {
                Direction::Write => (fits.flat_map(|one| &one.makers).collect(), "makes"),
                Direction::Read => (fits.flat_map(|one| &one.users).collect(), "works from"),
            };
            let mut agents: Vec<&str> = agents.into_iter().map(String::as_str).collect();
            agents.dedup();
            if !agents.is_empty() {
                words.push(format!("{} {verb} {}", agents.join(" and "), need.mime));
            }
        }
        match words.is_empty() {
            true => String::new(),
            false => format!("Project agents: {}.", words.join("; ")),
        }
    }

    /// The models and media section, or `None` when the project's kinds
    /// keep no media.
    pub(crate) fn media_text(&self) -> Option<String> {
        let (kinds, registry) = self.kinds().ok()?;
        let uses = media_uses(&kinds, &registry, &self.project_specialists());
        if uses.is_empty() {
            return None;
        }
        let (project, user) = self.routing_tables();
        Some(match self.snapshot() {
            Ok(snapshot) => section(&uses, &snapshot, (&project, &user)),
            Err(problem) => format!("{problem}\n{MEDIA_RULE}"),
        })
    }

    /// The agent creator's `resolved_models` input: the section, then every
    /// routing rule in effect with who chose it, which its design uses as
    /// they are.
    pub(crate) fn resolved_models(&self) -> String {
        let mut text = self.media_text().unwrap_or_else(|| {
            "This project's kinds keep no media: every stage runs on Muse Spark.".to_string()
        });
        let (project, user) = self.routing_tables();
        let rules = routing::effective(&project, &user);
        if !rules.is_empty() {
            text.push_str("\nRouting rules in effect (PolyWright applies them to your design):");
        }
        for rule in rules {
            let who = match rule.rule.source {
                RuleSource::User => "the user chose",
                RuleSource::Auto => "PolyWright chose",
            };
            let way = match rule.rule.direction {
                Direction::Read => "reads",
                Direction::Write => "makes",
            };
            let _ = write!(
                text,
                "\n- a stage that {way} {} runs on {} ({who} it)",
                rule.rule.mime,
                rule.rule.models.join(", then ")
            );
        }
        text
    }
}

#[cfg(test)]
pub(crate) mod tests;
