//! `cargo xtask linux-test`: the Linux leg of the app view crates
//! ([`PACKAGES`]), run in a container in a Lima VM from macOS.
//!
//! ```text
//! cargo xtask linux-test                 start the VM, build the image, test, then gate each package at 100%
//! cargo xtask linux-test --no-coverage   start the VM, build the image and test
//! ```
//!
//! The `dmabuf` profile's tests export real DMA-BUFs from Mesa's lavapipe,
//! which allocates them through the kernel's `/dev/udmabuf`. Docker
//! Desktop's LinuxKit kernel is built without it (`CONFIG_UDMABUF` is not
//! set, and it has no DMA-BUF heaps or `/dev/dri`), so the container runs
//! on a [Lima](https://lima-vm.io) VM ([`INSTANCE`], from [`LIMA_CONFIG`]):
//! Ubuntu's kernel, which has the driver, with rootful Docker. Install Lima
//! with `brew install lima`, no root needed; the first run creates the VM.
//!
//! The image ([`DOCKERFILE_DIR`]) holds rust-toolchain.toml's Rust,
//! cargo-llvm-cov and Mesa's lavapipe, so wgpu has a Vulkan adapter
//! without a GPU, and the container gets `/dev/udmabuf`. The VM mounts the
//! workspace writable at its own path, which is mounted at `/work`; builds
//! go to the [`TARGET_VOLUME`] volume and the registry to [`CARGO_VOLUME`],
//! so the host's `target/` is never touched and reruns are incremental.
//! Coverage is `cargo xtask coverage --package <pkg>` inside the container,
//! the same gate CI runs, with `CARGO_INCREMENTAL=0`.

use std::path::Path;

use anyhow::{Context, Result, bail};

use crate::runner::{RealRunner, Runner};
use crate::workspace;

/// The image's tag.
pub const IMAGE: &str = "polywright-linux-test";

/// Where its Dockerfile is, relative to the workspace root.
pub const DOCKERFILE_DIR: &str = "tools/linux-test";

/// The Lima VM's name.
pub const INSTANCE: &str = "polywright-linux";

/// The VM's Lima template, relative to the workspace root.
pub const LIMA_CONFIG: &str = "tools/linux-test/lima.yaml";

/// The device lavapipe exports DMA-BUFs through.
pub const UDMABUF: &str = "/dev/udmabuf";

/// The packages tested.
pub const PACKAGES: &[&str] = &["pipeui-surface", "pipeui-sys"];

/// The volume builds go to.
pub const TARGET_VOLUME: &str = "polywright-linux-target";

/// The volume cargo's registry goes to.
pub const CARGO_VOLUME: &str = "polywright-linux-cargo";

/// `limactl list --format`: each instance's name, status, then each mount
/// as `location:writable`, tab-separated so paths may hold spaces.
pub const LIST_FORMAT: &str = "{{.Name}}{{\"\\t\"}}{{.Status}}{{range .Config.Mounts}}{{\"\\t\"}}{{.Location}}:{{.Writable}}{{end}}";

/// `limactl list --format`: where the VM's Docker socket is forwarded to.
pub const SOCKET_FORMAT: &str = "unix://{{.Dir}}/sock/docker.sock";

/// What `cargo xtask linux-test` was asked to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxTestMode {
    /// Test, then gate coverage.
    Full,
    /// Test only.
    NoCoverage,
}

impl LinuxTestMode {
    /// Parse the arguments after `cargo xtask linux-test`.
    pub fn parse(args: &[String]) -> Result<Self> {
        match args {
            [] => Ok(Self::Full),
            [flag] if flag == "--no-coverage" => Ok(Self::NoCoverage),
            _ => bail!(
                "unknown `linux-test` arguments `{}` (expected nothing or `--no-coverage`)",
                args.join(" ")
            ),
        }
    }
}

/// The `limactl` calls that leave [`INSTANCE`] running with the workspace
/// at `root` mounted writable, given `listing` ([`LIST_FORMAT`]'s output):
/// create it if it is missing, remount it (stopped) if it mounts something
/// else, then start it, which does nothing if it is running.
pub fn vm_steps(root: &Path, listing: &str) -> Vec<Vec<String>> {
    let config = root.join(LIMA_CONFIG).display().to_string();
    let mount = format!("{}:w", root.display());
    let mounted = format!("{}:true", root.display());
    let instance = listing
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .find(|fields| fields.first() == Some(&INSTANCE));
    let owned = |items: &[&str]| items.iter().map(|item| (*item).to_owned()).collect();
    let mut steps: Vec<Vec<String>> = Vec::new();
    match instance {
        None => steps.push(owned(&[
            "create",
            "--tty=false",
            &format!("--name={INSTANCE}"),
            "--mount-only",
            &mount,
            &config,
        ])),
        Some(fields) if !fields.contains(&mounted.as_str()) => {
            if fields.get(1) == Some(&"Running") {
                steps.push(owned(&["stop", INSTANCE]));
            }
            steps.push(owned(&[
                "edit",
                "--tty=false",
                "--mount-only",
                &mount,
                INSTANCE,
            ]));
        }
        Some(_) => {}
    }
    steps.push(owned(&["start", "--tty=false", INSTANCE]));
    steps
}

