//! The pure parts of attachments: icons, sizes, and what the composer can
//! send.

use super::*;

#[test]
fn a_files_icon_follows_its_type_or_else_its_name() {
    assert_eq!(icon_for(Some("image/png"), "x"), Icon::Picture);
    assert_eq!(icon_for(Some("video/mp4"), "x"), Icon::Film);
    assert_eq!(icon_for(Some("audio/wav"), "x"), Icon::Sound);
    assert_eq!(icon_for(Some("model/gltf-binary"), "x"), Icon::Cube);
    assert_eq!(icon_for(Some("application/pdf"), "x.png"), Icon::File);
    assert_eq!(icon_for(None, "Shot.JPG"), Icon::Picture);
    assert_eq!(icon_for(None, "take.mov"), Icon::Film);
    assert_eq!(icon_for(None, "line.m4a"), Icon::Sound);
    assert_eq!(icon_for(None, "ship.usdz"), Icon::Cube);
    assert_eq!(icon_for(None, "notes.md"), Icon::File);
    assert_eq!(icon_for(None, "README"), Icon::File);
}

#[test]
fn sizes_read_the_way_people_read_them() {
    assert_eq!(human_size(512), "512 B");
    assert_eq!(human_size(240 * 1024), "240 KB");
    assert_eq!(human_size(18 * 1024 * 1024 + 200 * 1024), "18.2 MB");
}

#[test]
fn a_file_is_named_by_the_last_part_of_its_path() {
    assert_eq!(file_name(Path::new("/tmp/cat.png")), "cat.png");
    assert_eq!(file_name(Path::new("/")), "/");
}
