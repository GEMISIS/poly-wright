use super::*;

#[test]
fn each_joined_file_is_for_the_item_its_folder_names_typed_by_its_name() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(outputs(dir.path()), vec![]);
    let root = dir.path().join(JOINED);
    for (folder, name) in [
        ("level/one", "music.wav"),
        ("cutscene/intro", "clip.mov"),
        ("cutscene/outro", "clip.mp4"),
        ("Not A Kind/x", "music.wav"),
    ] {
        std::fs::create_dir_all(root.join(folder)).unwrap();
        std::fs::write(root.join(folder).join(name), name).unwrap();
    }
    let found = outputs(dir.path());
    let said: Vec<(String, &str, &str)> = found
        .iter()
        .map(|(key, output)| (key.to_string(), output.path.as_str(), output.mime.as_str()))
        .collect();
    assert_eq!(
        said,
        vec![
            (
                "cutscene/intro".to_owned(),
                ".pw-joined/cutscene/intro/clip.mov",
                "video/quicktime"
            ),
            (
                "cutscene/outro".to_owned(),
                ".pw-joined/cutscene/outro/clip.mp4",
                "video/mp4"
            ),
            (
                "level/one".to_owned(),
                ".pw-joined/level/one/music.wav",
                "audio/wav"
            ),
        ],
        "a folder that names no item is passed over"
    );
    let music = &found[2].1;
    assert!(!music.part && music.sha256.is_none());
    // Read from the copy, never fetched; any other file is the run's.
    assert_eq!(staged(dir.path(), music), Some(Ok(b"music.wav".to_vec())));
    let mut other = music.clone();
    other.path = "music.wav".to_owned();
    assert_eq!(staged(dir.path(), &other), None);
    // Gone once its guard is dropped.
    drop(Cleared(dir.path()));
    let gone = staged(dir.path(), music).unwrap().unwrap_err();
    assert!(
        gone.starts_with("PolyWright couldn't read the joined file"),
        "{gone}"
    );
    clear(dir.path());
}