/// `docker run` on the VM's daemon at `host`, in the image with the
/// workspace at `root` mounted and [`UDMABUF`] passed in, then `command`.
pub fn run_args(root: &Path, host: &str, command: &[&str]) -> Vec<String> {
    let mut args: Vec<String> = [
        "--host",
        host,
        "run",
        "--rm",
        "--device",
        UDMABUF,
        "-v",
        &format!("{}:/work", root.display()),
        "-v",
        &format!("{TARGET_VOLUME}:/target"),
        "-v",
        &format!("{CARGO_VOLUME}:/usr/local/cargo/registry"),
        "-e",
        "CARGO_TARGET_DIR=/target",
        "-e",
        "CARGO_INCREMENTAL=0",
        "-e",
        "CARGO_TERM_COLOR=always",
        "-w",
        "/work",
        IMAGE,
    ]
    .map(str::to_owned)
    .to_vec();
    args.extend(command.iter().map(|part| (*part).to_owned()));
    args
}

/// Every `docker` invocation `mode` makes on the daemon at `host`, in order.
pub fn steps(root: &Path, host: &str, mode: LinuxTestMode) -> Vec<Vec<String>> {
    let dockerfile = root.join(DOCKERFILE_DIR).display().to_string();
    let mut test = vec!["cargo", "test", "--all-features"];
    for package in PACKAGES {
        test.extend(["-p", package]);
    }
    let mut steps = vec![
        ["--host", host, "build", "-t", IMAGE, &dockerfile]
            .map(str::to_owned)
            .to_vec(),
        run_args(root, host, &test),
    ];
    if mode == LinuxTestMode::Full {
        for package in PACKAGES {
            let gate = ["cargo", "xtask", "coverage", "--package", package];
            steps.push(run_args(root, host, &gate));
        }
    }
    steps
}

/// Run `mode` with real Lima and Docker, from the workspace root.
pub fn run(mode: LinuxTestMode) -> Result<()> {
    run_with(&RealRunner, &workspace::workspace_root(), mode)
}

/// Run `program` with each of `steps` through `runner`, stopping at the
/// first failure, which `hint` explains.
fn run_all(runner: &dyn Runner, program: &str, steps: &[Vec<String>], hint: &str) -> Result<()> {
    for step in steps {
        let refs: Vec<&str> = step.iter().map(String::as_str).collect();
        if !runner.run(program, &refs, &[])? {
            bail!("`{program} {}` failed; see above ({hint})", step.join(" "));
        }
    }
    Ok(())
}

