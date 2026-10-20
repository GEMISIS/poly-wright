use super::*;

fn declared() -> BTreeMap<String, PortDecl> {
    BTreeMap::from([
        ("doc".to_string(), PortDecl::value(Mime::json())),
        ("note".to_string(), PortDecl::value(Mime::text_plain())),
        ("blob".to_string(), PortDecl::value(Mime::octet_stream())),
    ])
}

fn raw(port: &str, mime: &str, bytes: &[u8]) -> Raw {
    (port.to_string(), mime.to_string(), bytes.to_vec())
}

fn one_error(port: &str, mime: &str, bytes: &[u8]) -> String {
    check(vec![raw(port, mime, bytes)], &declared(), 1 << 20)
        .unwrap_err()
        .message
}

#[test]
fn good_outputs_take_the_declared_type_unless_they_name_one() {
    let outputs = check(
        vec![
            raw("doc", "", b"[1]"),
            raw("note", "text/plain; charset=utf-8", b"hi"),
            raw("blob", "", &[0xff]),
        ],
        &declared(),
        1 << 20,
    )
    .unwrap();
    let mimes: Vec<String> = outputs
        .iter()
        .map(|named| named.payload.mime.to_string())
        .collect();
    assert_eq!(
        mimes,
        ["application/json", "text/plain", "application/octet-stream"]
    );
}

#[test]
fn a_bad_or_foreign_type_is_refused() {
    let bad = one_error("doc", "nonsense", b"1");
    assert!(bad.starts_with("output `doc` has a bad type: "), "{bad}");
    assert_eq!(
        one_error("doc", "text/plain", b"1"),
        "output `doc` is declared application/json, but the transform set it to text/plain"
    );
}

#[test]
fn bytes_must_be_what_the_type_says() {
    let bad = one_error("doc", "", b"{");
    assert!(
        bad.starts_with("output `doc` is application/json, but its bytes aren't JSON: "),
        "{bad}"
    );
    assert_eq!(
        one_error("note", "", &[0xff]),
        "output `note` is text/plain, but its bytes aren't UTF-8 text"
    );
}
