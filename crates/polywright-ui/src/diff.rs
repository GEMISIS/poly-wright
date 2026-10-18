//! A unified diff, split into lines the Changes view can color.
//!
//! Classification follows `git diff`'s layout: a `diff --git` line starts a
//! file, the lines after it up to the first `@@` describe the file, and
//! inside a hunk the first character says whether a line was added, removed
//! or kept. Tracking the hunk is what tells a removed line that happens to
//! start with `--` from a file's `---` header.

/// What a diff line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LineKind {
    /// The start of a file: its text is the file's path.
    File,
    /// A file's header lines, such as `index ..` or `+++ b/app.js`.
    Meta,
    /// A hunk header, `@@ -1,3 +1,4 @@`.
    Hunk,
    /// An added line.
    Added,
    /// A removed line.
    Removed,
    /// An unchanged line shown for context.
    Context,
}

/// One line of a diff, ready to draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DiffLine {
    /// What it is.
    pub(crate) kind: LineKind,
    /// What to show: the line with tabs expanded, or a file's path.
    pub(crate) text: String,
}

/// How much a diff changes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct DiffStats {
    /// Files touched.
    pub(crate) files: usize,
    /// Lines added.
    pub(crate) added: usize,
    /// Lines removed.
    pub(crate) removed: usize,
}

/// Split `diff` into classified lines.
pub(crate) fn parse(diff: &str) -> Vec<DiffLine> {
    let mut in_hunk = false;
    diff.lines()
        .map(|line| {
            let kind = classify(line, &mut in_hunk);
            let text = match kind {
                LineKind::File => file_path(line),
                _ => line.replace('\t', "    "),
            };
            DiffLine { kind, text }
        })
        .collect()
}

/// What `line` is, given whether the lines before it opened a hunk.
fn classify(line: &str, in_hunk: &mut bool) -> LineKind {
    if line.starts_with("diff --git ") {
        *in_hunk = false;
        return LineKind::File;
    }
    if line.starts_with("@@") {
        *in_hunk = true;
        return LineKind::Hunk;
    }
    if !*in_hunk {
        return LineKind::Meta;
    }
    match line.chars().next() {
        Some('+') => LineKind::Added,
        Some('-') => LineKind::Removed,
        Some('\\') => LineKind::Meta,
        _ => LineKind::Context,
    }
}

/// The path a `diff --git a/<path> b/<path>` line names: the new side, or
/// the whole line when it cannot be split.
fn file_path(line: &str) -> String {
    match line.rsplit_once(" b/") {
        Some((_, path)) => path.to_string(),
        None => line.to_string(),
    }
}

/// Count the files and lines `lines` change.
pub(crate) fn stats(lines: &[DiffLine]) -> DiffStats {
    let mut stats = DiffStats::default();
    for line in lines {
        match line.kind {
            LineKind::File => stats.files += 1,
            LineKind::Added => stats.added += 1,
            LineKind::Removed => stats.removed += 1,
            LineKind::Meta | LineKind::Hunk | LineKind::Context => {}
        }
    }
    stats
}

/// `stats` in words, such as `2 files, +10 -3`.
pub(crate) fn stats_text(stats: DiffStats) -> String {
    let files = match stats.files {
        1 => "1 file".to_string(),
        n => format!("{n} files"),
    };
    format!("{files}, +{} -{}", stats.added, stats.removed)
}

#[cfg(test)]
mod tests;
