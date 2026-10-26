use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use polywright_testkit::wait_until;

use super::*;

/// What `typed` came to, comparable.
fn shown(typed: &Typed) -> String {
    match typed {
        Typed::Line(line) => format!("line {line:?}"),
        Typed::End => "end".to_string(),
        Typed::Failed(error) => format!("failed: {error}"),
    }
}

/// The next thing `keyboard` hands over, polling until it has one.
fn ready(keyboard: &mut StdinKeyboard) -> Typed {
    let mut typed = None;
    wait_until("something typed", &mut || {
        typed = keyboard.next();
        typed.is_some()
    });
    typed.unwrap()
}

/// Everything a keyboard on `input` hands over, in order, waiting for each.
fn all_of(input: &'static [u8], wake: Repaint) -> Vec<String> {
    let mut keyboard = StdinKeyboard::spawn(Box::new(input), wake);
    let mut seen = Vec::new();
    loop {
        let typed = ready(&mut keyboard);
        let last = !format!("{typed:?}").starts_with("Line");
        seen.push(shown(&typed));
        if last {
            return seen;
        }
    }
}

#[test]
fn lines_arrive_in_order_then_the_end() {
    let wakes = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&wakes);
    let wake: Repaint = Arc::new(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    });
    assert_eq!(
        all_of(b"hello\n/tasks\n", wake),
        ["line \"hello\\n\"", "line \"/tasks\\n\"", "end"]
    );
    // One ring per thing handed over, each just after it.
    wait_until("three rings", &mut || wakes.load(Ordering::SeqCst) == 3);
}

#[test]
fn reading_stops_after_quit() {
    assert_eq!(
        all_of(b"hello\n /quit \nnever read\n", Arc::new(|| {})),
        ["line \"hello\\n\"", "line \" /quit \\n\"", "end"]
    );
}

#[test]
fn a_failed_read_is_handed_over_and_ends_reading() {
    assert_eq!(
        all_of(b"\xff\xfe\nnever read\n", Arc::new(|| {})),
        ["failed: stream did not contain valid UTF-8"]
    );
}

#[test]
fn once_the_reader_is_gone_the_input_has_ended() {
    let mut keyboard = StdinKeyboard::spawn(Box::new(&b""[..]), Arc::new(|| {}));
    assert_eq!(shown(&ready(&mut keyboard)), "end");
    // The reader has hung up: nothing more is typed, and it stays ended.
    assert!(keyboard.typed().is_none());
    assert_eq!(shown(&ready(&mut keyboard)), "end");
}

#[test]
fn what_was_typed_already_is_taken_without_waiting() {
    let (sender, lines) = mpsc::channel();
    let mut keyboard = StdinKeyboard { lines };
    assert!(keyboard.typed().is_none());
    assert!(keyboard.next().is_none(), "nothing typed at the prompt yet");
    sender.send(Typed::Line("/stop\n".to_string())).unwrap();
    assert_eq!(
        keyboard.typed().as_ref().map(shown).as_deref(),
        Some("line \"/stop\\n\"")
    );
}

#[test]
fn reading_stops_when_nobody_listens() {
    let (sender, lines) = mpsc::channel();
    drop(lines);
    let mut input = &b"first\nsecond\n"[..];
    let wakes = AtomicUsize::new(0);
    read_lines(&mut input, &sender, &|| {
        wakes.fetch_add(1, Ordering::SeqCst);
    });
    assert_eq!(input, b"second\n", "only the first line was read");
    assert_eq!(wakes.load(Ordering::SeqCst), 1);
}
