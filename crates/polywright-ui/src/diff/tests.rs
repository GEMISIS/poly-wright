use super::*;

fn line(kind: LineKind, text: &str) -> DiffLine {
    DiffLine {
        kind,
        text: text.to_string(),
    }
}

const DIFF: &str = "diff --git a/app.js b/app.js
index 1..2 100644
--- a/app.js
+++ b/app.js
@@ -1,3 +1,3 @@
 keep
-\told
+new
--- removed dashes
+++ added pluses
\\ No newline at end of file
diff --git a/b/c.txt b/b/c.txt
@@ -0,0 +1 @@
+x
";

#[test]
fn lines_are_classified_by_where_they_sit() {
    assert_eq!(
        parse(DIFF),
        [
            line(LineKind::File, "app.js"),
            line(LineKind::Meta, "index 1..2 100644"),
            line(LineKind::Meta, "--- a/app.js"),
            line(LineKind::Meta, "+++ b/app.js"),
            line(LineKind::Hunk, "@@ -1,3 +1,3 @@"),
            line(LineKind::Context, " keep"),
            line(LineKind::Removed, "-    old"),
            line(LineKind::Added, "+new"),
            line(LineKind::Removed, "--- removed dashes"),
            line(LineKind::Added, "+++ added pluses"),
            line(LineKind::Meta, "\\ No newline at end of file"),
            line(LineKind::File, "b/c.txt"),
            line(LineKind::Hunk, "@@ -0,0 +1 @@"),
            line(LineKind::Added, "+x"),
        ]
    );
}

#[test]
fn an_empty_line_in_a_hunk_is_context() {
    assert_eq!(
        parse("@@ -1 +1 @@\n\n"),
        [
            line(LineKind::Hunk, "@@ -1 +1 @@"),
            line(LineKind::Context, "")
        ]
    );
}

#[test]
fn a_file_line_that_cannot_be_split_is_shown_whole() {
    assert_eq!(
        parse("diff --git odd"),
        [line(LineKind::File, "diff --git odd")]
    );
}

#[test]
fn stats_count_files_and_lines() {
    let counted = stats(&parse(DIFF));
    assert_eq!(
        counted,
        DiffStats {
            files: 2,
            added: 3,
            removed: 2,
        }
    );
    assert_eq!(files_text(counted), "2 files changed");
    let one = DiffStats {
        files: 1,
        added: 0,
        removed: 4,
    };
    assert_eq!(files_text(one), "1 file changed");
    assert_eq!(stats(&[]), DiffStats::default());
}
