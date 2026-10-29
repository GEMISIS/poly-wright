//! How a task's changes reach the project: [`FsLander`], the real
//! [`Lander`](polywright_core::landing::Lander).
//!
//! Each task works in a private workspace, a copy of the project taken when
//! it starts, and its changes land on their own when it finishes. Nothing
//! here touches the project's own version control.
//!
//! # Where things live
//!
//! Everything is in PolyWright's data folder
//! ([`polywright_core::profile::Profile::landing_dir`]), one folder per
//! project ([`project_dir`]), never inside the project:
//!
//! ```text
//! <landing>/<project name>-<hash of its path>/
//!   work/<task>/        the task's workspace, where its agents work: the
//!                       folder Leviath's sidecar allows (`--workdir-root`)
//!   base/<task>/        the pristine copy it started from
//!   history/<task>.json what its landing changed, for History and undo
//!   blobs/<aa>/<sha256> the files' contents before and after, by hash
//! ```
//!
//! # Copying
//!
//! A workspace is copied file by file, copy-on-write where the filesystem
//! can (APFS, btrfs, XFS, ReFS, through `reflink-copy`) and a plain copy
//! otherwise. It leaves out what the project's ignore files leave out, read
//! the way git reads them (`.gitignore` whether or not the project uses git,
//! `.ignore`, nested ones), plus `.git` and PolyWright's own state
//! (`.polywright/conversations`, `tasks`, `worktrees` and `local`, except
//! `local/panels`, which holds panels kept on this machine), in any letter
//! case. Symbolic links are left out, and landing writes only regular files
//! in folders that stay inside the project, never through a link. The
//! landing folder is for the user alone (`0o700` on Unix).
//!
//! # Landing
//!
//! A file only the task changed is copied over; a text file both changed is
//! merged line by line ([`merge::reconcile`]), and an item's record by what
//! it holds, so two tasks filling different slots of one item both land
//! ([`merge::reconcile_at`]); anything else is a conflict
//! and nothing is written for it. Each file is written atomically, through
//! a temporary file beside it. What landed becomes the workspace's new
//! base, so a later landing (a panel landing as its builder finishes, then
//! the rest) lands only what is left. Every landing is recorded, with the
//! file's contents before and after, so it can be undone: a file nobody
//! changed since goes back as it was, and one changed since is merged back.
//! A file that holds the workspace's own path is left out, and stays there: it
//! is tool state generated in that copy, which works nowhere else. A
//! configure step's cache among them (`CMakeCache.txt`, `build.ninja`,
//! `config.status`) marks its folder as the tool's build tree, which stays
//! there whole.

pub mod merge;

mod bound;
mod history;
mod lander;
mod layout;
mod tree;

pub use bound::left_out_note;
pub use lander::FsLander;
pub use layout::{project_dir, work_root};
pub use tree::skips;
