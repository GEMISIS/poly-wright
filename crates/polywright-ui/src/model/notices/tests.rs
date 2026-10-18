use super::*;

#[test]
fn notices_queue_with_ids_and_errors_sound() {
    let mut notices = Notices::default();
    let mut feedback = Feedback::default();
    notices.push(NoticeLevel::Info, "a".to_string(), &mut feedback);
    notices.push(NoticeLevel::Warning, "b".to_string(), &mut feedback);
    assert!(feedback.cues().is_empty());
    notices.push(NoticeLevel::Error, "c".to_string(), &mut feedback);
    assert_eq!(feedback.take(), [Cue::Error]);
    let ids: Vec<u64> = notices.items().iter().map(|notice| notice.id).collect();
    assert_eq!(ids, [1, 2, 3]);

    notices.dismiss(2);
    let texts: Vec<&str> = notices.items().iter().map(|n| n.text.as_str()).collect();
    assert_eq!(texts, ["a", "c"]);
}

#[test]
fn only_the_newest_notices_stay() {
    let mut notices = Notices::default();
    let mut feedback = Feedback::default();
    for n in 0..6 {
        notices.push(NoticeLevel::Info, n.to_string(), &mut feedback);
    }
    let texts: Vec<&str> = notices.items().iter().map(|n| n.text.as_str()).collect();
    assert_eq!(texts.len(), MAX_NOTICES);
    assert_eq!(texts, ["2", "3", "4", "5"]);
}
