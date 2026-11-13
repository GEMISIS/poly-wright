//! What the setup card says once setting a project up is over, or while
//! it is paused, as plain text: the card's heading draws these words, and
//! `polywright chat` prints them when setting up ends or is read back, so
//! the same standing reads the same wherever it is seen.

use polywright_core::worker::SetupPause;

/// The card's tag once setting up is over with every step done.
pub const WORKSPACE_READY: &str = "workspace ready";

/// The card's tag once setting up is over with a step that failed.
pub const READY_WITH_GAPS: &str = "ready, with gaps";

/// How a setup read back opens its pause note.
const CLOSED: &str = "PolyWright closed before setting up was over. ";

/// How a setup whose starting setup didn't make it into the project
/// opens its pause note: what happened, which stays true once a kept copy
/// of it is landed.
const STOPPED: &str = "Setting up stopped before the project's commands: its starting setup \
    didn't make it into the project. ";

/// What a paused note says when nothing of setting up is still running.
const NOTHING_NEW: &str = "Nothing new starts until you continue.";

/// What a paused note says while a step that was already running carries
/// on.
const RUNNING_ON: &str = "What was already running carries on; nothing new starts until you \
    continue.";

/// What the card's subtitle says while setting up is paused, for `why`:
/// read back, it came to a step that had not started, which only the
/// user starts; or its starting setup didn't make it into the project, so
/// it stopped before the project's commands. `running` while a step that
/// was already running carries on.
pub fn paused_note(why: SetupPause, running: bool) -> String {
    let opening = match why {
        SetupPause::ReadBack => CLOSED,
        SetupPause::StartingSetup => STOPPED,
    };
    format!("{opening}{}", tail(running))
}

/// What is said beside "Setting up is paused" where that heads the note,
/// as in the workspace's strip: a read-back note past its opening, and
/// for a starting setup, why, in short, first.
pub fn paused_rest(why: SetupPause, running: bool) -> String {
    match why {
        SetupPause::ReadBack => tail(running).to_string(),
        SetupPause::StartingSetup => format!("{DID_NOT_LAND}{}", tail(running)),
    }
}

/// How a paused note ends: what still moves, and that nothing new starts.
fn tail(running: bool) -> &'static str {
    match running {
        true => RUNNING_ON,
        false => NOTHING_NEW,
    }
}

/// Why a setup paused for its starting setup, where "Setting up is
/// paused" heads it.
const DID_NOT_LAND: &str = "Its starting setup didn't make it into the project. ";

/// What the card's subtitle says when some steps failed.
pub const SOME_FAILED: &str = "Some steps didn’t finish. The project still opens, and the \
    Project Agent can pick them up from there.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_back_pause_says_polywright_closed_and_its_rest_drops_that() {
        let why = SetupPause::ReadBack;
        assert_eq!(
            paused_note(why, false),
            "PolyWright closed before setting up was over. Nothing new starts until you \
             continue."
        );
        assert_eq!(
            paused_note(why, true),
            "PolyWright closed before setting up was over. What was already running carries \
             on; nothing new starts until you continue."
        );
        assert_eq!(
            paused_rest(why, false),
            "Nothing new starts until you continue."
        );
        assert!(paused_rest(why, true).starts_with("What was already running carries on;"));
    }

    #[test]
    fn a_pause_for_the_starting_setup_says_what_happened_never_that_polywright_closed() {
        let why = SetupPause::StartingSetup;
        let stopped = "Setting up stopped before the project's commands: its starting setup \
                       didn't make it into the project.";
        assert_eq!(
            paused_note(why, false),
            format!("{stopped} Nothing new starts until you continue.")
        );
        assert_eq!(
            paused_note(why, true),
            format!(
                "{stopped} What was already running carries on; nothing new starts until you \
                 continue."
            )
        );
        // The strip keeps why, in short, first.
        assert_eq!(
            paused_rest(why, false),
            "Its starting setup didn't make it into the project. Nothing new starts until you \
             continue."
        );
        for running in [false, true] {
            assert!(!paused_note(why, running).contains("closed"));
            assert!(!paused_rest(why, running).contains("closed"));
        }
    }
}
