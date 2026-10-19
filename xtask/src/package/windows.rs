//! The Windows installer: a per-user `.msi`, made with WiX 3, which GitHub's
//! Windows runners ship (its folder is in the `WIX` variable).
//!
//! It installs without asking for administrator rights:
//!
//! - `%LOCALAPPDATA%\Programs\PolyWright\` holds `polywright.exe` (the app
//!   and the CLI), `polywright-app.exe` (the launcher) and the icon;
//! - the Start Menu gets "PolyWright", which runs the launcher, and
//!   "Uninstall PolyWright";
//! - the folder goes on the user's PATH, so `polywright` works in a new
//!   terminal;
//! - Settings > Apps lists it, with its icon, to uninstall.
//!
//! `polywright.exe` is a console program, so the CLI prints where it was
//! started. Started from the Start Menu it would open a console window too,
//! which is why the shortcut runs `polywright-app.exe`, a GUI program that
//! starts `polywright.exe` with no console at all.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use super::{APP_NAME, BIN, Job, LAUNCHER_BIN};
use crate::icons::ICO;
use crate::runner::Runner;

/// The MSI's upgrade code: the same for every version, so installing a new
/// one replaces the old. Never change it.
pub const UPGRADE_CODE: &str = "0AA9EF54-2615-4861-BDAE-62E3450F038D";

/// The component holding the files and the PATH entry.
const FILES_GUID: &str = "2A50D65B-71E7-4E78-AB50-6D0043376C88";

/// The component holding the Start Menu shortcuts.
const SHORTCUTS_GUID: &str = "21AE5056-552F-4195-848D-242458593841";

/// The registry key the components' key paths live under, per user.
const REGISTRY_KEY: &str = r"Software\PolyWright";

/// `text` safe inside an XML attribute.
pub fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The WiX source for `version`, installing the binaries in `bin_dir` and
/// the icon at `icon`.
pub fn wxs(version: &str, bin_dir: &Path, icon: &Path) -> String {
    let source = |name: &str| xml_escape(&bin_dir.join(name).display().to_string());
    let icon = xml_escape(&icon.display().to_string());
    let app = source(&format!("{BIN}.exe"));
    let launcher = source(&format!("{LAUNCHER_BIN}.exe"));
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
  <Product Id="*" Name="{APP_NAME}" Language="1033" Version="{version}" Manufacturer="{APP_NAME}" UpgradeCode="{UPGRADE_CODE}">
    <Package InstallerVersion="500" Compressed="yes" InstallScope="perUser" InstallPrivileges="limited" Description="{APP_NAME} {version}" />
    <MajorUpgrade AllowSameVersionUpgrades="yes" DowngradeErrorMessage="A newer version of {APP_NAME} is already installed." />
    <MediaTemplate EmbedCab="yes" />
    <Icon Id="{ICO}" SourceFile="{icon}" />
    <Property Id="ARPPRODUCTICON" Value="{ICO}" />
    <Directory Id="TARGETDIR" Name="SourceDir">
      <Directory Id="LocalAppDataFolder">
        <Directory Id="UserPrograms" Name="Programs">
          <Directory Id="INSTALLFOLDER" Name="{APP_NAME}" />
        </Directory>
      </Directory>
      <Directory Id="ProgramMenuFolder" />
    </Directory>
    <DirectoryRef Id="INSTALLFOLDER">
      <Component Id="Files" Guid="{FILES_GUID}">
        <File Id="App" Name="{BIN}.exe" Source="{app}" />
        <File Id="Launcher" Name="{LAUNCHER_BIN}.exe" Source="{launcher}" />
        <File Id="IconFile" Name="{ICO}" Source="{icon}" />
        <Environment Id="UserPath" Name="PATH" Value="[INSTALLFOLDER]" Action="set" Part="last" System="no" Permanent="no" />
        <RemoveFolder Id="RemoveInstallFolder" Directory="INSTALLFOLDER" On="uninstall" />
        <RemoveFolder Id="RemoveUserPrograms" Directory="UserPrograms" On="uninstall" />
        <RegistryValue Root="HKCU" Key="{REGISTRY_KEY}" Name="Files" Type="integer" Value="1" KeyPath="yes" />
      </Component>
    </DirectoryRef>
    <DirectoryRef Id="ProgramMenuFolder">
      <Component Id="Shortcuts" Guid="{SHORTCUTS_GUID}">
        <Shortcut Id="AppShortcut" Name="{APP_NAME}" Description="Open {APP_NAME}" Target="[INSTALLFOLDER]{LAUNCHER_BIN}.exe" WorkingDirectory="INSTALLFOLDER" Icon="{ICO}" />
        <Shortcut Id="UninstallShortcut" Name="Uninstall {APP_NAME}" Description="Remove {APP_NAME}" Target="[SystemFolder]msiexec.exe" Arguments="/x [ProductCode]" />
        <RegistryValue Root="HKCU" Key="{REGISTRY_KEY}" Name="Shortcuts" Type="integer" Value="1" KeyPath="yes" />
      </Component>
    </DirectoryRef>
    <Feature Id="Main" Title="{APP_NAME}" Level="1">
      <ComponentRef Id="Files" />
      <ComponentRef Id="Shortcuts" />
    </Feature>
  </Product>
</Wix>
"#
    )
}

/// WiX's `candle` and `light`: in the `bin` folder of `WIX` when it is set,
/// as on GitHub's runners, otherwise on the PATH.
pub fn wix_tools(wix: Option<&str>) -> (String, String) {
    match wix {
        Some(dir) if !dir.is_empty() => {
            let bin = Path::new(dir).join("bin");
            let tool = |name: &str| bin.join(name).display().to_string();
            (tool("candle.exe"), tool("light.exe"))
        }
        _ => ("candle".to_owned(), "light".to_owned()),
    }
}

/// The `candle` arguments that compile `wxs` to `obj`.
pub fn candle_args(wxs: &Path, obj: &Path) -> Vec<String> {
    vec![
        "-nologo".to_owned(),
        "-arch".to_owned(),
        "x64".to_owned(),
        "-out".to_owned(),
        obj.display().to_string(),
        wxs.display().to_string(),
    ]
}

/// The `light` arguments that link `obj` into `msi`. ICE91 only warns that
/// per-user files cannot move to a per-machine install, which this never
/// does.
pub fn light_args(obj: &Path, msi: &Path) -> Vec<String> {
    vec![
        "-nologo".to_owned(),
        "-spdb".to_owned(),
        "-sice:ICE91".to_owned(),
        "-out".to_owned(),
        msi.display().to_string(),
        obj.display().to_string(),
    ]
}

/// Write the WiX source for `job` and run WiX on it.
pub fn package(
    runner: &dyn Runner,
    job: &Job,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<PathBuf> {
    let source = job.work.join("polywright.wxs");
    let obj = job.work.join("polywright.wixobj");
    let text = wxs(&job.version, &job.bin_dir, &job.icons.join(ICO));
    std::fs::write(&source, text).with_context(|| format!("writing {}", source.display()))?;
    let (candle, light) = wix_tools(env("WIX").as_deref());
    let msi = job.installer();
    for (tool, args) in [
        (candle, candle_args(&source, &obj)),
        (light, light_args(&obj, &msi)),
    ] {
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        anyhow::ensure!(
            runner.run(&tool, &refs, &[])?,
            "`{tool}` failed; is WiX 3 installed?"
        );
    }
    Ok(msi)
}
