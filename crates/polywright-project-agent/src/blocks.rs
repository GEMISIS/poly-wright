//! Keeping PolyWright's blocks installed in Leviath
//! ([`polywright_agents::blocks`]).
//!
//! A block is rendered for the machine it runs on: its media stages list
//! the models connected here ([`machine`]). So what is installed is checked
//! against what this machine renders now, before a run that uses a block
//! starts ([`ensure_blocks`]), and each block comes back as one of:
//!
//! - **ready**, with the installed revision's digest, which a run pins
//!   (`{name, digest}`), so a later update never disturbs it. It was
//!   installed just now because nothing had its name; or it is already
//!   what this machine renders; or it was the copy PolyWright last wrote
//!   and is now replaced by this machine's, without a question
//!   ([`polywright_core::blueprints::Upkeep`]): a list of models that
//!   follows the connected providers changes with no new PolyWright, and
//!   nothing of the user's is in a copy PolyWright wrote; or the user chose
//!   to keep their own copy;
//! - **changed**: the installed copy was edited outside PolyWright, or
//!   PolyWright has no record of installing it. It is never replaced here:
//!   whoever is starting the run asks the user, as a built-in agent's task
//!   does, with the blueprint and the revision it would replace;
//! - **unrendered**: no connected model makes what the block makes, and it
//!   says what to connect;
//! - **failed**: Leviath could not be read or refused the write.
//!
//! What PolyWright installs is recorded through `installed`, which the
//! caller keeps in the user's settings beside the built-in agents' records
//! (`installed_agents`): the same record tells PolyWright's copy from the
//! user's edit the next time.
//!
//! Nothing here starts a run, and nothing calls a model.

use leviath_core::mime::MimeRegistry;
use polywright_agents::blocks::{self, Block, Unrendered};
use polywright_backend::{Backend, BackendError, InstalledBlueprint, ShippedBlueprint, VERSION};
use polywright_core::blueprints::{BlueprintState, Upkeep};
use polywright_core::capability::lookup::ModelSnapshot;
use polywright_core::capability::routing::UnfitMarks;
use polywright_core::capability::{ModelInfo, ProviderInfo};
use polywright_core::settings::UserSettings;

use crate::agent_blueprints::state_of;

/// Why no block is installed on a task runner that keeps no blueprints.
pub const NO_BLUEPRINTS: &str = "Leviath (lev) is too old to keep installed agents, which \
    PolyWright's building blocks need. Update Leviath.";

/// The machine blocks are rendered for: what Leviath reports (its
/// `models`, its `providers` and the user's provider `order`), the models
/// runs showed cannot do a purpose (`unfit`), and Leviath's mime
/// `registry`.
pub fn machine(
    (models, providers, order): (Vec<ModelInfo>, Vec<ProviderInfo>, Vec<String>),
    unfit: UnfitMarks,
    registry: &MimeRegistry,
) -> ModelSnapshot {
    ModelSnapshot {
        models,
        providers,
        order,
        unfit: unfit.unfit,
        mime_rows: ModelSnapshot::rows_of(registry),
    }
}

/// One block, and where its copy in Leviath stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnsuredBlock {
    /// The block's id, such as `make-image`.
    pub id: &'static str,
    /// The name it is installed under, such as `polywright-make-image`.
    pub name: String,
    /// Where its installed copy stands.
    pub copy: BlockCopy,
}

/// Where a block's copy in Leviath stands once it was looked after.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockCopy {
    /// It can be used: a run names it at this revision.
    Ready {
        /// The installed revision's digest.
        digest: String,
    },
    /// The installed copy is the user's or someone else's, and they have
    /// not said to keep it: ask before replacing it.
    Changed {
        /// What this machine would install in its place.
        shipped: Box<ShippedBlueprint>,
        /// How the installed copy stands: changed since PolyWright wrote
        /// it, or never PolyWright's.
        state: BlueprintState,
        /// The installed revision a replacement is pinned to.
        installed: String,
    },
    /// It cannot be rendered on this machine.
    Unrendered(Unrendered),
    /// Leviath could not be read, or refused the write: why.
    Failed(String),
}

impl BlockCopy {
    /// Why no copy can be used, in words: one that can't be rendered or
    /// written. `None` for one ready, or the user's own.
    pub fn problem(&self) -> Option<String> {
        match self {
            Self::Ready { .. } | Self::Changed { .. } => None,
            Self::Unrendered(unrendered) => Some(unrendered.words()),
            Self::Failed(why) => Some(why.clone()),
        }
    }
}

