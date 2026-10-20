//! `cargo xtask js-engine`: rebuild the JS engine component pipeui-wasm
//! embeds, or check the committed one is current.
//!
//! ```text
//! cargo xtask js-engine           rebuild crates/pipeui-wasm/assets/pipeui-js-engine.wasm
//! cargo xtask js-engine --check   verify it matches its .sha256 and its sources
//! ```
//!
//! The engine is `tools/pipeui-js-engine`, a crate outside the workspace
//! (it builds for `wasm32-wasip2` only). A rebuild:
//!
//! 1. builds the core module with `cargo build --release --target
//!    wasm32-wasip2`, linked with `--skip-wit-component` so it stays a core
//!    module (rquickjs-sys compiles QuickJS with the wasi-sdk at `$WASI_SDK`,
//!    or downloads it);
//! 2. shrinks it with `wasm-opt -Oz` (`$WASM_OPT`, or `wasm-opt` on PATH);
//! 3. wraps it as a component with `wasm-tools component new`;
//! 4. writes `pipeui-js-engine.sha256`: the component's SHA-256 and a
//!    SHA-256 over the engine's sources and the WIT world.
//!
//! `--check` needs no wasm toolchain: it rehashes the committed component
//! and the sources, so CI catches an engine edited without a rebuild, or a
//! component replaced by hand.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};

use crate::runner::{RealRunner, Runner};
use crate::workspace;

/// The engine crate, relative to the workspace root.
pub const ENGINE_DIR: &str = "tools/pipeui-js-engine";
/// The committed component.
pub const ASSET: &str = "crates/pipeui-wasm/assets/pipeui-js-engine.wasm";
/// Its hashes.
pub const SHA_FILE: &str = "crates/pipeui-wasm/assets/pipeui-js-engine.sha256";
/// The WIT world the engine implements, part of its sources.
pub const WIT: &str = "crates/pipeui-wasm/wit/transform.wit";
/// The target it builds for.
pub const TARGET: &str = "wasm32-wasip2";
/// The features `wasm-opt` may assume: what Rust's `wasm32-wasip2` emits.
pub const WASM_OPT_FEATURES: &[&str] = &[
    "--enable-bulk-memory",
    "--enable-sign-ext",
    "--enable-mutable-globals",
    "--enable-nontrapping-float-to-int",
    "--enable-multivalue",
    "--enable-reference-types",
];
/// The name the component's line in the hash file carries.
const ASSET_NAME: &str = "pipeui-js-engine.wasm";
/// The name the sources' line carries.
const SOURCES_NAME: &str = "sources";

/// What `cargo xtask js-engine` was asked to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsEngineMode {
    /// Rebuild the component and its hash file.
    Build,
    /// Verify the committed component and hash file.
    Check,
}

impl JsEngineMode {
    /// Parse the arguments after `cargo xtask js-engine`.
    pub fn parse(args: &[String]) -> Result<Self> {
        match args {
            [] => Ok(Self::Build),
            [flag] if flag == "--check" => Ok(Self::Check),
            _ => bail!(
                "unexpected `js-engine` arguments `{}` (expected nothing or --check)",
                args.join(" ")
            ),
        }
    }
}

/// Run `mode` from the workspace root.
pub fn run(mode: JsEngineMode) -> Result<()> {
    let root = workspace::workspace_root();
    match mode {
        JsEngineMode::Build => build_with(&RealRunner, &root, &wasm_opt()),
        JsEngineMode::Check => check(&root),
    }
}

/// `$WASM_OPT`, or `wasm-opt` on PATH.
fn wasm_opt() -> String {
    std::env::var("WASM_OPT").unwrap_or_else(|_| "wasm-opt".to_owned())
}

/// Where the build's intermediate files go.
fn target_dir(root: &Path) -> PathBuf {
    root.join(ENGINE_DIR).join("target")
}

