//! Tests for media types and patterns.

use super::*;

fn mime(text: &str) -> Mime {
    Mime::parse(text).unwrap()
}

fn pattern(text: &str) -> MimePattern {
    MimePattern::parse(text).unwrap()
}

#[test]
fn parses_and_normalizes() {
    let table = mime("Application/VND.pipeui.Table+JSON; Schema=failures");
    assert_eq!(table.ty(), "application");
    assert_eq!(table.subtype(), "vnd.pipeui.table");
    assert_eq!(table.suffix(), Some("json"));
    assert_eq!(table.schema(), Some("failures"));
    assert_eq!(table.essence(), "application/vnd.pipeui.table+json");
    assert_eq!(
        table.to_string(),
        "application/vnd.pipeui.table+json; schema=failures"
    );
    assert_eq!(table.params().len(), 1);
    assert_eq!(mime(" text/plain ;; ").to_string(), "text/plain");
}

#[test]
fn text_defaults_to_utf8() {
    assert_eq!(mime("text/plain"), mime("text/plain; charset=UTF-8"));
    assert_eq!(mime("text/plain").charset(), Some("utf-8"));
    assert_eq!(
        mime("text/csv; charset=Latin1").to_string(),
        "text/csv; charset=latin1"
    );
    assert_eq!(mime("application/json").charset(), None);
    assert_eq!(
        mime("application/json; charset=UTF-8").charset(),
        Some("utf-8")
    );
}

