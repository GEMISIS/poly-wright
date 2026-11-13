use super::*;

#[test]
fn one_format_is_one_format_however_it_is_spelled() {
    assert!(same_format("audio/mpeg", "audio/mp3"));
    assert!(same_format("Audio/X-WAV; rate=24000", "audio/wav"));
    assert!(same_format("audio/x-m4a", "audio/mp4"));
    assert!(same_format("video/x-m4v", "video/mp4"));
    assert!(same_format("image/jpg", "image/jpeg"));
    assert!(same_format("model/obj", "model/OBJ"));
    assert!(!same_format("audio/mpeg", "audio/wav"));
    assert!(!same_format("video/mp4", "video/quicktime"));
    assert_eq!(known_as("audio/wave"), "audio/wav");
    assert_eq!(known_as("image/webp"), "image/webp");
}

#[test]
fn every_spelling_is_a_lowercase_type_in_one_list() {
    let mut seen = std::collections::BTreeSet::new();
    for format in &FORMATS.format {
        assert!(format.spellings.len() > 1);
        for spelling in &format.spellings {
            assert_eq!(*spelling, spelling.to_ascii_lowercase());
            assert!(spelling.split_once('/').is_some(), "{spelling}");
            assert!(seen.insert(spelling.clone()), "{spelling} twice");
        }
    }
}
