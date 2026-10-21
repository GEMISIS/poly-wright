use pipeui_core::payload::StreamEnd;
use pipeui_core::wellknown::EVENT;

use super::*;
use crate::page::Port;
use crate::tests::URLS;

fn ports() -> Ports {
    Ports {
        accepts: Vec::new(),
        emits: vec![
            Port::new("pick", &["application/json"], PortMode::Value),
            Port::new("click", &[EVENT], PortMode::Event),
            Port::new("log", &["text/plain"], PortMode::Stream),
            Port::new("bytes", &["image/*"], PortMode::Value),
        ],
    }
}

fn payload(mime: &str, bytes: &[u8]) -> Payload {
    Payload::new(Mime::parse(mime).expect("mime"), Arc::from(bytes))
}

#[test]
fn every_message_kind_is_read() {
    for (body, want) in [
        (r#"{"t":"hello"}"#, PageMessage::Hello),
        (r#"{"t":"ready"}"#, PageMessage::Ready),
        (r#"{"t":"focus"}"#, PageMessage::Focus),
        (r#"{"t":"blur"}"#, PageMessage::Blur),
        (
            r#"{"t":"emit","port":"pick","mime":"application/json","encoding":"json","data":{"row":3}}"#,
            PageMessage::Emit {
                port: "pick".to_owned(),
                mime: "application/json".to_owned(),
                encoding: Encoding::Json,
                data: json!({"row": 3}),
            },
        ),
        (
            r#"{"t":"emit","port":"p","mime":"text/plain","encoding":"utf8"}"#,
            PageMessage::Emit {
                port: "p".to_owned(),
                mime: "text/plain".to_owned(),
                encoding: Encoding::Utf8,
                data: Value::Null,
            },
        ),
    ] {
        assert_eq!(parse(body), Ok(want), "{body}");
    }
}

#[test]
fn what_is_not_a_message_says_why() {
    let big = format!("\"{}\"", "x".repeat(MAX_MESSAGE));
    assert_eq!(
        parse(&big),
        Err(format!("a message is larger than {MAX_MESSAGE} bytes"))
    );
    assert!(
        parse("{nope")
            .expect_err("not JSON")
            .starts_with("a message isn't JSON")
    );
    assert_eq!(parse("{}"), Err("a message has no \"t\"".to_owned()));
    assert_eq!(
        parse(r#"{"t":"run"}"#),
        Err(
            "\"run\" is not a message; they are hello, ready, emit, focus, blur and problem"
                .to_owned()
        )
    );
    assert_eq!(
        parse(r#"{"t":"emit","port":"p","mime":"text/plain"}"#),
        Err("a message needs a \"encoding\" string".to_owned())
    );
    assert_eq!(
        parse(r#"{"t":"emit","mime":"text/plain","encoding":"utf8"}"#),
        Err("a message needs a \"port\" string".to_owned())
    );
    assert_eq!(
        parse(r#"{"t":"emit","port":"p","encoding":"utf8"}"#),
        Err("a message needs a \"mime\" string".to_owned())
    );
    assert_eq!(
        parse(r#"{"t":"emit","port":"p","mime":"text/plain","encoding":"rot13"}"#),
        Err("\"rot13\" is not an encoding".to_owned())
    );
    assert_eq!(
        parse(r#"{"t":"problem","kind":"error","text":"x is not defined"}"#),
        Ok(PageMessage::Problem(PageProblem::new(
            ProblemKind::Error,
            "x is not defined"
        )))
    );
    assert_eq!(
        parse(r#"{"t":"problem","kind":"oops","text":"x"}"#),
        Err("\"oops\" is not a kind of problem".to_owned())
    );
    assert_eq!(
        parse(r#"{"t":"problem","kind":"load"}"#),
        Err("a message needs a \"text\" string".to_owned())
    );
    assert_eq!(
        parse(r#"{"t":"problem","text":"x"}"#),
        Err("a message needs a \"kind\" string".to_owned())
    );
}

#[test]
fn an_emit_is_checked_against_the_declared_ports() {
    let ports = ports();
    assert_eq!(
        check_emit(
            &ports,
            "pick",
            "application/json",
            Encoding::Json,
            &json!({"row": 3})
        ),
        Ok(Signal::Value(payload("application/json", br#"{"row":3}"#)))
    );
    assert_eq!(
        check_emit(
            &ports,
            "click",
            EVENT,
            Encoding::Json,
            &json!({"type": "click"})
        ),
        Ok(Signal::Event(payload(EVENT, br#"{"type":"click"}"#)))
    );
    assert_eq!(
        check_emit(&ports, "log", "text/plain", Encoding::Utf8, &json!("line")),
        Ok(Signal::Chunk(payload("text/plain", b"line")))
    );
    assert_eq!(
        check_emit(
            &ports,
            "bytes",
            "image/png",
            Encoding::Base64,
            &json!("iVBO")
        ),
        Ok(Signal::Value(payload("image/png", &[0x89, 0x50, 0x4e])))
    );
}

#[test]
fn a_bad_emit_is_refused_with_why() {
    let ports = ports();
    let refuse = |port, mime, encoding, data: Value| {
        check_emit(&ports, port, mime, encoding, &data).expect_err("refused")
    };
    assert_eq!(
        refuse("nope", "text/plain", Encoding::Utf8, json!("x")),
        "this page declares no output port \"nope\"; it has [pick, click, log, bytes]"
    );
    assert!(refuse("pick", "not a type", Encoding::Json, json!(1)).starts_with("pick: "));
    assert_eq!(
        refuse("pick", "text/plain", Encoding::Utf8, json!("x")),
        "pick doesn't send text/plain"
    );
    assert_eq!(
        refuse("log", "text/plain", Encoding::Json, json!("x")),
        "log: JSON data needs a JSON media type"
    );
    assert_eq!(
        refuse("bytes", "image/png", Encoding::Base64, json!("*")),
        "bytes: the data isn't base64"
    );
    assert_eq!(
        refuse("bytes", "image/png", Encoding::Url, json!("x://y")),
        "bytes: a page can't emit an address"
    );
    assert_eq!(
        refuse("log", "text/plain", Encoding::Utf8, json!(3)),
        "log: utf8 data must be a string"
    );
    let huge = "x".repeat(MAX_EMIT + 1);
    assert_eq!(
        refuse("log", "text/plain", Encoding::Utf8, json!(huge)),
        format!("log: at most {MAX_EMIT} bytes can be emitted")
    );
}

#[test]
fn encodings_have_names() {
    for encoding in [
        Encoding::Utf8,
        Encoding::Json,
        Encoding::Base64,
        Encoding::Url,
    ] {
        assert_eq!(Encoding::parse(encoding.as_str()), Some(encoding));
    }
    assert_eq!(Encoding::parse("hex"), None);
}

fn encoder(pipes: &PipeStore) -> Encoder<'_> {
    Encoder {
        urls: URLS,
        pipes,
        key: "p:v",
    }
}

#[test]
fn small_payloads_are_delivered_inline_as_what_they_are() {
    let pipes = PipeStore::new();
    let to = encoder(&pipes);
    let json_value =
        encode(&to, "seek", 1, &Signal::Event(Payload::json(&json!(4.5)))).expect("ok");
    assert_eq!(
        json_value.to_json(),
        json!({"port": "seek", "seq": 1, "mime": "application/json", "encoding": "json", "data": 4.5})
    );
    let text = encode(&to, "t", 2, &Signal::Value(Payload::text("héllo"))).expect("ok");
    assert_eq!((text.encoding, text.data), (Encoding::Utf8, json!("héllo")));
    let broken = encode(
        &to,
        "t",
        3,
        &Signal::Value(payload("application/json", b"{x")),
    )
    .expect("ok");
    assert_eq!(
        (broken.encoding, broken.data),
        (Encoding::Utf8, json!("{x"))
    );
    let png = encode(
        &to,
        "i",
        4,
        &Signal::Chunk(payload("image/png", &[0x89, 0x50, 0x4e])),
    )
    .expect("ok");
    assert_eq!((png.encoding, png.data), (Encoding::Base64, json!("iVBO")));
    let latin = encode(&to, "i", 5, &Signal::Value(payload("text/plain", &[0xff]))).expect("ok");
    assert_eq!(latin.encoding, Encoding::Base64);
    assert!(pipes.is_empty());
}

#[test]
fn large_payloads_and_files_are_delivered_by_address() {
    let pipes = PipeStore::new();
    let to = encoder(&pipes);
    let big = payload("video/mp4", &vec![0; INLINE_MAX + 1]);
    let delivery = encode(&to, "src", 7, &Signal::Value(big.clone())).expect("ok");
    assert_eq!(
        (delivery.encoding, delivery.data),
        (Encoding::Url, json!("polywright://pipe/p%3Av/src/7"))
    );
    assert_eq!(pipes.get("p:v", "src", 7), Some(Piped::Bytes(big)));
    let file_ref = |value: Value| {
        Signal::Value(Payload::json_as(
            Mime::parse(FILE_REF).expect("mime"),
            &value,
        ))
    };
    let glb = encode(
        &to,
        "src",
        8,
        &file_ref(json!({"path": "models/robot.glb"})),
    )
    .expect("ok");
    assert_eq!(
        glb.to_json(),
        json!({
            "port": "src", "seq": 8, "mime": "model/gltf-binary", "encoding": "url",
            "data": "polywright://pipe/p%3Av/src/8/robot.glb", "name": "robot.glb"
        })
    );
    assert_eq!(
        pipes.get("p:v", "src", 8),
        Some(Piped::File {
            path: "models/robot.glb".to_owned(),
            mime: Mime::parse("model/gltf-binary").expect("mime"),
            neighbours: false,
        })
    );
    let gltf = encode(&to, "src", 9, &file_ref(json!({"path": "scene.gltf"}))).expect("ok");
    assert_eq!(gltf.name.as_deref(), Some("scene.gltf"));
    let Some(Piped::File { neighbours, .. }) = pipes.get("p:v", "src", 9) else {
        panic!("a file");
    };
    assert!(neighbours, "a glTF's buffers are beside it");
    let typed = encode(
        &to,
        "src",
        10,
        &file_ref(json!({"path": "a.bin", "mime": "audio/flac"})),
    )
    .expect("ok");
    assert_eq!(typed.mime, "audio/flac");
    let untyped = encode(
        &to,
        "src",
        11,
        &file_ref(json!({"path": "a.mp3", "mime": "??"})),
    )
    .expect("ok");
    assert_eq!(untyped.mime, "audio/mpeg");
    assert!(
        encode(&to, "src", 12, &file_ref(json!({"path": "../x"})))
            .expect_err("refused")
            .starts_with("src: ../x: ")
    );
    assert!(
        encode(&to, "src", 13, &file_ref(json!("x")))
            .expect_err("refused")
            .starts_with("src: not a file reference")
    );
    let huge = payload("video/mp4", &vec![0; crate::pipe::PIPE_CAP + 1]);
    assert!(encode(&to, "src", 14, &Signal::Value(huge)).is_err());
}

#[test]
fn the_end_of_a_stream_is_delivered_as_such() {
    let pipes = PipeStore::new();
    let to = encoder(&pipes);
    let done = encode(&to, "log", 1, &Signal::End(StreamEnd::default())).expect("ok");
    assert_eq!(
        done.to_json(),
        json!({"port": "log", "seq": 1, "mime": "", "encoding": "json", "data": null,
               "end": true, "error": ""})
    );
    let failed = StreamEnd {
        error: Some("killed".to_owned()),
    };
    let broke = encode(&to, "log", 2, &Signal::End(failed)).expect("ok");
    assert_eq!(broke.end.as_deref(), Some("killed"));
}
