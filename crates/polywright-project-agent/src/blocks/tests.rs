//! Tests for keeping the blocks installed: on a fake Leviath that keeps
//! blueprints in memory, with no model and no run.

use polywright_agents::blocks::{CHECK_ID, MAKE_IMAGE_ID, MAKE_SPRITE_ID};
use polywright_backend::fake::{FakeBackend, FakeBackendCall};
use polywright_core::blueprints::{self, InstalledAgent, KeptAgent};
use polywright_core::capability::ProviderAuth;
use polywright_core::setup::BackendStatus;

use super::*;

const IMAGE: &str = "polywright-make-image";
const SPRITE: &str = "polywright-make-sprite";
const CHECK: &str = "polywright-check";
const TEXT: &str = "polywright-make-text";
const DATA: &str = "polywright-make-data";
const CODE: &str = "polywright-make-code";
const FRAMES: &str = "polywright-make-frames";
const PIECES: &str = "polywright-make-pieces";

/// A Leviath that keeps blueprints.
fn leviath() -> FakeBackend {
    let backend = FakeBackend::new(
        BackendStatus::Ready {
            version: "lev 1.0".to_string(),
        },
        Vec::new(),
    );
    backend.keep_blueprints();
    backend
}

/// A machine whose connected picture makers are `makers`, each a
/// `(provider, model)`.
fn machine_with(makers: &[(&str, &str)]) -> ModelSnapshot {
    let models = makers
        .iter()
        .map(|(provider, model)| ModelInfo {
            provider: provider.to_string(),
            model: model.to_string(),
            display_name: None,
            input_types: vec!["text/*".to_string(), "image/*".to_string()],
            output_types: vec!["image/*".to_string()],
            supports_tools: false,
            context_window: None,
            configured: true,
            pricing: None,
        })
        .collect();
    let providers = makers
        .iter()
        .map(|(provider, _)| ProviderInfo {
            id: provider.to_string(),
            name: provider.to_uppercase(),
            auth: ProviderAuth::ApiKey,
            configured: true,
        })
        .collect();
    let order = makers
        .iter()
        .map(|(provider, _)| provider.to_string())
        .collect();
    machine(
        (models, providers, order),
        UnfitMarks::default(),
        &MimeRegistry::builtin(),
    )
}

/// Look after the blocks, and keep in `settings` what PolyWright wrote, as
/// the service records an installed built-in.
fn ensure(
    backend: &FakeBackend,
    models: &ModelSnapshot,
    settings: &mut UserSettings,
) -> Vec<EnsuredBlock> {
    let mut wrote: Vec<(ShippedBlueprint, String)> = Vec::new();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let ensured = runtime.block_on(ensure_blocks(
        backend,
        models,
        settings,
        &mut |shipped, digest| wrote.push((shipped.clone(), digest.to_string())),
    ));
    for (shipped, digest) in wrote {
        settings.kept_agents.remove(&shipped.name);
        settings.installed_agents.insert(
            shipped.name,
            InstalledAgent {
                digest,
                graph: shipped.graph_digest,
                version: VERSION.to_string(),
                stages: shipped.stages,
            },
        );
    }
    ensured
}

/// The digest each block is ready at, by its installed name; a block that
/// is not ready says how it stands instead.
fn digests(ensured: &[EnsuredBlock]) -> Vec<(String, String)> {
    ensured
        .iter()
        .map(|block| {
            let stands = match &block.copy {
                BlockCopy::Ready { digest } => digest.clone(),
                other => format!("{other:?}"),
            };
            (block.name.clone(), stands)
        })
        .collect()
}

/// The blueprint writes `backend` was asked for, as `verb name`.
fn writes(backend: &FakeBackend) -> Vec<String> {
    backend
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            FakeBackendCall::InstallBlueprint { name, .. } => Some(format!("install {name}")),
            FakeBackendCall::UpdateBlueprint { name, digest, .. } => {
                Some(format!("update {name}@{}", blueprints::short(&digest)))
            }
            _ => None,
        })
        .collect()
}

