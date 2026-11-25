//! What each item handed to a task is to the item the task fills.
//!
//! Every picture a task was handed had one caption shape, `frame/a: its
//! picture`, whether it was a character's reference to keep to or another
//! frame drawn a minute ago. Live (2026-11-19) a storyboard artist asked
//! for "A Real Conversation" was shown "To the Porch", a frame already
//! made, for continuity, and handed the same picture back: nothing told it
//! a picture to match from a picture to move on from.
//!
//! The item graph says which is which, with no word from the agent:
//!
//! - an item the target links to, or that an item handed links to, is a
//!   **reference**: it shows how something looks, to keep to;
//! - another item of the target's own kind is a **sibling**: a piece like
//!   the one being made, already made. It shows what is already drawn.
//!
//! Each picture's caption says so ([`Roles::caption`]), and the `items`
//! text says which pieces are already made ([`Roles::say`]). What an agent makes of it is still its
//! own; a picture that comes back as its sibling again is found when it
//! lands ([`crate::outputs`]).

use std::collections::BTreeMap;
use std::fmt::Write as _;

use polywright_backend::TaskAttachment;
use polywright_core::item::{ItemKey, ItemRef};
use polywright_core::task::ItemPlan;

/// What an item handed to a task is to the item the task fills.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Role {
    /// It shows how something in the piece looks.
    Reference,
    /// It is a piece like the one being made, already made.
    Sibling,
}

/// How the caption of a reference's picture begins.
pub(crate) const REFERENCE: &str = "reference, keep to its look";

/// How the caption of a sibling's picture begins.
pub(crate) const SIBLING: &str = "already made, for continuity only, never to be drawn again";

/// What each item handed to a task is to its target.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Roles {
    /// The item the task fills.
    target: Option<ItemKey>,
    /// Each item that is something to it.
    held: BTreeMap<ItemKey, Role>,
}

impl Roles {
    /// What `handed` (the items a task names) and `linked` (the items its
    /// target or the items handed link to) are to `target`, the item the
    /// task fills: nothing when it fills none.
    pub(crate) fn of(target: Option<&ItemKey>, handed: &[ItemKey], linked: &[ItemKey]) -> Self {
        let Some(target) = target else {
            return Self::default();
        };
        let mut held = BTreeMap::new();
        for key in linked.iter().filter(|key| *key != target) {
            held.insert(key.clone(), Role::Reference);
        }
        // An item of the target's kind is a piece like it, whatever links
        // to it.
        for key in handed.iter().filter(|key| *key != target) {
            if key.kind == target.kind {
                held.insert(key.clone(), Role::Sibling);
            }
        }
        Self {
            target: Some(target.clone()),
            held,
        }
    }

    /// The siblings: the pieces like the target, already made.
    pub(crate) fn siblings(&self) -> Vec<&ItemKey> {
        self.of_role(Role::Sibling)
    }

    /// The items that are `role`, in order.
    fn of_role(&self, role: Role) -> Vec<&ItemKey> {
        let held = self.held.iter().filter(|(_, held)| **held == role);
        held.map(|(key, _)| key).collect()
    }

    /// Say on each picture of `files` what its item is to the target,
    /// before its caption (`<item>: its <slot>`).
    pub(crate) fn caption(&self, files: &mut [TaskAttachment]) {
        for file in files
            .iter_mut()
            .filter(|file| file.mime.starts_with("image/"))
        {
            let Some(caption) = &mut file.caption else {
                continue;
            };
            let role = self
                .held
                .iter()
                .find(|(key, _)| caption.starts_with(&format!("{key}: ")));
            let lead = match role {
                Some((_, Role::Reference)) => REFERENCE,
                Some((_, Role::Sibling)) => SIBLING,
                None => continue,
            };
            *caption = format!("{lead}: {caption}");
        }
    }

    /// Say in `text`, the task's items, which of the items handed are
    /// pieces like its target, already made, and what that means for the
    /// one being made: nothing when none is. (A reference is said where it
    /// is listed, through the link it comes by.)
    pub(crate) fn say(&self, text: &mut String) {
        let siblings = self.siblings().into_iter().map(ToString::to_string);
        let siblings: Vec<String> = siblings.collect();
        let Some(target) = self.target.as_ref().filter(|_| !siblings.is_empty()) else {
            return;
        };
        let kind = &target.kind;
        let _ = writeln!(
            text,
            "Already made, each another {kind} like {target}: {}. They show what is already \
             drawn, for continuity only. {target} is a picture of its own, from its own fields: \
             never one of them again, nor the same composition.",
            siblings.join(", ")
        );
    }
}

impl crate::service::Service {
    /// What the items a task names (`handed`), and those they link to
    /// (`linked`), are to the item `plan` fills, which its own links make
    /// references too ([`Roles::of`]). Only an item handed that has a file
    /// is a piece already made.
    pub(crate) fn roles(
        &self,
        plan: Option<&ItemPlan>,
        handed: &[ItemKey],
        linked: &[ItemKey],
    ) -> Roles {
        let target = plan.and_then(|plan| plan.target.as_ref());
        let own = target.and_then(|key| self.item(key).ok().flatten());
        let own = own.iter().flat_map(|item| &item.refs).map(ItemRef::key);
        let linked: Vec<ItemKey> = linked.iter().cloned().chain(own).collect();
        let made = |key: &&ItemKey| {
            let item = self.item(key).ok().flatten();
            item.is_some_and(|item| !item.parts.is_empty())
        };
        let handed: Vec<ItemKey> = handed.iter().filter(made).cloned().collect();
        Roles::of(target, &handed, &linked)
    }
}

#[cfg(test)]
mod tests;
