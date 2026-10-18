//! `cargo xtask` entry point: hands the arguments to [`xtask::dispatch`].
//!
//! Everything else lives in the library, where it is tested; this file only
//! connects the process's arguments to it.

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    xtask::dispatch(&args)
}
