use super::*;
use polywright_testkit::TempProject;

fn text(opened: Opened) -> String {
    match opened.content {
        FileContent::Text(text) => text,
        other => panic!("not text: {other:?}"),
    }
}

#[test]
fn only_plain_paths_inside_the_project_and_outside_git_open() {
    for good in [
        "src/App.tsx",
        "README.md",
        ".polywright/panels/a.json",
        "a b/c.txt",
    ] {
        assert_eq!(refusal(good), None, "{good}");
    }
    assert_eq!(refusal(" "), Some("No file was named.".to_owned()));
    for outside in ["/etc/passwd", "../x", "a/../b", "./a", "a\\b"] {
        assert_eq!(
            refusal(outside),
            Some(format!("{outside} isn't a file inside the project.")),
        );
    }
    // In any letter case: macOS and Windows ignore it.
    for git in [
        ".git/config",
        "sub/.git/HEAD",
        ".git",
        ".GIT/hooks/pre-commit",
        ".Git/config",
        "sub/.gIT/HEAD",
    ] {
        assert_eq!(
            refusal(git),
            Some(format!(
                "{git} is inside .git, which belongs to version control."
            )),
        );
    }
}

#[test]
fn a_text_file_reads_with_plain_line_ends() {
    let temp = TempProject::new()
        .with_file("src/App.tsx", "const a = 1;\n")
        .with_file("win.txt", "one\r\ntwo\r\n");
    let unix = read(temp.path(), "src/App.tsx").unwrap();
    assert!(!unix.crlf);
    assert_eq!(text(unix), "const a = 1;\n");
    let windows = read(temp.path(), "win.txt").unwrap();
    assert!(windows.crlf);
    assert_eq!(text(windows), "one\ntwo\n");
}

#[test]
fn a_missing_file_reads_as_missing() {
    let temp = TempProject::new();
    let opened = read(temp.path(), "src/gone.ts").unwrap();
    assert_eq!(
        opened,
        Opened {
            content: FileContent::Missing,
            crlf: false
        }
    );
}

#[test]
fn a_folder_or_a_refused_path_does_not_open() {
    let temp = TempProject::new().with_dir("src");
    assert_eq!(read(temp.path(), "src"), Err("src is a folder.".to_owned()));
    assert_eq!(
        read(temp.path(), ".git/config"),
        Err(".git/config is inside .git, which belongs to version control.".to_owned())
    );
}

#[test]
fn a_project_that_is_gone_cannot_be_read() {
    let temp = TempProject::new();
    let error = read(&temp.path().join("gone"), "a.txt").unwrap_err();
    assert!(error.starts_with("The project can't be read: "), "{error}");
}

#[cfg(unix)]
#[test]
fn a_link_out_of_the_project_is_refused() {
    let outside = TempProject::new().with_file("secret.txt", "s");
    let temp = TempProject::new();
    std::os::unix::fs::symlink(outside.path().join("secret.txt"), temp.path().join("link"))
        .unwrap();
    std::os::unix::fs::symlink(outside.path(), temp.path().join("dir")).unwrap();
    assert_eq!(
        read(temp.path(), "link"),
        Err("link leads outside the project.".to_owned())
    );
    assert_eq!(
        read(temp.path(), "dir/new.txt"),
        Err("dir/new.txt leads outside the project.".to_owned())
    );
}

#[cfg(unix)]
#[test]
fn a_link_into_git_is_refused() {
    let temp = TempProject::new().with_file(".git/hooks/pre-commit", "#!/bin/sh\n");
    std::os::unix::fs::symlink(temp.path().join(".git"), temp.path().join("repo")).unwrap();
    for path in ["repo/hooks/pre-commit", "repo/hooks/new"] {
        assert_eq!(
            read(temp.path(), path),
            Err(format!(
                "{path} is inside .git, which belongs to version control."
            ))
        );
    }
    assert!(write(temp.path(), "repo/hooks/pre-commit", "evil\n", false).is_err());
    assert_eq!(
        std::fs::read_to_string(temp.path().join(".git/hooks/pre-commit")).unwrap(),
        "#!/bin/sh\n"
    );
}

#[cfg(unix)]
#[test]
fn a_link_inside_the_project_is_followed_both_ways() {
    let temp = TempProject::new().with_file("real.md", "# Real\n");
    std::os::unix::fs::symlink(temp.path().join("real.md"), temp.path().join("alias.md")).unwrap();
    assert_eq!(text(read(temp.path(), "alias.md").unwrap()), "# Real\n");
    write(temp.path(), "alias.md", "# Changed\n", false).unwrap();
    assert_eq!(
        std::fs::read_to_string(temp.path().join("real.md")).unwrap(),
        "# Changed\n"
    );
    assert!(
        std::fs::symlink_metadata(temp.path().join("alias.md"))
            .unwrap()
            .file_type()
            .is_symlink(),
        "the link stays a link"
    );
}

