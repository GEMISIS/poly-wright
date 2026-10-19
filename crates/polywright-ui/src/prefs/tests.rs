use polywright_testkit::FakeStorage;

use super::*;

fn with_volume(volume: f32) -> Prefs {
    Prefs {
        volume,
        ..Prefs::default()
    }
}

#[test]
fn defaults_follow_the_system_and_stay_silent() {
    let prefs = Prefs::default();
    assert_eq!(prefs.appearance, Appearance::System);
    assert!(!prefs.background_chime, "the chime starts off");
    assert_eq!(prefs.volume, DEFAULT_VOLUME);
    assert!(!prefs.debug_window);
    assert_eq!(prefs.nav_width, shell::NAV_WIDTH);
    assert!(prefs.projects.is_empty());
    let project = ProjectPrefs::default();
    assert!(project.drawer_open, "the drawer is open on first open");
    assert_eq!(project.drawer_width, shell::DRAWER_WIDTH);
    assert_eq!(project.last_page, None);
}

#[test]
fn without_storage_the_defaults_load() {
    assert_eq!(Prefs::load(None), Prefs::default());
    let storage = FakeStorage::default();
    assert_eq!(Prefs::load(Some(&storage)), Prefs::default());
}

#[test]
fn prefs_round_trip_under_one_key() {
    let mut storage = FakeStorage::default();
    let mut prefs = Prefs {
        appearance: Appearance::Dark,
        background_chime: true,
        volume: 0.25,
        debug_window: true,
        nav_width: 260.0,
        ..Prefs::default()
    };
    let project = prefs.project("/work/demo");
    project.drawer_open = false;
    project.drawer_width = 480.0;
    project.last_page = Some("changes".to_string());
    prefs.save(&mut storage);
    assert_eq!(storage.values.len(), 1);
    assert!(storage.values.contains_key(PREFS_KEY));
    assert_eq!(Prefs::load(Some(&storage)), prefs);
}

#[test]
fn a_project_is_remembered_once_it_is_asked_for() {
    let mut prefs = Prefs::default();
    assert_eq!(prefs.project("/a"), &mut ProjectPrefs::default());
    prefs.project("/a").drawer_open = false;
    assert!(!prefs.project("/a").drawer_open);
    assert_eq!(prefs.projects.len(), 1);
}

#[test]
fn missing_fields_fall_back_to_their_defaults() {
    let mut storage = FakeStorage::default();
    storage.values.insert(
        PREFS_KEY.to_string(),
        "(background_chime: true)".to_string(),
    );
    assert_eq!(
        Prefs::load(Some(&storage)),
        Prefs {
            background_chime: true,
            ..Prefs::default()
        }
    );
}

#[test]
fn the_old_settings_key_is_ignored() {
    let mut storage = FakeStorage::default();
    storage.values.insert(
        "polywright.settings".to_string(),
        "(sound_enabled: true, volume: 0.9)".to_string(),
    );
    assert_eq!(Prefs::load(Some(&storage)), Prefs::default());
}

#[test]
fn unreadable_prefs_load_the_defaults() {
    let mut storage = FakeStorage::default();
    storage
        .values
        .insert(PREFS_KEY.to_string(), "not ron at all {".to_string());
    assert_eq!(Prefs::load(Some(&storage)), Prefs::default());
}

#[test]
fn out_of_range_numbers_are_clamped() {
    let mut storage = FakeStorage::default();
    let mut prefs = with_volume(7.0);
    prefs.nav_width = 10.0;
    prefs.project("/a").drawer_width = 5000.0;
    prefs.save(&mut storage);
    let loaded = Prefs::load(Some(&storage));
    assert_eq!(loaded.volume, 1.0);
    assert_eq!(loaded.nav_width, shell::NAV_MIN);
    assert_eq!(loaded.projects["/a"].drawer_width, shell::DRAWER_MAX);

    with_volume(-1.0).save(&mut storage);
    assert_eq!(Prefs::load(Some(&storage)).volume, 0.0);
}

#[test]
fn non_finite_numbers_reset_to_their_defaults() {
    let mut prefs = with_volume(f32::NAN);
    prefs.nav_width = f32::INFINITY;
    prefs.project("/a").drawer_width = f32::NAN;
    let prefs = prefs.sanitized();
    assert_eq!(prefs.volume, DEFAULT_VOLUME);
    assert_eq!(prefs.nav_width, shell::NAV_WIDTH);
    assert_eq!(prefs.projects["/a"].drawer_width, shell::DRAWER_WIDTH);
}

#[test]
fn a_focused_desk_opens_new_projects_with_the_drawer_closed() {
    let mut prefs = Prefs {
        detail: crate::detail::DetailLevel::Focused,
        ..Prefs::default()
    };
    assert!(!prefs.project("/new").drawer_open);
    // A project already remembered keeps how it was left.
    prefs.detail = crate::detail::DetailLevel::Everything;
    assert!(!prefs.project("/new").drawer_open);
    assert!(prefs.project("/other").drawer_open);
}
