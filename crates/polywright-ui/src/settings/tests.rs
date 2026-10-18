use polywright_testkit::FakeStorage;

use super::*;

fn with_volume(volume: f32) -> Settings {
    Settings {
        volume,
        ..Settings::default()
    }
}

#[test]
fn defaults_are_sound_on_at_a_moderate_volume() {
    let settings = Settings::default();
    assert!(settings.sound_enabled);
    assert_eq!(settings.volume, DEFAULT_VOLUME);
}

#[test]
fn without_storage_the_defaults_load() {
    assert_eq!(Settings::load(None), Settings::default());
}

#[test]
fn empty_storage_loads_the_defaults() {
    let storage = FakeStorage::default();
    assert_eq!(Settings::load(Some(&storage)), Settings::default());
}

#[test]
fn settings_round_trip_under_one_key() {
    let mut storage = FakeStorage::default();
    let settings = Settings {
        sound_enabled: false,
        volume: 0.25,
    };
    settings.save(&mut storage);
    assert_eq!(storage.values.len(), 1);
    assert!(storage.values.contains_key(SETTINGS_KEY));
    assert_eq!(Settings::load(Some(&storage)), settings);
}

#[test]
fn missing_fields_fall_back_to_their_defaults() {
    let mut storage = FakeStorage::default();
    storage.values.insert(
        SETTINGS_KEY.to_string(),
        "(sound_enabled: false)".to_string(),
    );
    let loaded = Settings::load(Some(&storage));
    assert_eq!(
        loaded,
        Settings {
            sound_enabled: false,
            ..Settings::default()
        }
    );
}

#[test]
fn settings_saved_with_an_autonomy_level_still_load() {
    // Earlier versions kept a copy of the autonomy level here; the worker's
    // setup report is now its only source.
    let mut storage = FakeStorage::default();
    storage.values.insert(
        SETTINGS_KEY.to_string(),
        "(sound_enabled: false, volume: 0.5, autonomy: Some(GuideMe))".to_string(),
    );
    assert_eq!(
        Settings::load(Some(&storage)),
        Settings {
            sound_enabled: false,
            volume: 0.5,
        }
    );
}

#[test]
fn unreadable_settings_load_the_defaults() {
    let mut storage = FakeStorage::default();
    storage
        .values
        .insert(SETTINGS_KEY.to_string(), "not ron at all {".to_string());
    assert_eq!(Settings::load(Some(&storage)), Settings::default());
}

#[test]
fn an_out_of_range_volume_is_clamped() {
    let mut storage = FakeStorage::default();
    with_volume(7.0).save(&mut storage);
    assert_eq!(Settings::load(Some(&storage)).volume, 1.0);

    with_volume(-1.0).save(&mut storage);
    assert_eq!(Settings::load(Some(&storage)).volume, 0.0);
}

#[test]
fn a_non_finite_volume_resets_to_the_default() {
    assert_eq!(with_volume(f32::NAN).sanitized().volume, DEFAULT_VOLUME);
}
