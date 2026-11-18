//! What the media editor's work says: to the Project Agent, to the user,
//! and to the model that makes the change.

use leviath_core::mime::MimeType;
use polywright_agents::MEDIA_EDITOR_ID;
use polywright_core::capability::medium;
use polywright_core::conversation::{FileContext, FilePart};

use super::EditFile;
use crate::mend::RepairDiff;

/// What the picture attached for a change of `path` is, when it is the
/// file enlarged `by` times ([`crate::outputs::enlarged`]): said to the
/// model that makes the change, and on the attachment.
pub(crate) fn enlarged(path: &str, by: u32) -> String {
    format!(
        "The attached picture is {path} as it is now, enlarged {by} times: each square is one \
         pixel of the real picture, so keep the squares' grid."
    )
}

/// Why `path`, the sheet of `part`'s animated part, is not the media
/// editor's, and who changes it: one of `makers`, the agents that make
/// the part, dispatched with the change, which redraws each frame from
/// the one it has, `cost` saying how many pictures that draws; or, with
/// no maker, that none of the project's agents makes it and one can be
/// created.
pub(crate) fn by_maker(
    path: &str,
    FilePart { item, slot }: &FilePart,
    makers: &[String],
    cost: Option<String>,
) -> String {
    let what = format!(
        "{path} is the sheet of `{item}`'s `{slot}`, its frames laid out in one picture, so the \
         media editor never changes it as a whole: a change to it is made by the agent that \
         makes that part"
    );
    if makers.is_empty() {
        return format!(
            "{what}, which redraws each frame from the one it has, and no agent of this project \
             makes it. Tell the user so, and that an agent can be created to make it; dispatch \
             nothing for it now."
        );
    }
    let named: Vec<String> = makers.iter().map(|maker| format!("`{maker}`")).collect();
    let who = named.join(" or ");
    let cost = cost.map_or_else(String::new, |cost| {
        format!(" A change of all of it {cost}.")
    });
    format!(
        "{what}, {who}, which redraws its key pose from the one it has, then each frame from the \
         frame it has, with the change. Dispatch {who} with `target` set to `{item}`, `slot` set \
         to `{slot}`, the change in `task`, and `animation` set to {{\"change\": true}}; add \
         `state`, and `frame`, to change only those.{cost}"
    )
}

/// What the agent that makes a part can do for a change of one of its
/// files the media editor stopped short on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Redo {
    /// Make a still part again from the item's fields: a new picture.
    Still,
    /// Redraw an animated part's frames from the ones it has.
    Frames,
    /// Redraw one frame of an animated part, by state and number, from the
    /// one it has.
    Frame(String, u32),
}

/// The answer that offers `maker`, the agent that makes `part`, doing
/// `redo` with the change, said so the user knows what they pick and the
/// Project Agent how to dispatch it.
pub(crate) fn remake(maker: &str, FilePart { item, slot }: &FilePart, redo: &Redo) -> String {
    match redo {
        Redo::Still => format!(
            "Have {maker} make {item}'s {slot} again from the item's fields, asking for the \
             change: a new picture, not this one changed."
        ),
        Redo::Frames => format!(
            "Have {maker}, which makes {item}'s {slot}, redraw its frames from the ones it has, \
             with the change: dispatch it with `target`, `slot` and `animation` \
             {{\"change\": true}}."
        ),
        Redo::Frame(state, n) => format!(
            "Have {maker}, which makes {item}'s {slot}, redraw its {state} frame {n} from the \
             one it has, with the change: dispatch it with `target`, `slot` and `animation` \
             {{\"change\": true, \"state\": \"{state}\", \"frame\": {n}}}."
        ),
    }
}

/// What can be done about `item`'s `slot` once the media editor's change
/// of it stopped short, each something PolyWright carries out from a
/// reply: what the agent that makes the part can do with the change
/// (`remade`, [`remake`]), when one does; the change asked for
/// differently; or left as it is. Never a value of the item's spec: an
/// editor makes nothing from them.
pub(crate) fn editor_answers(item: &str, slot: &str, remade: Option<&str>) -> String {
    let mut offered: Vec<String> = remade.map(str::to_owned).into_iter().collect();
    offered.push(format!(
        "Ask for the change differently: have {MEDIA_EDITOR_ID} change {item}'s {slot} again \
         with a changed request."
    ));
    offered.push(format!(
        "Leave it: nothing more is done, and {item}'s {slot} stays as it is."
    ));
    format!(
        "What can be done, each carried out from a reply, and nothing else:\n- {}",
        offered.join("\n- ")
    )
}

/// What a dispatch of the media editor with no file is told.
pub(crate) const NO_FILE: &str = "The media editor changes one picture, sound or video in \
    place: name it in `file`, by its path from the project root. It never makes a new file: \
    for that, dispatch the agent that makes it.";

