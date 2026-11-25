use polywright_backend::{AttachmentContent, TaskAttachment};

use super::{REFERENCE, Role, Roles, SIBLING};
use crate::tests::kinds::key;

/// A file of the type `mime`, captioned `caption`.
fn file(caption: Option<&str>, mime: &str) -> TaskAttachment {
    TaskAttachment {
        name: "file".to_owned(),
        content: AttachmentContent::Path("file".to_owned()),
        mime: mime.to_owned(),
        sha256: None,
        region: None,
        caption: caption.map(str::to_owned),
    }
}

/// The live task: "A Real Conversation" drawn with two frames already
/// made (one of another beat) and its own beat's links.
fn live() -> Roles {
    let target = key("frame/a-real-conversation");
    let handed = [
        target.clone(),
        key("frame/to-the-porch"),
        key("frame/see-you-tomorrow"),
        key("character/nia"),
    ];
    let linked = [
        key("beat/a-friend"),
        key("character/nia"),
        key("frame/to-the-porch"),
        target.clone(),
    ];
    Roles::of(Some(&target), &handed, &linked)
}

#[test]
fn an_item_of_the_target_s_kind_is_a_sibling_and_what_is_linked_a_reference() {
    let roles = live();
    assert_eq!(
        roles.siblings(),
        [&key("frame/see-you-tomorrow"), &key("frame/to-the-porch")]
    );
    assert_eq!(
        roles.of_role(Role::Reference),
        [&key("beat/a-friend"), &key("character/nia")]
    );
    // The target is nothing to itself, and a task that fills no item
    // makes nothing of what it is handed.
    assert!(!roles.held.contains_key(&key("frame/a-real-conversation")));
    let none = Roles::of(None, &[key("frame/a")], &[key("character/nia")]);
    assert_eq!(none, Roles::default());
}

#[test]
fn each_picture_s_caption_says_what_its_item_is() {
    let roles = live();
    let mut files = vec![
        file(Some("frame/to-the-porch: its picture"), "image/png"),
        file(Some("character/nia: its reference"), "image/webp"),
        file(Some("frame/a-real-conversation: its picture"), "image/png"),
        // An item whose key begins another's is not that item.
        file(Some("frame/to-the-porch-2: its picture"), "image/png"),
        // Only pictures are said, and only those captioned.
        file(Some("frame/to-the-porch: its notes"), "text/markdown"),
        file(None, "image/png"),
    ];
    roles.caption(&mut files);
    let said: Vec<Option<String>> = files.into_iter().map(|file| file.caption).collect();
    assert_eq!(
        said,
        [
            Some(format!("{SIBLING}: frame/to-the-porch: its picture")),
            Some(format!("{REFERENCE}: character/nia: its reference")),
            Some("frame/a-real-conversation: its picture".to_owned()),
            Some("frame/to-the-porch-2: its picture".to_owned()),
            Some("frame/to-the-porch: its notes".to_owned()),
            None,
        ]
    );
    assert_eq!(
        SIBLING,
        "already made, for continuity only, never to be drawn again"
    );
    assert_eq!(REFERENCE, "reference, keep to its look");
}

#[test]
fn the_items_text_says_which_pieces_are_already_made() {
    let mut text = "- frame/a-real-conversation\n".to_owned();
    live().say(&mut text);
    assert_eq!(
        text,
        "- frame/a-real-conversation\n\
         Already made, each another frame like frame/a-real-conversation: \
         frame/see-you-tomorrow, frame/to-the-porch. They show what is already drawn, for \
         continuity only. frame/a-real-conversation is a picture of its own, from its own \
         fields: never one of them again, nor the same composition.\n"
    );
    // References alone, the target alone, and no target: nothing is said.
    let target = key("frame/a");
    let mut text = String::new();
    Roles::of(Some(&target), &[], &[key("character/nia")]).say(&mut text);
    Roles::of(Some(&target), std::slice::from_ref(&target), &[]).say(&mut text);
    Roles::default().say(&mut text);
    assert_eq!(text, "");
}
