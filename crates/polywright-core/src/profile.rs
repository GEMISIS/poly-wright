//! Where PolyWright keeps what it saves: the real installation's places, or
//! a sandbox profile's, for trying a clean install beside the real one.
//!
//! One [`Profile`] decides every location. Without a sandbox
//! ([`Profile::real`]) each path is exactly the one PolyWright has always
//! used. A sandbox (`polywright --profile <name>`) keeps everything under one
//! root, `<data dir>/dev.polywright.app/profiles/<name>/`:
//!
//! | Folder | What it holds |
//! |---|---|
//! | `config/` | `settings.toml` (with the onboarding state) and `recents.toml` |
//! | `storage/` | eframe's `app.ron`: the UI preferences and window geometry |
//! | `logs/` | `polywright.log` |
//! | `leviath/` | the sandbox's own `LEVIATH_HOME`: its daemon, config and keys |
//! | `Projects/` | the default projects folder |
//! | `sidecars/` | the `lev serve` processes it started, so a crash's are stopped later |
//!
//! Leviath's control socket is `$LEVIATH_HOME/.leviath/control.sock`, and a
//! Unix socket path is capped (103 bytes on macOS). When the sandbox's
//! folder would make it longer, `LEVIATH_HOME` is a short link to that
//! folder instead, in PolyWright's cache folder (see [`LeviathHome`]); the
//! data still lives in the sandbox.
//!
//! The OS folders come in through [`BaseDirs`], so tests work out every path
//! in both modes without the real ones.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use crate::recents::RECENTS_FILE_NAME;
use crate::settings::{CONFIG_DIR_NAME, SETTINGS_FILE_NAME, projects_folder_in};

/// The environment variable that names a sandbox profile, like `--profile`.
pub const PROFILE_ENV: &str = "POLYWRIGHT_PROFILE";

/// The most characters a profile name may have.
pub const MAX_NAME_CHARS: usize = 32;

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

/// eframe's storage file inside [`STORAGE_DIR`].
pub const STORAGE_FILE_NAME: &str = "app.ron";

/// Leviath's control socket, relative to `LEVIATH_HOME`.
pub const LEVIATH_SOCKET: &str = ".leviath/control.sock";

/// A valid profile name: lowercase letters, digits and dashes, at most
/// [`MAX_NAME_CHARS`] of them.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProfileName(String);

impl ProfileName {
    /// `text` as a profile name, or what is wrong with it.
    pub fn parse(text: &str) -> Result<Self, NameError> {
        if text.is_empty() {
            return Err(NameError::Empty);
        }
        if let Some(bad) = text
            .chars()
            .find(|c| !(c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '-'))
        {
            return Err(NameError::Invalid(bad));
        }
        let chars = text.chars().count();
        if chars > MAX_NAME_CHARS {
            return Err(NameError::TooLong(chars));
        }
        Ok(Self(text.to_string()))
    }

    /// The name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for ProfileName {
    type Err = NameError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::parse(text)
    }
}

impl fmt::Display for ProfileName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What is wrong with a profile name.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NameError {
    /// It is empty.
    #[error("a profile name can't be empty")]
    Empty,
    /// It has a character other than a lowercase letter, a digit or a dash.
    #[error("a profile name has only lowercase letters, digits and dashes, not {0:?}")]
    Invalid(char),
    /// It has more than [`MAX_NAME_CHARS`] characters.
    #[error("a profile name has at most {MAX_NAME_CHARS} characters; this one has {0}")]
    TooLong(usize),
}

/// Why a sandbox profile cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProfileError {
    /// The name is not valid.
    #[error("{0}")]
    Name(#[from] NameError),
    /// The OS reports no per-user data folder to keep it in.
    #[error("this system has no data folder to keep the sandbox profile in")]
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
        }
    }
}

/// Where PolyWright keeps everything: the real installation, or a sandbox.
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

    /// The sandbox `name`, under `dirs`' data folder. With `allow_env`,
    /// API keys in the environment are used as the real installation uses
    /// them; without it they are ignored.
    pub fn sandbox(
        name: ProfileName,
        allow_env: bool,
        dirs: BaseDirs,
    ) -> Result<Self, ProfileError> {
        let data = dirs.data.as_ref().ok_or(ProfileError::NoDataDir)?;
        let root = data
            .join(CONFIG_DIR_NAME)
            .join(PROFILES_DIR_NAME)
            .join(name.as_str());
        let links = dirs.cache.as_ref().map(|cache| cache.join(CONFIG_DIR_NAME));
        let sandbox = Sandbox {
            name,
            root,
            links,
            allow_env,
        };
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

    /// The sandbox's name, or `None` for the real installation.
    pub fn name(&self) -> Option<&str> {
        self.sandbox.as_ref().map(|sandbox| sandbox.name.as_str())
    }

    /// How a sandbox is marked wherever it shows, such as `Sandbox · try`,
    /// or `None` for the real installation.
    pub fn label(&self) -> Option<String> {
        self.name().map(|name| format!("Sandbox · {name}"))
    }

    /// Whether API keys in the environment are used: always for the real
    /// installation, and in a sandbox only when it was asked for.
    pub fn uses_env_keys(&self) -> bool {
        self.sandbox
            .as_ref()
            .is_none_or(|sandbox| sandbox.allow_env)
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

    /// Where new projects go until the user chooses another folder:
    /// `~/Projects`, or a sandbox's own `Projects` folder.
    pub fn projects_folder(&self) -> PathBuf {
        match &self.sandbox {
            Some(sandbox) => sandbox.root.join(PROJECTS_DIR),
            None => projects_folder_in(self.dirs.home.clone()),
        }
    }

    /// The arguments that start another PolyWright in this profile:
    /// `--profile=<name>` (and `--profile-env` when it was given), or none
    /// for the real installation.
    pub fn args(&self) -> Vec<String> {
        let Some(sandbox) = &self.sandbox else {
            return Vec::new();
        };
        let mut args = vec![format!("--profile={}", sandbox.name)];
        if sandbox.allow_env {
            args.push("--profile-env".to_string());
        }
        args
    }
}

/// A sandbox profile.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Sandbox {
    name: ProfileName,
    root: PathBuf,
    /// Where short links to `LEVIATH_HOME` go, when the OS has a cache folder.
    links: Option<PathBuf>,
    allow_env: bool,
}

impl Sandbox {
    /// Its name.
    pub fn name(&self) -> &ProfileName {
        &self.name
    }

    /// The folder that holds everything it keeps.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Whether it uses API keys in the environment.
    pub fn allows_env(&self) -> bool {
        self.allow_env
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
            .map(|links| links.join(format!("lev-{}", short_hash(self.name.as_str()))));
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
    if let Some(parent) = at.parent() {
        fs::create_dir_all(parent)?;
    }
    if fs::symlink_metadata(at).is_ok() {
        fs::remove_file(at)?;
    }
    std::os::unix::fs::symlink(target, at)
}

#[cfg(test)]
mod tests;
