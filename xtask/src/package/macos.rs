//! The macOS installer: `PolyWright.app` in a `.dmg` beside a link to
//! `/Applications`.
//!
//! ```text
//! PolyWright.app/Contents/
//!   Info.plist                 bundle id dev.polywright.app, the workspace version
//!   PkgInfo                    APPL????
//!   MacOS/polywright           the one binary: the app and the CLI
//!   Resources/PolyWright.icns  the Building blocks mark
//! ```
//!
//! The bundle is signed ad hoc (`codesign --sign -`), which is not an
//! identity: it only seals the bundle, so a downloaded copy is "from an
//! unidentified developer" (right-click > Open) rather than "damaged".

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use super::{APP_ID, APP_NAME, BIN, Job, copy_tree, fresh_dir, symlink};
use crate::icons::ICNS;
use crate::runner::Runner;

/// The bundle's folder name.
pub const BUNDLE: &str = "PolyWright.app";

/// The oldest macOS the app runs on: Big Sur, the first with Apple Silicon.
pub const MIN_MACOS: &str = "11.0";

/// The App Store category the bundle declares.
pub const CATEGORY: &str = "public.app-category.developer-tools";

/// The bundle's `Info.plist` for `version`.
pub fn info_plist(version: &str) -> String {
    let entries = [
        (
            "CFBundleDevelopmentRegion",
            "<string>en</string>".to_owned(),
        ),
        (
            "CFBundleDisplayName",
            format!("<string>{APP_NAME}</string>"),
        ),
        ("CFBundleExecutable", format!("<string>{BIN}</string>")),
        ("CFBundleIconFile", format!("<string>{ICNS}</string>")),
        ("CFBundleIdentifier", format!("<string>{APP_ID}</string>")),
        (
            "CFBundleInfoDictionaryVersion",
            "<string>6.0</string>".to_owned(),
        ),
        ("CFBundleName", format!("<string>{APP_NAME}</string>")),
        ("CFBundlePackageType", "<string>APPL</string>".to_owned()),
        (
            "CFBundleShortVersionString",
            format!("<string>{version}</string>"),
        ),
        ("CFBundleVersion", format!("<string>{version}</string>")),
        (
            "LSApplicationCategoryType",
            format!("<string>{CATEGORY}</string>"),
        ),
        (
            "LSMinimumSystemVersion",
            format!("<string>{MIN_MACOS}</string>"),
        ),
        ("NSHighResolutionCapable", "<true/>".to_owned()),
        ("NSSupportsAutomaticGraphicsSwitching", "<true/>".to_owned()),
    ];
    let mut plist = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n<dict>\n",
    );
    for (key, value) in entries {
        plist.push_str(&format!("\t<key>{key}</key>\n\t{value}\n"));
    }
    plist.push_str("</dict>\n</plist>\n");
    plist
}

/// Assemble `PolyWright.app` in `dir` from the built `binary` and the
/// `icns`, for `version`, and return its path. An old bundle there is
/// replaced.
pub fn assemble(dir: &Path, binary: &Path, icns: &Path, version: &str) -> Result<PathBuf> {
    let app = dir.join(BUNDLE);
    if app.exists() {
        std::fs::remove_dir_all(&app).with_context(|| format!("removing {}", app.display()))?;
    }
    let contents = app.join("Contents");
    for sub in ["MacOS", "Resources"] {
        let path = contents.join(sub);
        std::fs::create_dir_all(&path).with_context(|| format!("creating {}", path.display()))?;
    }
    let write = |path: PathBuf, text: &str| {
        std::fs::write(&path, text).with_context(|| format!("writing {}", path.display()))
    };
    write(contents.join("Info.plist"), &info_plist(version))?;
    write(contents.join("PkgInfo"), "APPL????")?;
    copy_tree(binary, &contents.join("MacOS").join(BIN))?;
    copy_tree(icns, &contents.join("Resources").join(ICNS))?;
    Ok(app)
}

/// The `codesign` arguments that seal `app` with an ad hoc signature.
pub fn codesign_args(app: &Path) -> Vec<String> {
    vec![
        "--force".to_owned(),
        "--sign".to_owned(),
        "-".to_owned(),
        app.display().to_string(),
    ]
}

/// Assemble the bundle in `dir` and sign it: what both the `.dmg` and
/// `cargo xtask install` ship.
pub fn bundle(runner: &dyn Runner, job: &Job, dir: &Path) -> Result<PathBuf> {
    let app = assemble(dir, &job.binary(BIN), &job.icons.join(ICNS), &job.version)?;
    let args = codesign_args(&app);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    anyhow::ensure!(runner.run("codesign", &refs, &[])?, "codesign failed");
    Ok(app)
}

/// The `hdiutil` arguments that make `dmg` from the `staging` folder.
pub fn hdiutil_args(staging: &Path, dmg: &Path) -> Vec<String> {
    [
        "create",
        "-volname",
        APP_NAME,
        "-srcfolder",
        &staging.display().to_string(),
        "-fs",
        "HFS+",
        "-format",
        "UDZO",
        "-ov",
        &dmg.display().to_string(),
    ]
    .iter()
    .map(|arg| (*arg).to_owned())
    .collect()
}

/// Make the `.dmg`: the signed bundle and an `Applications` link, so the
/// window Finder opens says what to do.
pub fn package(runner: &dyn Runner, job: &Job) -> Result<PathBuf> {
    let staging = job.work.join("dmg");
    fresh_dir(&staging)?;
    bundle(runner, job, &staging)?;
    symlink(Path::new("/Applications"), &staging.join("Applications"))?;
    let dmg = job.installer();
    let args = hdiutil_args(&staging, &dmg);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    anyhow::ensure!(runner.run("hdiutil", &refs, &[])?, "hdiutil failed");
    Ok(dmg)
}
