use super::*;

#[test]
fn lines_keep_the_order_they_arrived_in_across_both_streams() {
    let mut log = LogTail::new();
    assert_eq!(log.text(), "");
    assert_eq!(log.changes(), 0);
    log.push(Stream::Out, "");
    assert_eq!(log.changes(), 0, "nothing arrived");
    log.push(Stream::Out, "configuring\n");
    log.push(Stream::Err, "warning: old flag\r\n");
    log.push(Stream::Out, "building\nlinking\n");
    log.push(Stream::Err, "error: no input files\n");
    assert_eq!(
        log.text(),
        "configuring\nwarning: old flag\nbuilding\nlinking\nerror: no input files"
    );
    assert_eq!(log.changes(), 4);
}

#[test]
fn an_open_line_shows_and_is_completed_when_the_rest_arrives() {
    let mut log = LogTail::new();
    log.push(Stream::Out, "[1/4] Build");
    log.push(Stream::Err, "warn");
    assert_eq!(log.text(), "[1/4] Build\nwarn");
    log.push(Stream::Err, "ing: slow\n");
    assert_eq!(log.text(), "warning: slow\n[1/4] Build");
    log.push(Stream::Out, "ing main\n[2/4]");
    assert_eq!(log.text(), "warning: slow\n[1/4] Building main\n[2/4]");
    // Its process ended: an open line is a line, and what comes next
    // starts on its own.
    log.ended();
    log.push(Stream::Out, "next step\n");
    assert_eq!(
        log.text(),
        "warning: slow\n[1/4] Building main\n[2/4]\nnext step"
    );
    let before = log.changes();
    log.ended();
    assert_eq!(log.changes(), before, "nothing was waiting");
}

#[test]
fn a_line_a_tool_redraws_shows_its_newest_drawing() {
    let mut log = LogTail::new();
    log.push(Stream::Out, "fetching\n 10%\r 20%");
    assert_eq!(log.text(), "fetching\n 20%");
    // A carriage return at the end of a read waits to know what it is.
    log.push(Stream::Out, "\r");
    assert_eq!(log.text(), "fetching\n 20%");
    log.push(Stream::Out, " 90%\r100%\r");
    assert_eq!(log.text(), "fetching\n100%");
    // Then the newline: kept as its last drawing.
    log.push(Stream::Out, "\ndone\r");
    assert_eq!(log.text(), "fetching\n100%\ndone");
    // A carriage return and a newline split across two reads end a line.
    log.push(Stream::Err, "warning: slow\r");
    log.push(Stream::Err, "\nnext");
    assert_eq!(log.text(), "fetching\n100%\nwarning: slow\ndone\nnext");
    // A carriage return at the very end of the run keeps the drawing.
    log.push(Stream::Out, "\r");
    log.ended();
    assert_eq!(log.text(), "fetching\n100%\nwarning: slow\ndone\nnext");
    // Two in a row start it again once, when something follows.
    log.push(Stream::Out, "y\r\r");
    assert!(log.text().ends_with("\nnext\ny"), "{}", log.text());
    log.push(Stream::Out, "x");
    assert!(log.text().ends_with("\nnext\nx"), "{}", log.text());
}

#[test]
fn it_keeps_the_last_lines() {
    let mut log = LogTail::new();
    for n in 0..MAX_LOG_LINES + 50 {
        log.push(Stream::Out, &format!("line {n}\n"));
    }
    log.push(Stream::Err, "partial");
    let text = log.text();
    assert_eq!(text.lines().count(), MAX_LOG_LINES);
    assert!(text.starts_with("line 51\n"), "{text}");
    assert!(text.ends_with("line 249\npartial"));
}

#[test]
fn it_keeps_its_bytes_bounded_however_long_a_line_runs() {
    let newlines = |text: &str| text.matches('\n').count();
    let mut log = LogTail::new();
    log.push(Stream::Out, "first\n");
    // A progress line that never ends keeps its newest bytes.
    for _ in 0..100 {
        log.push(Stream::Out, &".".repeat(8 * 1024));
    }
    log.push(Stream::Out, "done");
    let text = log.text();
    assert!(text.len() <= MAX_LOG_BYTES + newlines(&text));
    assert!(text.ends_with("...done"));
    // Both streams' long lines together stay within the bound.
    log.push(Stream::Err, &"e".repeat(MAX_LOG_BYTES));
    let text = log.text();
    assert!(text.len() <= MAX_LOG_BYTES + newlines(&text));
    assert!(!text.contains("first"), "the oldest line went");
    // A whole line of wide characters longer than the bound keeps its end,
    // from a character.
    let mut log = LogTail::new();
    let mut long = "é".repeat(MAX_LINE_BYTES);
    long.push_str("end\n");
    log.push(Stream::Out, &long);
    let text = log.text();
    assert!(text.len() <= MAX_LINE_BYTES);
    assert!(text.starts_with('é') && text.ends_with("éend"));
    // Open, too.
    let mut log = LogTail::new();
    log.push(Stream::Out, &"€".repeat(MAX_LINE_BYTES));
    let text = log.text();
    assert!(text.len() <= MAX_LINE_BYTES && text.starts_with('€'));
    // Many lines that each fit, but not all together, keep the newest.
    let mut log = LogTail::new();
    let line = format!("{}\n", "x".repeat(1000));
    for _ in 0..150 {
        log.push(Stream::Out, &line);
    }
    let text = log.text();
    assert!(text.len() <= MAX_LOG_BYTES + newlines(&text));
    assert_eq!(text.lines().count(), MAX_LOG_BYTES / 1000);
}
