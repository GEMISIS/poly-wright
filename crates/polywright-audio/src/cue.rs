//! The cues the shell can play.

/// A short sound that acknowledges something the user did or something that
/// happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cue {
    /// A button press.
    Click,
    /// A toggle switched on.
    ToggleOn,
    /// A toggle switched off.
    ToggleOff,
    /// A confirmation, such as a choice being accepted.
    Confirm,
    /// Something failed.
    Error,
    /// A piece of background work finished.
    Done,
}

impl Cue {
    /// Every cue, in a stable order.
    pub const ALL: [Self; 6] = [
        Self::Click,
        Self::ToggleOn,
        Self::ToggleOff,
        Self::Confirm,
        Self::Error,
        Self::Done,
    ];

    /// A human-readable name, used by the debug window's cue buttons.
    pub fn label(self) -> &'static str {
        match self {
            Self::Click => "Click",
            Self::ToggleOn => "Toggle on",
            Self::ToggleOff => "Toggle off",
            Self::Confirm => "Confirm",
            Self::Error => "Error",
            Self::Done => "Done",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_lists_every_cue_once_in_a_stable_order() {
        assert_eq!(
            Cue::ALL,
            [
                Cue::Click,
                Cue::ToggleOn,
                Cue::ToggleOff,
                Cue::Confirm,
                Cue::Error,
                Cue::Done,
            ]
        );
    }

    #[test]
    fn labels_are_human_readable() {
        assert_eq!(
            Cue::ALL.map(Cue::label),
            [
                "Click",
                "Toggle on",
                "Toggle off",
                "Confirm",
                "Error",
                "Done"
            ]
        );
    }
}
