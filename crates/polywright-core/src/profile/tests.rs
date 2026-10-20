use super::*;
use crate::recents::FileRecentsStore;
use crate::settings::{FileSettingsStore, default_projects_folder};

/// Folders under `base`, as a fake OS would report them.
fn dirs_in(base: &Path) -> BaseDirs {
    BaseDirs {
        home: Some(base.join("home")),
        config: Some(base.join("config")),
        data: Some(base.join("data")),
        data_local: Some(base.join("local")),
        cache: Some(base.join("cache")),
        downloads: None,
    }
}

fn sandbox(base: &Path) -> Profile {
    Profile::sandbox(dirs_in(base)).unwrap()
}

#[test]
fn the_error_says_what_is_missing() {
    assert_eq!(
        ProfileError::NoDataDir.to_string(),
        "this system has no data folder to keep the sandbox in"
    );
}

#[test]
fn the_system_folders_are_the_ones_dirs_reports() {
    assert_eq!(
        BaseDirs::system(),
        BaseDirs {
            home: dirs::home_dir(),
            config: dirs::config_dir(),
            data: dirs::data_dir(),
            data_local: dirs::data_local_dir(),
            cache: dirs::cache_dir(),
            downloads: dirs::download_dir(),
        }
    );
}

#[test]
fn the_real_installation_keeps_every_path_it_always_had() {
    let real = Profile::real(BaseDirs::system());
    assert_eq!(real.settings_path(), FileSettingsStore::default_path());
    assert_eq!(real.recents_path(), FileRecentsStore::default_path());
    assert_eq!(real.projects_folder(), default_projects_folder());
    assert_eq!(real.storage_file(), None, "eframe finds it from the app id");
    assert_eq!(real.log_dir(), None, "it logs where it always has");
    assert_eq!(real.as_sandbox(), None);
    assert_eq!(real.label(), None);
    assert!(real.uses_env_keys());
    assert!(real.args().is_empty());
    assert_eq!(real.dirs(), &BaseDirs::system());
}

#[test]
fn the_real_paths_follow_the_reported_folders() {
    let base = Path::new("/os");
    let real = Profile::real(dirs_in(base));
    assert_eq!(
        real.settings_path(),
        Some(base.join("config/dev.polywright.app/settings.toml"))
    );
    assert_eq!(
        real.recents_path(),
        Some(base.join("config/dev.polywright.app/recents.toml"))
    );
    assert_eq!(real.projects_folder(), base.join("home/Projects"));
    assert_eq!(
        real.landing_dir(),
        Some(base.join("local/dev.polywright.app/landing"))
    );
    let bare = Profile::real(BaseDirs::default());
    assert_eq!(bare.landing_dir(), None);
    assert_eq!(bare.settings_path(), None);
    assert_eq!(bare.recents_path(), None);
    assert_eq!(bare.projects_folder(), PathBuf::from("Projects"));
}

#[test]
fn a_sandbox_keeps_everything_under_its_root() {
    let base = Path::new("/os");
    let profile = sandbox(base);
    let root = base.join("data/dev.polywright.app/profiles/sandbox");
    let sandbox = profile.as_sandbox().unwrap();
    assert_eq!(sandbox.root(), root);
    assert_eq!(sandbox.sidecars(), root.join("sidecars"));
    assert_eq!(profile.label(), Some("Sandbox"));
    assert_eq!(profile.config_dir(), Some(root.join("config")));
    assert_eq!(
        profile.settings_path(),
        Some(root.join("config/settings.toml"))
    );
    assert_eq!(
        profile.recents_path(),
        Some(root.join("config/recents.toml"))
    );
    assert_eq!(profile.storage_file(), Some(root.join("storage/app.ron")));
    assert_eq!(profile.log_dir(), Some(root.join("logs")));
    assert_eq!(profile.projects_folder(), root.join("Projects"));
    assert_eq!(profile.landing_dir(), Some(root.join("landing")));
    assert!(!profile.uses_env_keys());
    assert_eq!(profile.args(), vec!["--sandbox"]);
}

