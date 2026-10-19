//! `cargo xtask package`: build the installer for one platform.
//!
//! ```text
//! cargo xtask package                          this machine's installer, into target/package/
//! cargo xtask package --target <triple>        another target's (built on its own OS)
//! cargo xtask package --out DIR                somewhere else
//! cargo xtask package --no-build               package the release binary already built
//! ```
//!
//! | OS | Installer | Made with |
//! |---|---|---|
//! | macOS | `polywright-macos-<arch>.dmg`: `PolyWright.app` and an Applications link | `codesign` (ad hoc), `hdiutil` ([`macos`]) |
//! | Windows | `polywright-windows-x64.msi`: per user, Start Menu, PATH, uninstall | WiX 3, as GitHub's Windows runners ship it ([`windows`]) |
//! | Linux | `polywright-linux-<arch>.AppImage`, with the desktop entry and icons | `appimagetool`, pinned by CI ([`linux`]) |
//!
//! The installers are unsigned. Every file layout and argument list is built
//! by a pure function here, and every program runs through the
//! [`Runner`], so the tests cover each platform from any OS. The icons come
//! from [`crate::icons`], committed, so packaging needs no GPU.

pub mod linux;
pub mod macos;
pub mod windows;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::icons;
use crate::runner::{RealRunner, Runner};
use crate::version;
use crate::workspace::{self, ROOT_MANIFEST};

/// The app's display name.
pub const APP_NAME: &str = "PolyWright";

/// The app id: the bundle id, the desktop entry's name and the window's app
/// id (`polywright_ui::APP_ID`).
pub const APP_ID: &str = "dev.polywright.app";

/// The binary every platform ships.
pub const BIN: &str = "polywright";

/// The Windows-only launcher: a GUI-subsystem program the Start Menu runs, so
/// opening PolyWright never flashes a console.
pub const LAUNCHER_BIN: &str = "polywright-app";

/// Where installers go by default, relative to the workspace root.
pub const DEFAULT_OUT: &str = "target/package";

/// The operating systems PolyWright ships on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    /// macOS: a `.dmg`.
    MacOs,
    /// Windows: an `.msi`.
    Windows,
    /// Linux: an AppImage.
    Linux,
}

impl Os {
    /// The OS as [`std::env::consts::OS`] names it.
    pub fn parse(os: &str) -> Result<Self> {
        match os {
            "macos" => Ok(Self::MacOs),
            "windows" => Ok(Self::Windows),
            "linux" => Ok(Self::Linux),
            other => bail!("PolyWright has no installer for {other}"),
        }
    }

    /// The name in release file names.
    pub fn label(self) -> &'static str {
        match self {
            Self::MacOs => "macos",
            Self::Windows => "windows",
            Self::Linux => "linux",
        }
    }
}

/// One target PolyWright ships: a triple, its OS and its architecture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// The Rust target triple, such as `aarch64-apple-darwin`.
    pub triple: String,
    /// Its operating system.
    pub os: Os,
    /// Its CPU, as Rust names it: `x86_64` or `aarch64`.
    pub arch: &'static str,
}

impl Target {
    /// The target `triple` names, if PolyWright ships it.
    pub fn parse(triple: &str) -> Result<Self> {
        let (os, arch) = match triple {
            "aarch64-apple-darwin" => (Os::MacOs, "aarch64"),
            "x86_64-apple-darwin" => (Os::MacOs, "x86_64"),
            "x86_64-pc-windows-msvc" => (Os::Windows, "x86_64"),
            "x86_64-unknown-linux-gnu" => (Os::Linux, "x86_64"),
            "aarch64-unknown-linux-gnu" => (Os::Linux, "aarch64"),
            other => bail!(
                "no installer for `{other}`; the release targets are aarch64-apple-darwin, \
                 x86_64-apple-darwin, x86_64-pc-windows-msvc, x86_64-unknown-linux-gnu and \
                 aarch64-unknown-linux-gnu"
            ),
        };
        Ok(Self {
            triple: triple.to_owned(),
            os,
            arch,
        })
    }

    /// The target this machine is, from [`std::env::consts`]' `os` and
    /// `arch`.
    pub fn host(os: &str, arch: &str) -> Result<Self> {
        let triple = match (Os::parse(os)?, arch) {
            (Os::MacOs, "aarch64" | "x86_64") => format!("{arch}-apple-darwin"),
            (Os::Windows, "x86_64") => "x86_64-pc-windows-msvc".to_owned(),
            (Os::Linux, "aarch64" | "x86_64") => format!("{arch}-unknown-linux-gnu"),
            (_, other) => bail!("PolyWright has no installer for {os} on {other}"),
        };
        Self::parse(&triple)
    }