#[test]
fn a_file_that_is_not_text_is_binary() {
    let temp = TempProject::new();
    std::fs::write(temp.path().join("logo.bin"), [0x89, b'P', b'N', b'G', 0, 1]).unwrap();
    std::fs::write(temp.path().join("latin1.txt"), [b'c', b'a', b'f', 0xE9]).unwrap();
    assert_eq!(
        read(temp.path(), "logo.bin").unwrap().content,
        FileContent::Binary { size: 6 }
    );
    assert_eq!(
        read(temp.path(), "latin1.txt").unwrap().content,
        FileContent::Binary { size: 4 }
    );
}

#[test]
fn a_picture_opens_as_a_picture_not_as_a_binary_note() {
    let temp = TempProject::new();
    std::fs::write(temp.path().join("hero.png"), [0x89, b'P', b'N', b'G', 0, 1]).unwrap();
    std::fs::write(temp.path().join("Theme.MP3"), [b'I', b'D', b'3', 0, 4]).unwrap();
    std::fs::create_dir(temp.path().join("clips")).unwrap();
    std::fs::write(temp.path().join("clips/intro.mov"), []).unwrap();
    let picture = FileContent::Media {
        size: 6,
        media: MediaKind::Picture,
    };
    assert_eq!(read(temp.path(), "hero.png").unwrap().content, picture);
    let sound = FileContent::Media {
        size: 5,
        media: MediaKind::Sound,
    };
    assert_eq!(read(temp.path(), "Theme.MP3").unwrap().content, sound);
    // An empty one is a video not made yet, not a text file.
    let video = FileContent::Media {
        size: 0,
        media: MediaKind::Video,
    };
    assert_eq!(read(temp.path(), "clips/intro.mov").unwrap().content, video);
}

#[test]
fn a_text_file_with_a_media_name_opens_as_text() {
    let temp = TempProject::new();
    let pointer = "version https://git-lfs.github.com/spec/v1\noid sha256:4d7a\nsize 12345\n";
    std::fs::write(temp.path().join("hero.png"), pointer).unwrap();
    let opened = read(temp.path(), "hero.png").unwrap();
    assert_eq!(text(opened), pointer);
}

#[test]
fn media_is_known_by_its_extension_in_any_case() {
    assert_eq!(
        MediaKind::of("art/Hero.PNG"),
        Some((MediaKind::Picture, "image/png"))
    );
    assert_eq!(
        MediaKind::of("sfx/jump.wav"),
        Some((MediaKind::Sound, "audio/wav"))
    );
    assert_eq!(
        MediaKind::of("clips/a.m4v"),
        Some((MediaKind::Video, "video/mp4"))
    );
    for other in ["notes.txt", "Makefile", "art.png/readme", "model.glb"] {
        assert_eq!(MediaKind::of(other), None, "{other}");
    }
    let nouns = [MediaKind::Picture, MediaKind::Sound, MediaKind::Video].map(MediaKind::noun);
    assert_eq!(nouns, ["picture", "sound", "video"]);
}

#[test]
fn a_file_too_large_to_edit_shows_its_first_lines() {
    let temp = TempProject::new();
    let line = "x".repeat(99) + "\r\n";
    let big = line.repeat((MAX_EDIT_BYTES as usize) / line.len() + 10);
    std::fs::write(temp.path().join("big.log"), &big).unwrap();
    let opened = read(temp.path(), "big.log").unwrap();
    assert!(opened.crlf);
    let FileContent::TooLarge { size, head } = opened.content else {
        panic!("not too large");
    };
    assert_eq!(size, big.len() as u64);
    assert!(head.ends_with("x\n"), "cut at a line end");
    assert_eq!(head.lines().count(), HEAD_BYTES / line.len());
}

#[test]
fn a_large_file_is_still_binary_when_it_is_not_text() {
    let mut bytes = vec![0_u8; 16];
    bytes.extend(std::iter::repeat_n(b'a', 64));
    let opened = content(bytes, MAX_EDIT_BYTES + 1);
    assert_eq!(
        opened.content,
        FileContent::Binary {
            size: MAX_EDIT_BYTES + 1
        }
    );
    let single = content(b"no line end".to_vec(), MAX_EDIT_BYTES + 1);
    assert_eq!(
        single.content,
        FileContent::TooLarge {
            size: MAX_EDIT_BYTES + 1,
            head: "no line end".to_owned()
        }
    );
}

#[test]
fn a_save_writes_the_whole_file_with_its_own_line_ends() {
    let temp = TempProject::new().with_file("a.txt", "old\r\n");
    write(temp.path(), "a.txt", "new\nlines\n", true).unwrap();
    assert_eq!(
        std::fs::read_to_string(temp.path().join("a.txt")).unwrap(),
        "new\r\nlines\r\n"
    );
    write(temp.path(), "made/here.txt", "fresh", false).unwrap();
    assert_eq!(
        std::fs::read_to_string(temp.path().join("made/here.txt")).unwrap(),
        "fresh"
    );
    assert_eq!(
        write(temp.path(), "../out.txt", "x", false),
        Err("../out.txt isn't a file inside the project.".to_owned())
    );
}

/// `path` under `root` with its permission bits set to `mode`.
#[cfg(unix)]
fn chmod(root: &Path, path: &str, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(root.join(path), std::fs::Permissions::from_mode(mode)).unwrap();
}