#[test]
fn quoted_parameters_round_trip() {
    let quoted = mime(r#"text/plain; title="a \"b\" c\\d""#);
    assert_eq!(quoted.param("title"), Some(r#"a "b" c\d"#));
    assert_eq!(quoted.to_string(), r#"text/plain; title="a \"b\" c\\d""#);
    assert_eq!(mime(&quoted.to_string()), quoted);
}

#[test]
fn bad_types_say_why() {
    for (text, why) in [
        ("json", "no \"/\""),
        ("*/*", "concrete type"),
        ("text/*", "concrete type"),
        ("text/", "non-empty"),
        ("te xt/plain", "non-empty"),
        ("application/+json", "both sides"),
        ("application/x+", "both sides"),
        ("text/plain; charset", "name=value"),
        ("text/plain; =x", "name=value"),
        ("text/plain; a=", "name=value"),
        ("text/plain; a=1; A=2", "twice"),
    ] {
        let err = Mime::parse(text).unwrap_err().to_string();
        assert!(err.contains(why), "{text}: {err}");
        assert!(
            err.starts_with(&format!("{text:?} is not a media type")),
            "{err}"
        );
    }
    let pattern = MimePattern::parse("text/*; charset")
        .unwrap_err()
        .to_string();
    assert!(pattern.contains("name=value"), "{pattern}");
}

#[test]
fn constructors_and_helpers() {
    assert_eq!(Mime::text_plain(), mime("text/plain"));
    assert_eq!(Mime::json(), mime("application/json"));
    assert_eq!(Mime::octet_stream(), mime("application/octet-stream"));
    let json = Mime::json().with_param("Schema", "history");
    assert_eq!(json.to_string(), "application/json; schema=history");
    assert_eq!(json.without_params(), Mime::json());
    assert_eq!(
        Mime::text_plain().with_param("charset", "UTF-8"),
        Mime::text_plain()
    );
    assert!(Mime::json().is_json() && mime("application/vnd.pipeui.run+json").is_json());
    assert!(!mime("application/jsonx").is_json() && !mime("text/json").is_json());
    assert!(Mime::text_plain().is_text() && Mime::json().is_text());
    assert!(!Mime::octet_stream().is_text());
    assert_eq!("text/csv".parse::<Mime>().unwrap(), mime("text/csv"));
}

#[test]
fn file_extensions_imply_types() {
    for (path, want) in [
        ("deploy.config.json", "application/json"),
        ("docs/README.MD", "text/markdown"),
        ("a/b/song.mp3", "audio/mpeg"),
        ("x.m4a", "audio/mp4"),
        ("clip.webm", "video/webm"),
        ("logo.svg", "image/svg+xml"),
        ("robot.glb", "model/gltf-binary"),
        ("scene.gltf", "model/gltf+json"),
        ("Makefile", "application/octet-stream"),
        ("dir.d/noext", "application/octet-stream"),
    ] {
        assert_eq!(Mime::for_path(path).to_string(), want, "{path}");
    }
    for ext in [
        "markdown", "txt", "log", "csv", "html", "htm", "css", "js", "mjs", "yaml", "yml", "toml",
        "xml", "wasm", "png", "jpg", "jpeg", "gif", "webp", "mp4", "m4v", "mov", "wav", "flac",
        "ogg", "oga", "aac", "obj", "stl",
    ] {
        assert_ne!(
            Mime::for_path(&format!("f.{ext}")),
            Mime::octet_stream(),
            "{ext}"
        );
    }
}

#[test]
fn serde_uses_the_string_form() {
    let json = serde_json::to_string(&mime("text/csv")).unwrap();
    assert_eq!(json, r#""text/csv""#);
    assert_eq!(
        serde_json::from_str::<Mime>(&json).unwrap(),
        mime("text/csv")
    );
    assert!(serde_json::from_str::<Mime>(r#""nope""#).is_err());
    let any = serde_json::to_string(&MimePattern::Any).unwrap();
    assert_eq!(
        serde_json::from_str::<MimePattern>(&any).unwrap(),
        MimePattern::Any
    );
    assert!(serde_json::from_str::<MimePattern>(r#""*/x""#).is_err());
}

#[test]
fn patterns_parse_and_display() {
    assert_eq!(pattern("*/*"), MimePattern::Any);
    assert_eq!(pattern("Text/*"), MimePattern::Type("text".to_owned()));
    assert_eq!(pattern("text/csv"), MimePattern::Exact(mime("text/csv")));
    for text in ["*/*", "text/*", "application/json; schema=a"] {
        assert_eq!(pattern(text).to_string(), text);
    }
    for bad in ["*/json", "text/*; a=b", "*/*; a=b", "x y/*", "nope"] {
        assert!(MimePattern::parse(bad).is_err(), "{bad}");
    }
    assert_eq!("*/*".parse::<MimePattern>().unwrap(), MimePattern::Any);
    assert_eq!(MimeError("x".to_owned()).to_string(), "x");
}

#[test]
fn patterns_match_concrete_types() {
    let table = mime("application/vnd.pipeui.table+json");
    assert!(pattern("*/*").matches(&table));
    assert!(pattern("application/*").matches(&table));
    assert!(!pattern("text/*").matches(&table));
    assert!(pattern("application/vnd.pipeui.table+json").matches(&table));
    // An accepted application/json takes any +json producer.
    assert!(pattern("application/json").matches(&table));
    assert!(!pattern("application/json").matches(&mime("text/json")));
    assert!(!pattern("application/vnd.pipeui.series+json").matches(&table));
    assert!(!pattern("application/vnd.pipeui.table+json").matches(&Mime::json()));
    // The schema parameter is the compiler's business, not matching's.
    assert!(pattern("application/json; schema=a").matches(&mime("application/json; schema=b")));
    assert!(pattern("application/json").matches(&mime("application/json; schema=b")));
    // Other parameters must agree; charset with its default.
    assert!(pattern("text/plain; charset=utf-8").matches(&Mime::text_plain()));
    assert!(!pattern("text/plain; charset=latin1").matches(&Mime::text_plain()));
    assert!(pattern("text/x-log; level=1").matches(&mime("text/x-log; level=1")));
    assert!(!pattern("text/x-log; level=1").matches(&mime("text/x-log")));
    assert!(matches(
        &[pattern("text/csv"), pattern("text/*")],
        &Mime::text_plain()
    ));
    assert!(!matches(&[], &Mime::text_plain()));
}

#[test]
fn patterns_overlap() {
    let any = MimePattern::Any;
    let text = pattern("text/*");
    let image = pattern("image/*");
    let csv = pattern("text/csv");
    let json = pattern("application/json");
    let table = pattern("application/vnd.pipeui.table+json");
    assert!(any.overlaps(&csv) && csv.overlaps(&any));
    assert!(text.overlaps(&text) && !text.overlaps(&image));
    assert!(text.overlaps(&csv) && csv.overlaps(&text) && !image.overlaps(&csv));
    assert!(json.overlaps(&table) && table.overlaps(&json));
    assert!(!csv.overlaps(&json));
}

#[test]
fn binary_types_and_their_signatures() {
    for binary in [
        "image/png",
        "audio/wav",
        "video/mp4",
        "font/woff2",
        "model/gltf-binary",
        "application/octet-stream",
        "application/pdf",
    ] {
        assert!(mime(binary).is_binary(), "{binary}");
    }
    for text in [
        "text/plain",
        "application/json",
        "image/svg+xml",
        "model/obj",
        "model/gltf+json",
        "application/yaml",
        "message/rfc822",
    ] {
        assert!(!mime(text).is_binary(), "{text}");
    }
    let fits = |ty: &str, bytes: &[u8]| mime(ty).signature_fits(bytes);
    assert!(fits("image/png", b"\x89PNG\r\n\x1a\n...."));
    assert!(!fits("image/png", b"{\"not\": \"a png\"}"));
    assert!(!fits("image/png", b""));
    assert!(fits("image/jpeg", b"\xff\xd8\xff\xe0"));
    assert!(fits("image/gif", b"GIF89a") && fits("image/gif", b"GIF87a"));
    assert!(!fits("image/gif", b"GIF88a"));
    assert!(fits("image/webp", b"RIFF\0\0\0\0WEBPVP8 "));
    assert!(!fits("image/webp", b"RIFF\0\0\0\0WAVE"));
    assert!(fits("audio/wav", b"RIFF\0\0\0\0WAVEfmt "));
    assert!(fits("audio/flac", b"fLaC") && fits("audio/ogg", b"OggS"));
    assert!(fits("model/gltf-binary", b"glTF\x02"));
    assert!(fits("application/pdf", b"%PDF-1.7") && fits("application/wasm", b"\0asm"));
    // A type with no known signature takes any bytes.
    assert!(fits("video/mp4", b"") && fits("text/plain", b"\xff"));
}

#[test]
fn patterns_cover_narrower_patterns() {
    let p = |text: &str| MimePattern::parse(text).unwrap();
    assert!(p("*/*").covers(&p("image/*")));
    assert!(!p("image/*").covers(&p("*/*")));
    assert!(p("image/*").covers(&p("image/*")));
    assert!(!p("image/*").covers(&p("audio/*")));
    assert!(p("image/*").covers(&p("image/png")));
    assert!(!p("image/*").covers(&p("audio/wav")));
    assert!(!p("image/png").covers(&p("image/*")));
    assert!(p("image/png").covers(&p("image/png")));
    assert!(!p("image/png").covers(&p("image/gif")));
}