/// What this machine renders the block `id` as.
fn rendered(id: &str, models: &ModelSnapshot) -> ShippedBlueprint {
    let block = blocks::block(id).unwrap();
    block.shipped(models, VERSION).unwrap()
}

#[test]
fn a_machine_s_parts_make_the_snapshot_blocks_are_rendered_from() {
    let mut unfit = UnfitMarks::default();
    unfit.mark_unfit("gpt-image-3", "sprite", "it draws sheets");
    let built = machine(
        (Vec::new(), Vec::new(), vec!["openai".to_string()]),
        unfit.clone(),
        &MimeRegistry::builtin(),
    );
    assert_eq!(built.order, ["openai"]);
    assert_eq!(built.unfit, unfit.unfit);
    assert!(
        built.mime_rows.contains_key("image/*"),
        "{:?}",
        built.mime_rows.keys()
    );
}

#[test]
fn missing_blocks_are_installed_once_and_then_left_alone() {
    let backend = leviath();
    let models = machine_with(&[("meta", "muse-image-1.0")]);
    let mut settings = UserSettings::default();
    let first = ensure(&backend, &models, &mut settings);
    let ids: Vec<&str> = first.iter().map(|block| block.id).collect();
    let every: Vec<&str> = blocks::all().iter().map(|block| block.id).collect();
    assert_eq!(ids, every);
    assert_eq!(ids[..3], [MAKE_IMAGE_ID, MAKE_SPRITE_ID, CHECK_ID]);
    let want = |id: &str| rendered(id, &models).digest;
    assert_eq!(
        digests(&first)[..3],
        [
            (IMAGE.to_string(), want(MAKE_IMAGE_ID)),
            (SPRITE.to_string(), want(MAKE_SPRITE_ID)),
            (CHECK.to_string(), want(CHECK_ID)),
        ]
    );
    // The blocks this machine renders: it makes pictures, and the blocks
    // that write text, data and code need no media model. It makes no sound and
    // no video, so those blocks are not installed, nor the blocks that
    // hand their work to them.
    let names = [IMAGE, SPRITE, CHECK, TEXT, DATA, CODE, FRAMES, PIECES]
        .map(str::to_string)
        .to_vec();
    let installs: Vec<String> = names.iter().map(|name| format!("install {name}")).collect();
    assert_eq!(writes(&backend), installs);
    // Every block is asked about by name, in one read.
    assert!(
        backend
            .calls()
            .contains(&FakeBackendCall::Blueprints(names))
    );
    // What was installed is recorded beside the built-in agents'.
    let recorded = &settings.installed_agents[SPRITE];
    assert_eq!(recorded.digest, want(MAKE_SPRITE_ID));
    assert_eq!(
        recorded.graph,
        rendered(MAKE_SPRITE_ID, &models).graph_digest
    );
    // The same machine again: nothing is written, and nothing recorded anew.
    let before = settings.clone();
    let again = ensure(&backend, &models, &mut settings);
    assert_eq!(digests(&again), digests(&first));
    assert_eq!(writes(&backend), installs);
    assert_eq!(settings, before);
}

#[test]
fn a_copy_that_is_already_this_machine_s_is_recorded_as_polywright_s() {
    let backend = leviath();
    let models = machine_with(&[("meta", "muse-image-1.0")]);
    // Installed by this build on this machine, the record lost since.
    let check = rendered(CHECK_ID, &models);
    backend.seed_blueprint(CHECK, &check.manifest);
    let mut settings = UserSettings::default();
    let ensured = ensure(&backend, &models, &mut settings);
    assert_eq!(
        digests(&ensured)[2],
        (CHECK.to_string(), check.digest.clone())
    );
    assert!(!writes(&backend).contains(&format!("install {CHECK}")));
    assert_eq!(settings.installed_agents[CHECK].digest, check.digest);
}