    /// The architecture in release file names: `x64` or `arm64`.
    pub fn arch_label(&self) -> &'static str {
        if self.arch == "aarch64" {
            "arm64"
        } else {
            "x64"
        }
    }

    /// The release name stem, such as `polywright-macos-arm64`; the archive
    /// beside the installer has the same one.
    pub fn stem(&self) -> String {
        format!("{BIN}-{}-{}", self.os.label(), self.arch_label())
    }

    /// The installer's file name, such as `polywright-macos-arm64.dmg`.
    pub fn installer(&self) -> String {
        let ext = match self.os {
            Os::MacOs => "dmg",
            Os::Windows => "msi",
            Os::Linux => "AppImage",
        };
        format!("{}.{ext}", self.stem())
    }

    /// The binaries this target ships: the launcher too on Windows.
    pub fn bins(&self) -> Vec<&'static str> {
        match self.os {
            Os::Windows => vec![BIN, LAUNCHER_BIN],
            Os::MacOs | Os::Linux => vec![BIN],
        }
    }

    /// A binary's file name on this target.
    pub fn exe(&self, bin: &str) -> String {
        match self.os {
            Os::Windows => format!("{bin}.exe"),
            Os::MacOs | Os::Linux => bin.to_owned(),
        }
    }
}

/// What `cargo xtask package` was asked to make.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PackageMode {
    /// The target triple, or `None` for this machine.
    pub target: Option<String>,
    /// Where the installer goes, or `None` for [`DEFAULT_OUT`].
    pub out: Option<PathBuf>,
    /// Package the release binary already built instead of building it:
    /// CI builds it with hardening flags first.
    pub no_build: bool,
}

impl PackageMode {
    /// Parse the arguments after `cargo xtask package`.
    pub fn parse(args: &[String]) -> Result<Self> {
        let mut mode = Self::default();
        let mut rest = args.iter();
        while let Some(flag) = rest.next() {
            match flag.as_str() {
                "--no-build" => mode.no_build = true,
                "--target" | "--out" => {
                    let Some(value) = rest.next() else {
                        bail!("`{flag}` needs a value, e.g. `cargo xtask package {flag} <value>`");
                    };
                    if flag == "--target" {
                        mode.target = Some(value.clone());
                    } else {
                        mode.out = Some(PathBuf::from(value));
                    }
                }
                other => bail!(
                    "unknown `package` argument `{other}` (expected --target, --out or --no-build)"
                ),
            }
        }
        Ok(mode)
    }
}

/// The `cargo build` arguments for `target`'s release binaries. Without
/// `triple`, cargo builds for this machine into `target/release`.
pub fn build_args(target: &Target, triple: Option<&str>) -> Vec<String> {
    let mut args = vec!["build".to_owned(), "--release".to_owned()];
    for bin in target.bins() {
        args.push("--bin".to_owned());
        args.push(bin.to_owned());
    }
    if let Some(triple) = triple {
        args.push("--target".to_owned());
        args.push(triple.to_owned());
    }
    args
}

/// Where cargo puts the release binaries: under the target directory, in
/// `<triple>/release` when one was named.
pub fn release_dir(target_dir: &Path, triple: Option<&str>) -> PathBuf {
    match triple {
        Some(triple) => target_dir.join(triple).join("release"),
        None => target_dir.join("release"),
    }
}

/// The target directory `cargo metadata` reports.
pub fn target_dir(metadata: &serde_json::Value) -> Result<PathBuf> {
    metadata["target_directory"]
        .as_str()
        .map(PathBuf::from)
        .context("`cargo metadata` names no target_directory")
}

/// Everything a platform's packager needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    /// What is being packaged.
    pub target: Target,
    /// The workspace version, which the installer carries.
    pub version: String,
    /// Where the release binaries are.
    pub bin_dir: PathBuf,
    /// The committed icons ([`icons::ICONS_DIR`]).
    pub icons: PathBuf,
    /// Where the installer goes.
    pub out: PathBuf,
    /// A scratch folder for the installer's contents, emptied first.
    pub work: PathBuf,
}

impl Job {
    /// A built binary's path.
    pub fn binary(&self, bin: &str) -> PathBuf {
        self.bin_dir.join(self.target.exe(bin))
    }

