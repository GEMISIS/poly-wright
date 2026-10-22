use std::sync::Arc;

use serde_json::json;

use super::*;

fn typed(mime_name: &str, text: &str) -> Payload {
    Payload::new(mime(mime_name), Arc::from(text.as_bytes()))
}

fn element(props: Value) -> Element {
    let mut value = props;
    value["kind"] = json!("text");
    serde_json::from_value(value).unwrap()
}

#[test]
fn text_reads_text_json_and_bytes() {
    assert_eq!(text_of(&Payload::text("hi")), "hi");
    assert_eq!(text_of(&Payload::json(&json!("quoted"))), "quoted");
    assert_eq!(text_of(&Payload::json(&json!(3))), "3");
    assert_eq!(text_of(&Payload::json(&json!([1]))), "[\n  1\n]");
    // A list of strings, such as a log's last lines, is its lines.
    assert_eq!(text_of(&Payload::json(&json!(["one", "two"]))), "one\ntwo");
    assert_eq!(
        text_of(&Payload::json(&json!(["one", 2]))),
        "[\n  \"one\",\n  2\n]"
    );
    assert_eq!(text_of(&Payload::json(&json!([]))), "[]");
    assert_eq!(text_of(&typed("application/json", "{bad")), "{bad");
    let binary = Payload::new(Mime::octet_stream(), Arc::from(&[0xff_u8][..]));
    assert_eq!(text_of(&binary), "\u{fffd}");
    assert_eq!(json_text(&json!({"a": 1})), "{\n  \"a\": 1\n}");
    assert_eq!(json_text(&json!(true)), "true");
}

#[test]
fn props_read_by_type() {
    let el = element(json!({"s": "x", "b": true, "n": 2.5, "l": ["a", 1]}));
    assert_eq!(prop_str(&el, "s"), Some("x"));
    assert_eq!(prop_str(&el, "b"), None);
    assert!(prop_bool(&el, "b", false));
    assert!(prop_bool(&el, "missing", true));
    assert_eq!(prop_f64(&el, "n"), Some(2.5));
    assert_eq!(prop_strings(&el, "l"), ["a", "1"]);
    assert!(prop_strings(&el, "missing").is_empty());
}

#[test]
fn events_carry_modifiers_and_hits() {
    let modifiers = egui::Modifiers {
        shift: true,
        mac_cmd: true,
        ..egui::Modifiers::NONE
    };
    let payload = event("click", modifiers, Some(json!({"row": 1})));
    assert_eq!(payload.mime.essence(), wellknown::EVENT);
    assert_eq!(
        payload.as_json().unwrap(),
        json!({"type": "click", "modifiers": {"shift": true, "ctrl": false, "alt": false, "meta": true}, "hit": {"row": 1}})
    );
    assert_eq!(mime("not a mime"), Mime::json());
}

#[test]
fn bools_numbers_and_busy() {
    assert!(bool_of(&Payload::json(&json!(true))));
    assert!(!bool_of(&Payload::json(&json!(false))));
    assert!(bool_of(&Payload::text("true")));
    assert!(!bool_of(&Payload::json(&json!(1))));
    assert_eq!(number_of(&Payload::json(&json!(4))), Some(4.0));
    assert_eq!(number_of(&Payload::json(&json!(" 5 "))), Some(5.0));
    assert_eq!(number_of(&Payload::json(&json!(null))), None);
    assert_eq!(number_of(&Payload::text("6")), Some(6.0));
    assert_eq!(number_of(&Payload::text("x")), None);
    assert!(busy_of(&Payload::json(&json!(true))));
    assert!(busy_of(&Payload::json(&json!({"state": "running"}))));
    assert!(!busy_of(&Payload::json(&json!({"state": "succeeded"}))));
    assert!(!busy_of(&Payload::json(&json!(3))));
    assert!(!busy_of(&Payload::text("busy")));
}

#[test]
fn progress_reads_fractions_and_runs() {
    let read = |value: Value| progress_of(&Payload::json(&value));
    assert_eq!(
        read(json!({"value": 1.5, "label": "x"})),
        Shown::Fraction(1.0, Some("x".into()))
    );
    assert_eq!(
        read(json!({"label": "spin"})),
        Shown::Busy(Some("spin".into()))
    );
    assert_eq!(read(json!(7)), Shown::Busy(None));
    assert_eq!(read(json!({"state": "idle"})), Shown::Resting);
    assert_eq!(
        read(json!({"state": "queued"})),
        Shown::Busy(Some("Queued".into()))
    );
    assert_eq!(
        read(json!({"state": "running", "message": "tests"})),
        Shown::Busy(Some("tests".into()))
    );
    assert_eq!(
        read(json!({"state": "succeeded"})),
        Shown::Done(Level::Ok, "Succeeded".into())
    );
    assert_eq!(
        read(json!({"state": "failed", "message": "boom"})),
        Shown::Done(Level::Error, "boom".into())
    );
    assert_eq!(
        read(json!({"state": "denied"})),
        Shown::Done(Level::Error, "Denied".into())
    );
    assert_eq!(progress_of(&Payload::text("x")), Shown::Resting);
    for (state, label) in [
        (RunState::Idle, "Idle"),
        (RunState::AwaitingApproval, "Waiting for approval"),
        (RunState::Cancelled, "Cancelled"),
        (RunState::Failed, "Failed"),
    ] {
        assert_eq!(run_label(state), label);
    }
}

