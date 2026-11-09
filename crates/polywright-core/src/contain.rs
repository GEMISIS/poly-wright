//! Containing a bug in background work, so it can never take the app down.
//!
//! The services' threads handle one command, job or task at a time, each
//! through [`catch`]: a panic in it fails just that piece of work, as an
//! ordinary error the UI shows ([`bug`]), and the thread goes on to the
//! next. The crash recorder's panic hook still writes a report for it, and
//! marks it contained ([`containing`]), so the user can tell a bug
//! PolyWright recovered from from one that ended it.
//!
//! The release profile unwinds (`panic = "abort"` is deliberately not set),
//! which is what makes this possible. One thing still aborts: a panic in a
//! destructor while unwinding. Values whose drop can panic (egui's texture
//! deltas, in a debug build) are cleared on every way out of the code that
//! holds them, a panic included.

use std::any::Any;
use std::cell::Cell;
use std::fmt::{self, Debug};
use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::worker::with_details;

thread_local! {
    /// How many [`catch`]es this thread is inside.
    static DEPTH: Cell<usize> = const { Cell::new(0) };
}

/// Run `work`, turning a panic in it into an error: what the panic said.
///
/// Whatever `work` was changing is left as the panic left it; callers only
/// use this where that state is either thrown away or kept behind locks
/// that tolerate poisoning.
pub fn catch<T>(work: impl FnOnce() -> T) -> Result<T, String> {
    DEPTH.with(|depth| depth.set(depth.get() + 1));
    let caught = catch_unwind(AssertUnwindSafe(work));
    DEPTH.with(|depth| depth.set(depth.get() - 1));
    caught.map_err(|payload| message(payload.as_ref()))
}

/// Whether a panic on this thread now would be caught by a [`catch`]: the
/// panic hook asks, as the panic starts.
pub fn containing() -> bool {
    DEPTH.with(Cell::get) > 0
}

/// What a panic's `payload` says: its text, or that it said nothing.
pub fn message(payload: &(dyn Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic with no message".to_string())
}

/// What `value`, a command, asks for, in plain words from its name:
/// `send message` for `Command::SendMessage { .. }`. Only the name is read,
/// never what it carries (a key, a file's text).
pub fn named(value: &impl Debug) -> String {
    let mut name = Name(String::new());
    // Stops at the first character after the name, so the rest is never
    // formatted.
    let _ = fmt::write(&mut name, format_args!("{value:?}"));
    let mut words = String::new();
    for c in name.0.chars() {
        if c.is_uppercase() && !words.is_empty() {
            words.push(' ');
        }
        words.extend(c.to_lowercase());
    }
    words
}

/// Collects a value's `Debug` text up to the end of its leading name.
struct Name(String);

impl fmt::Write for Name {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let rest = text.trim_start_matches(char::is_alphanumeric);
        self.0.push_str(text.strip_suffix(rest).unwrap_or_default());
        match rest.is_empty() {
            true => Ok(()),
            false => Err(fmt::Error),
        }
    }
}

/// What the user is told when PolyWright hit a bug while `doing` something
/// ("opening the file"), with what the panic said, `panic`, behind Details.
pub fn bug(doing: &str, panic: &str) -> String {
    let plain = format!(
        "PolyWright hit a bug while {doing}, and stopped just that. A crash report was \
         saved: Help > Report a Bug… can include it."
    );
    with_details(&plain, panic)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker::split_details;

    #[test]
    fn a_panic_is_caught_as_its_message_and_the_thread_goes_on() {
        assert_eq!(catch(|| 7), Ok(7));
        assert!(!containing());
        let caught = catch(|| -> u8 {
            assert!(containing());
            panic!("the {} broke", "widget")
        });
        assert_eq!(caught, Err("the widget broke".to_string()));
        assert!(!containing());
        let caught = catch(|| std::panic::panic_any(3_u8));
        assert_eq!(caught, Err("a panic with no message".to_string()));
        assert_eq!(message(&"plain"), "plain");
    }

    #[test]
    fn a_command_is_named_in_plain_words_from_its_name_alone() {
        use crate::{ActivityId, Command, Secret};
        assert_eq!(named(&Command::LoadSummary), "load summary");
        assert_eq!(named(&Command::Cancel(ActivityId(3))), "cancel");
        let key = Command::StoreProviderKey {
            provider: "openrouter".to_string(),
            key: Secret::new("sk-not-shown".to_string()),
        };
        assert_eq!(named(&key), "store provider key");
    }

    #[test]
    fn a_bug_says_what_was_being_done_and_keeps_the_panic_behind_details() {
        let text = bug("opening the file", "index out of bounds");
        let (plain, details) = split_details(&text);
        assert!(plain.contains("while opening the file"), "{plain}");
        assert!(plain.contains("crash report was saved"), "{plain}");
        assert_eq!(details, Some("index out of bounds"));
    }
}