    /// The installer's path.
    pub fn installer(&self) -> PathBuf {
        self.out.join(self.target.installer())
    }
}

/// Build the release binaries for `mode`'s target (unless `--no-build`) and
/// return the [`Job`] that packages them, its scratch folder empty.
pub fn prepare(
    runner: &dyn Runner,
    root: &Path,
    target: Target,
    explicit: bool,
    mode: &PackageMode,
) -> Result<Job> {
    let triple = explicit.then_some(target.triple.as_str());
    if !mode.no_build {
        let args = build_args(&target, triple);
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        anyhow::ensure!(runner.cargo(&refs)?, "`cargo {}` failed", args.join(" "));
    }
    let target_dir = target_dir(&runner.cargo_metadata()?)?;
    let version = version::workspace_version(&workspace::read(root, ROOT_MANIFEST)?)?;
    let out = mode.out.clone().unwrap_or_else(|| root.join(DEFAULT_OUT));
    let work = target_dir.join("package-work").join(target.stem());
    fresh_dir(&work)?;
    std::fs::create_dir_all(&out).with_context(|| format!("creating {}", out.display()))?;
    Ok(Job {
        bin_dir: release_dir(&target_dir, triple),
        icons: root.join(icons::ICONS_DIR),
        version,
        out,
        work,
        target,
    })
}

/// Make `dir` exist and be empty.
pub fn fresh_dir(dir: &Path) -> Result<()> {
    if dir.exists() {
        std::fs::remove_dir_all(dir).with_context(|| format!("removing {}", dir.display()))?;
    }
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))
}

/// Copy `from` to `to`, a file or a whole folder, keeping symbolic links as
/// links. `to` must not exist yet.
pub fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    let kind = std::fs::symlink_metadata(from)
        .with_context(|| format!("reading {}", from.display()))?
        .file_type();
    if kind.is_symlink() {
        let target =
            std::fs::read_link(from).with_context(|| format!("reading {}", from.display()))?;
        return symlink(&target, to);
    }
    if kind.is_dir() {
        std::fs::create_dir_all(to).with_context(|| format!("creating {}", to.display()))?;
        for entry in
            std::fs::read_dir(from).with_context(|| format!("listing {}", from.display()))?
        {
            let entry = entry?;
            copy_tree(&entry.path(), &to.join(entry.file_name()))?;
        }
        return Ok(());
    }
    std::fs::copy(from, to)
        .map(drop)
        .with_context(|| format!("copying {} to {}", from.display(), to.display()))
}

/// Make `link` a symbolic link to `target`.
#[cfg(unix)]
pub fn symlink(target: &Path, link: &Path) -> Result<()> {
    std::os::unix::fs::symlink(target, link)
        .with_context(|| format!("linking {} to {}", link.display(), target.display()))
}

/// Make `link` a symbolic link to `target`: never needed on Windows, whose
/// installers have none.
#[cfg(not(unix))]
pub fn symlink(target: &Path, link: &Path) -> Result<()> {
    bail!(
        "symbolic links are only made on macOS and Linux ({} to {})",
        link.display(),
        target.display()
    )
}

/// Package for `mode` on this machine.
pub fn run(mode: PackageMode) -> Result<()> {
    let env = |name: &str| std::env::var(name).ok();
    let made = run_with(
        &RealRunner,
        &workspace::workspace_root(),
        &mode,
        (std::env::consts::OS, std::env::consts::ARCH),
        &env,
    )?;
    println!("package: {}", made.display());
    Ok(())
}

/// Package for `mode` from the workspace at `root`, on a machine that is
/// `host` (`os`, `arch`), reading tool locations through `env`. Returns the
/// installer's path.
pub fn run_with(
    runner: &dyn Runner,
    root: &Path,
    mode: &PackageMode,
    host: (&str, &str),
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<PathBuf> {
    let (target, explicit) = match &mode.target {
        Some(triple) => (Target::parse(triple)?, true),
        None => (Target::host(host.0, host.1)?, false),
    };
    let here = Os::parse(host.0)?;
    anyhow::ensure!(
        target.os == here,
        "a {} installer is built on {}, not on {}",
        target.os.label(),
        target.os.label(),
        here.label()
    );
    let job = prepare(runner, root, target, explicit, mode)?;
    match job.target.os {
        Os::MacOs => macos::package(runner, &job),
        Os::Windows => windows::package(runner, &job, env),
        Os::Linux => linux::package(runner, &job, env),
    }
}

#[cfg(test)]
mod tests;
