//! Tests for open requests: every accepted type, the line suffix, and every
//! way a request is refused.

use std::sync::Arc;

use super::*;
use crate::mime::Mime;

/// A payload of type `mime` holding `value`.
fn typed(mime: &str, value: &Value) -> Payload {
    Payload::json_as(Mime::parse(mime).unwrap(), value)
}

/// What `payload` opens, against `file` and a `panel` target.
fn read(payload: &Payload) -> Result<OpenRequest, String> {
    OpenRequest::from_payload(payload, &[FILE, PANEL])
}

/// A target that names a panel by id.
const PANEL: OpenTarget = OpenTarget {
    name: "panel",
    summary: "A panel.",
    fields: &[req("id", Ty::PanelId, "The panel.")],
};

/// The file at `path`, at `line` and `column`.
fn at(path: &str, line: Option<u32>, column: Option<u32>) -> OpenRequest {
    OpenRequest {
        line,
        column,
        ..OpenRequest::file(ProjectPath::new(path).unwrap())
    }
}

#[test]
fn each_accepted_type_reads_as_a_request() {
    let request = read(&typed(
        wellknown::OPEN,
        &json!({"target": "file", "path": "src/a.rs", "line": 3}),
    ));
    assert_eq!(request, Ok(at("src/a.rs", Some(3), None)));
    let request = read(&typed(
        wellknown::OPEN,
        &json!({"target": "panel", "id": "tests"}),
    ));
    let request = request.unwrap();
    assert_eq!(
        (request.target.as_str(), request.id.as_deref()),
        ("panel", Some("tests"))
    );
    let request = read(&typed(wellknown::FILE_REF, &json!({"path": "README.md"})));
    assert_eq!(request, Ok(at("README.md", None, None)));
    assert_eq!(
        read(&Payload::text(" src/a.rs#L12C3\n")),
        Ok(at("src/a.rs", Some(12), Some(3)))
    );
    let link = json!({"type": "link", "href": "docs/a.md#L7", "hit": "x"});
    assert_eq!(
        read(&typed(wellknown::EVENT, &link)),
        Ok(at("docs/a.md", Some(7), None))
    );
    let click = json!({"type": "click", "hit": "src/lib.rs"});
    assert_eq!(
        read(&typed(wellknown::EVENT, &click)),
        Ok(at("src/lib.rs", None, None))
    );
    let markdown = Payload::new(
        Mime::parse("text/markdown").unwrap(),
        Arc::from(&b"a.md"[..]),
    );
    assert_eq!(read(&markdown), Ok(at("a.md", None, None)));
}

#[test]
fn only_a_line_suffix_is_kept() {
    for (text, line, column) in [
        ("a.md#install", None, None),
        ("a.md#L", None, None),
        ("a.md#L2C", None, None),
        ("a.md#Lx", None, None),
        ("a.md#L2Cx", None, None),
        ("a.md#", None, None),
    ] {
        assert_eq!(
            read(&Payload::text(text)),
            Ok(at("a.md", line, column)),
            "{text}"
        );
    }
}

#[test]
fn requests_that_dont_fit_are_refused_with_a_reason() {
    let refused = |payload: &Payload| read(payload).unwrap_err();
    let unknown = refused(&typed(
        wellknown::OPEN,
        &json!({"target": "task", "id": "1"}),
    ));
    assert_eq!(
        unknown,
        "there is no open target \"task\"; this app opens file, panel"
    );
    let missing = refused(&typed(wellknown::OPEN, &json!({"target": "file"})));
    assert!(
        missing.starts_with("the file request doesn't fit: "),
        "{missing}"
    );
    let line = refused(&typed(
        wellknown::OPEN,
        &json!({"target": "file", "path": "a", "line": 0}),
    ));
    assert!(
        line.starts_with("the file request doesn't fit at /line: "),
        "{line}"
    );
    let git = refused(&Payload::text(".git/config#L1"));
    assert!(git.contains("it points into .git/"), "{git}");
    let url = refused(&typed(
        wellknown::EVENT,
        &json!({"type": "link", "href": "https://example.com"}),
    ));
    assert!(url.contains("it names a drive or a URL"), "{url}");
    let row = refused(&typed(
        wellknown::EVENT,
        &json!({"type": "select", "hit": {"row": 1}}),
    ));
    assert_eq!(row, "the event has no href or text hit to open");
    for mime in [wellknown::OPEN, wellknown::FILE_REF, wellknown::EVENT] {
        let broken = Payload::new(Mime::parse(mime).unwrap(), Arc::from(&b"{"[..]));
        assert!(!refused(&broken).is_empty(), "{mime}");
    }
    let pathless = refused(&typed(wellknown::FILE_REF, &json!({"size": 1})));
    assert!(
        pathless.starts_with("the file request doesn't fit"),
        "{pathless}"
    );
    let bytes = Payload::new(Mime::text_plain(), Arc::from(&[0xff_u8][..]));
    assert!(!refused(&bytes).is_empty());
    let other = Payload::new(Mime::octet_stream(), Arc::from(&b"a"[..]));
    assert_eq!(
        refused(&other),
        "an open sink can't read application/octet-stream"
    );
}

#[test]
fn a_host_target_whose_fields_serde_cant_read_is_refused() {
    const ODD: OpenTarget = OpenTarget {
        name: "odd",
        summary: "Takes any id.",
        fields: &[opt("id", Ty::Json, "Anything.")],
    };
    let payload = typed(wellknown::OPEN, &json!({"target": "odd", "id": 5}));
    let refused = OpenRequest::from_payload(&payload, &[ODD]).unwrap_err();
    assert!(
        refused.starts_with("the odd request can't be read: "),
        "{refused}"
    );
    let payload = typed(wellknown::OPEN, &json!({"target": "odd"}));
    assert!(OpenRequest::from_payload(&payload, &[ODD]).is_ok());
}

#[test]
fn a_target_schema_names_it_and_its_fields() {
    let schema = FILE.schema();
    assert_eq!(schema["required"], json!(["target", "path"]));
    assert_eq!(schema["properties"]["target"], json!({"const": "file"}));
    assert_eq!(schema["description"], json!(FILE.summary));
    let extra = OpenRequest {
        extra: [("section".to_owned(), json!("models"))].into(),
        ..OpenRequest::file(ProjectPath::new("a").unwrap())
    };
    assert_eq!(
        serde_json::to_value(&extra).unwrap(),
        json!({"target": "file", "path": "a", "section": "models"})
    );
}
