use panel_spec::slice::SlicePart;

use super::*;

#[test]
fn an_animated_assets_input_is_the_picture_a_view_of_it_shows_not_its_index() {
    // A sprite as it is recorded: the index, the key pose, then the sheet.
    let mut item = SliceItem::new("character", "one");
    let mut index = SlicePart::made("sprite", "art/one.json", "application/json");
    index.value = Some(serde_json::json!({"sheet": "one.png"}));
    item.parts.push(index);
    for file in ["art/one-key.png", "art/one.png"] {
        item.parts
            .push(SlicePart::made("sprite", file, "image/png"));
    }
    let slice = ModelSlice::Asset {
        item,
        slot: "sprite".into(),
    };
    let input = classify(&slice);
    assert_eq!(input.shapes, vec![Shape::asset("image/png")]);
    assert_eq!(input.slot, Some("sprite"));
}
