use super::*;

fn at(text: &str) -> Timestamp {
    crate::clock::Timestamp::parse_rfc3339(text).unwrap()
}

fn need(stage: &str, purpose: Option<&str>) -> StageNeed {
    StageNeed {
        stage: stage.to_string(),
        writes: vec!["audio/*".to_string()],
        purpose: purpose.map(str::to_string),
        ..StageNeed::default()
    }
}

#[test]
fn a_refusal_holds_seven_days_by_the_bare_model_then_lapses() {
    let now = at("2026-11-10T05:08:30Z");
    let mut refused = ToolsRefused::new();
    let until = note(
        &mut refused,
        "google/gemini-omni-1.2-flash",
        "Function calling is not enabled for this model",
        now,
    );
    assert_eq!(until, at("2026-11-17T05:08:30Z"));
    assert_eq!(refused["gemini-omni-1.2-flash"].until, until);
    assert!(holds(&refused, "gemini-omni-1.2-flash", now));
    assert!(holds(
        &refused,
        "openrouter/gemini-omni-1.2-flash",
        at("2026-11-17T05:08:29Z")
    ));
    assert!(!holds(&refused, "gemini-omni-1.2-flash", until));
    assert!(!holds(&refused, "lyria-002", now));
}

#[test]
fn while_it_holds_the_model_is_unfit_for_every_media_purpose_and_then_it_is_not() {
    // Marks are read against the clock, so this one is now.
    let now = Timestamp::now();
    let mut refused = ToolsRefused::new();
    note(&mut refused, "gemini-omni-1.2-flash", "no tools", now);
    let needs = [
        need("music", Some("music")),
        need("clip", Some("video")),
        need("plain", None),
    ];
    let marks = as_marks(&refused, &needs, UnfitMarks::default(), now);
    assert!(marks.is_unfit("gemini-omni-1.2-flash", "music"));
    assert!(marks.is_unfit("gemini-omni-1.2-flash", "video"));
    assert_eq!(marks.unfit.len(), 2);
    assert_eq!(marks.unfit[0].until, Some(now + Duration::days(HOLDS_DAYS)));
    // Lapsed: nothing is marked, and marks already there are kept.
    let mut kept = UnfitMarks::default();
    kept.mark_unfit("tunesmith-1", "music", "refused music");
    let later = now + Duration::days(HOLDS_DAYS);
    let marks = as_marks(&refused, &needs, kept.clone(), later);
    assert_eq!(marks, kept);
}
