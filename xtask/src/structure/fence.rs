//! The unsafe fence: inside the [`UNSAFE_EXCEPTIONS`] crates, unsafe code
//! lives only in [`UNSAFE_FILES`].
//!
//! Those crates leave `unsafe_code` out of their lint tables, so the
//! compiler alone would let any of their files add `unsafe`. Every other
//! `.rs` file in them therefore opens with [`FORBID`], which no attribute
//! inside it can undo. A file that is the parent module of a listed one (the
//! crate root, or `dxgi.rs` above `dxgi/d3d11.rs`) can't: `forbid` reaches
//! every module under it. So a parent is read instead, and must not say
//! `unsafe` anywhere in its code (comments and literals aside).

use anyhow::Result;

use super::{UNSAFE_EXCEPTIONS, Within, char_literal_len, raw_string_hashes};
use crate::workspace::Member;

/// The files of the [`UNSAFE_EXCEPTIONS`] crates allowed unsafe code, each
/// an FFI boundary whose every unsafe block says why it is sound:
/// AVFoundation for video frames; the app view's GPU profiles on Linux
/// (dmabuf, Vulkan), Windows (D3D11) and macOS (IOSurface and Mach ports,
/// whose tests send real port rights); and each platform's producer.
pub const UNSAFE_FILES: &[&str] = &[
    "crates/media-frames/src/macos.rs",
    "crates/pipeui-sys/src/dmabuf.rs",
    "crates/pipeui-sys/src/dxgi/d3d11.rs",
    "crates/pipeui-sys/src/iosurface.rs",
    "crates/pipeui-sys/src/iosurface/mach.rs",
    "crates/pipeui-sys/src/iosurface/mach/tests.rs",
    "crates/pipeui-sys/src/producer/linux.rs",
    "crates/pipeui-sys/src/producer/macos.rs",
    "crates/pipeui-sys/src/producer/windows.rs",
];

/// The attribute every other file of those crates holds.
pub const FORBID: &str = "#![forbid(unsafe_code)]";

/// Every way the [`UNSAFE_EXCEPTIONS`] members in `members` break the
/// fence, given every walked `.rs` path in `paths` and a reader: a listed
/// file that isn't there, a parent of one that says `unsafe`, and any other
/// file without [`FORBID`].
pub fn unsafe_fence_gaps(
    members: &[Member],
    paths: &[String],
    read: &dyn Fn(&str) -> Result<String>,
) -> Result<Vec<String>> {
    let mut gaps = Vec::new();
    for member in members
        .iter()
        .filter(|m| UNSAFE_EXCEPTIONS.contains(&m.name.as_str()))
    {
        let inside = format!("{}/", member.path);
        let listed: Vec<&str> = UNSAFE_FILES
            .iter()
            .copied()
            .filter(|file| file.starts_with(&inside))
            .collect();
        for file in listed
            .iter()
            .filter(|file| !paths.iter().any(|p| p == *file))
        {
            gaps.push(format!(
                "{file} is listed in UNSAFE_FILES (xtask/src/structure/fence.rs) but isn't \
                 there; take it off the list"
            ));
        }
        for file in paths.iter().filter(|p| p.starts_with(&inside)) {
            if listed.contains(&file.as_str()) {
                continue;
            }
            let source = read(file)?;
            if parents_any(&member.path, file, &listed) {
                if says_unsafe(&source) {
                    gaps.push(format!(
                        "{file} has unsafe code, but only the files in UNSAFE_FILES \
                         (xtask/src/structure/fence.rs) may; it is their parent module, so \
                         it can't forbid unsafe_code, and it is read for `unsafe` instead. \
                         Move the unsafe code into a listed file."
                    ));
                }
            } else if !source.lines().any(|line| line.trim() == FORBID) {
                gaps.push(format!(
                    "{file} is in {}, a crate allowed unsafe code, but isn't one of its \
                     UNSAFE_FILES (xtask/src/structure/fence.rs): open it with `{FORBID}`",
                    member.name
                ));
            }
        }
    }
    Ok(gaps)
}

/// The module path of the file `file` in the member at `member`, as its
/// names from the crate root (`src/lib.rs` or `src/main.rs` is none,
/// `src/a/mod.rs` and `src/a.rs` are `a`); `None` outside `src/`.
fn module_path(member: &str, file: &str) -> Option<Vec<String>> {
    let rest = file
        .strip_prefix(member)?
        .strip_prefix("/src/")?
        .strip_suffix(".rs")?;
    let mut names: Vec<String> = rest.split('/').map(str::to_owned).collect();
    if names == ["lib"] || names == ["main"] || names.last().is_some_and(|last| last == "mod") {
        names.pop();
    }
    Some(names)
}

/// Whether `file` is the parent module, at any depth, of any of `listed`.
fn parents_any(member: &str, file: &str, listed: &[&str]) -> bool {
    let Some(parent) = module_path(member, file) else {
        return false;
    };
    listed.iter().any(|child| {
        module_path(member, child)
            .is_some_and(|child| child.len() > parent.len() && child.starts_with(&parent))
    })
}

/// Whether `source` says the keyword `unsafe` in its code: outside line
/// and block comments and string, raw-string and char literals, and not as
/// part of a longer word (`unsafe_code`).
pub fn says_unsafe(source: &str) -> bool {
    let chars: Vec<char> = source.chars().collect();
    let next = |at: usize| chars.get(at).copied();
    let mut within = Within::Code;
    let mut word = String::new();
    let mut i = 0;
    while let Some(ch) = next(i) {
        i += 1;
        match within {
            Within::BlockComment(depth) => {
                if ch == '*' && next(i) == Some('/') {
                    i += 1;
                    within = match depth {
                        1 => Within::Code,
                        _ => Within::BlockComment(depth - 1),
                    };
                } else if ch == '/' && next(i) == Some('*') {
                    i += 1;
                    within = Within::BlockComment(depth + 1);
                }
            }
            Within::Str => match ch {
                '\\' => i += 1,
                '"' => within = Within::Code,
                _ => {}
            },
            Within::RawStr(hashes) => {
                if ch == '"' && (i..i + hashes).all(|at| next(at) == Some('#')) {
                    i += hashes;
                    within = Within::Code;
                }
            }
            Within::Code => {
                let starts_raw = ch == 'r' && (word.is_empty() || word == "b");
                if let Some(hashes) = starts_raw.then(|| raw_string_hashes(&chars, i)).flatten() {
                    i += hashes + 1;
                    word.clear();
                    within = Within::RawStr(hashes);
                    continue;
                }
                if ch.is_alphanumeric() || ch == '_' {
                    word.push(ch);
                    continue;
                }
                if word == "unsafe" {
                    return true;
                }
                word.clear();
                match ch {
                    // The rest of the line is a comment.
                    '/' if next(i) == Some('/') => {
                        i = chars
                            .iter()
                            .skip(i)
                            .position(|c| *c == '\n')
                            .map_or(chars.len(), |at| i + at);
                    }
                    '/' if next(i) == Some('*') => {
                        i += 1;
                        within = Within::BlockComment(1);
                    }
                    '"' => within = Within::Str,
                    '\'' => i += char_literal_len(&chars, i),
                    _ => {}
                }
            }
        }
    }
    word == "unsafe"
}

#[cfg(test)]
mod tests;