/// `RUSTFLAGS` for the build, encoded as `CARGO_ENCODED_RUSTFLAGS` (unit
/// separators, so a path with spaces survives): keep the core module, and
/// strip the checkout's path from what is embedded.
pub fn encoded_rustflags(root: &Path) -> String {
    [
        "-Clink-arg=--skip-wit-component".to_owned(),
        format!("--remap-path-prefix={}=/pipeui", root.display()),
    ]
    .join("\u{1f}")
}

/// Rebuild the component through `runner`, then its hash file.
pub fn build_with(runner: &dyn Runner, root: &Path, wasm_opt: &str) -> Result<()> {
    let manifest = root
        .join(ENGINE_DIR)
        .join("Cargo.toml")
        .display()
        .to_string();
    let target = target_dir(root);
    let target_arg = target.display().to_string();
    let flags = encoded_rustflags(root);
    let built = runner.run(
        "cargo",
        &[
            "build",
            "--release",
            "--locked",
            "--target",
            TARGET,
            "--manifest-path",
            &manifest,
            "--target-dir",
            &target_arg,
        ],
        &[("CARGO_ENCODED_RUSTFLAGS", &flags)],
    )?;
    anyhow::ensure!(built, "building the JS engine failed; see above");

    let core = target
        .join(TARGET)
        .join("release")
        .join("pipeui_js_engine.wasm");
    let small = target.join("pipeui-js-engine.opt.wasm");
    let (core, small) = (core.display().to_string(), small.display().to_string());
    let mut opt_args = vec!["-Oz"];
    opt_args.extend_from_slice(WASM_OPT_FEATURES);
    opt_args.extend([core.as_str(), "-o", small.as_str()]);
    anyhow::ensure!(
        runner.run(wasm_opt, &opt_args, &[])?,
        "`{wasm_opt} -Oz` failed; see above (install binaryen, or set WASM_OPT)"
    );

    let asset = root.join(ASSET).display().to_string();
    anyhow::ensure!(
        runner.run(
            "wasm-tools",
            &["component", "new", &small, "-o", &asset],
            &[]
        )?,
        "`wasm-tools component new` failed; see above (cargo install wasm-tools --locked)"
    );
    record(root)
}

/// Write the hash file for the component and sources now in `root`.
pub fn record(root: &Path) -> Result<()> {
    let text = hash_file(&asset_hash(root)?, &sources_hash(root)?);
    let path = root.join(SHA_FILE);
    std::fs::write(&path, text).with_context(|| format!("writing {}", path.display()))?;
    println!("wrote {ASSET} and {SHA_FILE}");
    Ok(())
}

/// The hash file's text.
pub fn hash_file(asset: &str, sources: &str) -> String {
    format!("{asset}  {ASSET_NAME}\n{sources}  {SOURCES_NAME}\n")
}

/// The hash on the line of `text` named `name`.
pub fn recorded<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    text.lines().find_map(|line| {
        let (hash, label) = line.split_once("  ")?;
        (label.trim() == name).then_some(hash.trim())
    })
}

/// Check the committed component and hash file in `root`.
pub fn check(root: &Path) -> Result<()> {
    let text = workspace::read(root, SHA_FILE)?;
    let fix = "run `cargo xtask js-engine` and commit the result";
    let want_asset = recorded(&text, ASSET_NAME)
        .with_context(|| format!("{SHA_FILE} has no `{ASSET_NAME}` line; {fix}"))?;
    let want_sources = recorded(&text, SOURCES_NAME)
        .with_context(|| format!("{SHA_FILE} has no `{SOURCES_NAME}` line; {fix}"))?;
    let asset = asset_hash(root)?;
    if asset != want_asset {
        bail!("{ASSET} doesn't match {SHA_FILE} (it hashes to {asset}); {fix}");
    }
    let sources = sources_hash(root)?;
    if sources != want_sources {
        bail!("the JS engine's sources changed since {ASSET} was built; {fix}");
    }
    println!("{ASSET} is current");
    Ok(())
}

