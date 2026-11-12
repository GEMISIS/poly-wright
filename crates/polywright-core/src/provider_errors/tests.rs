use super::*;

#[test]
fn a_sent_tag_at_the_head_of_a_message_is_taken_out() {
    // After the kind's label, as Leviath writes it, the label kept.
    assert_eq!(
        without_sent_tags("Request failed: [timeout] [sent] calling: it failed"),
        "Request failed: [timeout] calling: it failed"
    );
    // At the start, with no label.
    assert_eq!(
        without_sent_tags("[not-sent] the stage gave no input"),
        "the stage gave no input"
    );
    // An unusable provider's detail, in brackets.
    assert_eq!(
        without_sent_tags("Check the key ([sent-unknown] HTTP 401: no)"),
        "Check the key (HTTP 401: no)"
    );
    // Inside a run's ending, after the stage's own words.
    assert_eq!(
        without_sent_tags("draw failed on flux: API error: [bad-request] [sent] HTTP 400"),
        "draw failed on flux: API error: [bad-request] HTTP 400"
    );
    // A tag that ends the text.
    assert_eq!(without_sent_tags("[sent]"), "");
}

#[test]
fn the_same_word_further_into_a_message_is_kept() {
    for text in [
        "the provider said [sent] twice",
        "HTTP 400: [\"x\"] [sent] is a field",
        "a [Big Tag] [not-sent] here",
        "odd] [sent-unknown] text",
        "nothing tagged at all",
    ] {
        assert_eq!(without_sent_tags(text), text);
    }
    // Only the head's tag goes; a later one in the body stays.
    assert_eq!(
        without_sent_tags("[sent] the body said [sent]"),
        "the body said [sent]"
    );
}
