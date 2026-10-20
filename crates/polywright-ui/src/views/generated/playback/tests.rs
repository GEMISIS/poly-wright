use serde_json::json;

use super::*;

fn data(path: &str) -> Target {
    Target::Data(path.to_owned())
}

/// A bind of `time` and `playing` to the data, holding `time` and
/// `playing`.
fn bind(time: Value, playing: Value) -> BTreeMap<String, Bind> {
    BTreeMap::from([
        (
            "time".to_owned(),
            Bind {
                target: data("/time"),
                value: time,
            },
        ),
        (
            "playing".to_owned(),
            Bind {
                target: data("/playing"),
                value: playing,
            },
        ),
    ])
}

#[test]
fn the_player_is_first_told_what_the_data_holds() {
    let mut synced = Synced::default();
    let step = sync(&bind(json!(2.0), json!(false)), &mut synced, None);
    assert_eq!(step.control, Some(json!({"time": 2.0, "playing": false})));
    assert!(step.edits.is_empty());
    // Told once: the next frame says nothing.
    assert_eq!(
        sync(&bind(json!(2.0), json!(false)), &mut synced, None),
        Step::default()
    );
    // Nothing in the data yet: nothing to tell.
    let mut fresh = Synced::default();
    assert_eq!(
        sync(&bind(Value::Null, Value::Null), &mut fresh, None),
        Step::default()
    );
}

#[test]
fn what_the_player_says_goes_into_the_data_without_an_echo() {
    let mut synced = Synced::default();
    sync(&bind(json!(0), json!(false)), &mut synced, None);
    // It plays: time and playing are written.
    let report = json!({"time": 0.5, "playing": true, "duration": 12});
    let step = sync(&bind(json!(0), json!(false)), &mut synced, Some(&report));
    assert_eq!(step.control, None);
    assert_eq!(
        step.edits,
        [(data("/playing"), json!(true)), (data("/time"), json!(0.5))]
    );
    // The data caught up: nothing goes back.
    assert_eq!(
        sync(&bind(json!(0.5), json!(true)), &mut synced, None),
        Step::default()
    );
    // The same report again is no news; a time close enough is not written.
    let step = sync(&bind(json!(0.5), json!(true)), &mut synced, Some(&report));
    assert_eq!(step, Step::default());
    let close = json!({"time": 0.6, "playing": true});
    let step = sync(&bind(json!(0.5), json!(true)), &mut synced, Some(&close));
    assert_eq!(step, Step::default());
}

#[test]
fn a_control_s_change_is_sent_to_the_player() {
    let mut synced = Synced::default();
    sync(&bind(json!(0), json!(false)), &mut synced, None);
    sync(
        &bind(json!(0), json!(false)),
        &mut synced,
        Some(&json!({"time": 0, "playing": false})),
    );
    // A slider scrubs, a button plays.
    let step = sync(&bind(json!(7.5), json!(true)), &mut synced, None);
    assert_eq!(step.control, Some(json!({"time": 7.5, "playing": true})));
    // It says it plays, as told: nothing to write.
    let playing = json!({"time": 7.5, "playing": true});
    let step = sync(&bind(json!(7.5), json!(true)), &mut synced, Some(&playing));
    assert_eq!(step, Step::default());
    // The player paused on its own, then a button plays it again.
    let paused = json!({"playing": false});
    let step = sync(&bind(json!(7.5), json!(true)), &mut synced, Some(&paused));
    assert_eq!(step.edits, [(data("/playing"), json!(false))]);
    assert_eq!(step.control, None);
    let step = sync(&bind(json!(7.5), json!(true)), &mut synced, None);
    assert_eq!(step.control, Some(json!({"playing": true})));
}

#[test]
fn trim_points_and_other_values_are_compared_exactly() {
    assert!(same("time", &json!(1.0), &json!(1.2)));
    assert!(!same("time", &json!(1.0), &json!(1.5)));
    assert!(!same("in", &json!(1.0), &json!(1.2)));
    assert!(!same("time", &json!("a"), &json!(1)));
    let bind = BTreeMap::from([(
        "in".to_owned(),
        Bind {
            target: Target::File {
                file: ".polywright/panels/cut/state.json".to_owned(),
                pointer: "/in".to_owned(),
            },
            value: json!(1),
        },
    )]);
    let mut synced = Synced::default();
    // A trim handle moved in the player.
    let step = sync(&bind, &mut synced, Some(&json!({"in": 2.5})));
    assert_eq!(step.edits.len(), 1);
    assert_eq!(step.control, None);
}