/// Bring every block's copy in `backend` up to what the machine `models`
/// describes renders, as the module says, with what `settings` recorded of
/// earlier installs; `installed` is told each revision PolyWright wrote or
/// found to be its own, to record it.
pub async fn ensure_blocks(
    backend: &dyn Backend,
    models: &ModelSnapshot,
    settings: &UserSettings,
    installed: &mut dyn FnMut(&ShippedBlueprint, &str),
) -> Vec<EnsuredBlock> {
    let all: Vec<&Block> = blocks::all().iter().collect();
    ensure_some(backend, (models, settings), installed, &all).await
}

/// [`ensure_blocks`], for the blocks `all` alone: a set block's workers,
/// before its run hands them anything.
pub async fn ensure_some(
    backend: &dyn Backend,
    (models, settings): (&ModelSnapshot, &UserSettings),
    installed: &mut dyn FnMut(&ShippedBlueprint, &str),
    all: &[&Block],
) -> Vec<EnsuredBlock> {
    let ensured = |copies: Vec<BlockCopy>| -> Vec<EnsuredBlock> {
        let named = all.iter().zip(copies);
        named
            .map(|(block, copy)| EnsuredBlock {
                id: block.id,
                name: block.blueprint_name(),
                copy,
            })
            .collect()
    };
    if !backend.keeps_blueprints() {
        let failed = BlockCopy::Failed(NO_BLUEPRINTS.to_string());
        return ensured(vec![failed; all.len()]);
    }
    let rendered: Vec<Result<ShippedBlueprint, Unrendered>> = all
        .iter()
        .map(|block| block.shipped(models, VERSION))
        .collect();
    let names = rendered
        .iter()
        .flatten()
        .map(|shipped| shipped.name.clone())
        .collect();
    let listed = match backend.blueprints(names).await {
        Ok(listed) => listed,
        Err(error) => {
            let failed = BlockCopy::Failed(format!(
                "PolyWright couldn't read the agents installed in Leviath: {error}"
            ));
            return ensured(vec![failed; all.len()]);
        }
    };
    let mut copies = Vec::new();
    for rendered in rendered {
        copies.push(match rendered {
            Err(unrendered) => BlockCopy::Unrendered(unrendered),
            Ok(shipped) => {
                let found = listed.iter().find(|found| found.name == shipped.name);
                look_after(backend, shipped, found, settings, installed).await
            }
        });
    }
    ensured(copies)
}

/// Look after one block: `shipped` is what this machine renders, `found`
/// what Leviath has under its name.
async fn look_after(
    backend: &dyn Backend,
    shipped: ShippedBlueprint,
    found: Option<&InstalledBlueprint>,
    settings: &UserSettings,
    installed: &mut dyn FnMut(&ShippedBlueprint, &str),
) -> BlockCopy {
    let state = state_of(&shipped, found, settings);
    let (name, manifest) = (shipped.name.clone(), shipped.manifest.clone());
    match (state.rendered_upkeep(), found) {
        // Nothing installed is always missing.
        (Upkeep::Install, _) | (_, None) => {
            let made = backend.install_blueprint(name, manifest).await;
            wrote(&shipped, made, "install", installed)
        }
        (Upkeep::Leave, Some(found)) => {
            let recorded = settings.installed_agents.get(&shipped.name);
            if recorded.map(|recorded| recorded.digest.as_str()) != Some(found.digest.as_str()) {
                installed(&shipped, &found.digest);
            }
            BlockCopy::Ready {
                digest: found.digest.clone(),
            }
        }
        (Upkeep::Update, Some(found)) => {
            let pin = found.digest.clone();
            let made = backend.update_blueprint(name, pin, manifest).await;
            wrote(&shipped, made, "update", installed)
        }
        (Upkeep::Ask, Some(found)) => {
            let kept = settings.keeps_agent(&shipped.name, &found.digest, &shipped.graph_digest);
            match kept {
                true => BlockCopy::Ready {
                    digest: found.digest.clone(),
                },
                false => BlockCopy::Changed {
                    installed: found.digest.clone(),
                    shipped: Box::new(shipped),
                    state,
                },
            }
        }
    }
}

/// What a write of `shipped` that `made` came to, recording it when it
/// went through.
fn wrote(
    shipped: &ShippedBlueprint,
    made: Result<InstalledBlueprint, BackendError>,
    verb: &str,
    installed: &mut dyn FnMut(&ShippedBlueprint, &str),
) -> BlockCopy {
    match made {
        Ok(made) => {
            installed(shipped, &made.digest);
            BlockCopy::Ready {
                digest: made.digest,
            }
        }
        Err(error) => BlockCopy::Failed(format!(
            "PolyWright couldn't {verb} {} in Leviath: {error}",
            shipped.name
        )),
    }
}

#[cfg(test)]
mod tests;
