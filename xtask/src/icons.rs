//! `cargo xtask icons`: regenerate the app icon from the logo mark.
//!
//! The mark is painted by `polywright_ui::icons::paint_logo`, and nothing
//! else draws it: the gallery (`tools/gallery --logo DIR`) renders it to PNG
//! at every size, and this command lays those out as the files packaging and
//! the window use, all committed under [`ICONS_DIR`] so CI never needs a GPU
//! to package:
//!
//! | File | For |
//! |---|---|
//! | `hicolor/<n>x<n>/apps/dev.polywright.app.png` | Linux: the AppImage, the desktop entry, the window |
//! | `PolyWright.ico` | Windows: the MSI, its shortcut and the window |
//! | `PolyWright.iconset/` | macOS: the input to `iconutil`, and the window's Dock icon |
//! | `PolyWright.icns` | macOS: the app bundle |
//!
//! The `.icns` comes from `iconutil`, so it is regenerated on macOS only;
//! elsewhere the command says so and leaves the committed one alone.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::gallery;
use crate::runner::{RealRunner, Runner};
use crate::workspace;

/// Where the generated icons live, relative to the workspace root.
pub const ICONS_DIR: &str = "packaging/icons";

/// The icon's name in the hicolor theme and the desktop entry: the app id.
pub const ICON_NAME: &str = "dev.polywright.app";

/// The hicolor sizes installed on Linux.
pub const HICOLOR_SIZES: [u32; 9] = [16, 22, 24, 32, 48, 64, 128, 256, 512];

/// The sizes in the Windows `.ico`.
pub const ICO_SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

/// The macOS `.iconset` entries: each file name and its pixel size.
pub const ICONSET: [(&str, u32); 10] = [
    ("icon_16x16.png", 16),
    ("icon_16x16@2x.png", 32),
    ("icon_32x32.png", 32),
    ("icon_32x32@2x.png", 64),
    ("icon_128x128.png", 128),
    ("icon_128x128@2x.png", 256),
    ("icon_256x256.png", 256),
    ("icon_256x256@2x.png", 512),
    ("icon_512x512.png", 512),
    ("icon_512x512@2x.png", 1024),
];

/// The `.ico` file name.
pub const ICO: &str = "PolyWright.ico";

/// The `.icns` file name.
pub const ICNS: &str = "PolyWright.icns";

/// The `.iconset` folder name.
pub const ICONSET_DIR: &str = "PolyWright.iconset";

/// The PNG signature every rendered file must start with.
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n'];

/// `cargo xtask icons` takes no arguments.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IconsMode;

impl IconsMode {
    /// Parse the arguments after `cargo xtask icons`.
    pub fn parse(args: &[String]) -> Result<Self> {
        if args.is_empty() {
            Ok(Self)
        } else {
            bail!(
                "`icons` takes no arguments, got `{}`; it always writes {ICONS_DIR}",
                args.join(" ")
            )
        }
    }
}

/// The hicolor path of the `size` icon, relative to an `icons/` folder.
pub fn hicolor_path(size: u32) -> PathBuf {
    PathBuf::from("hicolor")
        .join(format!("{size}x{size}"))
        .join("apps")
        .join(format!("{ICON_NAME}.png"))
}

/// The width and height a PNG's header declares.
pub fn png_size(png: &[u8]) -> Result<(u32, u32)> {
    let word = |at: usize| -> Option<u32> {
        let bytes: [u8; 4] = png.get(at..at + 4)?.try_into().ok()?;
        Some(u32::from_be_bytes(bytes))
    };
    match (png.get(..8), word(16), word(20)) {
        (Some(signature), Some(width), Some(height)) if signature == PNG_SIGNATURE => {
            Ok((width, height))
        }
        _ => bail!("not a PNG"),
    }
}

/// A Windows `.ico` holding `pngs` as they are (PNG-compressed entries, which
/// Windows has read since Vista), smallest first as given.
pub fn ico(pngs: &[Vec<u8>]) -> Result<Vec<u8>> {
    let count = u16::try_from(pngs.len()).context("too many images for one .ico")?;
    let header_len = 6 + 16 * pngs.len();
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    let mut offset = header_len;
    for png in pngs {
        let (width, height) = png_size(png)?;
        anyhow::ensure!(
            width == height && (1..=256).contains(&width),
            "an .ico entry must be square and at most 256 pixels, not {width}x{height}"
        );
        // 256 is written as 0: the field is one byte.
        let side = u8::try_from(width % 256).unwrap_or(0);
        out.extend_from_slice(&[side, side, 0, 0]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&u32::try_from(png.len())?.to_le_bytes());
        out.extend_from_slice(&u32::try_from(offset)?.to_le_bytes());
        offset += png.len();
    }
    for png in pngs {
        out.extend_from_slice(png);
    }
    Ok(out)
}