#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_read_or_written_says_why() {
    let temp = TempProject::new()
        .with_file("locked.txt", "x")
        .with_file("shut/inner.txt", "y")
        .with_file("ro/a.txt", "z");
    chmod(temp.path(), "locked.txt", 0o000);
    chmod(temp.path(), "shut", 0o000);
    chmod(temp.path(), "ro", 0o555);
    let locked = read(temp.path(), "locked.txt").unwrap_err();
    let shut = read(temp.path(), "shut/inner.txt").unwrap_err();
    let saved = write(temp.path(), "ro/a.txt", "new", false).unwrap_err();
    chmod(temp.path(), "shut", 0o755);
    chmod(temp.path(), "ro", 0o755);
    assert!(locked.starts_with("Couldn't read locked.txt: "), "{locked}");
    assert!(shut.starts_with("Couldn't read shut/inner.txt: "), "{shut}");
    assert!(saved.starts_with("Couldn't save ro/a.txt: "), "{saved}");
}

#[test]
fn a_stamp_changes_with_the_file_and_is_none_once_it_is_gone() {
    let temp = TempProject::new().with_file("a.txt", "one");
    let first = stamp(temp.path(), "a.txt");
    assert!(first.is_some());
    std::fs::write(temp.path().join("a.txt"), "three").unwrap();
    assert_ne!(stamp(temp.path(), "a.txt"), first);
    std::fs::remove_file(temp.path().join("a.txt")).unwrap();
    assert_eq!(stamp(temp.path(), "a.txt"), None);
}

#[test]
fn a_picture_s_bytes_are_read_within_its_limit() {
    let temp = TempProject::new()
        .with_file("art/a.png", "PNG!")
        .with_dir("art/folder");
    assert_eq!(
        read_bytes(temp.path(), "art/a.png", 10),
        Ok(Some(b"PNG!".to_vec()))
    );
    assert_eq!(read_bytes(temp.path(), "art/gone.png", 10), Ok(None));
    assert_eq!(
        read_bytes(temp.path(), "art/folder", 10),
        Err("art/folder is a folder.".to_owned())
    );
    assert_eq!(
        read_bytes(temp.path(), "../a.png", 10),
        Err("../a.png isn't a file inside the project.".to_owned())
    );
    assert_eq!(
        read_bytes(temp.path(), "art/a.png", 3),
        Err("art/a.png is 1 MB, more than the 0 MB a picture may be.".to_owned())
    );
}

#[cfg(unix)]
#[test]
fn a_picture_that_cannot_be_read_says_why() {
    use std::os::unix::fs::PermissionsExt;
    let temp = TempProject::new().with_file("art/locked.png", "x");
    let file = temp.path().join("art/locked.png");
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    let read = read_bytes(temp.path(), "art/locked.png", 10);
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(
        read.as_ref()
            .is_err_and(|why| why.starts_with("Couldn't read art/locked.png")),
        "{read:?}"
    );
    // A folder that can't be looked in hides what is inside it.
    let dir = temp.path().join("art");
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o000)).unwrap();
    let read = read_bytes(temp.path(), "art/locked.png", 10);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(read.is_err(), "{read:?}");
}

#[test]
fn a_picture_says_only_its_size_when_shown_for_debugging() {
    let picture = Picture {
        width: 2,
        height: 1,
        rgba: vec![0; 8].into(),
    };
    assert_eq!(format!("{picture:?}"), "Picture(2x1)");
    assert_eq!(
        format!("{:?}", PictureLoad::Ready(picture.clone())),
        "Ready(Picture(2x1))"
    );
    assert_eq!(picture.clone(), picture);
}

#[test]
fn a_contained_path_stays_in_the_project_and_out_of_git() {
    let temp = TempProject::new();
    let root = temp.path();
    std::fs::create_dir_all(root.join("docs")).unwrap();
    std::fs::write(root.join("docs/parts.md"), "# Parts\n").unwrap();
    std::fs::create_dir_all(root.join(".Git")).unwrap();
    std::fs::write(root.join(".Git/config"), "x").unwrap();
    let full = contained(root, "docs/parts.md").unwrap();
    assert!(full.ends_with("docs/parts.md"), "{full:?}");
    assert_eq!(
        contained(root, "docs/missing.md"),
        Err("docs/missing.md doesn't exist".to_owned())
    );
    let not_a_folder = contained(root, "docs/parts.md/x").unwrap_err();
    assert!(
        not_a_folder.starts_with("docs/parts.md/x can't be read: "),
        "{not_a_folder}"
    );
    assert_eq!(
        contained(root, ".Git/config"),
        Err(".Git/config is inside .git, which belongs to version control.".to_owned())
    );
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("secret.txt"), "key").unwrap();
    let escape = format!(
        "../{}/secret.txt",
        outside.path().file_name().unwrap().to_string_lossy()
    );
    assert_eq!(
        contained(root, &escape),
        Err(format!("{escape} leads outside the project"))
    );
    let gone = contained(&root.join("gone"), "docs/parts.md").unwrap_err();
    assert!(gone.starts_with("the project can't be read: "), "{gone}");
}
