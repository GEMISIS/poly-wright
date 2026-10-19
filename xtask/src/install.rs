//! `cargo xtask install`: build a release and install it where the installer
//! would, replacing any copy already there, installer-made or not.
//!
//! ```text
//! cargo xtask install               install for this user
//! cargo xtask install --dest DIR    install into DIR instead, as if it were / and ~
//! ```
//!
//! | OS | Where |
//! |---|---|
//! | macOS | `/Applications/PolyWright.app` (`~/Applications` when `/Applications` is not writable), and a `polywright` link to its binary in `/usr/local/bin` when writable, otherwise `~/.local/bin` |
//! | Windows | `%LOCALAPPDATA%\Programs\PolyWright`, a Start Menu shortcut and the user PATH, as the MSI does |
//! | Linux | `~/.local/bin/polywright`, its desktop entry and the hicolor icons under `~/.local/share` |
//!
//! `--dest` puts every path under DIR, which stands for both the file
//! system's root and the home folder, and changes no settings outside it (no
//! PATH entry): it is how tests and smoke runs install. It prints what went
//! where.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::icons::ICO;
use crate::package::{
    self, APP_NAME, BIN, Job, LAUNCHER_BIN, Os, PackageMode, Target, copy_tree, linux, macos,
    symlink,
};
use crate::runner::{RealRunner, Runner};
use crate::workspace;

/// What `cargo xtask install` was asked to do.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstallMode {
    /// Install under this folder instead of the real locations.
    pub dest: Option<PathBuf>,
}

impl InstallMode {
    /// Parse the arguments after `cargo xtask install`.
    pub fn parse(args: &[String]) -> Result<Self> {
        match args {
            [] => Ok(Self::default()),
            [flag, dir] if flag == "--dest" => Ok(Self {
                dest: Some(PathBuf::from(dir)),
            }),
            [flag] if flag == "--dest" => {
                bail!("`--dest` needs a folder, e.g. `cargo xtask install --dest \"$(mktemp -d)\"`")
            }
            _ => bail!(
                "unknown `install` arguments `{}` (expected nothing, or `--dest <DIR>`)",
                args.join(" ")
            ),
        }
    }
}

/// The folders an install starts from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Roots {
    /// The file system's root, for `/Applications` and `/usr/local/bin`.
    pub system: PathBuf,
    /// The user's home folder.
    pub home: PathBuf,
    /// Windows' per-user local data folder (`%LOCALAPPDATA%`).
    pub local_data: PathBuf,
    /// Windows' per-user roaming data folder (`%APPDATA%`), which holds the
    /// Start Menu; on Linux, the XDG data folder.
    pub data: PathBuf,
    /// Whether this is a `--dest` folder, where no setting outside it may
    /// change.
    pub test_root: bool,
}

impl Roots {
    /// The roots for `os`: everything under `dest` when given, otherwise
    /// from the environment through `env`.
    pub fn new(os: Os, dest: Option<&Path>, env: &dyn Fn(&str) -> Option<String>) -> Result<Self> {
        if let Some(dest) = dest {
            let data = match os {
                Os::Windows => dest.join("AppData").join("Roaming"),
                Os::MacOs | Os::Linux => dest.join(".local").join("share"),
            };
            return Ok(Self {
                system: dest.to_path_buf(),
                home: dest.to_path_buf(),
                local_data: dest.join("AppData").join("Local"),
                data,
                test_root: true,
            });
        }
        let var = |name: &str| {
            env(name)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        };
        let need = |name: &str| var(name).with_context(|| format!("{name} is not set"));
        let home = match os {
            Os::Windows => need("USERPROFILE")?,
            Os::MacOs | Os::Linux => need("HOME")?,
        };
        let (local_data, data) = match os {
            Os::Windows => (need("LOCALAPPDATA")?, need("APPDATA")?),
            Os::MacOs | Os::Linux => {
                let share =
                    var("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local").join("share"));
                (share.clone(), share)
            }
        };
        Ok(Self {
            system: PathBuf::from("/"),
            home,
            local_data,
            data,
            test_root: false,
        })
    }
}

