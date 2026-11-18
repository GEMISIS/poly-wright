use super::super::log::MAX_LOG_BYTES;
use super::super::{MAX_ERROR_LINES, error_lines};
use super::*;

/// Push `stdout` and `stderr` in reads of `size` bytes, turn about, and
/// finish.
fn streamed(stdout: &[u8], stderr: &[u8], fails_on: &[String], size: usize) -> Finished {
    let failed = fails_on.is_empty();
    let mut output = RunOutput::new(fails_on);
    let (mut out, mut err) = (stdout.chunks(size), stderr.chunks(size));
    loop {
        let (a, b) = (out.next(), err.next());
        if a.is_none() && b.is_none() {
            break;
        }
        output.push(Stream::Out, a.unwrap_or_default());
        output.push(Stream::Err, b.unwrap_or_default());
    }
    output.finish(failed)
}

/// What the whole text gives.
fn whole(stdout: &[u8], stderr: &[u8], fails_on: &[String]) -> (String, String, Vec<String>) {
    let (out, err) = (
        String::from_utf8_lossy(stdout),
        String::from_utf8_lossy(stderr),
    );
    let errors = error_lines(&out, &err, fails_on, fails_on.is_empty());
    (tail(&out), tail(&err), errors)
}

#[test]
fn the_streamed_result_is_what_the_whole_text_gives() {
    let early_errors: String = (0..3)
        .map(|n| format!("error: early {n}\n"))
        .chain((0..20_000).map(|n| format!("frame {n} drawn\n")))
        .collect();
    let many_errors: String = (0..50).map(|n| format!("ERROR: number {n}\n")).collect();
    let declared = vec!["FAILED".to_owned(), "panicked".to_owned()];
    let cases: Vec<(Vec<u8>, Vec<u8>, Vec<String>)> = vec![
        // Errors early in a long output the tail no longer holds.
        (
            b"starting\n".to_vec(),
            early_errors.clone().into_bytes(),
            vec![],
        ),
        (early_errors.clone().into_bytes(), b"".to_vec(), vec![]),
        (b"".to_vec(), many_errors.into_bytes(), vec![]),
        // What a command declares, on both streams: the output's first.
        (
            b"ok 1\nFAILED test b\nok 3\n".to_vec(),
            b"thread panicked at x\nFAILED in stderr\n".to_vec(),
            declared.clone(),
        ),
        // A character split across reads, no newline at the end.
        (
            "résumé\n".as_bytes().to_vec(),
            "  error: café crème".as_bytes().to_vec(),
            vec![],
        ),
        // A failed run whose last line is the reason; Windows line ends.
        (
            b"building\r\n".to_vec(),
            b"cmake: warning\r\n\r\nno such file: main.c\r\n  \n".to_vec(),
            vec![],
        ),
        // Bytes that are not text.
        (
            vec![0xff, 0xfe, b'\n', 0xe2, 0x82],
            vec![0x80, b'x'],
            vec![],
        ),
        // A line far longer than what is judged of it.
        (
            b"".to_vec(),
            format!("{}error: at the end\nerror: next\n", "x".repeat(10_000)).into_bytes(),
            vec![],
        ),
    ];
    for (stdout, stderr, fails_on) in cases {
        let (out, err, errors) = whole(&stdout, &stderr, &fails_on);
        for size in [1, 3, 7, 4096] {
            let finished = streamed(&stdout, &stderr, &fails_on, size);
            assert_eq!(finished.stdout, out, "size {size}");
            assert_eq!(finished.stderr, err, "size {size}");
            assert_eq!(finished.errors, errors, "size {size}");
        }
    }
    // The first case's errors are its first lines, gone from its tail.
    let (_, err, errors) = whole(b"", early_errors.as_bytes(), &[]);
    assert_eq!(errors.len(), 3);
    assert!(err.starts_with(CUT_NOTE) && !err.contains("early"));
    assert_eq!(
        whole(b"", b"x\nERROR: 1\n", &declared).2,
        Vec::<String>::new()
    );
    let (_, _, many) = whole(b"", "ERROR: x\n".repeat(30).as_bytes(), &[]);
    assert_eq!(many.len(), MAX_ERROR_LINES);
}

#[test]
fn a_character_split_across_reads_shows_whole_once_it_arrived() {
    let mut output = RunOutput::new(&[]);
    let bytes = "naïve".as_bytes();
    output.push(Stream::Out, &bytes[..3]);
    assert_eq!(output.log().text(), "na", "never half a character");
    output.push(Stream::Out, &bytes[3..]);
    assert_eq!(output.log().text(), "naïve");
    // One never completed is marked once it ends.
    output.push(Stream::Err, &[0xe2, 0x82]);
    assert_eq!(output.log().text(), "naïve");
    let finished = output.finish(false);
    assert_eq!(finished.log, "naïve\n\u{FFFD}");
    let mut decoder = Decoder::default();
    assert_eq!(decoder.finish(), "");
}

#[test]
fn a_run_that_prints_far_more_than_it_keeps_holds_no_more() {
    let mut output = RunOutput::new(&[]);
    let line = "Frame drawn in 16 ms, 3 sprites, ünïcödé\n".repeat(100);
    let junk: Vec<u8> = (0..100 * 1024).map(|n| [0xff, 0x80, 0xc3][n % 3]).collect();
    for _ in 0..2_000 {
        output.push(Stream::Out, line.as_bytes());
        output.push(Stream::Err, &junk[..8 * 1024]);
    }
    // What it holds stays bounded: each stream's end, its log and its
    // error lines.
    for at in 0..2 {
        assert!(output.tails[at].text.len() <= 2 * MAX_OUTPUT_BYTES + 3 * 8 * 1024);
        assert!(output.lines[at].line.len() <= MAX_SCANNED_BYTES);
    }
    // 100 KB of bytes that are not text keep the log within its bound.
    output.push(Stream::Err, &junk);
    let log = output.log().text();
    assert!(log.len() <= MAX_LOG_BYTES + log.matches('\n').count());
    let finished = output.finish(true);
    assert!(finished.stdout.len() <= MAX_OUTPUT_BYTES + CUT_NOTE.len());
    assert!(finished.stderr.len() <= MAX_OUTPUT_BYTES + CUT_NOTE.len());
    assert!(finished.stdout.starts_with(CUT_NOTE));
    assert!(finished.log.len() <= MAX_LOG_BYTES + finished.log.matches('\n').count());
    assert_eq!(finished.errors.len(), 1, "its last line, as it failed");
}

#[test]
fn a_step_that_ended_leaves_its_last_line_whole_in_the_log_only() {
    let mut output = RunOutput::new(&[]);
    output.push(Stream::Out, b"half");
    output.step_ended();
    output.push(Stream::Out, b"next\n");
    // The log starts the next step on its own line; the stream reads on,
    // as its whole text would.
    let finished = output.finish(false);
    assert_eq!(finished.log, "half\nnext");
    assert_eq!(finished.stdout, "halfnext\n");
}

#[test]
fn a_tail_cut_once_and_never_added_to_says_so() {
    let mut tail = StreamTail::default();
    tail.push(&"a".repeat(2 * MAX_OUTPUT_BYTES + 1));
    assert!(tail.cut && tail.text.len() == MAX_OUTPUT_BYTES);
    let text = tail.text();
    assert!(text.starts_with(CUT_NOTE));
    assert_eq!(text.len(), MAX_OUTPUT_BYTES + CUT_NOTE.len());
}