/// Lay the gallery's renders in `rendered` out under `icons`: the hicolor
/// tree, the `.ico` and the `.iconset`. Returns every file written.
pub fn lay_out(rendered: &Path, icons: &Path) -> Result<Vec<PathBuf>> {
    let read = |name: String| {
        let path = rendered.join(&name);
        std::fs::read(&path).with_context(|| format!("reading the render {}", path.display()))
    };
    let mut written = Vec::new();
    let mut write = |path: PathBuf, bytes: &[u8]| -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
        std::fs::write(&path, bytes).with_context(|| format!("writing {}", path.display()))?;
        written.push(path);
        Ok(())
    };
    for size in HICOLOR_SIZES {
        write(
            icons.join(hicolor_path(size)),
            &read(format!("full-{size}.png"))?,
        )?;
    }
    let ico_pngs = ICO_SIZES
        .iter()
        .map(|size| read(format!("full-{size}.png")))
        .collect::<Result<Vec<_>>>()?;
    write(icons.join(ICO), &ico(&ico_pngs)?)?;
    for (name, size) in ICONSET {
        write(
            icons.join(ICONSET_DIR).join(name),
            &read(format!("mac-{size}.png"))?,
        )?;
    }
    Ok(written)
}

/// The `iconutil` arguments that turn the `.iconset` under `icons` into the
/// `.icns`.
pub fn iconutil_args(icons: &Path) -> Vec<String> {
    vec![
        "-c".to_owned(),
        "icns".to_owned(),
        "-o".to_owned(),
        icons.join(ICNS).display().to_string(),
        icons.join(ICONSET_DIR).display().to_string(),
    ]
}

/// Regenerate the icons in the workspace.
pub fn run(_mode: IconsMode) -> Result<()> {
    let root = workspace::workspace_root();
    let rendered = root.join("target").join("icons");
    run_with(&RealRunner, &root, &rendered, std::env::consts::OS)
}

