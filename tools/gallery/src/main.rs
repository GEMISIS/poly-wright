//! PolyWright's screenshot gallery: renders named scenes of the real shell to
//! PNG, at two window sizes and in both themes, for visual review.
//!
//! ```text
//! cargo xtask gallery                       every scene, into target/gallery/
//! cargo xtask gallery --scene drawer-chat   one scene (or every scene whose
//!                                           name starts with the argument)
//! cargo xtask gallery --out DIR             somewhere else
//! cargo xtask gallery --size 1280x800       one size only
//! cargo xtask gallery --theme dark          one theme only
//! cargo xtask gallery --scale 2             Retina-sharp images
//! cargo xtask icons                         the app icon, through --logo DIR
//! ```
//!
//! Each scene drives the public `PolyWrightApp` API through egui_kittest with
//! its wgpu renderer, against scripted fake worker links: the gallery holds
//! each [`polywright_core::WorkerEndpoint`] and emits the events a real
//! service would. Files are named `<scene>-<w>x<h>-<theme>.png`. A scene
//! whose panel shows less than it holds (measured, by
//! [`panel_egui::cutoff::cut_off`]) fails, naming what is cut.

mod art;
mod fixtures;
mod logo;
mod model;
mod scenes;
mod stage;
mod studio;

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use eframe::egui::Theme;

use scenes::{Kind, Scene};
use stage::{MemoryStorage, Stage};

/// The window sizes every scene is rendered at, in points.
const SIZES: [(u32, u32); 2] = [(1280, 800), (960, 620)];

/// What the command line asked for.
struct Args {
    scene: Option<String>,
    out: PathBuf,
    sizes: Vec<(u32, u32)>,
    themes: Vec<Theme>,
    scale: f32,
}

fn parse(args: &[String]) -> Result<Args> {
    let mut parsed = Args {
        scene: None,
        out: PathBuf::from("target/gallery"),
        sizes: SIZES.to_vec(),
        themes: vec![Theme::Dark, Theme::Light],
        scale: 1.0,
    };
    let mut rest = args.iter();
    while let Some(flag) = rest.next() {
        let mut value = || {
            rest.next()
                .with_context(|| format!("`{flag}` needs a value"))
                .cloned()
        };
        match flag.as_str() {
            "--scene" => parsed.scene = Some(value()?),
            "--out" => parsed.out = PathBuf::from(value()?),
            "--scale" => parsed.scale = value()?.parse().context("`--scale` takes a number")?,
            "--size" => {
                let size = value()?;
                let (w, h) = size
                    .split_once('x')
                    .with_context(|| format!("`--size {size}`: expected WxH"))?;
                parsed.sizes = vec![(w.parse()?, h.parse()?)];
            }
            "--theme" => {
                parsed.themes = match value()?.as_str() {
                    "dark" => vec![Theme::Dark],
                    "light" => vec![Theme::Light],
                    other => bail!("unknown theme `{other}` (dark or light)"),
                }
            }
            "--logo" => {
                let dir = PathBuf::from(value()?);
                let written = logo::render_all(&dir)?;
                println!("wrote {written} icon images to {}", dir.display());
                std::process::exit(0);
            }
            "--list" => {
                for scene in scenes::all() {
                    println!("{}", scene.name);
                }
                std::process::exit(0);
            }
            other => bail!("unknown argument `{other}`"),
        }
    }
    Ok(parsed)
}

fn theme_name(theme: Theme) -> &'static str {
    match theme {
        Theme::Dark => "dark",
        Theme::Light => "light",
    }
}

/// Render `scene` at each size and theme `args` asks for: how many pictures
/// were written, and what each measured as cut off, by picture.
fn render(scene: &Scene, args: &Args) -> Result<(usize, Vec<String>)> {
    let mut written = 0;
    let mut cuts = Vec::new();
    for &(w, h) in &args.sizes {
        for &theme in &args.themes {
            let size = (w as f32, h as f32);
            let (image, cut) = match &scene.kind {
                Kind::App { launch, prefs, run } => {
                    let mut storage = MemoryStorage::default();
                    if let Some(prefs) = prefs {
                        eframe::Storage::set_string(
                            &mut storage,
                            "polywright.prefs",
                            prefs.to_string(),
                        );
                    }
                    let mut stage = Stage::new(*launch, storage, size, theme, args.scale);
                    run(&mut stage);
                    (stage.render()?, stage::cut_off(&stage.harness.ctx))
                }
                Kind::Ui(ui) => stage::render_ui(*ui, size, theme, args.scale)?,
                Kind::Script(run) => {
                    let storage = MemoryStorage::default();
                    let mut stage =
                        Stage::new(scenes::Launch::Project, storage, size, theme, args.scale);
                    run(&mut stage);
                    (stage.render()?, stage::cut_off(&stage.harness.ctx))
                }
            };
            let path = args
                .out
                .join(format!("{}-{w}x{h}-{}.png", scene.name, theme_name(theme)));
            image
                .save(&path)
                .with_context(|| format!("writing {}", path.display()))?;
            println!("  {}", path.display());
            // A panel that shows less than it holds fails the scene, by
            // what is cut; its picture is kept to look at. A scene showing
            // a cut on purpose lists its chart's own cut, and fails on any
            // other.
            let (meant, failed): (Vec<_>, Vec<_>) = cut.iter().partition(|cut| {
                scene.shows_cut && cut.part.as_deref() == Some(panel_egui::views::flow::CHART)
            });
            for cut in meant {
                println!("    cuts off, as meant: {}: {}", cut.panel, cut.words());
            }
            if !failed.is_empty() {
                let said: Vec<String> = failed
                    .iter()
                    .map(|cut| format!("{}: {}", cut.panel, cut.words()))
                    .collect();
                cuts.push(format!(
                    "{} cuts off:\n  {}",
                    path.display(),
                    said.join("\n  ")
                ));
            }
            written += 1;
        }
    }
    Ok((written, cuts))
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args = parse(&args)?;
    std::fs::create_dir_all(&args.out)
        .with_context(|| format!("creating {}", args.out.display()))?;
    let chosen: Vec<Scene> = scenes::all()
        .into_iter()
        .filter(|scene| {
            args.scene
                .as_deref()
                .is_none_or(|wanted| scene.name.starts_with(wanted))
        })
        .collect();
    if chosen.is_empty() {
        bail!("no scene matches; run with --list to see them");
    }
    let mut written = 0;
    let mut cuts = Vec::new();
    for scene in &chosen {
        println!("{}", scene.name);
        let (made, cut) = render(scene, &args)?;
        written += made;
        cuts.extend(cut);
    }
    println!("wrote {written} images to {}", args.out.display());
    if !cuts.is_empty() {
        bail!(
            "{} pictures cut something off:\n{}",
            cuts.len(),
            cuts.join("\n")
        );
    }
    Ok(())
}
