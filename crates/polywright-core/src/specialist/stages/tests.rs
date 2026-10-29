use super::*;

fn decl(role: StageRole, purpose: Purpose, outputs: &[&str]) -> StageDecl {
    StageDecl {
        name: "draw".to_string(),
        role,
        purpose,
        outputs: outputs.iter().map(|mime| mime.to_string()).collect(),
        kind: None,
    }
}

#[test]
fn each_purpose_is_spelled_as_the_table_spells_it_with_its_family() {
    for purpose in Purpose::ALL {
        let spelled = serde_json::to_value(purpose).unwrap();
        assert_eq!(spelled, purpose.as_str());
        let read: Purpose = serde_json::from_value(spelled).unwrap();
        assert_eq!(read, purpose);
        // The purposes table knows each one, for the same family.
        let family = purpose.family().unwrap_or("text/*");
        let table: toml::Value =
            toml::from_str(include_str!("../../capability/purposes.toml")).unwrap();
        let known = table["infer"].as_array().unwrap().iter().any(|entry| {
            entry["purpose"].as_str() == Some(purpose.as_str())
                && entry["mime"].as_str() == Some(family)
        });
        assert!(known, "{}", purpose.as_str());
    }
    assert!(serde_json::from_str::<Purpose>("\"bgm\"").is_err());
}

#[test]
fn a_declaration_must_agree_with_what_its_stage_makes() {
    let image = ["image/png".to_string()];
    // Pictures, made by a make stage for sprites: nothing to say.
    let sprite = decl(StageRole::Make, Purpose::Sprite, &["image/*"]);
    assert!(sprite.problems(&image).is_empty());
    // A planning stage that makes nothing, for prose.
    assert!(
        decl(StageRole::Plan, Purpose::Prose, &[])
            .problems(&[])
            .is_empty()
    );
    // Outputs the graph doesn't make, or that leave out what it does.
    let said = sprite.problems(&[]);
    assert_eq!(
        said,
        [
            "Stage 'draw' declares outputs image/* but its graph makes none: declare exactly the \
             media types it makes."
        ]
    );
    let said = decl(StageRole::Make, Purpose::Sprite, &[]).problems(&image);
    assert!(
        said[0].contains("declares outputs none but its graph makes image/png"),
        "{said:?}"
    );
    // A purpose that is not of the family it makes, or text for media.
    let said = decl(StageRole::Make, Purpose::Music, &["image/*"]).problems(&image);
    assert_eq!(
        said,
        [
            "Stage 'draw' is for music, which is audio/*, but it makes image/*: one purpose per \
          stage, of the family it makes."
        ]
    );
    let said = decl(StageRole::Plan, Purpose::Music, &[]).problems(&[]);
    assert!(
        said[0].ends_with("but it makes no media: one purpose per stage, of the family it makes."),
        "{said:?}"
    );
    let said = decl(StageRole::Make, Purpose::Code, &["image/*"]).problems(&image);
    assert_eq!(
        said[0],
        "Stage 'draw' makes image/* but its purpose is code, which is text: give it the purpose \
         of what it makes."
    );
    // Only a stage that makes media has the make role.
    let said = decl(StageRole::Check, Purpose::Sprite, &["image/*"]).problems(&image);
    assert_eq!(said, ["Stage 'draw' makes media, so its role is make."]);
    let said = decl(StageRole::Make, Purpose::Prose, &[]).problems(&[]);
    assert_eq!(
        said,
        ["Stage 'draw' makes no media, so its role is not make."]
    );
}