/// Whether this process can create files in `dir`, which must exist: a probe
/// file is made and removed.
pub fn writable(dir: &Path) -> bool {
    let probe = dir.join(".polywright-install-probe");
    let made = std::fs::write(&probe, b"").is_ok();
    made && std::fs::remove_file(&probe).is_ok()
}

/// Where macOS puts the bundle and the CLI link: the system folders when
/// `writable` says so, otherwise the home folder's.
pub fn mac_places(roots: &Roots, writable: &dyn Fn(&Path) -> bool) -> (PathBuf, PathBuf) {
    let pick = |system: PathBuf, home: PathBuf| if writable(&system) { system } else { home };
    let apps = pick(
        roots.system.join("Applications"),
        roots.home.join("Applications"),
    );
    let bin = pick(
        roots.system.join("usr").join("local").join("bin"),
        roots.home.join(".local").join("bin"),
    );
    (apps, bin)
}

/// Where Windows puts the program and the shortcut, as the MSI does.
pub fn windows_places(roots: &Roots) -> (PathBuf, PathBuf) {
    let programs = roots.local_data.join("Programs").join(APP_NAME);
    let start_menu = roots
        .data
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs");
    (programs, start_menu)
}

/// A hint to put `dir` on the PATH, unless `path` (the PATH variable)
/// already has it.
pub fn path_hint(dir: &Path, path: Option<&str>) -> Option<String> {
    let listed = path.is_some_and(|path| std::env::split_paths(path).any(|entry| entry == dir));
    (!listed).then(|| {
        format!(
            "{} is not on your PATH; add it to use `polywright` in a terminal:\n    \
             export PATH=\"{}:$PATH\"",
            dir.display(),
            dir.display()
        )
    })
}

/// `text` as a single-quoted PowerShell string.
pub fn ps_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// The PowerShell that makes the Start Menu shortcut `link` to `target`,
/// with `icon`.
pub fn shortcut_script(link: &Path, target: &Path, icon: &Path) -> String {
    let dir = target.parent().unwrap_or(target);
    format!(
        "$s = (New-Object -ComObject WScript.Shell).CreateShortcut({}); \
         $s.TargetPath = {}; $s.WorkingDirectory = {}; $s.IconLocation = {}; \
         $s.Description = 'Open {APP_NAME}'; $s.Save()",
        ps_quote(&link.display().to_string()),
        ps_quote(&target.display().to_string()),
        ps_quote(&dir.display().to_string()),
        ps_quote(&icon.display().to_string()),
    )
}

/// The PowerShell that adds `dir` to the user's PATH unless it is there.
pub fn user_path_script(dir: &Path) -> String {
    let dir = ps_quote(&dir.display().to_string());
    format!(
        "$p = [Environment]::GetEnvironmentVariable('Path', 'User'); \
         if (-not $p) {{ $p = '' }}; \
         if (-not (($p -split ';') -contains {dir})) {{ \
         [Environment]::SetEnvironmentVariable('Path', (($p.TrimEnd(';') + ';' + {dir}).TrimStart(';')), 'User') }}"
    )
}

/// Remove whatever is at `path`: a file, a link or a folder.
pub fn remove(path: &Path) -> Result<()> {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return Ok(());
    };
    let removed = if meta.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    };
    removed.with_context(|| format!("removing the old {}", path.display()))
}

/// Make `dir` and its parents.
fn make_dir(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))
}

/// Install `job`'s build for macOS under `roots`.
pub fn install_macos(
    runner: &dyn Runner,
    job: &Job,
    roots: &Roots,
    writable: &dyn Fn(&Path) -> bool,
    path: Option<&str>,
) -> Result<Vec<String>> {
    let built = macos::bundle(runner, job, &job.work)?;
    let (apps, bin) = mac_places(roots, writable);
    make_dir(&apps)?;
    let app = apps.join(macos::BUNDLE);
    remove(&app)?;
    copy_tree(&built, &app)?;
    make_dir(&bin)?;
    let link = bin.join(BIN);
    remove(&link)?;
    let binary = app.join("Contents").join("MacOS").join(BIN);
    symlink(&binary, &link)?;
    let mut report = vec![
        format!("app: {}", app.display()),
        format!("cli: {} -> {}", link.display(), binary.display()),
    ];
    report.extend(path_hint(&bin, path));
    Ok(report)
}