#[test]
fn a_block_no_connected_model_can_make_is_left_out_and_the_rest_installed() {
    let backend = leviath();
    let models = machine_with(&[]);
    let ensured = ensure(&backend, &models, &mut UserSettings::default());
    let stands: Vec<String> = ensured
        .iter()
        .map(|block| match &block.copy {
            BlockCopy::Unrendered(why) => {
                format!("{}: no {} for {}", block.id, why.mime, why.purpose)
            }
            BlockCopy::Ready { .. } => format!("{}: ready", block.id),
            other => format!("{other:?}"),
        })
        .collect();
    assert_eq!(
        stands,
        [
            "make-image: no image/* for illustration",
            "make-sprite: no image/* for sprite",
            "check: ready",
            "make-text: ready",
            "make-data: ready",
            "make-video: no video/* for video",
            "make-music: no audio/* for music",
            "make-speech: no audio/* for speech",
            "make-sound: no audio/* for sound_effect",
            "make-code: ready",
            "make-frames: no image/* for sprite",
            "make-pieces: no image/* for illustration",
            "make-long-music: no audio/* for music",
            "make-long-speech: no audio/* for speech",
            "make-long-sound: no audio/* for sound_effect",
            "make-long-video: no video/* for video",
        ]
    );
    assert_eq!(
        writes(&backend),
        [
            format!("install {CHECK}"),
            format!("install {TEXT}"),
            format!("install {DATA}"),
            format!("install {CODE}")
        ]
    );
}

/// What stops a copy being used is said; a copy ready, or the user's own,
/// is used as it is.
#[test]
fn a_copy_that_can_t_be_used_says_why() {
    let models = machine_with(&[]);
    let image = polywright_agents::blocks::block("make-image").unwrap();
    let unrendered = image.shipped(&models, "1.0.0").unwrap_err();
    let check = rendered("check", &models);
    assert_eq!(
        BlockCopy::Unrendered(unrendered.clone()).problem(),
        Some(unrendered.words())
    );
    assert_eq!(
        BlockCopy::Failed("refused".to_string()).problem(),
        Some("refused".to_string())
    );
    let ready = BlockCopy::Ready {
        digest: "abc".to_string(),
    };
    assert_eq!(ready.problem(), None);
    let changed = BlockCopy::Changed {
        shipped: Box::new(check),
        state: polywright_core::blueprints::BlueprintState::Modified,
        installed: "abc".to_string(),
    };
    assert_eq!(changed.problem(), None);
}

/// A provider connected later changes what the machine renders: the copy
/// PolyWright wrote is replaced at the revision it wrote, with no question.
#[test]
fn polywright_s_own_copy_follows_the_machine_without_asking() {
    let backend = leviath();
    let one = machine_with(&[("meta", "muse-image-1.0")]);
    let mut settings = UserSettings::default();
    let first = ensure(&backend, &one, &mut settings);
    let two = machine_with(&[("meta", "muse-image-1.0"), ("google", "imagen-5")]);
    let second = ensure(&backend, &two, &mut settings);
    let old = blueprints::short(&digests(&first)[0].1).to_string();
    let old_sprite = blueprints::short(&digests(&first)[1].1).to_string();
    let old_frames = blueprints::short(&digests(&first)[10].1).to_string();
    assert_eq!(
        writes(&backend).split_off(8),
        [
            format!("update {IMAGE}@{old}"),
            format!("update {SPRITE}@{old_sprite}"),
            format!("update {FRAMES}@{old_frames}")
        ]
    );
    assert_eq!(digests(&second)[0].1, rendered(MAKE_IMAGE_ID, &two).digest);
    assert_ne!(digests(&second)[0].1, digests(&first)[0].1);
    // The check has no media stage: it is the same on both machines.
    assert_eq!(digests(&second)[2], digests(&first)[2]);
    assert_eq!(
        settings.installed_agents[IMAGE].digest,
        digests(&second)[0].1
    );
}