#[test]
fn levels_and_statuses() {
    assert_eq!(level_named("warn"), Level::Warn);
    assert_eq!(level_named("nope"), Level::Unknown);
    let status = status_of(
        &Payload::json(&json!({"level": "ok", "text": "fine"})),
        Level::Info,
    );
    assert_eq!((status.level, status.text.as_str()), (Level::Ok, "fine"));
    let plain = status_of(&Payload::text("hello"), Level::Warn);
    assert_eq!((plain.level, plain.text.as_str()), (Level::Warn, "hello"));
}

#[test]
fn a_badge_reads_a_run_state_and_its_exit() {
    let read = |value: Value| {
        let status = status_of(&Payload::json(&value), Level::Info);
        (status.level, status.text, status.detail)
    };
    let exit = |extra: Value| {
        let mut exit = json!({"success": false, "code": 2, "duration_ms": 10});
        exit.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        json!({"state": "failed", "exit": exit})
    };
    let text = |level, text: &str, detail: Option<&str>| {
        (level, text.to_owned(), detail.map(str::to_owned))
    };
    assert_eq!(
        read(json!({"state": "idle"})),
        text(Level::Unknown, "Idle", None)
    );
    for state in ["awaiting_approval", "queued", "running"] {
        assert_eq!(read(json!({"state": state})).0, Level::Pending);
    }
    assert_eq!(
        read(json!({"state": "succeeded", "exit": {"success": true, "code": 0}})),
        text(Level::Ok, "Succeeded", Some("exit 0"))
    );
    assert_eq!(
        read(exit(json!({}))),
        text(Level::Error, "Failed (exit 2)", Some("exit 2"))
    );
    assert_eq!(
        read(exit(json!({"timed_out": true}))).1,
        "Failed (timed out)"
    );
    assert_eq!(
        read(exit(json!({"cancelled": true}))).1,
        "Failed (cancelled)"
    );
    assert_eq!(
        read(exit(json!({"code": null}))).1,
        "Failed (ended by a signal)"
    );
    assert_eq!(
        read(json!({"state": "failed", "message": "no such program"})),
        text(Level::Error, "Failed", Some("no such program"))
    );
    assert_eq!(read(json!({"state": "cancelled"})).0, Level::Warn);
    assert_eq!(read(json!({"state": "denied"})).0, Level::Warn);
}

#[test]
fn tables_from_json_arrays_and_csv() {
    let table = typed(
        wellknown::TABLE,
        r#"{"columns": [{"key": "a", "label": "A"}], "rows": [{"a": 1}, {"a": null}]}"#,
    );
    let grid = table_of(&table, None).unwrap();
    assert_eq!(grid.columns[0].label.as_deref(), Some("A"));
    assert_eq!(grid.rows, [vec!["1".to_owned()], vec![String::new()]]);

    let objects = Payload::json(&json!([{"name": "x", "n": 2}, {"name": "y"}]));
    let grid = table_of(&objects, None).unwrap();
    assert_eq!(
        grid.columns
            .iter()
            .map(|c| c.key.as_str())
            .collect::<Vec<_>>(),
        ["n", "name"]
    );
    assert_eq!(grid.rows[1], ["", "y"]);

    let arrays = Payload::json(&json!([["a", "b"], ["c"]]));
    let grid = table_of(&arrays, None).unwrap();
    assert_eq!(grid.rows, [vec!["a", "b"], vec!["c", ""]]);

    let given = json!([{"key": "1", "label": "Second"}]);
    let grid = table_of(&arrays, Some(&given)).unwrap();
    assert_eq!(grid.rows, [vec!["b"], vec![""]]);
    let grid = table_of(&arrays, Some(&json!([]))).unwrap();
    assert_eq!(grid.columns.len(), 2);

    let csv = typed(
        "text/csv",
        "name,note\r\nx,\"a, \"\"b\"\"\"\n\ny,\"two\nlines\"\n",
    );
    let grid = table_of(&csv, None).unwrap();
    assert_eq!(grid.columns[1].label.as_deref(), Some("note"));
    assert_eq!(grid.rows, [vec!["x", "a, \"b\""], vec!["y", "two\nlines"]]);

    assert!(
        table_of(&Payload::json(&json!({"nope": 1})), None)
            .unwrap_err()
            .starts_with("expected a table")
    );
    assert!(table_of(&typed("application/json", "{"), None).is_err());
    assert_eq!(
        table_of(&Payload::text("x"), None).unwrap_err(),
        "a table can't show text/plain"
    );
    assert_eq!(
        table_of(&Payload::json(&json!([])), None).unwrap(),
        Grid::default()
    );
    assert_eq!(csv_records(""), Vec::<Vec<String>>::new());
    assert_eq!(csv_table("").rows, Vec::<Value>::new());
}

#[test]
fn series_and_numbers() {
    let series = series_of(&Payload::json(
        &json!({"series": [{"name": "a", "values": [1, null]}]}),
    ))
    .unwrap();
    assert_eq!(series.series[0].values, [Some(1.0), None]);
    assert!(
        series_of(&Payload::text("x"))
            .unwrap_err()
            .starts_with("expected named series")
    );
    let rows = vec![
        vec!["1,204".to_owned()],
        vec!["40%".to_owned()],
        vec![" ".to_owned()],
    ];
    assert!(is_numeric(&rows, 0));
    assert!(!is_numeric(&rows, 1));
    assert!(!is_numeric(&[vec!["x".to_owned()]], 0));
    assert_eq!(numeric("-3.5"), Some(-3.5));
}