/// Install `job`'s build for Linux under `roots`.
pub fn install_linux(job: &Job, roots: &Roots, path: Option<&str>) -> Result<Vec<String>> {
    let bin = roots.home.join(".local").join("bin");
    make_dir(&bin)?;
    let binary = bin.join(BIN);
    remove(&binary)?;
    copy_tree(&job.binary(BIN), &binary)?;
    let apps = roots.data.join("applications");
    make_dir(&apps)?;
    let entry = apps.join(linux::desktop_file());
    let exec = binary.display().to_string();
    std::fs::write(&entry, linux::desktop_entry(&exec))
        .with_context(|| format!("writing {}", entry.display()))?;
    let icons = linux::install_icons(&job.icons, &roots.data)?;
    let mut report = vec![
        format!("cli: {}", binary.display()),
        format!("desktop entry: {}", entry.display()),
        format!(
            "icons: {} sizes under {}",
            icons.len(),
            roots.data.join("icons").join("hicolor").display()
        ),
    ];
    report.extend(path_hint(&bin, path));
    Ok(report)
}

/// Install `job`'s build for Windows under `roots`: the files, the Start
/// Menu shortcut and, unless this is a `--dest` folder, the user PATH.
pub fn install_windows(runner: &dyn Runner, job: &Job, roots: &Roots) -> Result<Vec<String>> {
    let (programs, start_menu) = windows_places(roots);
    make_dir(&programs)?;
    for name in [format!("{BIN}.exe"), format!("{LAUNCHER_BIN}.exe")] {
        let to = programs.join(&name);
        remove(&to)?;
        copy_tree(&job.bin_dir.join(&name), &to)?;
    }
    let icon = programs.join(ICO);
    remove(&icon)?;
    copy_tree(&job.icons.join(ICO), &icon)?;
    make_dir(&start_menu)?;
    let link = start_menu.join(format!("{APP_NAME}.lnk"));
    let launcher = programs.join(format!("{LAUNCHER_BIN}.exe"));
    let mut steps = vec![(shortcut_script(&link, &launcher, &icon), "the shortcut")];
    if !roots.test_root {
        steps.push((user_path_script(&programs), "the PATH entry"));
    }
    for (script, what) in &steps {
        let args = ["-NoProfile", "-NonInteractive", "-Command", script.as_str()];
        anyhow::ensure!(
            runner.run("powershell", &args, &[])?,
            "making {what} failed"
        );
    }
    let mut report = vec![
        format!("app: {}", programs.display()),
        format!("shortcut: {}", link.display()),
    ];
    report.push(if roots.test_root {
        "PATH: unchanged (--dest)".to_owned()
    } else {
        format!(
            "PATH: {} (open a new terminal to use it)",
            programs.display()
        )
    });
    Ok(report)
}

/// Install for this user, or under `mode.dest`.
pub fn run(mode: InstallMode) -> Result<()> {
    let env = |name: &str| std::env::var(name).ok();
    let report = run_with(
        &RealRunner,
        &workspace::workspace_root(),
        &mode,
        (std::env::consts::OS, std::env::consts::ARCH),
        &env,
        &writable,
    )?;
    for line in report {
        println!("install: {line}");
    }
    Ok(())
}

/// Build and install from the workspace at `root` on a `host` (`os`,
/// `arch`) machine, reading the user's folders through `env`, and return
/// what went where.
pub fn run_with(
    runner: &dyn Runner,
    root: &Path,
    mode: &InstallMode,
    host: (&str, &str),
    env: &dyn Fn(&str) -> Option<String>,
    writable: &dyn Fn(&Path) -> bool,
) -> Result<Vec<String>> {
    let target = Target::host(host.0, host.1)?;
    let roots = Roots::new(target.os, mode.dest.as_deref(), env)?;
    let job = package::prepare(runner, root, target, false, &PackageMode::default())?;
    let path = env("PATH");
    match job.target.os {
        Os::MacOs => install_macos(runner, &job, &roots, writable, path.as_deref()),
        Os::Linux => install_linux(&job, &roots, path.as_deref()),
        Os::Windows => install_windows(runner, &job, &roots),
    }
}

#[cfg(test)]
mod tests;
