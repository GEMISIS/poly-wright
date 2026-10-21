use super::*;

#[test]
fn input_messages_read_as_the_protocol_spells_them() {
    let messages = [
        json!({"t": "pointer", "kind": "down", "button": "left", "x": 1.5, "y": 2.0, "buttons": [], "mods": ["shift"]}),
        json!({"t": "wheel", "dx": 0.0, "dy": -3.0, "unit": "lines", "x": 1.0, "y": 1.0, "mods": []}),
        json!({"t": "key", "kind": "up", "code": "KeyW", "repeat": false, "mods": []}),
        json!({"t": "text", "text": "hé"}),
        json!({"t": "focus", "focused": true}),
    ];
    for message in messages {
        let Ok(Arrived::Input(input)) = Arrived::parse(&message) else {
            unreachable!("{message} is input")
        };
        assert_eq!(serde_json::to_value(input.message()).unwrap(), message);
    }
    assert_eq!(
        Arrived::parse(&json!({"t": "visible", "visible": false})),
        Ok(Arrived::Visible(false))
    );
}

#[test]
fn what_isnt_an_input_message_is_refused_with_why() {
    let refused = [
        json!({"t": "visible"}),
        json!({"t": "warp"}),
        json!({"kind": "move"}),
        json!({"t": "pointer", "kind": "sideways", "x": 0.0, "y": 0.0}),
    ];
    for value in refused {
        assert!(Arrived::parse(&value).is_err(), "{value}");
    }
}
