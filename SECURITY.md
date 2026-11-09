# Security

## Reporting a vulnerability

While the repository is private, report a vulnerability privately to the maintainer, [@GEMISIS](https://github.com/GEMISIS) on GitHub, rather than in an issue or pull request that every collaborator can read. Once the repository is public, use GitHub's private vulnerability reporting on this repository instead.

Include a description of the issue, the version or commit, and enough to reproduce it. A proof of concept helps but is not required.

Expect an acknowledgement within 3 business days and an assessment within 10. If it is a vulnerability, you'll hear the intended fix and timeline, and you'll be credited in the advisory unless you'd rather not be.

## Supported versions

The `latest` release channel. PolyWright is pre-1.0 and ships as a rolling release: fixes land on `main` and go out through alpha, beta and latest rather than as backports to older tags.

## Threat model

PolyWright is pre-alpha, and today it does very little that touches anything outside its own window.

**What it does now:**

- **It reads one folder.** Opening a project canonicalizes the path, lists the folder's top-level entries, and checks whether a `.polywright/` directory exists. It executes nothing from the folder.
- **It writes nothing to the project.** It never creates `.polywright/` or any other file there. The only thing it writes anywhere is its own settings (mute, volume, window state), which eframe keeps in the operating system's per-user app-data directory.
- **It makes no network connections**, and it has no agents and no model calls yet.
- **Logs go to stderr**, and nowhere else.

A bypass of any of these, such as opening a folder that makes PolyWright write to it, run something from it, or reach the network, is a vulnerability.

**What comes later, and the rules it will follow:**

- **API keys live in Leviath's credential storage or the OS credential store**: Leviath's config file, environment or credential store as you have configured Leviath, and PolyWright's own item in macOS Keychain, Windows Credential Manager, or the Secret Service on Linux. A key exists only in memory while in use, every keychain access runs off the UI thread, logs redact it, and it never goes into `.polywright/`, a settings file, or a log.
- **Anything irreversible needs your confirmation**: deleting or overwriting outside a task's own branch or worktree, pushing, publishing or deploying, sending anything off the machine, spending past a budget, and changing credentials. No setting can lower that floor.
- **Agents' code changes land on a per-task branch or worktree**, so reverting one is a single step.

This section will grow as those features arrive.

## Supply chain

- `Cargo.lock` is committed, and `cargo deny` gates advisories, yanked crates, licenses and sources on every pull request.
- Every GitHub Action is pinned to a full commit SHA, and Dependabot proposes updates weekly.
- CodeQL analyzes the Rust code and the workflows on every push and pull request, and any finding fails the run.
- Releases publish `SHA256SUMS` beside the archives, and beta and prod check every archive against it before republishing. Signed build provenance is added once the repository is public; GitHub doesn't offer artifact attestations to private repositories on personal accounts.

## Verifying a release

```bash
sha256sum -c SHA256SUMS --ignore-missing
gh attestation verify polywright-linux-x64.tar.gz --repo GEMISIS/poly-wright   # once releases are attested
```

The binaries are unsigned. macOS quarantines a downloaded binary until you clear it (`xattr -d com.apple.quarantine polywright`), and Windows SmartScreen may warn about an unknown publisher.
