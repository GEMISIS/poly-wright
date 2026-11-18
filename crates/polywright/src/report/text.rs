//! The words in a report: its system info, its `README.md` index, the
//! summary for the issue, and the excerpts in it.

use polywright_core::clock::Timestamp;

use super::SystemFacts;

/// An operating system's name as people say it.
pub fn os_name(os: &str) -> &str {
    match os {
        "macos" => "macOS",
        "windows" => "Windows",
        "linux" => "Linux",
        other => other,
    }
}

/// Which build this is: the commit's short hash, or `development build`.
pub fn build_label(commit: Option<&str>) -> String {
    match commit.map(str::trim).filter(|commit| !commit.is_empty()) {
        Some(commit) => commit.chars().take(7).collect(),
        None => "development build".to_string(),
    }
}

/// The version line, such as `PolyWright 0.1.0 (development build)`.
pub fn version_line(system: &SystemFacts) -> String {
    format!("PolyWright {} ({})", system.version, system.build)
}

/// `system.md`: the version, the build, the operating system, the
/// architecture, the display scale, and whether this is the sandbox.
pub fn system_info(system: &SystemFacts, display_scale: Option<&str>) -> String {
    let scale = display_scale.unwrap_or("unknown (no window asked)");
    let sandbox = if system.sandbox { "yes" } else { "no" };
    format!(
        "# System info\n\n\
         - Version: {}\n\
         - Build: {}\n\
         - Operating system: {} ({})\n\
         - Architecture: {}\n\
         - Display scale: {scale}\n\
         - Sandbox: {sandbox}\n",
        system.version,
        system.build,
        os_name(system.os),
        system.os,
        system.arch,
    )
}

/// What a report's index says about one file in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// Its path in the report.
    pub path: String,
    /// What it is.
    pub what: String,
}

/// What a report's index and summary are made from.
pub struct Index<'a> {
    /// The report's title.
    pub title: &'a str,
    /// What happened, in the user's words.
    pub description: &'a str,
    /// The build and machine.
    pub system: &'a SystemFacts,
    /// When it was made.
    pub at: Timestamp,
    /// Every file in it.
    pub rows: &'a [Row],
    /// What went in, by label.
    pub included: &'a [String],
    /// What was left out, by label, with why when it could not be gathered.
    pub excluded: &'a [String],
}

/// What a report says when the user did not describe the problem.
pub const NOT_DESCRIBED: &str = "_Not described._";

/// The report's `README.md`: what happened, what is inside, what was left
/// out, and how it was redacted.
pub fn readme(index: &Index<'_>) -> String {
    let mut out = String::from("# PolyWright problem report\n\n");
    if !index.title.trim().is_empty() {
        out.push_str(&format!("**{}**\n\n", index.title.trim()));
    }
    out.push_str(&format!(
        "Made {} by {}.\n\n## What happened\n\n{}\n\n## What’s inside\n\n| File | What it is |\n|---|---|\n",
        format_args!(
            "{} {} UTC",
            polywright_core::clock::date(index.at.utc().date()),
            polywright_core::clock::hour_minute(index.at.utc())
        ),
        version_line(index.system),
        description(index.description),
    ));
    for row in index.rows {
        out.push_str(&format!("| `{}` | {} |\n", row.path, row.what));
    }
    out.push_str("\n## Left out\n\n");
    if index.excluded.is_empty() {
        out.push_str("Nothing: everything PolyWright offered is included.\n");
    }
    for label in index.excluded {
        out.push_str(&format!("- {label}\n"));
    }
    out.push_str(REDACTION_NOTE);
    out
}

/// How a report was redacted, at the end of its index.
pub const REDACTION_NOTE: &str = "\n## Redaction\n\n\
    Every text file went through PolyWright’s redactor first: API keys, tokens, passwords and \
    other secrets were replaced with `[redacted]`, and your home folder is written as `~`. \
    Nothing from your system’s password storage was read. Conversations are included only when \
    you chose them, one by one. Read it before you share it.\n";

/// The description, or [`NOT_DESCRIBED`].
fn description(text: &str) -> &str {
    match text.trim() {
        "" => NOT_DESCRIBED,
        text => text,
    }
}

/// What the summary for an issue is made from, beyond the index.
pub struct Excerpts<'a> {
    /// The report's file name, to attach.
    pub file_name: &'a str,
    /// The newest included crash: its message and where it happened.
    pub crash: Option<String>,
    /// The included logs' last warnings and errors.
    pub warnings: Vec<String>,
    /// The display scale.
    pub display_scale: Option<&'a str>,
}

/// The fewest warnings and errors an issue's summary quotes.
pub const MAX_WARNINGS: usize = 10;

/// The Markdown for an issue's body: the description, the system, what the
/// attached report holds, and collapsed excerpts.
pub fn summary(index: &Index<'_>, excerpts: &Excerpts<'_>) -> String {
    let system = index.system;
    let scale = excerpts
        .display_scale
        .map(|scale| format!(", display scale {scale}"))
        .unwrap_or_default();
    let mut out = format!(
        "### What happened\n\n{}\n\n### System\n\n{}, {} {}{scale}\n\n### Report\n\n\
         Attach `{}` (it was saved for you) by dragging it into this issue. It holds: {}. \
         Keys, tokens and passwords were removed.\n",
        description(index.description),
        version_line(system),
        os_name(system.os),
        system.arch,
        excerpts.file_name,
        index.included.join(", "),
    );
    if let Some(crash) = &excerpts.crash {
        out.push_str(&details("Latest crash", crash));
    }
    if !excerpts.warnings.is_empty() {
        out.push_str(&details(
            "Recent warnings and errors",
            &excerpts.warnings.join("\n"),
        ));
    }
    out
}

