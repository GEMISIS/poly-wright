use super::*;

fn variant(error: &StoreError) -> &'static str {
    match error {
        StoreError::NotInitialized => "NotInitialized",
        StoreError::Io { .. } => "Io",
        StoreError::Invalid { .. } => "Invalid",
    }
}

#[test]
fn the_ignore_file_gains_local_once() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let path = dir.join(GITIGNORE_FILE);
    let read = || std::fs::read_to_string(&path).unwrap();
    for (before, after) in [
        (
            "conversations/\ntasks/\nworktrees/\n",
            "conversations/\ntasks/\nworktrees/\nlocal/\n",
        ),
        ("tasks/", "tasks/\nlocal/\n"),
        ("", "local/\n"),
        ("mine\n/local\n", "mine\n/local\n"),
    ] {
        std::fs::write(&path, before).unwrap();
        ignore_local(dir).unwrap();
        ignore_local(dir).unwrap();
        assert_eq!(read(), after, "{before:?}");
    }
    std::fs::remove_file(&path).unwrap();
    ignore_local(dir).unwrap();
    assert_eq!(read(), GITIGNORE);
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir_all(&path).unwrap();
    assert_eq!(variant(&ignore_local(dir).unwrap_err()), "Io");
}

#[test]
fn local_is_ignored_however_it_is_written() {
    for text in ["local/", "local", "/local/", " /local \n"] {
        assert!(ignores_local(text), "{text:?}");
    }
    for text in ["", "locals/", "# local/", "x/local/"] {
        assert!(!ignores_local(text), "{text:?}");
    }
}

#[test]
fn record_ids_are_safe_file_names() {
    for good in ["a", "mira-2", "A_b"] {
        assert!(is_record_id(good), "{good}");
    }
    for bad in ["", "a/b", "..", "a.b", "é"] {
        assert!(!is_record_id(bad), "{bad}");
    }
}

#[test]
fn listing_a_folder_finds_its_files_of_one_extension_in_order() {
    let temp = tempfile::tempdir().unwrap();
    assert!(
        list_files(&temp.path().join("none"), "yaml")
            .unwrap()
            .is_empty()
    );
    for name in ["b.yaml", "a.yaml", "c.toml"] {
        std::fs::write(temp.path().join(name), "").unwrap();
    }
    let found = list_files(temp.path(), "yaml").unwrap();
    let names: Vec<String> = found.iter().map(|path| file_stem(path)).collect();
    assert_eq!(names, ["a", "b"]);
    let file = temp.path().join("a.yaml");
    assert_eq!(variant(&list_files(&file, "yaml").unwrap_err()), "Io");
    let error = invalid(&file, &"  bad \n");
    assert_eq!(
        error.to_string(),
        format!("{} is not valid: bad", file.display())
    );
    assert!(
        StoreError::NotInitialized
            .to_string()
            .contains(".polywright")
    );
}