/// Render the mark into `rendered` through the gallery, then lay the icons
/// out under `root`'s [`ICONS_DIR`], making the `.icns` when `os` is macOS.
pub fn run_with(runner: &dyn Runner, root: &Path, rendered: &Path, os: &str) -> Result<()> {
    let mode = gallery::GalleryMode {
        out: None,
        flags: vec!["--logo".to_owned(), rendered.display().to_string()],
    };
    gallery::run_with(runner, root, &mode)?;
    let icons = root.join(ICONS_DIR);
    for path in lay_out(rendered, &icons)? {
        println!("  {}", path.display());
    }
    if os == "macos" {
        let args = iconutil_args(&icons);
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        anyhow::ensure!(runner.run("iconutil", &refs, &[])?, "iconutil failed");
        println!("  {}", icons.join(ICNS).display());
    } else {
        println!(
            "  {ICNS} is made by macOS's iconutil, so the committed one was kept; \
             run `cargo xtask icons` on a Mac to regenerate it"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::mock::MockRunner;

    /// The smallest PNG header that says `side`x`side`.
    fn png(side: u32) -> Vec<u8> {
        let mut bytes = PNG_SIGNATURE.to_vec();
        bytes.extend_from_slice(&[0, 0, 0, 13]);
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&side.to_be_bytes());
        bytes.extend_from_slice(&side.to_be_bytes());
        bytes.extend_from_slice(&[8, 6, 0, 0, 0]);
        bytes
    }

    /// Every render the gallery writes, as tiny fake PNGs, in a new folder.
    fn renders() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for side in [16, 22, 24, 32, 48, 64, 128, 256, 512, 1024] {
            for prefix in ["full", "mac"] {
                std::fs::write(dir.path().join(format!("{prefix}-{side}.png")), png(side)).unwrap();
            }
        }
        dir
    }

    #[test]
    fn icons_takes_no_arguments() {
        assert_eq!(IconsMode::parse(&[]).unwrap(), IconsMode);
        let err = IconsMode::parse(&["--out".to_owned()]).unwrap_err();
        assert!(err.to_string().contains("`--out`"), "{err}");
    }

    #[test]
    fn a_png_header_gives_its_size_and_anything_else_is_refused() {
        assert_eq!(png_size(&png(48)).unwrap(), (48, 48));
        assert!(png_size(b"GIF89a").is_err());
        let mut wrong = png(48);
        wrong[1] = b'X';
        assert!(png_size(&wrong).is_err());
    }

    #[test]
    fn an_ico_lists_each_png_then_holds_them_in_order() {
        let small = png(16);
        let large = png(256);
        let ico = ico(&[small.clone(), large.clone()]).unwrap();
        assert_eq!(&ico[..6], &[0, 0, 1, 0, 2, 0]);
        // The first entry: 16x16, 32 bits, its length, right after the
        // directory.
        assert_eq!(&ico[6..10], &[16, 16, 0, 0]);
        assert_eq!(&ico[10..14], &[1, 0, 32, 0]);
        assert_eq!(&ico[14..18], &(small.len() as u32).to_le_bytes());
        assert_eq!(&ico[18..22], &38u32.to_le_bytes());
        // 256 is written as 0.
        assert_eq!(&ico[22..24], &[0, 0]);
        assert_eq!(&ico[34..38], &(38 + small.len() as u32).to_le_bytes());
        assert_eq!(&ico[38..38 + small.len()], &small[..]);
        assert_eq!(&ico[38 + small.len()..], &large[..]);
    }

    #[test]
    fn an_ico_refuses_an_image_it_cannot_hold() {
        assert!(ico(&[png(512)]).is_err());
        let mut tall = png(32);
        tall[23] = 64;
        assert!(ico(&[tall]).is_err());
        assert!(ico(&[b"not a png".to_vec()]).is_err());
    }

    #[test]
    fn the_hicolor_path_names_the_app_id() {
        assert_eq!(
            hicolor_path(48),
            Path::new("hicolor/48x48/apps/dev.polywright.app.png")
        );
    }

    #[test]
    fn the_renders_are_laid_out_for_every_platform() {
        let rendered = renders();
        let out = tempfile::tempdir().unwrap();
        let written = lay_out(rendered.path(), out.path()).unwrap();
        assert_eq!(written.len(), HICOLOR_SIZES.len() + 1 + ICONSET.len());
        let read = |rel: &str| std::fs::read(out.path().join(rel)).unwrap();
        assert_eq!(
            png_size(&read("hicolor/512x512/apps/dev.polywright.app.png")).unwrap(),
            (512, 512)
        );
        assert_eq!(
            png_size(&read("PolyWright.iconset/icon_512x512@2x.png")).unwrap(),
            (1024, 1024)
        );
        assert_eq!(&read(ICO)[4..6], &[7, 0]);
    }

    #[test]
    fn a_missing_render_is_named() {
        let empty = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let err = lay_out(empty.path(), out.path()).unwrap_err();
        assert!(format!("{err:#}").contains("full-16.png"), "{err:#}");
    }

    #[test]
    fn regenerating_renders_through_the_gallery_then_runs_iconutil_on_macos() {
        let root = tempfile::tempdir().unwrap();
        let rendered = renders();
        let runner = MockRunner::new();
        run_with(&runner, root.path(), rendered.path(), "macos").unwrap();
        let calls = runner.calls.borrow();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].program, "cargo");
        assert!(calls[0].args.contains(&"--logo".to_owned()), "{calls:?}");
        assert_eq!(calls[1].program, "iconutil");
        assert_eq!(calls[1].args, iconutil_args(&root.path().join(ICONS_DIR)));
        assert!(root.path().join(ICONS_DIR).join(ICO).is_file());
    }

    #[test]
    fn elsewhere_the_icns_is_left_alone_and_failures_stop_the_command() {
        let root = tempfile::tempdir().unwrap();
        let rendered = renders();
        let runner = MockRunner::new();
        run_with(&runner, root.path(), rendered.path(), "linux").unwrap();
        assert_eq!(runner.calls.borrow().len(), 1);

        let failing = MockRunner::new().with_outcomes(vec![Ok(true), Ok(false)]);
        let err = run_with(&failing, root.path(), rendered.path(), "macos").unwrap_err();
        assert!(err.to_string().contains("iconutil"), "{err}");
        let no_gallery = MockRunner::new().with_outcomes(vec![Ok(false)]);
        assert!(run_with(&no_gallery, root.path(), rendered.path(), "macos").is_err());
    }
}
