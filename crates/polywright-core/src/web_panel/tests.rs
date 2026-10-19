use std::path::Path;

use serde_json::{Value, json};

use super::*;

const FOLDER: &str = ".polywright/panels/model";

/// A project with a text file, a binary file and a large file.
fn project() -> tempfile::TempDir {
    let temp = tempfile::tempdir().expect("temp dir");
    let root = temp.path();
    std::fs::create_dir_all(root.join("docs")).expect("docs");
    std::fs::write(root.join("docs/parts.md"), "# Parts\n").expect("write");
    std::fs::write(root.join("docs/blob.bin"), [0xff, 0xfe, 0x00]).expect("write");
    let big = vec![b'a'; READ_CAP as usize + 1];
    std::fs::write(root.join("docs/big.txt"), big).expect("write");
    temp
}

fn ask(root: &Path, call: WebCall) -> Result<Value, String> {
    answer(root, "model", Some(FOLDER), &call)
}

#[test]
fn a_panel_folder_is_the_panels_own() {
    assert!(is_panel_folder(".polywright/panels/model", "model"));
    assert!(is_panel_folder(".polywright/local/panels/model", "model"));
    assert!(!is_panel_folder(".polywright/panels/other", "model"));
    assert!(!is_panel_folder("docs", "model"));
    let temp = project();
    assert_eq!(
        answer(temp.path(), "model", Some("docs"), &WebCall::Data),
        Err("docs is not the model panel's folder".to_owned())
    );
    assert_eq!(
        answer(temp.path(), "model", None, &WebCall::SetData(json!(1))),
        Err("only a panel's own pages keep data".to_owned())
    );
    let read = answer(
        temp.path(),
        "model",
        None,
        &WebCall::ReadFile("docs/parts.md".into()),
    );
    assert_eq!(read, Ok(json!("# Parts\n")));
}

#[test]
fn a_declared_text_file_is_read() {
    let temp = project();
    let read = ask(temp.path(), WebCall::ReadFile("docs/parts.md".to_owned()));
    assert_eq!(read, Ok(json!("# Parts\n")));
}

#[test]
fn reads_refuse_what_is_not_small_text_in_the_project() {
    let temp = project();
    let root = temp.path();
    let refused = |path: &str| ask(root, WebCall::ReadFile(path.to_owned())).expect_err(path);
    assert_eq!(refused("docs/missing.md"), "docs/missing.md doesn't exist");
    assert_eq!(refused("docs/blob.bin"), "docs/blob.bin isn't text");
    assert_eq!(
        refused("docs/big.txt"),
        "docs/big.txt is larger than the 1 MB limit"
    );
    assert!(refused("docs/parts.md/x").starts_with("docs/parts.md/x can't be read: "));
    assert!(refused("docs").starts_with("docs can't be read: "));
    let outside = tempfile::tempdir().expect("outside");
    std::fs::write(outside.path().join("secret.txt"), "key").expect("write");
    let escape = format!(
        "../{}/secret.txt",
        outside.path().file_name().unwrap().to_string_lossy()
    );
    assert_eq!(
        refused(&escape),
        format!("{escape} leads outside the project")
    );
}

#[cfg(unix)]
#[test]
fn a_link_out_of_the_project_is_refused() {
    let temp = project();
    let outside = tempfile::tempdir().expect("outside");
    std::fs::write(outside.path().join("secret.txt"), "key").expect("write");
    std::os::unix::fs::symlink(outside.path(), temp.path().join("docs/link")).expect("link");
    assert_eq!(
        ask(
            temp.path(),
            WebCall::ReadFile("docs/link/secret.txt".to_owned())
        ),
        Err("docs/link/secret.txt leads outside the project".to_owned())
    );
}

#[test]
fn a_project_that_is_gone_says_so() {
    let temp = project();
    let gone = temp.path().join("gone");
    let message = contained(&gone, "docs/parts.md").expect_err("gone");
    assert!(
        message.starts_with("the project can't be read: "),
        "{message}"
    );
}

#[test]
fn data_starts_empty_and_round_trips() {
    let temp = project();
    let root = temp.path();
    assert_eq!(ask(root, WebCall::Data), Ok(Value::Null));
    let value = json!({"view": {"wireframe": true}});
    assert_eq!(ask(root, WebCall::SetData(value.clone())), Ok(Value::Null));
    let written = std::fs::read_to_string(root.join(FOLDER).join(DATA_FILE)).expect("file");
    assert!(written.ends_with("}\n"), "{written}");
    assert_eq!(ask(root, WebCall::Data), Ok(value));
}

#[test]
fn data_that_is_not_json_or_too_large_is_refused() {
    let temp = project();
    let root = temp.path();
    std::fs::create_dir_all(root.join(FOLDER)).expect("folder");
    std::fs::write(root.join(FOLDER).join(DATA_FILE), "{nope").expect("write");
    let bad = ask(root, WebCall::Data).expect_err("bad json");
    assert!(bad.starts_with("data.json isn't valid JSON: "), "{bad}");
    let other = tempfile::tempdir().expect("another project");
    std::fs::create_dir_all(other.path().join(FOLDER).join(DATA_FILE)).expect("a folder");
    let unreadable = ask(other.path(), WebCall::Data).expect_err("a folder");
    assert!(
        unreadable.starts_with("data.json can't be read: "),
        "{unreadable}"
    );
    let big = Value::String("a".repeat(READ_CAP as usize));
    assert_eq!(
        ask(root, WebCall::SetData(big)),
        Err("data.json is larger than the 1 MB limit".to_owned())
    );
}

#[test]
fn data_that_cannot_be_saved_says_why() {
    let temp = project();
    let root = temp.path();
    std::fs::create_dir_all(root.join(".polywright")).expect("marker");
    std::fs::write(root.join(".polywright/panels"), "a file, not a folder").expect("write");
    let message = ask(root, WebCall::SetData(json!(1))).expect_err("blocked");
    assert!(
        message.starts_with("data.json couldn't be saved: "),
        "{message}"
    );
}
