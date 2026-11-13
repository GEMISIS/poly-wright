use super::*;

#[test]
fn only_a_picture_a_timeline_or_a_frame_is_asked_of_the_file() {
    let at = |command: PanelCommand| ask_of(&command);
    let (panel, item, slot) = (FILE_PANEL.to_owned(), ITEM.to_owned(), SLOT.to_owned());
    let picture = PanelCommand::LoadPicture {
        panel: panel.clone(),
        item: item.clone(),
        slot: slot.clone(),
        sha256: None,
    };
    assert_eq!(at(picture), Some(FileAsk::Picture));
    let track = PanelCommand::LoadTrack {
        panel: panel.clone(),
        item: item.clone(),
        slot: slot.clone(),
        sha256: None,
    };
    assert_eq!(at(track), Some(FileAsk::Track));
    let frame = PanelCommand::LoadFrame {
        panel: panel.clone(),
        item: item.clone(),
        slot: slot.clone(),
        at_ms: 1_500,
        sha256: None,
    };
    assert_eq!(at(frame), Some(FileAsk::Frame(1_500)));
    // A file has no working copy, so no layer of one is asked for.
    let layer = PanelCommand::LoadLayer {
        panel,
        item,
        slot,
        layer: "ink".to_owned(),
    };
    assert_eq!(at(layer), None);
}

#[test]
fn the_file_is_its_items_one_part_named_after_it() {
    let ModelSlice::Item { item } = slice("art/hero.png", "image/png") else {
        panic!("an item's slice");
    };
    assert_eq!(item.key, ITEM);
    assert_eq!(item.fields["title"], "hero.png");
    let part = &item.parts[0];
    assert_eq!(
        (
            part.slot.as_str(),
            part.path.as_deref(),
            part.mime.as_deref()
        ),
        (SLOT, Some("art/hero.png"), Some("image/png"))
    );
    for media in [MediaKind::Picture, MediaKind::Sound, MediaKind::Video] {
        assert_eq!(spec(media).components.len(), 1, "{media:?}");
    }
}

#[test]
fn pixels_asked_and_a_timeline_given_is_the_wrong_answer() {
    let track = Ok(FileMedia::Track(
        polywright_core::worker::TrackInfo::default(),
    ));
    assert_eq!(image(track), Err(WRONG_ANSWER.to_owned()));
    assert_eq!(image(Err("gone".to_owned())), Err("gone".to_owned()));
}
