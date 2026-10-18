## What and why

<!-- What does this PR change, and what problem does it solve?
     Link the issue it addresses, if there is one: Fixes #NNN -->

## How it was tested

<!-- Beyond `cargo test`: if the change affects what you see or hear, describe
     the live run (`cargo run -p polywright -- open samples/todo-web`, the F12
     debug window's frame stats, `cargo xtask debug`). CI-green alone is not
     evidence a behavior change works. -->

## Checklist

- [ ] Commits follow [Conventional Commits](https://www.conventionalcommits.org) (`feat:`, `fix:`, `ci:`, ...)
- [ ] `cargo test --workspace --all-features` and `cargo clippy --all-targets --all-features -- -D warnings` pass locally (the pre-commit hook runs clippy, fmt, rustdoc, ast-grep and the xtask checks)
- [ ] New code is 100% covered on lines, functions and regions (`cargo xtask coverage --package <pkg>`), through seams rather than suppressions
- [ ] The responsiveness and visibility contract holds: no blocking on the UI thread, every input acknowledged in the same frame, controls come from `polywright_ui::widgets`, and running work shows in Activity (see [CONTRIBUTING](../CONTRIBUTING.md#the-responsiveness-and-visibility-contract))
- [ ] `CHANGELOG.md` updated under `## Unreleased` if this is user-visible
- [ ] A changed `main.rs` carries the `allow-main-rs-change` label
- [ ] The version is bumped only if this PR is meant to ship: `cargo xtask version <X.Y.Z>` plus the `allow-version-bump` label (see [CONTRIBUTING](../CONTRIBUTING.md#cutting-a-release))