#[test]
fn a_sandbox_needs_a_data_folder() {
    let dirs = BaseDirs {
        data: None,
        ..dirs_in(Path::new("/os"))
    };
    assert_eq!(Profile::sandbox(dirs), Err(ProfileError::NoDataDir));
}

#[test]
fn socket_limits_follow_the_os() {
    assert_eq!(socket_path_limit("macos"), Some(103));
    assert_eq!(socket_path_limit("freebsd"), Some(103));
    assert_eq!(socket_path_limit("linux"), Some(107));
    assert_eq!(socket_path_limit("android"), Some(107));
    assert_eq!(socket_path_limit("windows"), None);
    assert_eq!(
        socket_len(Path::new("/h")),
        "/h/.leviath/control.sock".len()
    );
}

#[test]
fn a_short_leviath_home_is_the_sandbox_folder_itself() {
    let base = Path::new("/os");
    let home = sandbox(base).as_sandbox().unwrap().leviath_home("macos");
    let dir = base.join("data/dev.polywright.app/profiles/sandbox/leviath");
    assert_eq!(
        home,
        LeviathHome {
            dir: dir.clone(),
            home: dir
        }
    );
    assert!(!home.linked());
}

#[test]
fn a_long_leviath_home_is_reached_through_a_short_link() {
    let base = PathBuf::from(format!("/{}", "u".repeat(60)));
    let profile = sandbox(&base);
    let home = profile.as_sandbox().unwrap().leviath_home("macos");
    assert!(socket_len(&home.dir) > 103);
    assert!(home.linked());
    assert_eq!(
        home.dir,
        base.join("data/dev.polywright.app/profiles/sandbox/leviath")
    );
    let link = home.home.to_string_lossy().into_owned();
    assert!(
        link.starts_with(
            &base
                .join("cache/dev.polywright.app/lev-")
                .to_string_lossy()
                .into_owned()
        ),
        "{link}"
    );
    // Stable between runs.
    assert_eq!(profile.as_sandbox().unwrap().leviath_home("macos"), home);
    // Windows has no socket path to keep short, and Linux allows a little more.
    assert!(
        !profile
            .as_sandbox()
            .unwrap()
            .leviath_home("windows")
            .linked()
    );
    // Without a cache folder there is nowhere for a link.
    let no_cache = BaseDirs {
        cache: None,
        ..dirs_in(&base)
    };
    let bare = Profile::sandbox(no_cache).unwrap();
    assert!(!bare.as_sandbox().unwrap().leviath_home("macos").linked());
}

#[test]
fn the_short_hash_is_fnv_1a() {
    assert_eq!(short_hash(""), "811c9dc5");
    assert_eq!(short_hash("a"), "e40c292c");
}

#[test]
fn preparing_makes_every_folder() {
    let temp = tempfile::tempdir().unwrap();
    let profile = sandbox(temp.path());
    let sandbox = profile.as_sandbox().unwrap();
    sandbox.prepare("windows").unwrap();
    for dir in ["config", "storage", "logs", "leviath", "Projects"] {
        assert!(sandbox.root().join(dir).is_dir(), "{dir}");
    }
    // Again is fine.
    sandbox.prepare("windows").unwrap();
    assert_eq!(
        sandbox.existing("windows"),
        vec![sandbox.root().to_path_buf()]
    );
}

#[test]
fn preparing_fails_when_the_root_cannot_be_made() {
    let temp = tempfile::tempdir().unwrap();
    let blocker = temp.path().join("data");
    std::fs::write(&blocker, b"a file").unwrap();
    let profile = sandbox(temp.path());
    assert!(profile.as_sandbox().unwrap().prepare("windows").is_err());
}

#[cfg(unix)]
mod links {
    use super::*;

    /// A sandbox whose Leviath home needs a link, under `temp`.
    fn linked(temp: &Path) -> Profile {
        let base = temp.join("u".repeat(80));
        sandbox(&base)
    }

