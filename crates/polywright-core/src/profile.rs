//! Where PolyWright keeps what it saves: the real installation's places, or
//! the dev sandbox's, for trying a clean install beside the real one.
//!
//! One [`Profile`] decides every location. Without the sandbox
//! ([`Profile::real`]) each path is exactly the one PolyWright has always
//! used. The sandbox (`polywright --sandbox`) keeps everything under one
//! root, `<data dir>/dev.polywright.app/profiles/sandbox/`:
//!
//! | Folder | What it holds |
//! |---|---|
//! | `config/` | `settings.toml` (with the onboarding state) and `recents.toml` |
//! | `storage/` | eframe's `app.ron`: the UI preferences and window geometry |
//! | `logs/` | `polywright.log` |
//! | `leviath/` | the sandbox's own `LEVIATH_HOME`: its daemon, config and keys |
//! | `Projects/` | the default projects folder |
//! | `sidecars/` | the `lev serve` processes it started, so a crash's are stopped later |
//! | `landing/` | tasks' workspaces and the history of what landed (see [`crate::landing`]) |
//!
//! Leviath's control socket is `$LEVIATH_HOME/.leviath/control.sock`, and a
//! Unix socket path is capped (103 bytes on macOS). When the sandbox's
//! folder would make it longer, `LEVIATH_HOME` is a short link to that
//! folder instead, in PolyWright's cache folder (see [`LeviathHome`]); the
//! data still lives in the sandbox.
//!
//! The OS folders come in through [`BaseDirs`], so tests work out every path
//! in both modes without the real ones.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::recents::RECENTS_FILE_NAME;
use crate::settings::{CONFIG_DIR_NAME, SETTINGS_FILE_NAME, projects_folder_in};

/// The environment variable that asks for the sandbox, like `--sandbox`.
pub const SANDBOX_ENV: &str = "POLYWRIGHT_SANDBOX";

/// The sandbox's name: its folder under [`PROFILES_DIR_NAME`], the end of its
/// keychain service, and what its short Leviath link is named after.
pub const SANDBOX_NAME: &str = "sandbox";

/// How the sandbox is marked wherever it shows.
pub const SANDBOX_LABEL: &str = "Sandbox";

/// The folder under PolyWright's data folder that holds the sandboxes.
pub const PROFILES_DIR_NAME: &str = "profiles";

/// A sandbox's folder for settings and recents.
pub const CONFIG_DIR: &str = "config";
/// A sandbox's folder for eframe's storage.
pub const STORAGE_DIR: &str = "storage";
/// A sandbox's folder for its log.
pub const LOGS_DIR: &str = "logs";
/// A sandbox's `LEVIATH_HOME`.
pub const LEVIATH_DIR: &str = "leviath";
/// A sandbox's default projects folder.
pub const PROJECTS_DIR: &str = "Projects";
/// A sandbox's record of the `lev serve` processes it started.
pub const SIDECARS_DIR: &str = "sidecars";
/// Where bug reports go, in PolyWright's data folder, when the system has
/// no Downloads folder.
pub const REPORTS_DIR: &str = "reports";
/// Where tasks' workspaces and the history of what landed live, in
/// PolyWright's folder for this machine's data, one folder per project.
pub const LANDING_DIR: &str = "landing";

/// eframe's storage file inside [`STORAGE_DIR`].
pub const STORAGE_FILE_NAME: &str = "app.ron";

/// Leviath's control socket, relative to `LEVIATH_HOME`.
pub const LEVIATH_SOCKET: &str = ".leviath/control.sock";

/// Why the sandbox cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProfileError {
    /// The OS reports no per-user data folder to keep it in.
    #[error("this system has no data folder to keep the sandbox in")]
    NoDataDir,
}

/// The user's own folders, as the OS reports them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct BaseDirs {
    /// The home folder.
    pub home: Option<PathBuf>,
    /// Where per-user configuration goes (`dirs::config_dir`).
    pub config: Option<PathBuf>,
    /// Where per-user data goes (`dirs::data_dir`).
    pub data: Option<PathBuf>,
    /// Where per-user data for this machine only goes (`dirs::data_local_dir`).
    pub data_local: Option<PathBuf>,
    /// Where per-user caches go (`dirs::cache_dir`).
    pub cache: Option<PathBuf>,
    /// The user's Downloads folder (`dirs::download_dir`), where bug
    /// reports are saved.
    pub downloads: Option<PathBuf>,
}

impl BaseDirs {
    /// This user's folders on this system.
    pub fn system() -> Self {
        Self {
            home: dirs::home_dir(),
            config: dirs::config_dir(),
            data: dirs::data_dir(),
            data_local: dirs::data_local_dir(),
            cache: dirs::cache_dir(),
            downloads: dirs::download_dir(),
        }
    }
}

/// Where PolyWright keeps everything: the real installation, or the sandbox.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Profile {
    dirs: BaseDirs,
    sandbox: Option<Sandbox>,
}

