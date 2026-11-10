use super::*;

#[test]
fn each_joined_file_is_a_file_the_run_handed_back_typed_by_its_name() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(outputs(dir.path()), vec![]);
    let folder = dir.path().join(JOINED);
    std::fs::create_dir_all(&folder).unwrap();
    for name in ["music.wav", "intro.mov", "clip.mp4"] {
        std::fs::write(folder.join(name), name).unwrap();
    }
    let found = outputs(dir.path());
    let said: Vec<(&str, &str, &str)> = found
        .iter()
        .map(|output| {
            (
                output.name.as_str(),
                output.path.as_str(),
                output.mime.as_str(),
            )
        })
        .collect();
    assert_eq!(
        said,
        vec![
            ("clip.mp4", ".pw-joined/clip.mp4", "video/mp4"),
            ("intro.mov", ".pw-joined/intro.mov", "video/quicktime"),
            ("music.wav", ".pw-joined/music.wav", "audio/wav"),
        ]
    );
    assert!(
        found
            .iter()
            .all(|output| !output.part && output.sha256.is_none())
    );
    // Read from the copy, never fetched; any other file is the run's.
    assert_eq!(
        staged(dir.path(), &found[2]),
        Some(Ok(b"music.wav".to_vec()))
    );
    let mut other = found[2].clone();
    other.path = "music.wav".to_owned();
    assert_eq!(staged(dir.path(), &other), None);
    clear(dir.path());
    let gone = staged(dir.path(), &found[2]).unwrap().unwrap_err();
    assert!(
        gone.starts_with("PolyWright couldn't read the joined file"),
        "{gone}"
    );
    clear(dir.path());
}
