//! PolyWright's repository automation, run as `cargo xtask <command>` from the
//! workspace root.
//!
//! | Command | What it does |
//! |---|---|
//! | `coverage [--package <pkg>]` | Gate each package at 100% lines, functions and regions ([`coverage`]) |
//! | `structure [--list]` | The line cap, the lint inheritance and the UI dependency ban ([`structure`]) |
//! | `version <X.Y.Z>` / `version --check` | Move the workspace version, or check what must agree with it ([`version`]) |
//! | `debug [--batch] [--deps-debuginfo] [-- <args>]` | Build `polywright` and run it under `rust-lldb` ([`debug`]) |
//! | `hooks [--check]` | Install, or check, the pre-commit hook where git runs it ([`hooks`]) |
//! | `demo [--dir PATH]` | Copy `samples/todo-web` into a fresh git repository to try PolyWright on ([`demo`]) |
//! | `gallery [--scene NAME] [--out DIR]` | Render the screenshot gallery of the real shell ([`gallery`]) |
//! | `render PROJECT [--sizes WxH,..] [--out DIR]` | Draw every panel of a real project, with a listing of what each shows ([`render`]) |
//! | `bakeoff [--roles r,..] [--dry-run] ..` | Run the live model bake-off on OpenRouter and propose each role's model order ([`bakeoff`]) |
//! | `agents [--out FILE]` | Write every built-in agent's graph, drawn, as Markdown ([`agents`]) |
//! | `icons` | Regenerate the app icon from the logo mark ([`icons`]) |
//! | `package [--target T] [--out DIR] [--no-build]` | Build this platform's installer ([`package`]) |
//! | `install [--dest DIR]` | Build and install where the installer would ([`install`]) |
//! | `linux-test [--no-coverage]` | Test and gate the app view crates on Linux, in Docker in a Lima VM ([`linux_test`]) |
//!
//! Every command parses its own arguments (`<Mode>::parse`), and
//! [`dispatch_with`] takes the handlers as parameters, so routing is testable
//! without running any of them. Commands that spawn processes do it through
//! [`runner::Runner`], and the logic they wrap is pure functions over text
//! that has already been read.

pub mod agents;
pub mod bakeoff;
pub mod coverage;
pub mod debug;
pub mod demo;
pub mod gallery;
pub mod hooks;
pub mod icons;
pub mod install;
pub mod linux_test;
pub mod package;
pub mod render;
pub mod runner;
pub mod structure;
pub mod version;
pub mod workspace;

use anyhow::Result;

use agents::AgentsMode;
use bakeoff::BakeoffMode;
use coverage::CoverageMode;
use debug::DebugMode;
use demo::DemoMode;
use gallery::GalleryMode;
use hooks::HooksMode;
use icons::IconsMode;
use install::InstallMode;
use linux_test::LinuxTestMode;
use package::PackageMode;
use render::RenderMode;
use structure::StructureMode;
use version::VersionMode;

/// The usage text `cargo xtask help` prints.
pub const HELP: &str = "\
Usage: cargo xtask <command>