impl Profile {
    /// The real installation, in the folders `dirs` names.
    pub fn real(dirs: BaseDirs) -> Self {
        Self {
            dirs,
            sandbox: None,
        }
    }

    /// The sandbox, under `dirs`' data folder. API keys in the environment
    /// are ignored in it.
    pub fn sandbox(dirs: BaseDirs) -> Result<Self, ProfileError> {
        let data = dirs.data.as_ref().ok_or(ProfileError::NoDataDir)?;
        let root = data
            .join(CONFIG_DIR_NAME)
            .join(PROFILES_DIR_NAME)
            .join(SANDBOX_NAME);
        let links = dirs.cache.as_ref().map(|cache| cache.join(CONFIG_DIR_NAME));
        let sandbox = Sandbox { root, links };
        Ok(Self {
            dirs,
            sandbox: Some(sandbox),
        })
    }

    /// The OS folders this profile was made from.
    pub fn dirs(&self) -> &BaseDirs {
        &self.dirs
    }

    /// The sandbox, or `None` for the real installation.
    pub fn as_sandbox(&self) -> Option<&Sandbox> {
        self.sandbox.as_ref()
    }

    /// How the sandbox is marked wherever it shows ([`SANDBOX_LABEL`]), or
    /// `None` for the real installation.
    pub fn label(&self) -> Option<&'static str> {
        self.sandbox.as_ref().map(|_| SANDBOX_LABEL)
    }

    /// Whether API keys in the environment are used: for the real
    /// installation only.
    pub fn uses_env_keys(&self) -> bool {
        self.sandbox.is_none()
    }

    /// The folder holding the settings and recents files.
    pub fn config_dir(&self) -> Option<PathBuf> {
        match &self.sandbox {
            Some(sandbox) => Some(sandbox.root.join(CONFIG_DIR)),
            None => self
                .dirs
                .config
                .as_ref()
                .map(|dir| dir.join(CONFIG_DIR_NAME)),
        }
    }

    /// The settings file, which also records the onboarding state.
    pub fn settings_path(&self) -> Option<PathBuf> {
        self.config_dir().map(|dir| dir.join(SETTINGS_FILE_NAME))
    }

    /// The recent projects file.
    pub fn recents_path(&self) -> Option<PathBuf> {
        self.config_dir().map(|dir| dir.join(RECENTS_FILE_NAME))
    }

    /// eframe's storage file in a sandbox; `None` for the real installation,
    /// whose storage eframe finds from the app id.
    pub fn storage_file(&self) -> Option<PathBuf> {
        self.sandbox
            .as_ref()
            .map(|sandbox| sandbox.root.join(STORAGE_DIR).join(STORAGE_FILE_NAME))
    }

    /// A sandbox's log folder; `None` for the real installation, which logs
    /// where it always has.
    pub fn log_dir(&self) -> Option<PathBuf> {
        self.sandbox
            .as_ref()
            .map(|sandbox| sandbox.root.join(LOGS_DIR))
    }

    /// Where bug reports are saved: the user's Downloads folder, else
    /// `reports` in PolyWright's data folder (the sandbox's own, in the
    /// sandbox); `None` when the system has neither.
    pub fn reports_dir(&self) -> Option<PathBuf> {
        let data = match &self.sandbox {
            Some(sandbox) => Some(sandbox.root.clone()),
            None => self
                .dirs
                .data
                .as_ref()
                .map(|data| data.join(CONFIG_DIR_NAME)),
        };
        self.dirs
            .downloads
            .clone()
            .or_else(|| data.map(|data| data.join(REPORTS_DIR)))
    }

    /// Where tasks' workspaces and the landing history live, one folder per
    /// project: `landing` in PolyWright's folder for this machine's data, or
    /// in the sandbox's own; `None` when the system has no such folder.
    /// Never inside a project.
    pub fn landing_dir(&self) -> Option<PathBuf> {
        match &self.sandbox {
            Some(sandbox) => Some(sandbox.root.join(LANDING_DIR)),
            None => self
                .dirs
                .data_local
                .as_ref()
                .map(|dir| dir.join(CONFIG_DIR_NAME).join(LANDING_DIR)),
        }
    }

    /// Where new projects go until the user chooses another folder:
    /// `~/Projects`, or a sandbox's own `Projects` folder.
    pub fn projects_folder(&self) -> PathBuf {
        match &self.sandbox {
            Some(sandbox) => sandbox.root.join(PROJECTS_DIR),
            None => projects_folder_in(self.dirs.home.clone()),
        }
    }

    /// The arguments that start another PolyWright in this profile:
    /// `--sandbox`, or none for the real installation.
    pub fn args(&self) -> Vec<&'static str> {
        match self.sandbox {
            Some(_) => vec!["--sandbox"],
            None => Vec::new(),
        }
    }
}

/// The sandbox.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Sandbox {
    root: PathBuf,
    /// Where short links to `LEVIATH_HOME` go, when the OS has a cache folder.
    links: Option<PathBuf>,
}

