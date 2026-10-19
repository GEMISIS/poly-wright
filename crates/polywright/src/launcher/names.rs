//! Checking a new project's name, which is also its folder's name.

/// The longest project name, in characters.
pub const MAX_NAME_CHARS: usize = 80;

/// Characters no folder name may hold on at least one of the systems
/// PolyWright runs on, besides control characters. A project folder is often
/// shared between a Mac, a Windows PC and a Linux machine.
const FORBIDDEN: &str = "/\\:*?\"<>|";

/// Why a project name was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameProblem {
    /// Nothing but spaces, or nothing at all.
    Empty,
    /// More than [`MAX_NAME_CHARS`] characters.
    TooLong,
    /// A path separator, or a character a folder name cannot hold.
    BadCharacter,
    /// `.`, or a name with `..` in it, which would reach outside the parent folder.
    Dots,
}

impl NameProblem {
    /// What to tell the user, in plain words.
    pub fn message(self) -> &'static str {
        match self {
            Self::Empty => "Give the project a name.",
            Self::TooLong => "Project names can be at most 80 characters.",
            Self::BadCharacter => {
                "A project name can't contain slashes or characters like : * ? \" < > |."
            }
            Self::Dots => "A project name can't be \".\" or contain \"..\".",
        }
    }
}

/// The folder name for the project name `raw`, trimmed, or what is wrong with it.
pub fn check_name(raw: &str) -> Result<&str, NameProblem> {
    let name = raw.trim();
    if name.is_empty() {
        Err(NameProblem::Empty)
    } else if name.chars().count() > MAX_NAME_CHARS {
        Err(NameProblem::TooLong)
    } else if name
        .chars()
        .any(|c| c.is_control() || FORBIDDEN.contains(c))
    {
        Err(NameProblem::BadCharacter)
    } else if name == "." || name.contains("..") {
        Err(NameProblem::Dots)
    } else {
        Ok(name)
    }
}

#[cfg(test)]
mod tests;