/// Lowercase hex SHA-256 of `bytes`.
pub fn hex_sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::new(), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}

/// The committed component's hash.
fn asset_hash(root: &Path) -> Result<String> {
    let path = root.join(ASSET);
    let bytes = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
    Ok(hex_sha256(&bytes))
}

/// Every source file of the engine, relative to `root` with `/`
/// separators, sorted: its manifest, lockfile, `src/`, and the WIT world.
pub fn source_files(root: &Path) -> Result<Vec<String>> {
    let mut files = vec![
        format!("{ENGINE_DIR}/Cargo.toml"),
        format!("{ENGINE_DIR}/Cargo.lock"),
        WIT.to_owned(),
    ];
    let src = root.join(ENGINE_DIR).join("src");
    let entries = std::fs::read_dir(&src).with_context(|| format!("reading {}", src.display()))?;
    for entry in entries {
        let name = entry?.file_name().to_string_lossy().into_owned();
        files.push(format!("{ENGINE_DIR}/src/{name}"));
    }
    files.sort();
    Ok(files)
}

/// A SHA-256 over every source file's path and text (line endings
/// normalized, so a Windows checkout hashes the same).
pub fn sources_hash(root: &Path) -> Result<String> {
    let mut all = Vec::new();
    for file in source_files(root)? {
        let text = workspace::read(root, &file)?.replace("\r\n", "\n");
        all.extend_from_slice(file.as_bytes());
        all.push(0);
        all.extend_from_slice(text.len().to_string().as_bytes());
        all.push(0);
        all.extend_from_slice(text.as_bytes());
    }
    Ok(hex_sha256(&all))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::mock::MockRunner;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    /// A workspace with the engine's sources and a component.
    fn fixture() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join(ENGINE_DIR).join("src")).unwrap();
        std::fs::create_dir_all(root.join(WIT).parent().unwrap()).unwrap();
        std::fs::create_dir_all(root.join(ASSET).parent().unwrap()).unwrap();
        std::fs::write(root.join(ENGINE_DIR).join("Cargo.toml"), "[package]\n").unwrap();
        std::fs::write(root.join(ENGINE_DIR).join("Cargo.lock"), "# lock\n").unwrap();
        std::fs::write(root.join(ENGINE_DIR).join("src/lib.rs"), "fn main() {}\r\n").unwrap();
        std::fs::write(root.join(ENGINE_DIR).join("src/prelude.js"), "1\n").unwrap();
        std::fs::write(root.join(WIT), "package a:b;\n").unwrap();
        std::fs::write(root.join(ASSET), b"\0asm").unwrap();
        dir
    }

    #[test]
    fn parses_its_arguments() {
        assert_eq!(JsEngineMode::parse(&[]).unwrap(), JsEngineMode::Build);
        assert_eq!(
            JsEngineMode::parse(&args(&["--check"])).unwrap(),
            JsEngineMode::Check
        );
        let err = JsEngineMode::parse(&args(&["--bogus", "x"])).unwrap_err();
        assert!(err.to_string().contains("`--bogus x`"), "{err}");
    }

    #[test]
    fn the_sources_are_every_engine_file_and_the_world() {
        let dir = fixture();
        assert_eq!(
            source_files(dir.path()).unwrap(),
            vec![
                WIT.to_owned(),
                format!("{ENGINE_DIR}/Cargo.lock"),
                format!("{ENGINE_DIR}/Cargo.toml"),
                format!("{ENGINE_DIR}/src/lib.rs"),
                format!("{ENGINE_DIR}/src/prelude.js"),
            ]
        );
        // Line endings don't change the hash.
        let before = sources_hash(dir.path()).unwrap();
        std::fs::write(
            dir.path().join(ENGINE_DIR).join("src/lib.rs"),
            "fn main() {}\n",
        )
        .unwrap();
        assert_eq!(sources_hash(dir.path()).unwrap(), before);
        std::fs::write(
            dir.path().join(ENGINE_DIR).join("src/lib.rs"),
            "fn main() { }\n",
        )
        .unwrap();
        assert_ne!(sources_hash(dir.path()).unwrap(), before);
    }

    #[test]
    fn a_recorded_build_checks_and_a_stale_one_does_not() {
        let dir = fixture();
        let root = dir.path();
        record(root).unwrap();
        check(root).unwrap();
        let text = std::fs::read_to_string(root.join(SHA_FILE)).unwrap();
        assert_eq!(
            recorded(&text, ASSET_NAME),
            Some(hex_sha256(b"\0asm").as_str())
        );

        std::fs::write(root.join(ENGINE_DIR).join("src/prelude.js"), "2\n").unwrap();
        let err = check(root).unwrap_err();
        assert!(err.to_string().contains("sources changed"), "{err}");

        std::fs::write(root.join(ASSET), b"\0asm!").unwrap();
        let err = check(root).unwrap_err();
        assert!(err.to_string().contains("doesn't match"), "{err}");
    }

    #[test]
    fn a_hash_file_missing_a_line_is_named() {
        let dir = fixture();
        let root = dir.path();
        std::fs::write(root.join(SHA_FILE), "abc  sources\n").unwrap();
        let err = check(root).unwrap_err();
        assert!(
            err.to_string().contains("no `pipeui-js-engine.wasm` line"),
            "{err}"
        );
        std::fs::write(root.join(SHA_FILE), "abc  pipeui-js-engine.wasm\n").unwrap();
        let err = check(root).unwrap_err();
        assert!(err.to_string().contains("no `sources` line"), "{err}");
        assert_eq!(recorded("no separator", "sources"), None);
    }

    #[test]
    fn missing_files_are_errors() {
        let dir = tempfile::tempdir().unwrap();
        assert!(check(dir.path()).is_err());
        assert!(source_files(dir.path()).is_err());
        assert!(asset_hash(dir.path()).is_err());
        assert!(record(dir.path()).is_err());
    }

    #[test]
    fn known_digest() {
        assert_eq!(
            hex_sha256(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn a_build_runs_cargo_wasm_opt_and_wasm_tools_then_records() {
        let dir = fixture();
        let root = dir.path();
        let runner = MockRunner::new();
        build_with(&runner, root, "my-wasm-opt").unwrap();
        let calls = runner.calls.borrow();
        let programs: Vec<&str> = calls.iter().map(|c| c.program.as_str()).collect();
        assert_eq!(programs, ["cargo", "my-wasm-opt", "wasm-tools"]);
        assert_eq!(
            calls[0].args[..5],
            args(&["build", "--release", "--locked", "--target", TARGET])[..]
        );
        assert_eq!(
            calls[0].env,
            vec![(
                "CARGO_ENCODED_RUSTFLAGS".to_owned(),
                encoded_rustflags(root)
            )]
        );
        assert_eq!(calls[1].args[0], "-Oz");
        assert_eq!(calls[2].args[..2], args(&["component", "new"])[..]);
        drop(calls);
        check(root).unwrap();
        assert!(encoded_rustflags(root).contains("\u{1f}--remap-path-prefix="));
    }

    #[test]
    fn each_failing_step_stops_the_build() {
        let dir = fixture();
        for (failing, message) in [
            (vec![Ok(false)], "building the JS engine failed"),
            (vec![Ok(true), Ok(false)], "-Oz` failed"),
            (vec![Ok(true), Ok(true), Ok(false)], "component new` failed"),
        ] {
            let runner = MockRunner::new().with_outcomes(failing);
            let err = build_with(&runner, dir.path(), "wasm-opt").unwrap_err();
            assert!(err.to_string().contains(message), "{err}");
        }
        assert!(!wasm_opt().is_empty());
    }
}
