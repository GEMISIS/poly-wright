//! The worker protocol's word for a choice still open: a kind with pieces
//! whose component nobody chose ([`UndecidedKind`]).
//!
//! A piece of a kind is shown by a component (a long text as a plain
//! area, a document, code or a diagram). When more than one can show its
//! data and none was chosen, the piece is drawn by the general one until
//! the user asks for the choice to be made
//! ([`super::Command::DecideKind`]); the worker says which kinds have
//! such pieces ([`super::Event::Undecided`]) so a panel's menu and the
//! chat can offer it.

/// A kind with pieces nobody chose a component for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndecidedKind {
    /// The kind's id.
    pub kind: String,
    /// The kind's name, as a person reads it.
    pub name: String,
    /// The pieces, by name, in the kind's order.
    pub pieces: Vec<String>,
    /// The panels kept as arrangements that show the kind, by id.
    pub panels: Vec<String>,
}

impl UndecidedKind {
    /// What the action that chooses them is called: "Choose how 2 pieces
    /// are shown".
    pub fn action(&self) -> String {
        match self.pieces.len() {
            1 => "Choose how 1 piece is shown".to_string(),
            count => format!("Choose how {count} pieces are shown"),
        }
    }

    /// What is said while they are chosen: "Choosing how 2 pieces of Beat
    /// are shown".
    pub fn doing(&self) -> String {
        match self.pieces.len() {
            1 => format!("Choosing how 1 piece of {} is shown", self.name),
            count => format!("Choosing how {count} pieces of {} are shown", self.name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_action_counts_the_pieces() {
        let mut kind = UndecidedKind {
            kind: "beat".to_string(),
            name: "Beat".to_string(),
            pieces: vec!["screenplay".to_string()],
            panels: Vec::new(),
        };
        assert_eq!(kind.action(), "Choose how 1 piece is shown");
        assert_eq!(kind.doing(), "Choosing how 1 piece of Beat is shown");
        kind.pieces.push("summary".to_string());
        assert_eq!(kind.action(), "Choose how 2 pieces are shown");
        assert_eq!(kind.doing(), "Choosing how 2 pieces of Beat are shown");
    }
}
