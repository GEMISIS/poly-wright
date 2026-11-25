//! Every panel of a real PolyWright project, drawn as the app draws it and
//! written out for review: a PNG of each panel at each window size, one of
//! each tab it has that isn't open (a panel's other tabs, a sprite's other
//! states, a document's Write beside its Read), one scrolled to the
//! bottom, and a listing of what each shows (buttons, tabs, pictures,
//! fields and text, with where each is), read through accesskit.
//!
//! ```text
//! cargo xtask render PROJECT                     every panel, into target/render/
//! cargo xtask render PROJECT --out DIR           somewhere else
//! cargo xtask render PROJECT --sizes 1200x800    one size (or several, with commas)
//! cargo xtask render PROJECT --panel level-maps  one panel
//! cargo xtask render PROJECT --item level/cave   with that item picked, where a
//!                                                panel picks one of its kind
//!                                                (several, with commas)
//! cargo xtask render PROJECT --arranged          each panel kept as an arrangement
//!                                                as it compiles now, not as saved
//! ```
//!
//! Files are named `<panel>-<w>x<h>.png`, `<panel>-<w>x<h>-tab<n>.png`,
//! `<panel>-<w>x<h>-scrolled.png` and `<panel>-<w>x<h>.txt`. The panels are
//! laid out by `polywright-render`, in the workspace; this binary adds
//! egui_kittest's wgpu renderer for the pixels. The project is only read:
//! nothing is written into it.

use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use egui_kittest::Harness;
use polywright_render::{
    Bench, Project, listing, open_tab_titled, scroll_down, settle, unopened_tabs,
};

/// The window sizes every panel is drawn at, in points, unless `--sizes`
/// says otherwise: the audits' two.
const SIZES: [(u32, u32); 2] = [(1200, 800), (1400, 900)];

/// What the command line asked for.
struct Args {
    project: PathBuf,
    out: PathBuf,
    sizes: Vec<(u32, u32)>,
    panel: Option<String>,
    /// The items picked, each `<kind>/<id>`.
    items: Vec<String>,
    /// Whether panels kept as arrangements are compiled again.
    arranged: bool,
}

fn parse(args: &[String]) -> Result<Args> {
    let mut project = None;
    let mut parsed = Args {
        project: PathBuf::new(),
        out: PathBuf::from("target/render"),
        sizes: SIZES.to_vec(),
        panel: None,
        items: Vec::new(),
        arranged: false,
    };
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let mut value = || {
            rest.next()
                .with_context(|| format!("`{arg}` needs a value"))
        };
        match arg.as_str() {
            "--out" => parsed.out = PathBuf::from(value()?),
            "--panel" => parsed.panel = Some(value()?.clone()),
            "--sizes" => parsed.sizes = sizes(value()?)?,
            "--item" => parsed.items.extend(value()?.split(',').map(str::to_owned)),
            "--arranged" => parsed.arranged = true,
            flag if flag.starts_with("--") => bail!("unknown argument `{flag}`"),
            path => match project {
                None => project = Some(PathBuf::from(path)),
                Some(_) => bail!("one project at a time; `{path}` is a second"),
            },
        }
    }
    parsed.project = project.context("which project? `cargo xtask render <project>`")?;
    Ok(parsed)
}

/// `1200x800,1400x900` as sizes.
fn sizes(text: &str) -> Result<Vec<(u32, u32)>> {
    text.split(',')
        .map(|one| {
            let (w, h) = one
                .split_once('x')
                .with_context(|| format!("`{one}` is not a size like 1200x800"))?;
            Ok((w.parse()?, h.parse()?))
        })
        .collect()
}

fn main() -> Result<()> {
    let args = parse(&std::env::args().skip(1).collect::<Vec<_>>())?;
    let project = Project::open(&args.project)
        .map_err(anyhow::Error::msg)?
        .arranged(args.arranged);
    std::fs::create_dir_all(&args.out)
        .with_context(|| format!("can't make {}", args.out.display()))?;
    let panels: Vec<String> = project
        .panels()
        .map_err(anyhow::Error::msg)?
        .into_iter()
        .filter(|panel| args.panel.as_ref().is_none_or(|only| only == panel))
        .collect();
    if panels.is_empty() {
        bail!("no panel to draw in {}", args.project.display());
    }
    let mut failed: Vec<(String, String)> = Vec::new();
    for panel in &panels {
        // A panel that panics (egui_kittest does, on a widget with no name)
        // is named with why; the panels after it are still drawn.
        let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            draw(&project, panel, &args)
        }));
        let why = match drawn {
            Ok(Ok(())) => continue,
            Ok(Err(error)) => format!("{error:#}"),
            Err(payload) => payload
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| {
                    payload
                        .downcast_ref::<&str>()
                        .map(|text| (*text).to_owned())
                })
                .unwrap_or_else(|| "it panicked".to_owned()),
        };
        println!("!! {panel} failed: {why}");
        failed.push((panel.clone(), why));
    }
    println!(
        "{} of {} panels drawn into {}",
        panels.len() - failed.len(),
        panels.len(),
        args.out.display()
    );
    if !failed.is_empty() {
        let listed: Vec<String> = failed
            .iter()
            .map(|(panel, why)| format!("  {panel}: {why}"))
            .collect();
        bail!("{} panels failed:\n{}", failed.len(), listed.join("\n"));
    }
    Ok(())
}

/// Draw one panel at every size into the output folder.
fn draw(project: &Project, panel: &str, args: &Args) -> Result<()> {
    for (w, h) in &args.sizes {
        let size = egui::vec2(*w as f32, *h as f32);
        let name = format!("{panel}-{w}x{h}");
        println!("== {name}");
        let mut harness = project
            .harness(panel, size, Harness::builder().wgpu())
            .map_err(anyhow::Error::msg)?;
        let mut picked = false;
        for item in &args.items {
            picked |= harness.state_mut().pick(item);
        }
        if picked {
            settle(&mut harness);
        }
        let mut text = listing(&harness).join("\n");
        shot(&mut harness, &args.out.join(format!("{name}.png")))?;
        // Each tab that isn't open, opened in turn where it then is: a
        // tab opened may move the ones after it.
        let others = unopened_tabs(&harness);
        for (at, label) in others.iter().enumerate() {
            if !open_tab_titled(&mut harness, label) {
                continue;
            }
            text.push_str(&format!("\n-- tab {label}\n"));
            text.push_str(&listing(&harness).join("\n"));
            shot(
                &mut harness,
                &args.out.join(format!("{name}-tab{}.png", at + 1)),
            )?;
        }
        scroll_down(&mut harness, size);
        shot(&mut harness, &args.out.join(format!("{name}-scrolled.png")))?;
        let listed = args.out.join(format!("{name}.txt"));
        std::fs::write(&listed, &text)
            .with_context(|| format!("can't write {}", listed.display()))?;
        println!(
            "  {} lines listed, {} tabs",
            text.lines().count(),
            others.len() + 1
        );
    }
    Ok(())
}

/// Render what the harness shows now to `path`.
fn shot(harness: &mut Harness<'static, Bench>, path: &std::path::Path) -> Result<()> {
    let image = harness
        .render()
        .map_err(|error| anyhow::anyhow!("rendering failed: {error}"))?;
    image
        .save(path)
        .with_context(|| format!("can't write {}", path.display()))?;
    println!("  {}", path.display());
    Ok(())
}