/// What a start of the media editor as it ships, with no file's graph, is
/// told: a panel's button, say.
pub(crate) const NOT_ITS_GRAPH: &str = "The media editor runs only on one file a request names, \
    its models picked for that file: ask the Project Agent to change the file instead.";

/// Why the media editor's task runs inline, as its record says.
pub(crate) const PER_FILE: &str = "its graph and models are made for the file it changes";

/// That PolyWright can't vouch for `model` editing files of `mime`'s
/// medium.
pub(crate) fn unverified(model: &str, mime: &str) -> String {
    format!(
        "PolyWright can't confirm {model} is made for editing {} files; it is the only model \
         set up that might do it.",
        medium(mime)
    )
}

/// Why `path` can't be changed: the project's ignore files leave it out.
pub(crate) fn ignored(path: &str) -> String {
    format!(
        "{path} is left out by the project's ignore files, so PolyWright can't change it in \
         place and keep the change in History. Nothing ran."
    )
}

/// What the Project Agent is told of a file the ignore files leave out.
pub(crate) fn ignored_line() -> &'static str {
    "The project's ignore files leave it out, so no agent can change it in place and keep \
     the change in History: tell the user so, and dispatch nothing for it."
}

/// Why `path` can't be changed: it is a picture that moves.
pub(crate) fn animated(path: &str) -> String {
    format!(
        "{path} is an animated picture: the models that change pictures answer with one still \
         frame, so changing it would lose its animation. Nothing ran."
    )
}

/// What the Project Agent is told of a picture that moves.
pub(crate) fn animated_line() -> &'static str {
    "It is an animated picture: the models that change pictures answer with one still frame, \
     so changing it would lose its animation. Tell the user so, and dispatch nothing for it."
}

/// Why `path` can't be read as a file.
pub(crate) fn unreadable(path: &str, error: &std::io::Error) -> String {
    format!(
        "PolyWright couldn't read {path} as a file ({error}): name the one picture, sound or \
         video to change."
    )
}

/// Why `path`, of the type `mime`, is not the media editor's.
pub(crate) fn text(path: &str, mime: &MimeType) -> String {
    format!(
        "{path} is {mime}, which is text: the media editor changes pictures, sounds and videos \
         only. Dispatch the coder, or the agent that writes it, to change it."
    )
}

/// What a dispatch no model can run is told: nothing ran, and where its
/// needs stand (`status`).
pub(crate) fn unmet(file: &EditFile, status: &str) -> String {
    format!(
        "Nothing ran: no model the user has set up can change {} files in place, so {} is as \
         it was. {status}",
        file.mime, file.path
    )
}

/// Why a repair can't run: no model set up edits `mime` files now.
pub(crate) fn no_model_now(mime: &str) -> String {
    format!("no model set up can change {mime} files in place any more")
}

/// The rest of the Project Agent's line about `file`, of the type `mime`,
/// which the media editor changes in place: for a part, which part, and
/// that making it again is its maker's work; then whom to dispatch for a
/// change, or, when `found` says no model set up edits it, that nothing
/// runs and the user is offered one.
pub(crate) fn routed(file: &FileContext, mime: &str, found: Option<bool>) -> String {
    let path = &file.path;
    let of = file.part.as_ref().map_or_else(String::new, |part| {
        format!(
            " It is the `{}` part of `{}`. A change to it that keeps the rest is the media \
             editor's, whether or not an agent makes that part; making it again, from the \
             item's fields or new ones, is the work of the agent that makes it, with `target` \
             and `slot`. Tell them apart by what the user asks, and dispatch the agent they \
             name when they name one.",
            part.slot, part.item
        )
    });
    let lands = match file.part {
        Some(_) => "it changes the file in place, and the item's part with it",
        None => "it changes the file in place",
    };
    match found {
        Some(false) => format!(
            "{of} No model the user has set up can change {mime} files in place. When they ask \
             for a change, dispatch `{MEDIA_EDITOR_ID}` with `file` set to `{path}` anyway: \
             nothing runs, and PolyWright tells them so and offers to connect a provider whose \
             model can."
        ),
        _ => format!(
            "{of} To change it and keep the rest, dispatch `{MEDIA_EDITOR_ID}` with `file` set \
             to `{path}`, and what to change in `task`: {lands}."
        ),
    }
}

/// The brief of a repair of what the media editor made, the one prompt its
/// model reads: what the change was asked as, then each way the last one
/// fell short, as a person would say it, with no field names.
pub(crate) fn repair_brief(asked: &str, diffs: &[RepairDiff]) -> String {
    let short: Vec<String> = diffs
        .iter()
        .map(|diff| {
            format!(
                "it must be {}, and it came back {}",
                diff.expected, diff.found
            )
        })
        .collect();
    format!(
        "{}\n\nThe last change fell short: {}. Make the change again so it holds, and keep \
         everything else as it is.",
        asked.trim(),
        short.join("; ")
    )
}