Commands:
  coverage                  Gate every gated package at 100% (lines, functions, regions)
  coverage --package <pkg>  Gate one package (CI's per-package fan-out)
  structure                 Check the line cap, the workspace lints and the UI dependency ban
  structure --list          Print every file's production-line count, longest first
  version <X.Y.Z>           Move the workspace version and date the changelog
  version --check           Check the version, manifests and workflow lists agree
  debug [--batch] [--deps-debuginfo] [-- <polywright args>]
                            Build polywright and run it under rust-lldb; --batch prints
                            every backtrace on a panic or crash, keeps stdout for the
                            program's own output, and exits with the program's status
  hooks                     Install the pre-commit hook where git runs it (worktrees too)
  hooks --check             Check the installed pre-commit hook is current
  demo [--dir PATH]         Copy samples/todo-web into a fresh git repository (default: a
                            new folder under the OS temp dir) and print how to open it
  gallery [--scene NAME] [--out DIR] [--theme dark|light] [--size WxH] [--scale N] [--list]
                            Render the screenshot gallery (tools/gallery) to PNGs, by
                            default every scene into target/gallery/
  render PROJECT [--sizes WxH,..] [--out DIR] [--panel NAME]
                            Draw every panel of the project at PROJECT (tools/render) to
                            PNGs, each tab and scrolled, with a listing of what each
                            shows; by default at 1200x800 and 1400x900 into target/render/
  bakeoff [--roles r,..] [--models m,..] [--runs N] [--max-spend USD] [--out DIR]
          [--dry-run] [--no-cache] [--judge MODEL] [--refresh-ids] [--jobs N] [--timeout S]
          [--check-timeout S] [--keep N] [--max-failure-rate R]
          [--from-report FILE]
                            Run the live model bake-off (tools/bakeoff) on OpenRouter with
                            OPENROUTER_API_KEY: score every candidate per role, then write
                            report.md, report.json and roles.proposed.toml into
                            target/bakeoff/<date>/; --dry-run estimates the cost offline; --from-report
                            re-scores a past report.json with no network calls
  agents [--out FILE]       Write every built-in agent's graph (a Mermaid flowchart and a
                            stage table with each stage's models in priority order) as
                            Markdown, by default to target/agent-graphs.md
  icons                     Regenerate the app icon (packaging/icons) from the logo mark,
                            through the gallery; the .icns only on macOS
  package [--target T] [--out DIR] [--no-build]
                            Build this platform's installer into target/package/: a .dmg
                            on macOS, an .msi on Windows, an AppImage on Linux (with
                            APPIMAGETOOL and APPIMAGE_RUNTIME set)
  install [--dest DIR]      Build a release and install it where the installer would,
                            replacing any copy there; --dest installs under DIR instead
  linux-test [--no-coverage]
                            Test pipeui-surface and pipeui-sys on Linux in Docker in a
                            Lima VM with /dev/udmabuf (tools/linux-test: Mesa lavapipe,
                            no GPU; `brew install lima`), then gate each at 100% there
  help                      Show this message
";

/// Route the arguments (after the binary name) to the real handlers.
pub fn dispatch(args: &[String]) -> Result<()> {
    route_linux(args, linux_test::run, |args| {
        route_render(args, render::run, |args| {
            route_bakeoff(args, bakeoff::run, |args| {
                route_agents(args, agents::run, |args| {
                    route(args, gallery::run, |args| {
                        route_release(args, icons::run, package::run, install::run, |args| {
                            dispatch_with(
                                args,
                                coverage::run,
                                structure::run,
                                version::run,
                                debug::run,
                                hooks::run,
                                demo::run,
                            )
                        })
                    })
                })
            })
        })
    })
}

/// Send `agents` to its handler with its parsed mode, and every other
/// command to `rest`.
pub fn route_agents(
    args: &[String],
    run_agents: impl FnOnce(AgentsMode) -> Result<()>,
    rest: impl FnOnce(&[String]) -> Result<()>,
) -> Result<()> {
    match args.split_first() {
        Some((command, more)) if command == "agents" => run_agents(AgentsMode::parse(more)?),
        _ => rest(args),
    }
}

/// Send `render` to its handler with its parsed mode, and every other
/// command to `rest`.
pub fn route_render(
    args: &[String],
    run_render: impl FnOnce(RenderMode) -> Result<()>,
    rest: impl FnOnce(&[String]) -> Result<()>,
) -> Result<()> {
    match args.split_first() {
        Some((command, more)) if command == "render" => run_render(RenderMode::parse(more)?),
        _ => rest(args),
    }
}

/// Send `bakeoff` to its handler with its parsed mode, and every other
/// command to `rest`.
pub fn route_bakeoff(
    args: &[String],
    run_bakeoff: impl FnOnce(BakeoffMode) -> Result<()>,
    rest: impl FnOnce(&[String]) -> Result<()>,
) -> Result<()> {
    match args.split_first() {
        Some((command, more)) if command == "bakeoff" => run_bakeoff(BakeoffMode::parse(more)?),
        _ => rest(args),
    }
}

/// Send `linux-test` to its handler with its parsed mode, and every other
/// command to `rest`.
pub fn route_linux(
    args: &[String],
    run_linux_test: impl FnOnce(LinuxTestMode) -> Result<()>,
    rest: impl FnOnce(&[String]) -> Result<()>,
) -> Result<()> {
    match args.split_first() {
        Some((command, more)) if command == "linux-test" => {
            run_linux_test(LinuxTestMode::parse(more)?)
        }
        _ => rest(args),
    }
}

/// Send `icons`, `package` and `install`, the commands that make what a
/// release ships, to their handlers with their parsed modes, and every other
/// command to `rest`.
pub fn route_release(
    args: &[String],
    run_icons: impl FnOnce(IconsMode) -> Result<()>,
    run_package: impl FnOnce(PackageMode) -> Result<()>,
    run_install: impl FnOnce(InstallMode) -> Result<()>,
    rest: impl FnOnce(&[String]) -> Result<()>,
) -> Result<()> {
    match args.split_first() {
        Some((command, more)) if command == "icons" => run_icons(IconsMode::parse(more)?),
        Some((command, more)) if command == "package" => run_package(PackageMode::parse(more)?),
        Some((command, more)) if command == "install" => run_install(InstallMode::parse(more)?),
        _ => rest(args),
    }
}

/// Send `gallery` to `run_gallery` with its parsed mode, and every other
/// command to `rest`.
///
/// These are routed apart from [`dispatch_with`] so that function keeps one
/// handler per core command within clippy's argument limit.
pub fn route(
    args: &[String],
    run_gallery: impl FnOnce(GalleryMode) -> Result<()>,
    rest: impl FnOnce(&[String]) -> Result<()>,
) -> Result<()> {
    match args.split_first() {
        Some((command, gallery_args)) if command == "gallery" => {
            run_gallery(GalleryMode::parse(gallery_args)?)
        }
        _ => rest(args),
    }
}

/// Route the arguments to the given handlers.
///
/// Each handler receives its command's parsed mode. Tests pass recording
/// stubs, which makes every arm reachable without spawning anything.
pub fn dispatch_with(
    args: &[String],
    run_coverage: impl FnOnce(CoverageMode) -> Result<()>,
    run_structure: impl FnOnce(StructureMode) -> Result<()>,
    run_version: impl FnOnce(VersionMode) -> Result<()>,
    run_debug: impl FnOnce(DebugMode) -> Result<()>,
    run_hooks: impl FnOnce(HooksMode) -> Result<()>,
    run_demo: impl FnOnce(DemoMode) -> Result<()>,
) -> Result<()> {
    let Some((command, rest)) = args.split_first() else {
        print!("{HELP}");
        return Ok(());
    };
    match command.as_str() {
        "coverage" => run_coverage(CoverageMode::parse(rest)?),
        "structure" => run_structure(StructureMode::parse(rest)?),
        "version" => run_version(VersionMode::parse(rest)?),
        "debug" => run_debug(DebugMode::parse(rest)?),
        "hooks" => run_hooks(HooksMode::parse(rest)?),
        "demo" => run_demo(DemoMode::parse(rest)?),
        "help" | "--help" | "-h" => {
            print!("{HELP}");
            Ok(())
        }
        other => anyhow::bail!("unknown command `{other}`; run `cargo xtask help` for usage"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Named stubs rather than closures: each one's body is covered once
    // across the suite instead of once per dispatched arm.
    fn cov_ok(_: CoverageMode) -> Result<()> {
        Ok(())
    }
    fn struct_ok(_: StructureMode) -> Result<()> {
        Ok(())
    }
    fn ver_ok(_: VersionMode) -> Result<()> {
        Ok(())
    }
    fn debug_ok(_: DebugMode) -> Result<()> {
        Ok(())
    }
    fn hooks_ok(_: HooksMode) -> Result<()> {
        Ok(())
    }
    fn demo_ok(_: DemoMode) -> Result<()> {
        Ok(())
    }

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn the_stubs_succeed() {
        assert!(cov_ok(CoverageMode::All).is_ok());
        assert!(struct_ok(StructureMode::Check).is_ok());
        assert!(ver_ok(VersionMode::Check).is_ok());
        assert!(debug_ok(DebugMode::default()).is_ok());
        assert!(hooks_ok(HooksMode::Install).is_ok());
        assert!(demo_ok(DemoMode::default()).is_ok());
    }

    #[test]
    fn help_in_every_spelling_succeeds() {
        for spelling in [&[][..], &["help"], &["--help"], &["-h"]] {
            assert!(dispatch(&args(spelling)).is_ok(), "{spelling:?}");
        }
        assert!(HELP.contains("cargo xtask"));
        for command in [
            "coverage",
            "structure",
            "version",
            "debug",
            "hooks",
            "demo",
            "gallery",
            "render",
            "icons",
            "package",
            "install",
            "linux-test",
            "bakeoff",
            "agents",
        ] {
            assert!(HELP.contains(command), "{command}");
        }
    }

    #[test]
    fn render_gets_its_parsed_mode_and_everything_else_passes_on() {
        let mut got = None;
        route_render(
            &args(&["render", "hop", "--sizes", "1200x800"]),
            |mode| {
                got = Some(mode);
                Ok(())
            },
            |_| anyhow::bail!("not the render"),
        )
        .unwrap();
        assert_eq!(
            got,
            Some(RenderMode {
                project: std::path::PathBuf::from("hop"),
                out: None,
                flags: args(&["--sizes", "1200x800"]),
            })
        );
        let mut passed = None;
        route_render(
            &args(&["gallery"]),
            |_| anyhow::bail!("not the gallery"),
            |rest| {
                passed = Some(rest.to_vec());
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(passed, Some(args(&["gallery"])));
        let ok = |_: &[String]| Ok(());
        assert!(route_render(&args(&["render"]), |_| Ok(()), ok).is_err());
    }

    #[test]
    fn linux_test_gets_its_parsed_mode() {
        let mut got = None;
        route_linux(
            &args(&["linux-test", "--no-coverage"]),
            |mode| {
                got = Some(mode);
                Ok(())
            },
            |_| unreachable!("linux-test is routed first"),
        )
        .unwrap();
        assert_eq!(got, Some(LinuxTestMode::NoCoverage));
        let mut rest = None;
        route_linux(
            &args(&["structure"]),
            |_| unreachable!(),
            |more| {
                rest = Some(more.to_vec());
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(rest, Some(args(&["structure"])));
        assert!(route_linux(&args(&["linux-test", "-x"]), |_| Ok(()), |_| Ok(())).is_err());
    }

    #[test]
    fn an_unknown_command_names_itself() {
        let err = dispatch(&args(&["frobnicate"])).unwrap_err();
        assert!(err.to_string().contains("`frobnicate`"), "{err}");
        assert!(dispatch(&args(&[""])).is_err());
    }

    #[test]
    fn coverage_gets_its_parsed_mode() {
        let mut got = None;
        dispatch_with(
            &args(&["coverage", "--package", "polywright-core"]),
            |mode| {
                got = Some(mode);
                Ok(())
            },
            struct_ok,
            ver_ok,
            debug_ok,
            hooks_ok,
            demo_ok,
        )
        .unwrap();
        assert_eq!(
            got,
            Some(CoverageMode::Package("polywright-core".to_owned()))
        );
    }

    #[test]
    fn structure_gets_its_parsed_mode() {
        let mut got = None;
        dispatch_with(
            &args(&["structure", "--list"]),
            cov_ok,
            |mode| {
                got = Some(mode);
                Ok(())
            },
            ver_ok,
            debug_ok,
            hooks_ok,
            demo_ok,
        )
        .unwrap();
        assert_eq!(got, Some(StructureMode::List));
    }

    #[test]
    fn version_gets_its_parsed_mode() {
        let mut got = None;
        dispatch_with(
            &args(&["version", "1.2.3"]),
            cov_ok,
            struct_ok,
            |mode| {
                got = Some(mode);
                Ok(())
            },
            debug_ok,
            hooks_ok,
            demo_ok,
        )
        .unwrap();
        assert_eq!(got, Some(VersionMode::Set("1.2.3".to_owned())));
    }

    #[test]
    fn debug_gets_its_parsed_mode() {
        let mut got = None;
        dispatch_with(
            &args(&["debug", "--batch", "--", "info", "."]),
            cov_ok,
            struct_ok,
            ver_ok,
            |mode| {
                got = Some(mode);
                Ok(())
            },
            hooks_ok,
            demo_ok,
        )
        .unwrap();
        assert_eq!(
            got,
            Some(DebugMode {
                batch: true,
                deps_debuginfo: false,
                args: args(&["info", "."]),
            })
        );
    }

    #[test]
    fn hooks_gets_its_parsed_mode() {
        let mut got = None;
        dispatch_with(
            &args(&["hooks", "--check"]),
            cov_ok,
            struct_ok,
            ver_ok,
            debug_ok,
            |mode| {
                got = Some(mode);
                Ok(())
            },
            demo_ok,
        )
        .unwrap();
        assert_eq!(got, Some(HooksMode::Check));
    }

    #[test]
    fn demo_gets_its_parsed_mode() {
        let mut got = None;
        dispatch_with(
            &args(&["demo", "--dir", "/tmp/todo-demo"]),
            cov_ok,
            struct_ok,
            ver_ok,
            debug_ok,
            hooks_ok,
            |mode| {
                got = Some(mode);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(
            got,
            Some(DemoMode {
                dir: Some(std::path::PathBuf::from("/tmp/todo-demo")),
            })
        );
    }

    #[test]
    fn bakeoff_gets_its_parsed_mode_and_everything_else_passes_on() {
        let mut got = None;
        route_bakeoff(
            &args(&["bakeoff", "--dry-run", "--roles", "fast"]),
            |mode| {
                got = Some(mode);
                Ok(())
            },
            |_| anyhow::bail!("not the bake-off"),
        )
        .unwrap();
        assert_eq!(
            got,
            Some(BakeoffMode {
                flags: args(&["--dry-run", "--roles", "fast"]),
            })
        );
        let mut passed = None;
        route_bakeoff(
            &args(&["gallery"]),
            |_| anyhow::bail!("not the gallery"),
            |rest| {
                passed = Some(rest.to_vec());
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(passed, Some(args(&["gallery"])));
        let ok = |_: &[String]| Ok(());
        assert!(route_bakeoff(&args(&["bakeoff", "--bogus"]), |_| Ok(()), ok).is_err());
    }

    #[test]
    fn agents_gets_its_parsed_mode_and_everything_else_passes_on() {
        let mut got = None;
        route_agents(
            &args(&["agents", "--out", "g.md"]),
            |mode| {
                got = Some(mode);
                Ok(())
            },
            |_| anyhow::bail!("not the agents"),
        )
        .unwrap();
        assert_eq!(
            got,
            Some(AgentsMode {
                out: Some(std::path::PathBuf::from("g.md")),
            })
        );
        let mut passed = None;
        route_agents(
            &args(&["gallery"]),
            |_| anyhow::bail!("not the gallery"),
            |rest| {
                passed = Some(rest.to_vec());
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(passed, Some(args(&["gallery"])));
        let ok = |_: &[String]| Ok(());
        assert!(route_agents(&args(&["agents", "--bogus"]), |_| Ok(()), ok).is_err());
    }

    #[test]
    fn gallery_gets_its_parsed_mode_and_everything_else_passes_on() {
        let mut got = None;
        route(
            &args(&["gallery", "--scene", "drawer"]),
            |mode| {
                got = Some(mode);
                Ok(())
            },
            |_| anyhow::bail!("not the gallery"),
        )
        .unwrap();
        assert_eq!(
            got,
            Some(GalleryMode {
                out: None,
                flags: args(&["--scene", "drawer"]),
            })
        );
        let mut passed = None;
        route(
            &args(&["demo"]),
            |_| anyhow::bail!("not the demo"),
            |rest| {
                passed = Some(rest.to_vec());
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(passed, Some(args(&["demo"])));
        let ok = |_: &[String]| Ok(());
        assert!(route(&args(&["gallery", "--bogus"]), |_| Ok(()), ok).is_err());
    }

    #[test]
    fn the_release_commands_get_their_parsed_modes_and_everything_else_passes_on() {
        let mut icons = None;
        route_release(
            &args(&["icons"]),
            |mode| {
                icons = Some(mode);
                Ok(())
            },
            |_| anyhow::bail!("not package"),
            |_| anyhow::bail!("not install"),
            |_| anyhow::bail!("not the rest"),
        )
        .unwrap();
        assert_eq!(icons, Some(IconsMode));
        let mut package = None;
        route_release(
            &args(&["package", "--target", "x86_64-apple-darwin"]),
            |_| anyhow::bail!("not icons"),
            |mode| {
                package = Some(mode);
                Ok(())
            },
            |_| anyhow::bail!("not install"),
            |_| anyhow::bail!("not the rest"),
        )
        .unwrap();
        assert_eq!(
            package.and_then(|mode| mode.target),
            Some("x86_64-apple-darwin".to_owned())
        );
        let mut install = None;
        route_release(
            &args(&["install", "--dest", "/tmp/root"]),
            |_| anyhow::bail!("not icons"),
            |_| anyhow::bail!("not package"),
            |mode| {
                install = Some(mode);
                Ok(())
            },
            |_| anyhow::bail!("not the rest"),
        )
        .unwrap();
        assert_eq!(
            install.and_then(|mode| mode.dest),
            Some(std::path::PathBuf::from("/tmp/root"))
        );
        let mut rest = None;
        route_release(
            &args(&["demo"]),
            |_| anyhow::bail!("not icons"),
            |_| anyhow::bail!("not package"),
            |_| anyhow::bail!("not install"),
            |more| {
                rest = Some(more.to_vec());
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(rest, Some(args(&["demo"])));
        for bad in [
            &["icons", "x"][..],
            &["package", "--bogus"],
            &["install", "--bogus"],
        ] {
            let result = route_release(&args(bad), |_| Ok(()), |_| Ok(()), |_| Ok(()), |_| Ok(()));
            assert!(result.is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_bad_argument_fails_before_any_handler_runs() {
        for bad in [
            &["coverage", "--bogus"][..],
            &["structure", "--bogus"],
            &["version", "not-a-version"],
            &["debug", "--bogus"],
            &["hooks", "--bogus"],
            &["demo", "--bogus"],
        ] {
            let result = dispatch_with(
                &args(bad),
                cov_ok,
                struct_ok,
                ver_ok,
                debug_ok,
                hooks_ok,
                demo_ok,
            );
            assert!(result.is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_handler_error_propagates() {
        let err = dispatch_with(
            &args(&["version", "--check"]),
            cov_ok,
            struct_ok,
            |_| anyhow::bail!("simulated version failure"),
            debug_ok,
            hooks_ok,
            demo_ok,
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "simulated version failure");
    }
}
