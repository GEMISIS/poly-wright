//! What the setup card says once setting a project up is over, as plain
//! text: the card's heading draws these words, and `polywright chat`
//! prints them when setting up ends or a finished setup is read back, so
//! the same end reads the same wherever it is seen.

/// The card's tag once setting up is over with every step done.
pub const WORKSPACE_READY: &str = "workspace ready";

/// The card's tag once setting up is over with a step that failed.
pub const READY_WITH_GAPS: &str = "ready, with gaps";

/// What the card's subtitle says when some steps failed.
pub const SOME_FAILED: &str = "Some steps didn’t finish. The project still opens, and the \
    Project Agent can pick them up from there.";
