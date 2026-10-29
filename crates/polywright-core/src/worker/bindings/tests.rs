use super::*;

#[test]
fn a_cards_options_bind_ask_or_unbind_the_field_by_its_label() {
    let broken = BrokenBinding {
        item: "character/frog".into(),
        field: "speed".into(),
        label: "Speed".into(),
        name: "MOVE_SPEED".into(),
        path: "scripts/player.gd".into(),
        why: "is no longer in scripts/player.gd".into(),
        candidates: vec!["scripts/a.gd".into(), "scripts/b.gd".into()],
    };
    let card = card(&broken);
    assert_eq!(card.id, "binding:character/frog#speed");
    assert_eq!(card.item, "character/frog");
    assert_eq!(
        card.title,
        "Speed's constant MOVE_SPEED is no longer in scripts/player.gd"
    );
    assert_eq!(card.why, WHY);
    let options: Vec<(&str, &str)> = card
        .options
        .iter()
        .map(|o| (o.choice.as_str(), o.label.as_str()))
        .collect();
    assert_eq!(
        options,
        [
            ("use:scripts/a.gd", "Bind it to MOVE_SPEED in scripts/a.gd"),
            ("use:scripts/b.gd", "Bind it to MOVE_SPEED in scripts/b.gd"),
            (AGENT, "Ask the Project Agent to fix it"),
            (UNBIND, "Unbind Speed"),
        ]
    );
}
