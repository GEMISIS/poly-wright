use super::*;

#[test]
fn wire_levels() {
    assert_eq!(
        [0, 1, 2, 3, 200].map(LogLevel::from_wire),
        [
            LogLevel::Debug,
            LogLevel::Info,
            LogLevel::Warn,
            LogLevel::Error,
            LogLevel::Error
        ]
    );
}

#[test]
fn reported_errors_read_their_kind_and_location() {
    let located = |kind, line, column, message: &str| TransformError {
        kind,
        message: message.to_string(),
        line: Some(line),
        column: Some(column),
    };
    assert_eq!(
        reported("syntax: 1:2: bad"),
        located(TransformErrorKind::Syntax, 1, 2, "bad")
    );
    assert_eq!(
        reported("interface: no run"),
        TransformError::new(TransformErrorKind::Interface, "no run")
    );
    assert_eq!(
        reported("runtime: 7:1: x: y"),
        located(TransformErrorKind::Runtime, 7, 1, "x: y")
    );
    assert_eq!(
        reported("plain"),
        TransformError::new(TransformErrorKind::Runtime, "plain")
    );
    assert_eq!(
        reported("3:4"),
        TransformError::new(TransformErrorKind::Runtime, "3:4")
    );
    assert_eq!(
        reported("3:x: y"),
        TransformError::new(TransformErrorKind::Runtime, "3:x: y")
    );
}
