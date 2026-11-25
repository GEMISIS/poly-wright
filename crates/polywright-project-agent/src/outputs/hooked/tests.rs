//! Tests for clearing the copies a run wrote of its artifacts.

use polywright_testkit::TempProject;

use super::*;

fn artifact(path: &str) -> RunArtifact {
    RunArtifact {
        name: "image".to_owned(),
        mime_type: "image/png".to_owned(),
        path: path.to_owned(),
        sha256: None,
        size: None,
    }
}

#[test]
fn only_a_file_the_run_added_inside_its_copy_is_cleared() {
    let project = TempProject::new();
    let copy = TempProject::new();
    // A file of the project the run changed and handed back stays.
    std::fs::write(project.path().join("kept.png"), b"old").unwrap();
    std::fs::write(copy.path().join("kept.png"), b"new").unwrap();
    // A file the run added goes.
    std::fs::write(copy.path().join("image.png"), b"made").unwrap();
    let artifacts = [
        artifact("kept.png"),
        artifact("image.png"),
        // Gone already, and a path outside the copy: nothing to do.
        artifact("never-written.png"),
        artifact("../outside.png"),
    ];
    clear_copies(copy.path(), project.path(), &artifacts);
    assert_eq!(std::fs::read(copy.path().join("kept.png")).unwrap(), b"new");
    assert!(!copy.path().join("image.png").exists());
}
