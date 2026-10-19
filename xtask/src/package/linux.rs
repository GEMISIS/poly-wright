//! The Linux installer: an AppImage, with the desktop entry and the hicolor
//! icons inside, made by `appimagetool`.
//!
//! ```text
//! PolyWright.AppDir/
//!   AppRun -> usr/bin/polywright
//!   dev.polywright.app.desktop          Exec=polywright
//!   dev.polywright.app.png, .DirIcon    the 256-pixel icon
//!   usr/bin/polywright
//!   usr/share/applications/dev.polywright.app.desktop
//!   usr/share/icons/hicolor/<n>x<n>/apps/dev.polywright.app.png
//! ```
//!
//! `appimagetool` and the AppImage runtime it embeds are given by path, in
//! `APPIMAGETOOL` and `APPIMAGE_RUNTIME`: CI downloads both pinned by version
//! and checksum, so nothing is fetched while packaging. The desktop entry is
//! named after the window's app id, so desktops match the window to it.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use super::{APP_ID, APP_NAME, BIN, Job, copy_tree, fresh_dir, symlink};
use crate::icons::{HICOLOR_SIZES, ICON_NAME, hicolor_path};
use crate::runner::Runner;

/// The variable naming the `appimagetool` to run.
pub const TOOL_VAR: &str = "APPIMAGETOOL";

/// The variable naming the AppImage runtime file to embed.
pub const RUNTIME_VAR: &str = "APPIMAGE_RUNTIME";

/// The desktop entry's file name.
pub fn desktop_file() -> String {
    format!("{APP_ID}.desktop")
}

/// `arg` as one argument of a desktop entry's `Exec`: quoted, with the
/// characters the specification reserves escaped, when it needs it.
pub fn exec_quote(arg: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._-+".contains(c);
    if !arg.is_empty() && arg.chars().all(plain) {
        return arg.to_owned();
    }
    let mut quoted = String::from("\"");
    for c in arg.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    quoted.push('"');
    quoted
}

/// The desktop entry, starting `exec` (a program name or an absolute path).
pub fn desktop_entry(exec: &str) -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name={APP_NAME}\n\
         GenericName=Agentic development environment\n\
         Comment=An agentic environment that builds the workspace around your product\n\
         Exec={}\n\
         Icon={ICON_NAME}\n\
         Terminal=false\n\
         Categories=Development;IDE;\n\
         StartupWMClass={APP_ID}\n\
         StartupNotify=true\n",
        exec_quote(exec)
    )
}

/// Copy every hicolor icon from `icons` into `share/icons`.
pub fn install_icons(icons: &Path, share: &Path) -> Result<Vec<PathBuf>> {
    let mut written = Vec::new();
    for size in HICOLOR_SIZES {
        let rel = hicolor_path(size);
        let to = share.join("icons").join(&rel);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
        if to.exists() {
            std::fs::remove_file(&to).with_context(|| format!("replacing {}", to.display()))?;
        }
        copy_tree(&icons.join(&rel), &to)?;
        written.push(to);
    }
    Ok(written)
}

/// Assemble the AppDir in `appdir` from the built `binary` and the committed
/// `icons`.
pub fn assemble(appdir: &Path, binary: &Path, icons: &Path) -> Result<()> {
    fresh_dir(appdir)?;
    let bin_dir = appdir.join("usr").join("bin");
    let apps = appdir.join("usr").join("share").join("applications");
    for dir in [&bin_dir, &apps] {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    copy_tree(binary, &bin_dir.join(BIN))?;
    let entry = desktop_entry(BIN);
    for path in [appdir.join(desktop_file()), apps.join(desktop_file())] {
        std::fs::write(&path, &entry).with_context(|| format!("writing {}", path.display()))?;
    }
    install_icons(icons, &appdir.join("usr").join("share"))?;
    let icon = format!("{ICON_NAME}.png");
    copy_tree(&icons.join(hicolor_path(256)), &appdir.join(&icon))?;
    symlink(Path::new(&icon), &appdir.join(".DirIcon"))?;
    symlink(
        &Path::new("usr").join("bin").join(BIN),
        &appdir.join("AppRun"),
    )
}

/// The `appimagetool` arguments that make `out` from `appdir` with the
/// `runtime` file.
pub fn appimagetool_args(runtime: &str, appdir: &Path, out: &Path) -> Vec<String> {
    vec![
        "--no-appstream".to_owned(),
        "--runtime-file".to_owned(),
        runtime.to_owned(),
        appdir.display().to_string(),
        out.display().to_string(),
    ]
}

/// Assemble the AppDir and run `appimagetool` on it, extracting itself
/// rather than mounting, since CI runners have no FUSE.
pub fn package(
    runner: &dyn Runner,
    job: &Job,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<PathBuf> {
    let need =
        |name: &str| {
            env(name).filter(|value| !value.is_empty()).with_context(|| {
            format!(
                "set {name}: an AppImage needs appimagetool and the AppImage runtime by path \
                 ({TOOL_VAR} and {RUNTIME_VAR}); CI downloads both, pinned"
            )
        })
        };
    let tool = need(TOOL_VAR)?;
    let runtime = need(RUNTIME_VAR)?;
    let appdir = job.work.join(format!("{APP_NAME}.AppDir"));
    assemble(&appdir, &job.binary(BIN), &job.icons)?;
    let out = job.installer();
    let args = appimagetool_args(&runtime, &appdir, &out);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let env = [
        ("ARCH", job.target.arch),
        ("VERSION", job.version.as_str()),
        ("APPIMAGE_EXTRACT_AND_RUN", "1"),
    ];
    anyhow::ensure!(runner.run(&tool, &refs, &env)?, "appimagetool failed");
    Ok(out)
}