/// Run `mode` through `runner`: bring the VM up, then the Docker steps,
/// stopping at the first failing one.
pub fn run_with(runner: &dyn Runner, root: &Path, mode: LinuxTestMode) -> Result<()> {
    let listing = runner
        .capture("limactl", &["list", "--format", LIST_FORMAT])
        .context("listing Lima VMs: is Lima installed (`brew install lima`)?")?;
    let vm = vm_steps(root, &listing);
    run_all(
        runner,
        "limactl",
        &vm,
        "see `limactl list` and the VM's logs",
    )?;
    let socket = runner.capture("limactl", &["list", "--format", SOCKET_FORMAT, INSTANCE])?;
    let docker = steps(root, socket.trim(), mode);
    run_all(runner, "docker", &docker, "is the VM's Docker up?")?;
    println!(
        "[linux-test] {} passed on Linux{}",
        PACKAGES.join(" and "),
        if mode == LinuxTestMode::Full {
            ", each at 100%"
        } else {
            ""
        }
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::mock::MockRunner;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    const SOCKET: &str = "unix:///home/me/.lima/polywright-linux/sock/docker.sock";

    fn listing(status: &str, mount: &str) -> String {
        format!("other\tRunning\nportable\tStopped\n{INSTANCE}\t{status}\t{mount}\n")
    }

    #[test]
    fn the_arguments_choose_whether_to_gate_coverage() {
        assert_eq!(LinuxTestMode::parse(&[]).unwrap(), LinuxTestMode::Full);
        assert_eq!(
            LinuxTestMode::parse(&args(&["--no-coverage"])).unwrap(),
            LinuxTestMode::NoCoverage
        );
        let err = LinuxTestMode::parse(&args(&["--bogus"])).unwrap_err();
        assert!(err.to_string().contains("--bogus"), "{err}");
    }

    #[test]
    fn a_missing_vm_is_created_mounting_the_workspace_then_started() {
        let root = Path::new("/repo");
        assert_eq!(
            vm_steps(root, "other\tRunning\t/x:true\n"),
            vec![
                args(&[
                    "create",
                    "--tty=false",
                    "--name=polywright-linux",
                    "--mount-only",
                    "/repo:w",
                    "/repo/tools/linux-test/lima.yaml",
                ]),
                args(&["start", "--tty=false", INSTANCE]),
            ]
        );
        assert_eq!(vm_steps(root, "").len(), 2);
    }

    #[test]
    fn a_vm_mounting_another_workspace_is_stopped_and_remounted() {
        let root = Path::new("/repo");
        let edit = args(&["edit", "--tty=false", "--mount-only", "/repo:w", INSTANCE]);
        let start = args(&["start", "--tty=false", INSTANCE]);
        assert_eq!(
            vm_steps(root, &listing("Running", "/elsewhere:true")),
            vec![args(&["stop", INSTANCE]), edit.clone(), start.clone()]
        );
        // Read-only isn't enough: coverage writes its report there.
        assert_eq!(
            vm_steps(root, &listing("Stopped", "/repo:false")),
            vec![edit, start.clone()]
        );
        assert_eq!(
            vm_steps(root, &listing("Stopped", "/repo:true")),
            vec![start]
        );
    }

    #[test]
    fn it_starts_the_vm_builds_the_image_tests_then_gates_each_package_in_the_container() {
        let root = Path::new("/repo");
        let runner = MockRunner::new().with_captures(vec![
            Ok(listing("Running", "/repo:true")),
            Ok(format!("{SOCKET}\n")),
        ]);
        run_with(&runner, root, LinuxTestMode::Full).unwrap();
        let calls = runner.calls.borrow();
        let programs: Vec<&str> = calls.iter().map(|call| call.program.as_str()).collect();
        assert_eq!(programs[..3], ["limactl", "limactl", "limactl"]);
        assert!(programs[3..].iter().all(|program| *program == "docker"));
        let calls = runner.arg_lists();
        assert_eq!(calls[0], args(&["list", "--format", LIST_FORMAT]));
        assert_eq!(calls[1], args(&["start", "--tty=false", INSTANCE]));
        assert_eq!(
            calls[2],
            args(&["list", "--format", SOCKET_FORMAT, INSTANCE])
        );
        let docker = &calls[3..];
        assert_eq!(docker.len(), 2 + PACKAGES.len());
        assert_eq!(
            docker[0],
            args(&[
                "--host",
                SOCKET,
                "build",
                "-t",
                IMAGE,
                "/repo/tools/linux-test"
            ])
        );
        assert!(docker[1].starts_with(&args(&["--host", SOCKET, "run"])));
        assert!(docker[1].contains(&"/repo:/work".to_owned()));
        assert!(
            docker[1]
                .windows(2)
                .any(|pair| pair == ["--device", UDMABUF])
        );
        assert!(docker[1].ends_with(&args(&[
            "cargo",
            "test",
            "--all-features",
            "-p",
            "pipeui-surface",
            "-p",
            "pipeui-sys"
        ])));
        assert!(docker[3].ends_with(&args(&["coverage", "--package", "pipeui-sys"])));
        assert!(docker[3].contains(&"CARGO_INCREMENTAL=0".to_owned()));

        let runner = MockRunner::new().with_captures(vec![
            Ok(listing("Running", "/repo:true")),
            Ok(SOCKET.to_owned()),
        ]);
        run_with(&runner, root, LinuxTestMode::NoCoverage).unwrap();
        assert_eq!(runner.arg_lists().len(), 3 + 2);
    }

    #[test]
    fn without_lima_it_says_how_to_install_it() {
        let runner = MockRunner::new();
        let err = run_with(&runner, Path::new("/repo"), LinuxTestMode::Full).unwrap_err();
        assert!(format!("{err:#}").contains("brew install lima"), "{err:#}");
    }

    #[test]
    fn a_failing_step_stops_the_run() {
        let captures = || vec![Ok(listing("Running", "/repo:true")), Ok(SOCKET.to_owned())];
        let runner = MockRunner::new()
            .with_captures(captures())
            .with_outcomes(vec![Ok(false)]);
        let err = run_with(&runner, Path::new("/repo"), LinuxTestMode::Full).unwrap_err();
        assert!(err.to_string().contains("limactl start"), "{err}");
        assert_eq!(runner.arg_lists().len(), 2);

        let runner = MockRunner::new()
            .with_captures(captures())
            .with_outcomes(vec![Ok(true), Ok(true), Ok(false)]);
        let err = run_with(&runner, Path::new("/repo"), LinuxTestMode::Full).unwrap_err();
        assert!(err.to_string().contains("cargo test"), "{err}");
        assert_eq!(runner.arg_lists().len(), 5);
    }
}
