//! The shell's panels and the views its central area can show.

pub(crate) mod nav;
pub(crate) mod overview;
pub(crate) mod top_bar;

/// A view the central area can show, listed in the left panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ViewId {
    /// The project at a glance.
    Overview,
}

impl ViewId {
    /// Every view, in the order the left panel lists them.
    pub(crate) const ALL: [Self; 1] = [Self::Overview];

    /// The name the left panel shows.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
        }
    }
}

#[cfg(test)]
mod tests;
