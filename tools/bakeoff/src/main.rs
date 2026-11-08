//! `polywright-bakeoff`: the live model bake-off. Run it with
//! `cargo xtask bakeoff`; see the library's docs for the flags.

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let options = polywright_bakeoff::Options::parse(&args)?;
    polywright_bakeoff::run(options)
}
