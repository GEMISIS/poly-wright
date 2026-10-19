use super::*;

#[test]
fn notices_queue_with_ids() {
    let mut notices = Notices::default();
    notices.push(NoticeLevel::Info, "a".to_string());
    notices.push(NoticeLevel::Warning, "b".to_string());
    notices.push(NoticeLevel::Error, "c".to_string());
    let ids: Vec<u64> = notices.items().iter().map(|notice| notice.id).collect();
    assert_eq!(ids, [1, 2, 3]);

    notices.dismiss(2);
    let texts: Vec<&str> = notices.items().iter().map(|n| n.text.as_str()).collect();
    assert_eq!(texts, ["a", "c"]);
}

#[test]
fn only_the_newest_notices_stay() {
    let mut notices = Notices::default();
    for n in 0..6 {
        notices.push(NoticeLevel::Info, n.to_string());
    }
    let texts: Vec<&str> = notices.items().iter().map(|n| n.text.as_str()).collect();
    assert_eq!(texts.len(), MAX_NOTICES);
    assert_eq!(texts, ["2", "3", "4", "5"]);
}