#[test]
fn a_copy_the_user_changed_is_never_overwritten() {
    let backend = leviath();
    let models = machine_with(&[("meta", "muse-image-1.0")]);
    let mut settings = UserSettings::default();
    ensure(&backend, &models, &mut settings);
    // The user edits one block in Leviath; another tool installs a
    // blueprint under a second block's name on a machine with no record.
    let edited = backend.seed_blueprint(IMAGE, "edited by the user");
    settings.installed_agents.remove(CHECK);
    let foreign = backend.seed_blueprint(CHECK, "someone else's");
    let wrote_before = writes(&backend);
    let ensured = ensure(&backend, &models, &mut settings);
    assert_eq!(writes(&backend), wrote_before);
    assert_eq!(
        ensured[0].copy,
        BlockCopy::Changed {
            shipped: Box::new(rendered(MAKE_IMAGE_ID, &models)),
            state: BlueprintState::Modified,
            installed: edited.digest.clone(),
        }
    );
    assert_eq!(
        ensured[2].copy,
        BlockCopy::Changed {
            shipped: Box::new(rendered(CHECK_ID, &models)),
            state: BlueprintState::Foreign,
            installed: foreign.digest.clone(),
        }
    );
    // Once the user said to keep theirs, runs use it as it is.
    settings.kept_agents.insert(
        IMAGE.to_string(),
        KeptAgent {
            installed: edited.digest.clone(),
            shipped: rendered(MAKE_IMAGE_ID, &models).graph_digest,
        },
    );
    let ensured = ensure(&backend, &models, &mut settings);
    assert_eq!(
        ensured[0].copy,
        BlockCopy::Ready {
            digest: edited.digest
        }
    );
    assert_eq!(writes(&backend), wrote_before);
}

#[test]
fn a_leviath_that_keeps_no_blueprints_or_cannot_be_read_installs_nothing() {
    let models = machine_with(&[("meta", "muse-image-1.0")]);
    let old = FakeBackend::new(
        BackendStatus::Ready {
            version: "lev 0.1".to_string(),
        },
        Vec::new(),
    );
    let ensured = ensure(&old, &models, &mut UserSettings::default());
    assert_eq!(ensured.len(), blocks::all().len());
    for block in &ensured {
        assert_eq!(block.copy, BlockCopy::Failed(NO_BLUEPRINTS.to_string()));
    }
    assert_eq!(old.calls(), []);
    let backend = leviath();
    backend.on_blueprints(Err(BackendError::Transport("connection reset".to_string())));
    let ensured = ensure(&backend, &models, &mut UserSettings::default());
    for block in &ensured {
        assert_eq!(
            block.copy,
            BlockCopy::Failed(
                "PolyWright couldn't read the agents installed in Leviath: could not reach the \
                 backend: connection reset"
                    .to_string()
            )
        );
    }
    assert_eq!(writes(&backend), [] as [String; 0]);
}

#[test]
fn a_write_leviath_refuses_is_said_and_not_recorded() {
    let backend = leviath();
    let one = machine_with(&[("meta", "muse-image-1.0")]);
    backend.on_install_blueprint(Err(BackendError::Rejected("no room".to_string())));
    let mut settings = UserSettings::default();
    let ensured = ensure(&backend, &one, &mut settings);
    assert_eq!(
        ensured[2].copy,
        BlockCopy::Failed(
            "PolyWright couldn't install polywright-check in Leviath: the backend refused the \
             request: no room"
                .to_string()
        )
    );
    assert!(settings.installed_agents.is_empty());
    // An update refused the same way leaves the old copy and its record.
    let backend = leviath();
    ensure(&backend, &one, &mut settings);
    let recorded = settings.installed_agents[IMAGE].clone();
    backend.on_update_blueprint(Err(BackendError::Rejected("no room".to_string())));
    let two = machine_with(&[("meta", "muse-image-1.0"), ("google", "imagen-5")]);
    let ensured = ensure(&backend, &two, &mut settings);
    assert_eq!(
        ensured[0].copy,
        BlockCopy::Failed(
            "PolyWright couldn't update polywright-make-image in Leviath: the backend refused \
             the request: no room"
                .to_string()
        )
    );
    assert_eq!(settings.installed_agents[IMAGE], recorded);
}
