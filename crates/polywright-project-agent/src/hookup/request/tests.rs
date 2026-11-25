//! Tests for what a filled hookup sends.

use std::collections::BTreeMap;

use polywright_backend::InputValue as Sent;
use polywright_core::hookup::InputValue;
use polywright_testkit::TempProject;

use super::*;
use crate::hookup::{FilledInput, InputDecl};

fn text(text: &str) -> InputValue {
    InputValue::Text(text.to_owned())
}

fn file(accepts: &[&str]) -> InputKind {
    InputKind::File {
        accepts: accepts.iter().map(|a| (*a).to_owned()).collect(),
    }
}

#[test]
fn a_text_is_sent_as_what_its_input_takes() {
    let choice = InputKind::Choice {
        options: vec!["calm".to_owned()],
    };
    assert_eq!(sent(&text("a.png"), &file(&[])), Sent::File("a.png".into()));
    assert_eq!(
        sent(&text("art/a.png"), &InputKind::Path),
        Sent::Path("art/a.png".into())
    );
    assert_eq!(sent(&text("calm"), &choice), Sent::Choice("calm".into()));
    assert_eq!(sent(&text("hello"), &InputKind::Text), Sent::text("hello"));
    assert_eq!(sent(&text("90s"), &InputKind::Duration), Sent::text("90s"));
}

#[test]
fn plain_values_lists_and_records_keep_their_shape() {
    assert_eq!(
        sent(&InputValue::Bool(true), &InputKind::Bool),
        Sent::Bool(true)
    );
    assert_eq!(sent(&InputValue::Int(3), &InputKind::Int), Sent::Int(3));
    assert_eq!(
        sent(&InputValue::Float(1.5), &InputKind::Float),
        Sent::float(1.5)
    );
    // Each item of a list as the list's item type.
    let names = InputValue::List(vec![text("a.png"), text("b.png")]);
    let files = InputKind::List(Box::new(file(&["image/*"])));
    assert_eq!(sent(&names, &files), Sent::files(&["a.png", "b.png"]));
    // A list an input that is no list was given goes as the input's type.
    assert_eq!(
        sent(&names, &InputKind::Path),
        Sent::List(vec![Sent::Path("a.png".into()), Sent::Path("b.png".into())])
    );
    let record = InputValue::Record(BTreeMap::from([
        ("piece".to_owned(), text("image")),
        ("width".to_owned(), InputValue::Int(64)),
    ]));
    assert_eq!(
        sent(&record, &InputKind::Record),
        Sent::record(&[("piece", Sent::text("image")), ("width", Sent::Int(64))])
    );
}

fn decl(name: &str, kind: InputKind, region: Option<&str>) -> InputDecl {
    InputDecl {
        name: name.to_owned(),
        kind,
        required: false,
        region: region.map(str::to_owned),
    }
}

fn filled_file(name: &str, input: &str, path: &str, content: FileContent) -> FilledFile {
    FilledFile {
        name: name.to_owned(),
        input: input.to_owned(),
        path: path.to_owned(),
        mime: "image/png".to_owned(),
        size: 3,
        sha256: "abc".to_owned(),
        region: None,
        content,
        caption: format!("character/mira: its {input}"),
    }
}

#[test]
fn a_request_sends_each_input_typed_and_each_file_from_where_the_run_can_read_it() {
    let shape = BlueprintShape {
        name: "maker".to_owned(),
        inputs: vec![
            decl("cover", file(&["image/*"]), Some("cover")),
            decl(
                "references",
                InputKind::List(Box::new(file(&["image/*"]))),
                Some("references"),
            ),
            decl("loose", InputKind::List(Box::new(file(&[]))), None),
        ],
        ..BlueprintShape::default()
    };
    let project = TempProject::new();
    let copy = TempProject::new();
    std::fs::write(project.path().join("in-both.png"), b"one").unwrap();
    std::fs::write(copy.path().join("in-both.png"), b"one").unwrap();
    std::fs::write(project.path().join("only-here.png"), b"two").unwrap();
    let filled = Filled {
        inputs: vec![
            FilledInput {
                name: "cover".to_owned(),
                value: text("in-both.png"),
            },
            FilledInput {
                name: "references".to_owned(),
                value: InputValue::List(vec![text("only-here.png"), text("local.png")]),
            },
            FilledInput {
                name: "loose".to_owned(),
                value: InputValue::List(vec![text("gone.png")]),
            },
            // An input the blueprint no longer declares goes as text.
            FilledInput {
                name: "undeclared".to_owned(),
                value: text("words"),
            },
        ],
        files: vec![
            filled_file("in-both.png", "cover", "in-both.png", FileContent::Project),
            filled_file(
                "only-here.png",
                "references",
                "only-here.png",
                FileContent::Project,
            ),
            filled_file(
                "local.png",
                "references",
                ".polywright/local/l.png",
                FileContent::Bytes(b"loc".to_vec()),
            ),
            filled_file("gone.png", "loose", "gone.png", FileContent::Project),
        ],
        left_out: Vec::new(),
    };
    let (inputs, attachments) = request(&filled, &shape, copy.path(), project.path());
    assert_eq!(
        inputs,
        vec![
            TaskInput::new("cover", Sent::File("in-both.png".into())),
            TaskInput::new("references", Sent::files(&["only-here.png", "local.png"])),
            TaskInput::new("loose", Sent::files(&["gone.png"])),
            TaskInput::new("undeclared", Sent::text("words")),
        ]
    );
    let sent: Vec<(&str, &AttachmentContent, Option<&str>)> = attachments
        .iter()
        .map(|file| (file.name.as_str(), &file.content, file.region.as_deref()))
        .collect();
    assert_eq!(
        sent,
        vec![
            // An input's whole value is placed by the input: no region.
            (
                "in-both.png",
                &AttachmentContent::Path("in-both.png".into()),
                None
            ),
            // The copy lacks it: its bytes, in its list's region.
            (
                "only-here.png",
                &AttachmentContent::Bytes(b"two".to_vec()),
                Some("references")
            ),
            (
                "local.png",
                &AttachmentContent::Bytes(b"loc".to_vec()),
                Some("references")
            ),
            // Nowhere to be read: by its path, for Leviath to refuse; and
            // its input binds no region.
            (
                "gone.png",
                &AttachmentContent::Path("gone.png".into()),
                None
            ),
        ]
    );
    assert_eq!(attachments[0].sha256.as_deref(), Some("abc"));
    assert_eq!(
        attachments[0].caption.as_deref(),
        Some("character/mira: its cover")
    );
}