    #[test]
    fn preparing_links_a_long_leviath_home_and_removing_takes_both_away() {
        let temp = tempfile::tempdir().unwrap();
        let profile = linked(temp.path());
        let sandbox = profile.as_sandbox().unwrap();
        let home = sandbox.leviath_home("macos");
        assert!(home.linked());
        sandbox.prepare("macos").unwrap();
        assert_eq!(std::fs::read_link(&home.home).unwrap(), home.dir);
        // A link already in place is kept.
        sandbox.prepare("macos").unwrap();
        assert_eq!(
            sandbox.existing("macos"),
            vec![sandbox.root().to_path_buf(), home.home.clone()]
        );
        sandbox.remove("macos").unwrap();
        assert_eq!(sandbox.existing("macos"), Vec::<PathBuf>::new());
        assert!(!sandbox.root().exists());
        // Removing what is gone is fine.
        sandbox.remove("macos").unwrap();
    }

    #[test]
    fn a_stale_link_is_replaced() {
        let temp = tempfile::tempdir().unwrap();
        let profile = linked(temp.path());
        let sandbox = profile.as_sandbox().unwrap();
        let home = sandbox.leviath_home("macos");
        std::fs::create_dir_all(home.home.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(temp.path(), &home.home).unwrap();
        sandbox.prepare("macos").unwrap();
        assert_eq!(std::fs::read_link(&home.home).unwrap(), home.dir);
    }

    #[test]
    fn a_link_that_cannot_be_made_fails_the_preparation() {
        let temp = tempfile::tempdir().unwrap();
        let profile = linked(temp.path());
        let sandbox = profile.as_sandbox().unwrap();
        let home = sandbox.leviath_home("macos");
        // Its folder is a file.
        let links = home.home.parent().unwrap();
        std::fs::create_dir_all(links.parent().unwrap()).unwrap();
        std::fs::write(links, b"a file").unwrap();
        assert!(sandbox.prepare("macos").is_err());
    }

    #[test]
    fn something_else_where_the_link_goes_is_not_removed() {
        let temp = tempfile::tempdir().unwrap();
        let profile = linked(temp.path());
        let sandbox = profile.as_sandbox().unwrap();
        let home = sandbox.leviath_home("macos");
        std::fs::create_dir_all(&home.home).unwrap();
        std::fs::write(home.home.join("keep"), b"x").unwrap();
        assert!(sandbox.prepare("macos").is_err(), "a folder is not a link");
        assert!(sandbox.remove("macos").is_err());
        assert!(home.home.join("keep").exists());
    }
}

#[test]
fn a_root_that_cannot_be_removed_fails() {
    let temp = tempfile::tempdir().unwrap();
    let profile = sandbox(temp.path());
    let sandbox = profile.as_sandbox().unwrap();
    // The root is a file: removing it as a folder fails.
    std::fs::create_dir_all(sandbox.root().parent().unwrap()).unwrap();
    std::fs::write(sandbox.root(), b"x").unwrap();
    assert!(sandbox.remove("windows").is_err());
}

#[test]
fn reports_go_to_downloads_else_the_data_folder() {
    let base = PathBuf::from("/base");
    let with_downloads = BaseDirs {
        downloads: Some(base.join("Downloads")),
        ..dirs_in(&base)
    };
    assert_eq!(
        Profile::real(with_downloads.clone()).reports_dir(),
        Some(base.join("Downloads"))
    );
    assert_eq!(
        Profile::sandbox(with_downloads).unwrap().reports_dir(),
        Some(base.join("Downloads"))
    );
    assert_eq!(
        Profile::real(dirs_in(&base)).reports_dir(),
        Some(base.join("data/dev.polywright.app/reports"))
    );
    assert_eq!(
        sandbox(&base).reports_dir(),
        Some(base.join("data/dev.polywright.app/profiles/sandbox/reports"))
    );
    assert_eq!(Profile::real(BaseDirs::default()).reports_dir(), None);
}