/// A collapsed `<details>` block with `text` as code.
fn details(summary: &str, text: &str) -> String {
    format!("\n<details><summary>{summary}</summary>\n\n```text\n{text}\n```\n\n</details>\n")
}

/// The last [`MAX_WARNINGS`] lines of `log` that are warnings or errors.
pub fn warnings(log: &str) -> Vec<String> {
    let found: Vec<&str> = log
        .lines()
        .filter(|line| line.contains(" WARN ") || line.contains(" ERROR "))
        .collect();
    let start = found.len().saturating_sub(MAX_WARNINGS);
    found
        .get(start..)
        .unwrap_or_default()
        .iter()
        .map(|line| (*line).to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn system() -> SystemFacts {
        SystemFacts {
            version: "0.1.0".to_string(),
            build: build_label(None),
            os: "macos",
            arch: "aarch64",
            sandbox: true,
        }
    }

    #[test]
    fn operating_systems_and_builds_are_named_as_people_say_them() {
        assert_eq!(os_name("macos"), "macOS");
        assert_eq!(os_name("windows"), "Windows");
        assert_eq!(os_name("linux"), "Linux");
        assert_eq!(os_name("freebsd"), "freebsd");
        assert_eq!(build_label(Some(" a3f70eb81eb5 ")), "a3f70eb");
        assert_eq!(build_label(Some("")), "development build");
        assert_eq!(build_label(None), "development build");
    }

    #[test]
    fn system_info_says_what_it_knows() {
        let text = system_info(&system(), Some("2"));
        assert!(text.contains("- Operating system: macOS (macos)"), "{text}");
        assert!(text.contains("- Display scale: 2"), "{text}");
        assert!(text.contains("- Sandbox: yes"), "{text}");
        let real = SystemFacts {
            sandbox: false,
            ..system()
        };
        let text = system_info(&real, None);
        assert!(text.contains("- Display scale: unknown"), "{text}");
        assert!(text.contains("- Sandbox: no"), "{text}");
    }

    #[test]
    fn the_index_lists_files_and_what_was_left_out() {
        let system = system();
        let rows = [Row {
            path: "system.md".to_string(),
            what: "System info".to_string(),
        }];
        let included = ["System info".to_string()];
        let excluded = ["PolyWright logs".to_string()];
        let index = Index {
            title: " It crashed ",
            description: "When I opened it.",
            system: &system,
            at: Timestamp::from_unix(1_800_000_000, 0).unwrap(),
            rows: &rows,
            included: &included,
            excluded: &excluded,
        };
        let text = readme(&index);
        assert!(text.contains("**It crashed**"), "{text}");
        assert!(
            text.contains("Made 2027-01-15 08:00 UTC by PolyWright 0.1.0 (development build).")
        );
        assert!(text.contains("When I opened it."));
        assert!(text.contains("| `system.md` | System info |"));
        assert!(text.contains("- PolyWright logs"));
        assert!(text.ends_with(REDACTION_NOTE));

        let nothing_left = Index {
            title: "",
            description: " ",
            excluded: &[],
            ..index
        };
        let text = readme(&nothing_left);
        assert!(!text.contains("**"), "{text}");
        assert!(text.contains(NOT_DESCRIBED));
        assert!(text.contains("Nothing: everything PolyWright offered is included."));
    }

    #[test]
    fn the_summary_quotes_the_crash_and_the_warnings_when_there_are_any() {
        let system = system();
        let included = ["System info".to_string(), "PolyWright logs".to_string()];
        let index = Index {
            title: "",
            description: "",
            system: &system,
            at: Timestamp::from_unix(1_800_000_000, 0).unwrap(),
            rows: &[],
            included: &included,
            excluded: &[],
        };
        let bare = Excerpts {
            file_name: "polywright-report-1.zip",
            crash: None,
            warnings: Vec::new(),
            display_scale: None,
        };
        let text = summary(&index, &bare);
        assert!(text.contains("PolyWright 0.1.0 (development build), macOS aarch64\n"));
        assert!(text.contains("Attach `polywright-report-1.zip`"));
        assert!(text.contains("It holds: System info, PolyWright logs."));
        assert!(!text.contains("<details>"));
        let full = Excerpts {
            crash: Some("boom\nat main.rs:1:2".to_string()),
            warnings: vec!["x WARN y".to_string()],
            display_scale: Some("2"),
            ..bare
        };
        let text = summary(&index, &full);
        assert!(text.contains(", display scale 2"));
        assert!(
            text.contains("<summary>Latest crash</summary>\n\n```text\nboom\nat main.rs:1:2\n```")
        );
        assert!(text.contains("<summary>Recent warnings and errors</summary>"));
    }

    #[test]
    fn only_the_last_warnings_and_errors_are_quoted() {
        let mut log: Vec<String> = (0..15)
            .map(|n| format!("t  WARN polywright: w{n}"))
            .collect();
        log.push("t  INFO polywright: fine".to_string());
        log.push("t ERROR polywright: bad".to_string());
        let found = warnings(&log.join("\n"));
        assert_eq!(found.len(), MAX_WARNINGS);
        assert_eq!(found[0], "t  WARN polywright: w6");
        assert_eq!(found.last().unwrap(), "t ERROR polywright: bad");
        assert!(warnings("").is_empty());
    }
}
