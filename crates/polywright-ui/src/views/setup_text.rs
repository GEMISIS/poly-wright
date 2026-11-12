//! What the setup card says once setting a project up is over, or while
//! it is paused, as plain text: the card's heading draws these words, and
//! `polywright chat` prints them when setting up ends or is read back, so
//! the same standing reads the same wherever it is seen.

/// The card's tag once setting up is over with every step done.
pub const WORKSPACE_READY: &str = "workspace ready";

/// The card's tag once setting up is over with a step that failed.
pub const READY_WITH_GAPS: &str = "ready, with gaps";

/// What a paused setup's note opens with.
const CLOSED: &str = "PolyWright closed before setting up was over. ";

/// What the card's subtitle says while setting up is paused: read back,
/// it came to a step that had not started, which only the user starts.
/// `running` while a step that was already running carries on.
pub fn paused_note(running: bool) -> &'static str {
    if running {
        "PolyWright closed before setting up was over. What was already running \
         carries on; nothing new starts until you continue."
    } else {
        "PolyWright closed before setting up was over. Nothing new starts until \
         you continue."
    }
}

/// [`paused_note`] past its opening: what is said beside "Setting up is
/// paused" where that heads it, as in the workspace's strip.
pub fn paused_rest(running: bool) -> &'static str {
    let note = paused_note(running);
    note.strip_prefix(CLOSED).unwrap_or(note)
}

/// What the card's subtitle says when some steps failed.
pub const SOME_FAILED: &str = "Some steps didn’t finish. The project still opens, and the \
    Project Agent can pick them up from there.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rest_of_a_paused_note_is_the_note_past_its_opening() {
        for running in [false, true] {
            let rest = paused_rest(running);
            assert_eq!(format!("{CLOSED}{rest}"), paused_note(running));
        }
        assert_eq!(paused_rest(false), "Nothing new starts until you continue.");
        assert!(paused_rest(true).starts_with("What was already running carries on;"));
    }
}
