use super::*;

#[test]
fn a_cards_options_bind_ask_or_unbind() {
    let broken = BrokenBinding {
        item: "character/frog".into(),
        field: "speed".into(),
        name: "MOVE_SPEED".into(),
        path: "scripts/player.gd".into(),
        why: "is no longer in scripts/player.gd".into(),
        candidates: vec!["scripts/a.gd".into()],
    };
    let card = card(&broken);
    assert_eq!(card.id, "binding:character/frog#speed");
    let choices: Vec<&str> = card.options.iter().map(|o| o.choice.as_str()).collect();
    assert_eq!(choices, ["use:scripts/a.gd", AGENT, UNBIND]);
}
