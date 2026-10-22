//! What every agent knows about media, and what PolyWright holds back.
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
//! **Landing** ([`Service::media_refusals`]): a task's file that is media
//! for one of the project's kinds (in a kind's folder whose slots all take
//! media, or of a media type a kind's slot takes) lands only when the task's
//! own models can make that type, and only when its bytes really are that
//! type. Otherwise it is held back, with a note naming the agent that makes
//! it.

use std::fmt::Write as _;

use leviath_core::mime::MimeRegistry;
use polywright_backend::tools::ProposedAgent;
use polywright_core::capability::resolve::{Catalog, Scope, StageNeed, StagePick, bare_id};
use polywright_core::capability::routing::{self, RuleSource};
use polywright_core::capability::{ContentNeed, Direction, ModelInfo, guide, matches, overlaps};
use polywright_core::kind::{KindCatalog, KindRef};
use polywright_core::specialist::{ProjectSpecialist, needs_a_model, stage_models};
use serde_json::Value;

use crate::capabilities::Snapshot;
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
                let at = match uses.iter().position(|known| known.mime == *mime) {
                    Some(at) => at,
                    None => {
                        uses.push(MediaUse {
                            mime: mime.clone(),
                            slots: Vec::new(),
                            makers: Vec::new(),
                            users: Vec::new(),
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
                    if !entry.makers.contains(&maker) {
                        entry.makers.push(maker);
                    }
                }
                for user in names(|agent| &agent.consumes) {
                    if !entry.users.contains(&user) {
                        entry.users.push(user);
                    }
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
            let key = guide(&offer.provider.id)
                .map(|guide| format!(", key from {}", guide.key_url))
                .unwrap_or_default();
            format!("on {name} once {} is connected{key}", offer.provider.name)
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
        "Models and media, from what Leviath offers (PolyWright picks every agent stage's model \
         by these; you never pick one yourself):\n",
    );
    for one in uses {
        let need = |direction: Direction| StageNeed {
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
        };
        let made = routing::resolve_routed(&need(Direction::Write), &catalog, Scope::Agent, tables);
        let read = routing::resolve_routed(&need(Direction::Read), &catalog, Scope::InApp, tables);
        let reader = match &read.pick {
            StagePick::Model { .. } => format!("PolyWright reads it {}", pick_words(&read.pick)),
            _ => "PolyWright can't read it itself; an agent does".to_string(),
        };
        let _ = write!(
            text,
            "- {} ({}): agents make it {}; {reader}.",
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

/// A file held back from landing, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Refusal {
    /// The file.
    pub(crate) path: String,
    /// Why, naming what makes it instead.
    pub(crate) note: String,
}

/// A file that is one of the project's kinds' media.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MediaFile {
    /// The media type it is, or the one its kind's folder expects.
    pub(crate) mime: String,
    /// The kind.
    pub(crate) kind: String,
}

/// What a file at `path` is for `kinds`: media of a kind whose folder holds
/// it and whose slots all take media (the first of their types), or of its
/// own type when a kind's media slot takes it. `None` when it is no kind's
/// media, such as a hidden file that keeps a folder (`.keep`, `.gitkeep`).
pub(crate) fn media_for(
    path: &str,
    kinds: &KindCatalog,
    registry: &MimeRegistry,
) -> Option<MediaFile> {
    let named = registry
        .from_name(path)
        .map(|mime| mime.as_str().to_string());
    let name = path.rsplit('/').next().unwrap_or_default();
    let hidden = name.starts_with('.');
    // A folder's notes (a README, a markdown file) describe its media rather
    // than pose as it, so only other files there count as the kind's media.
    let notes = named.as_deref() == Some("text/markdown") || is_notes(name);
    kinds.kinds().into_iter().find_map(|kind| {
        let types: Vec<&String> = kind.parts.iter().flat_map(|slot| &slot.accepts).collect();
        let media: Vec<&String> = types
            .iter()
            .copied()
            .filter(|mime| is_media(mime, registry))
            .collect();
        let first = media.first()?;
        let in_folder = kind.layout.as_ref().is_some_and(|layout| {
            path.strip_prefix(layout.folder.trim_end_matches('/'))
                .is_some_and(|rest| rest.starts_with('/'))
        });
        let typed = named
            .clone()
            .filter(|mime| media.iter().any(|pattern| matches(pattern, mime)));
        let folder = (in_folder && !hidden && !notes && media.len() == types.len())
            .then(|| (*first).clone());
        typed.or(folder).map(|mime| MediaFile {
            mime,
            kind: kind.id.to_string(),
        })
    })
}

/// Whether the file `name` is a folder's notes by its name, such as
/// `README`, `NOTES.txt` or `LICENSE`, whatever its extension.
fn is_notes(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(stem.as_str(), "readme" | "notes" | "license" | "changelog")
}

/// Whether `bytes` really are `mime`: a type Leviath knows the leading
/// bytes of must start with them, and bytes it recognizes must be of the
/// same family.
pub(crate) fn real(bytes: &[u8], mime: &str, registry: &MimeRegistry) -> bool {
    let family = |mime: &str| mime.split('/').next().unwrap_or_default().to_string();
    match registry.sniff(bytes) {
        Some(found) => family(found.as_str()) == family(mime),
        None => registry.row(mime).is_none_or(|row| row.magic.is_none()),
    }
}

/// Whether one of `names` (a stage list's models) makes `mime`, as
/// `models` describes them.
fn makes(names: &[String], mime: &str, models: &[ModelInfo]) -> bool {
    models.iter().any(|model| {
        let named = names.iter().any(|name| match name.split_once('/') {
            Some((provider, id)) if provider == model.provider => model.model == id,
            _ => model.model == *name || bare_id(&model.model) == name,
        });
        named
            && model
                .output_types
                .iter()
                .any(|pattern| overlaps(pattern, mime))
    })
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

    /// The files of `changed` (paths in `workspace`) that `specialist`'s
    /// task may not land: a kind's media its models can't make, or bytes
    /// that aren't the media they claim to be.
    pub(crate) fn media_refusals(
        &self,
        specialist: &str,
        changed: &[String],
        workspace: &std::path::Path,
    ) -> Vec<Refusal> {
        let Ok((kinds, registry)) = self.kinds() else {
            return Vec::new();
        };
        let found: Vec<(&String, MediaFile)> = changed
            .iter()
            .filter(|path| !path.starts_with(polywright_core::MARKER_DIR))
            .filter_map(|path| media_for(path, &kinds, &registry).map(|media| (path, media)))
            .collect();
        if found.is_empty() {
            return Vec::new();
        }
        let agents = self.project_specialists();
        let graph = match self.catalog.specialist(specialist) {
            Some(definition) => definition.graph.clone(),
            None => agents
                .iter()
                .find(|agent| agent.id == specialist)
                .map_or(Value::Null, |agent| agent.graph.clone()),
        };
        let names: Vec<String> = stage_models(&graph)
            .into_iter()
            .flat_map(|stage| stage.models)
            .collect();
        let models = self.snapshot().map(|(models, _, _)| models).ok();
        let starting: Vec<ProposedAgent> = self.state().starting_agents.values().cloned().collect();
        let mut refused = Vec::new();
        for (path, media) in found {
            let bytes = std::fs::read(workspace.join(path)).unwrap_or_default();
            let can = models
                .as_ref()
                .is_none_or(|models| makes(&names, &media.mime, models));
            let note = match (can, real(&bytes, &media.mime, &registry)) {
                (true, true) => continue,
                (false, _) => format!(
                    "{path} wasn't kept: {} files are {} made by a model, and {specialist}'s \
                     models can't make that. {}",
                    media.kind,
                    media.mime,
                    maker_words(&media, (&agents, &starting), &registry)
                ),
                (true, false) => format!(
                    "{path} wasn't kept: it is named as {} but its bytes aren't. Media comes \
                     from a model that makes it. {}",
                    media.mime,
                    maker_words(&media, (&agents, &starting), &registry)
                ),
            };
            refused.push(Refusal {
                path: path.clone(),
                note,
            });
        }
        refused
    }
}

/// Which agent makes `media`'s kind and on what (of `agents`, the
/// project's, then those of `starting` being set up), or that none does
/// yet.
fn maker_words(
    media: &MediaFile,
    (agents, starting): (&[ProjectSpecialist], &[ProposedAgent]),
    registry: &MimeRegistry,
) -> String {
    let soon = starting
        .iter()
        .filter(|agent| {
            agent
                .produces
                .iter()
                .any(|kind| kind.kind.as_str() == media.kind)
        })
        .filter(|agent| agents.iter().all(|known| known.id != agent.id))
        .map(|agent| format!("{} (being set up)", agent.id));
    let makers: Vec<String> = agents
        .iter()
        .filter(|agent| {
            agent
                .produces
                .iter()
                .any(|kind| kind.kind.as_str() == media.kind)
        })
        .map(|agent| {
            let needs = crate::repair::stage_needs(&agent.graph, registry);
            let models: Vec<String> = stage_models(&agent.graph)
                .into_iter()
                .filter(|stage| {
                    needs
                        .iter()
                        .any(|need| need.stage == stage.stage && !need.writes.is_empty())
                })
                .flat_map(|stage| stage.models)
                .collect();
            match models.is_empty() {
                true => agent.id.clone(),
                false => format!("{} ({})", agent.id, models.join(", ")),
            }
        })
        .chain(soon)
        .collect();
    match makers.is_empty() {
        true => format!(
            "No agent makes {} yet: have the Project Agent create one that produces it, and \
             PolyWright picks a model that makes {}.",
            media.kind, media.mime
        ),
        false => format!(
            "{} files are made by {}; dispatch it instead.",
            media.kind,
            makers.join(" or ")
        ),
    }
}

#[cfg(test)]
pub(crate) mod tests;