impl Sandbox {
    /// The folder that holds everything it keeps.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Its own record of the `lev serve` processes it started.
    pub fn sidecars(&self) -> PathBuf {
        self.root.join(SIDECARS_DIR)
    }

    /// Its Leviath home on the operating system named `os` (a value of
    /// [`std::env::consts::OS`]).
    pub fn leviath_home(&self, os: &str) -> LeviathHome {
        let dir = self.root.join(LEVIATH_DIR);
        let link = self
            .links
            .as_ref()
            .map(|links| links.join(format!("lev-{}", short_hash(SANDBOX_NAME))));
        let home = match (socket_path_limit(os), link) {
            (Some(limit), Some(link)) if socket_len(&dir) > limit => link,
            _ => dir.clone(),
        };
        LeviathHome { dir, home }
    }

    /// Make its folders, and the link to its Leviath home when it needs one.
    pub fn prepare(&self, os: &str) -> io::Result<()> {
        for dir in [CONFIG_DIR, STORAGE_DIR, LOGS_DIR, LEVIATH_DIR, PROJECTS_DIR] {
            fs::create_dir_all(self.root.join(dir))?;
        }
        self.link_leviath(os)
    }

    /// What [`Sandbox::remove`] removes that is there now: its root, and the
    /// link to its Leviath home.
    pub fn existing(&self, os: &str) -> Vec<PathBuf> {
        let root = fs::symlink_metadata(&self.root)
            .is_ok()
            .then(|| self.root.clone());
        root.into_iter().chain(self.leviath_link(os)).collect()
    }

    /// Remove everything it keeps on disk: its root and the link to its
    /// Leviath home. What is already gone is fine.
    pub fn remove(&self, os: &str) -> io::Result<()> {
        if fs::symlink_metadata(&self.root).is_ok() {
            fs::remove_dir_all(&self.root)?;
        }
        self.unlink_leviath(os)
    }

    /// Point the short link to its Leviath home, when it needs one.
    #[cfg(unix)]
    fn link_leviath(&self, os: &str) -> io::Result<()> {
        let leviath = self.leviath_home(os);
        if leviath.linked() {
            link(&leviath.dir, &leviath.home)?;
        }
        Ok(())
    }

    /// Windows has no socket path to keep short, so never a link.
    #[cfg(windows)]
    fn link_leviath(&self, _os: &str) -> io::Result<()> {
        Ok(())
    }

    /// The short link to its Leviath home, when it needs one and it is there.
    #[cfg(unix)]
    fn leviath_link(&self, os: &str) -> Option<PathBuf> {
        let leviath = self.leviath_home(os);
        (leviath.linked() && fs::symlink_metadata(&leviath.home).is_ok()).then_some(leviath.home)
    }

    /// Windows has no socket path to keep short, so never a link.
    #[cfg(windows)]
    fn leviath_link(&self, _os: &str) -> Option<PathBuf> {
        None
    }

    /// Remove the short link to its Leviath home, when it is there.
    fn unlink_leviath(&self, os: &str) -> io::Result<()> {
        self.leviath_link(os).map_or(Ok(()), fs::remove_file)
    }
}

/// A sandbox's Leviath home.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LeviathHome {
    /// Where the sandbox's Leviath keeps its data: `<root>/leviath`.
    pub dir: PathBuf,
    /// What `LEVIATH_HOME` is set to: [`LeviathHome::dir`] itself, or a
    /// short link to it when the control socket path would otherwise be
    /// longer than the OS allows.
    pub home: PathBuf,
}

impl LeviathHome {
    /// Whether `LEVIATH_HOME` is a link to the sandbox's folder.
    pub fn linked(&self) -> bool {
        self.home != self.dir
    }
}

/// The longest Unix socket path, in bytes, on the operating system named
/// `os`: the size of `sun_path` less its closing nul. `None` on Windows,
/// where Leviath uses a named pipe.
pub fn socket_path_limit(os: &str) -> Option<usize> {
    match os {
        "windows" => None,
        "linux" | "android" => Some(107),
        _ => Some(103),
    }
}

/// How long Leviath's control socket path is with `LEVIATH_HOME` at `home`.
pub fn socket_len(home: &Path) -> usize {
    home.join(LEVIATH_SOCKET).as_os_str().len()
}

/// Eight hex digits of a 32-bit FNV-1a hash of `text`.
fn short_hash(text: &str) -> String {
    let hash = text.bytes().fold(0x811c_9dc5_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    format!("{hash:08x}")
}

/// Point `at` to `target`, replacing a link that points elsewhere.
#[cfg(unix)]
fn link(target: &Path, at: &Path) -> io::Result<()> {
    if fs::read_link(at).is_ok_and(|to| to == target) {
        return Ok(());
    }
    at.parent().map(fs::create_dir_all).transpose()?;
    if fs::symlink_metadata(at).is_ok() {
        fs::remove_file(at)?;
    }
    std::os::unix::fs::symlink(target, at)
}

#[cfg(test)]
mod tests;
