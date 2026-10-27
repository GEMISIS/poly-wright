//! An agent's definition as text: written with its graph nested, read
//! back, and what is wrong with text that isn't one.

use super::*;
use crate::tests::fixtures::video_maker;

#[test]
fn a_definition_reads_back_as_the_agent_it_shows() {
    let agent = video_maker();
    let text = definition_text(&agent);
    assert!(text.contains("\"graph\": {"), "nested: {text}");
    assert!(text.contains("\"system_prompt\""), "{text}");
    assert_eq!(parse_definition(&text, "video-maker"), Ok(agent));
}

#[test]
fn text_that_is_not_a_definition_says_what_is_wrong_and_where() {
    assert_eq!(
        parse_definition("{\n  \"id\": ", "video-maker"),
        Err("Line 2, column 8: EOF while parsing a value.".to_string())
    );
    assert_eq!(
        parse_definition("[1]", "video-maker"),
        Err("The definition is a JSON object, in braces.".to_string())
    );
    assert_eq!(
        parse_definition("{\"id\": \"video-maker\"}", "video-maker"),
        Err("Missing field `schema`.".to_string())
    );
    let mut agent = video_maker();
    agent.id = "other".to_string();
    let renamed = parse_definition(&definition_text(&agent), "video-maker");
    assert!(
        renamed.unwrap_err().starts_with("Its id names its file"),
        "the id stays"
    );
}

#[test]
fn a_definition_without_a_graph_has_none() {
    let mut value: Value = serde_json::from_str(&definition_text(&video_maker())).unwrap();
    value.as_object_mut().unwrap().remove("graph");
    let agent = parse_definition(&value.to_string(), "video-maker").unwrap();
    assert_eq!(agent.graph, Value::Null);
}
