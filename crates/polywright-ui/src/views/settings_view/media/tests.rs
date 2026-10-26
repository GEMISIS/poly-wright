use super::*;

#[test]
fn a_content_type_is_type_slash_subtype() {
    assert!(mime_ok("audio/*"));
    assert!(mime_ok(" image/png "));
    for bad in ["", "audio", "audio/", "/png", "a/b/c"] {
        assert!(!mime_ok(bad), "{bad}");
    }
}
