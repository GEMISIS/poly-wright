use super::*;

fn ported() -> T {
    let mut c = config();
    c.ports = Ports::default()
        .input("level", "text/plain", PortKind::Value)
        .input("patch", "application/json", PortKind::Event)
        .input("blob", "image/png", PortKind::Value)
        .output("selection", "application/json")
        .output("name", "text/plain; charset=utf-8")
        .output("thumb", "image/png");
    t_with(c, Vec::new())
}

fn emit(name: &str, mime: &str, data: Option<serde_json::Value>, base64: Option<&str>) -> AppMsg {
    AppMsg::Emit(PortMsg {
        name: name.to_owned(),
        mime: mime.to_owned(),
        data,
        base64: base64.map(str::to_owned),
    })
}

fn problems(t: &mut T) -> Vec<String> {
    t.events()
        .into_iter()
        .filter_map(|e| match e {
            Event::Error(p) => Some(format!("{:?}: {} / {}", p.code, p.message, p.hint)),
            _ => None,
        })
        .collect()
}

#[test]
fn posts_are_checked_against_the_in_ports() {
    let mut t = ported();
    t.events();
    t.s.port("nope", PortData::Text("x".to_owned()));
    t.s.port("level", PortData::Json(json!(1)));
    t.s.port(
        "blob",
        PortData::Bytes(vec![0; crate::codec::MAX_PORT_DATA + 1]),
    );
    let found = problems(&mut t);
    assert_eq!(found.len(), 3);
    assert!(
        found[0].contains(
            "`nope` is not a declared in port / the declared ones are level, patch, blob"
        )
    );
    assert!(found[1].contains("post a string in `data`"));
    assert!(found[2].contains("BadPort"));
    // No in ports at all.
    let mut t = self::t();
    t.events();
    t.s.port("nope", PortData::Json(json!(null)));
    assert!(problems(&mut t)[0].contains("none are declared"));
}

#[test]
fn value_ports_replay_after_welcome_and_events_do_not() {
    let mut t = ported();
    t.s.port("level", PortData::Text("one".to_owned()));
    t.s.port("level", PortData::Text("two".to_owned()));
    t.s.port("patch", PortData::Json(json!({"a": 1})));
    t.s.port("blob", PortData::Bytes(vec![1, 2, 3]));
    t.s.connect(t.now);
    t.send(&hello());
    let ports: Vec<PortMsg> = t
        .sent()
        .into_iter()
        .filter_map(|m| match m {
            HostMsg::Port(p) => Some(p),
            _ => None,
        })
        .collect();
    assert_eq!(ports.len(), 2);
    assert_eq!(
        (ports[0].name.as_str(), ports[0].data.clone()),
        ("level", Some(json!("two")))
    );
    assert_eq!(ports[1].base64.as_deref(), Some("AQID"));
    // Live, every post goes straight out.
    t.s.port("patch", PortData::Json(json!([1])));
    assert!(
        matches!(&t.sent()[..], [HostMsg::Port(p)] if p.name == "patch" && p.data == Some(json!([1])))
    );
}

#[test]
fn emits_are_checked_against_the_out_ports() {
    let mut t = ported().live();
    t.send(&emit("other", "application/json", Some(json!(1)), None));
    t.send(&emit("selection", "text/plain", Some(json!(1)), None));
    t.send(&emit(
        "name",
        "text/plain; charset=utf-8",
        Some(json!(1)),
        None,
    ));
    t.send(&emit("thumb", "image/png", None, Some("!!")));
    t.send(&emit(
        "selection",
        "application/json",
        Some(json!(1)),
        Some("AQID"),
    ));
    let big = "a".repeat(crate::codec::MAX_PORT_DATA + 1);
    t.send(&emit(
        "name",
        "text/plain; charset=utf-8",
        Some(json!(big)),
        None,
    ));
    let found = problems(&mut t);
    assert_eq!(found.len(), 6);
    assert!(found[0].contains("not a declared out port"));
    assert!(found[0].contains("selection, name, thumb"));
    assert!(found[1].contains("send \"mime\":\"application/json\""));
    assert!(found[2].contains("a string in `data`"));
    assert!(found[3].contains("invalid base64"));
    assert!(found[4].contains("wrong fields"));
    assert!(found[5].contains("BadEmit"));
    // No out ports at all.
    let mut t = self::t().live();
    t.send(&emit("x", "text/plain", Some(json!("x")), None));
    assert!(problems(&mut t)[0].contains("none are declared"));
}

#[test]
fn good_emits_arrive_as_typed_data() {
    let mut t = ported().live();
    t.send(&emit(
        "selection",
        "application/json",
        Some(json!(null)),
        None,
    ));
    t.send(&emit(
        "name",
        "text/plain; charset=utf-8",
        Some(json!("hi")),
        None,
    ));
    t.send(&emit("thumb", "image/png", None, Some("AQID")));
    let data: Vec<PortData> = t
        .events()
        .into_iter()
        .filter_map(|e| match e {
            Event::Emit { data, .. } => Some(data),
            _ => None,
        })
        .collect();
    assert_eq!(
        data,
        vec![
            PortData::Json(json!(null)),
            PortData::Text("hi".to_owned()),
            PortData::Bytes(vec![1, 2, 3])
        ]
    );
}

#[test]
fn emits_are_throttled_per_port_with_the_latest_kept() {
    let mut t = ported().live();
    t.send(&emit("selection", "application/json", Some(json!(1)), None));
    t.send(&emit("selection", "application/json", Some(json!(2)), None));
    t.send(&emit("selection", "application/json", Some(json!(3)), None));
    t.send(&emit(
        "name",
        "text/plain; charset=utf-8",
        Some(json!("n")),
        None,
    ));
    assert_eq!(t.events().len(), 2);
    assert_eq!(t.s.deadline(), Some(t.now + Duration::from_millis(10)));
    t.advance(Duration::from_millis(9));
    assert!(t.events().is_empty());
    t.advance(Duration::from_millis(1));
    assert!(
        matches!(&t.events()[..], [Event::Emit { data: PortData::Json(v), .. }] if v == &json!(3))
    );
    t.advance(Duration::from_millis(20));
    t.send(&emit("selection", "application/json", Some(json!(4)), None));
    assert_eq!(t.events().len(), 1);
}
