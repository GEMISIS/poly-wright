//! Tool results routed into regions.

use leviath_core::region::{RegionKind, Volatility};
use polywright_backend::{region_text, route as route_into};
use serde_json::json;

use super::*;
use crate::context_regions::{CHECKS, FILE_READS, PANEL_READS};

fn call(id: &str, name: &str, arguments: Value) -> TurnItem {
    TurnItem::ToolCall {
        id: id.to_string(),
        name: name.to_string(),
        arguments,
        thought_signature: None,
    }
}

fn result(id: &str, output: &str) -> TurnItem {
    TurnItem::ToolResult {
        id: id.to_string(),
        output: output.to_string(),
        is_error: false,
    }
}

fn failed(id: &str, output: &str) -> TurnItem {
    TurnItem::ToolResult {
        id: id.to_string(),
        output: output.to_string(),
        is_error: true,
    }
}

fn output_of(history: &[TurnItem], id: &str) -> String {
    history
        .iter()
        .find_map(|item| match item {
            TurnItem::ToolResult { id: at, output, .. } if at == id => Some(output.clone()),
            _ => None,
        })
        .unwrap()
}

fn routed(region: &'static str, key: &str) -> Option<Route> {
    Some(Route::new(region, key.to_string()))
}

#[test]
fn each_read_routes_to_its_region_under_what_it_read() {
    let cases = [
        (
            READ_FILE,
            json!({"path": "src/a.rs"}),
            routed(FILE_READS, "src/a.rs"),
        ),
        (
            READ_FILE,
            json!({"path": "src/a.rs", "start_line": 40, "max_lines": 20}),
            routed(FILE_READS, "src/a.rs from line 40 (20 lines)"),
        ),
        (LIST_DIR, json!({}), routed(FILE_READS, "list_dir .")),
        (
            LIST_DIR,
            json!({"path": ""}),
            routed(FILE_READS, "list_dir ."),
        ),
        (
            LIST_DIR,
            json!({"path": "src"}),
            routed(FILE_READS, "list_dir src"),
        ),
        (
            SEARCH_FILES,
            json!({"query": "TODO"}),
            routed(FILE_READS, "search_files \"TODO\""),
        ),
        (
            SEARCH_FILES,
            json!({"query": "TODO", "path": "src"}),
            routed(FILE_READS, "search_files \"TODO\" in src"),
        ),
        (
            READ_PANEL,
            json!({"id": "board"}),
            routed(PANEL_READS, "board"),
        ),
        (
            PANEL_VERSIONS,
            json!({"id": "board"}),
            routed(PANEL_READS, "board versions"),
        ),
        (CHECK_ENVIRONMENT, json!({}), routed(CHECKS, "environment")),
        (
            CHECK_CAPABILITY,
            json!({"needs": [{"mime": "image/png"}]}),
            routed(CHECKS, "capability [{\"mime\":\"image/png\"}]"),
        ),
        (
            TASK_STATUS,
            json!({"task": "task_1"}),
            routed(TASKS, "task_1"),
        ),
        (TASK_STATUS, json!({}), routed(TASKS, ALL)),
        (
            SAVE_ITEM,
            json!({"kind": "shot", "item": "opening"}),
            routed(FOCUS, "shot/opening"),
        ),
        (
            KEEP_ATTACHMENT,
            json!({"attachment": "pic1", "kind": "character", "item": "mira"}),
            routed(FOCUS, "character/mira"),
        ),
    ];
    for (name, arguments, expected) in cases {
        assert_eq!(route(name, &arguments), expected, "{name} {arguments}");
    }
}

#[test]
fn calls_routed_nowhere_or_missing_what_names_them_stay_in_the_conversation() {
    let cases = [
        ("ask_user", json!({"question": "?"})),
        ("dispatch_specialist", json!({})),
        (READ_FILE, json!({})),
        (SEARCH_FILES, json!({"path": "src"})),
        (READ_PANEL, json!({})),
        (PANEL_VERSIONS, json!({})),
        (CHECK_CAPABILITY, json!({})),
        (SAVE_ITEM, json!({"kind": "shot"})),
        (SAVE_ITEM, json!({"item": "opening"})),
        (SAVE_ITEM, json!({"kind": "Not a kind!", "item": "x"})),
    ];
    for (name, arguments) in cases {
        assert_eq!(route(name, &arguments), None, "{name} {arguments}");
    }
}

#[test]
fn a_read_is_stored_and_a_later_read_of_the_same_replaces_it() {
    let history = vec![
        TurnItem::user("look at a.rs"),
        call("c1", READ_FILE, json!({"path": "a.rs"})),
        result("c1", "1: old"),
        call("c2", READ_PANEL, json!({"id": "board"})),
        result("c2", "the board"),
        call("c3", CHECK_ENVIRONMENT, json!({})),
        result("c3", "git 2.4"),
        call("c4", READ_FILE, json!({"path": "a.rs"})),
        result("c4", &format!("1: new{HAND_OFF_NOW}")),
        call("c5", READ_FILE, json!({"path": "gone.rs"})),
        failed("c5", "no such file"),
        call("c6", "ask_user", json!({})),
        result("c6", "The user answered: yes"),
    ];
    let routed = Routed::of(&history);
    let (regions, pointers) = routed.regions();
    let names: Vec<&str> = regions.iter().map(|region| region.name.as_str()).collect();
    assert_eq!(names, [FILE_READS, PANEL_READS, CHECKS]);
    let holds = [FILE_READS_HOLD, PANEL_READS_HOLD, CHECKS_HOLD];
    for ((region, kept), says) in regions.iter().zip([16, 6, 8]).zip(holds) {
        assert_eq!(
            region.kind,
            RegionKind::HashMap {
                max_entries: Some(kept)
            }
        );
        assert_eq!(region.volatility, Volatility::Rewritten);
        assert_eq!(region.description.as_deref(), Some(says));
        assert!(region.describe_in_prompt);
    }
    assert_eq!(regions[0].keys(), ["a.rs"]);
    assert_eq!(region_text(&regions[0]), "1: new", "the nudge stays behind");
    assert_eq!(region_text(&regions[1]), "the board");
    assert_eq!(region_text(&regions[2]), "git 2.4");

    let sent = routed.pointed(history, &regions, &pointers);
    // Leviath's own pointer, each with the start of what its call returned.
    let pointer = |preview: &str| {
        format!(
            "[output (2 tokens) is in your context under the 'file_reads' heading - it is \
             already in this prompt, so no tool call is needed to see it. Preview: {preview}]"
        )
    };
    assert_eq!(output_of(&sent, "c1"), pointer("1: old"));
    assert_eq!(
        output_of(&sent, "c4"),
        format!("{}{HAND_OFF_NOW}", pointer("1: new"))
    );
    assert!(output_of(&sent, "c2").contains("under the 'panel_reads' heading"));
    assert!(output_of(&sent, "c3").contains("under the 'checks' heading"));
    assert_eq!(output_of(&sent, "c5"), "no such file");
    assert_eq!(output_of(&sent, "c6"), "The user answered: yes");
}

#[test]
fn reads_past_the_regions_budget_stay_in_the_conversation() {
    let mut history = vec![TurnItem::user("read them all")];
    for n in 0..=FILE_READS_KEPT {
        let id = format!("c{n}");
        history.push(call(&id, READ_FILE, json!({"path": format!("f{n}.rs")})));
        history.push(result(&id, &format!("file {n}")));
    }
    let routed = Routed::of(&history);
    let (regions, pointers) = routed.regions();
    assert_eq!(regions[0].entry_count(), FILE_READS_KEPT);
    assert!(regions[0].get_by_key("f0.rs").is_none());
    // Held, but with no pointer (its region could not take it): as it was.
    let unpointed = routed.pointed(history.clone(), &regions, &Pointers::new());
    assert_eq!(output_of(&unpointed, "c1"), "file 1");
    let sent = routed.pointed(history, &regions, &pointers);
    assert_eq!(
        output_of(&sent, "c0"),
        "file 0",
        "evicted, so it stays as it was"
    );
    assert!(output_of(&sent, "c1").starts_with("[output (2 tokens) is in your context"));
    // Without the region in the context, nothing is pointed at it.
    let none = routed.pointed(sent.clone(), &[], &pointers);
    assert_eq!(output_of(&none, "c1"), output_of(&sent, "c1"));
}

#[test]
fn tasks_and_items_are_routed_only_since_the_user_last_wrote() {
    let history = vec![
        TurnItem::user("how is it going?"),
        call("old", TASK_STATUS, json!({"task": "task_1"})),
        result("old", "Task 1 then"),
        TurnItem::user("and now?"),
        call("t1", TASK_STATUS, json!({"task": "task_2"})),
        result("t1", "Task 2 now"),
        call("all", TASK_STATUS, json!({})),
        result("all", "every task"),
        call("s1", SAVE_ITEM, json!({"kind": "shot", "item": "opening"})),
        result("s1", &format!("Saved shot/opening.{HAND_OFF_NOW}")),
        call("s2", SAVE_ITEM, json!({"kind": "shot", "item": "bad"})),
        failed("s2", "There is no item"),
    ];
    let routed = Routed::of(&history);
    assert_eq!(
        routed.tasks,
        [Report {
            call: "t1".to_string(),
            task: "task_2".to_string(),
            text: "Task 2 now".to_string(),
        }]
    );
    assert!(routed.all_tasks);
    assert_eq!(routed.saved, [ItemKey::parse("shot/opening").unwrap()]);
    assert_eq!(
        routed
            .regions()
            .0
            .iter()
            .map(Region::entry_count)
            .sum::<usize>(),
        0
    );
    // The regions as the request builds them: the task's report and the
    // item, as it is now.
    let mut tasks = keyed_region(TASKS, "Tasks.", Volatility::Rewritten, 100, None);
    let pointer = route_into(&mut tasks, "task_2", "Task 2 now".into()).unwrap();
    let mut focus = keyed_region(FOCUS, "Items.", Volatility::Rewritten, 100, None);
    focus
        .upsert_by_key("shot/opening", "shot/opening", 3)
        .unwrap();
    let pointers = Pointers::from([("t1".to_string(), pointer.clone())]);
    let sent = routed.pointed(history, &[tasks, focus], &pointers);
    assert_eq!(output_of(&sent, "old"), "Task 1 then");
    assert_eq!(output_of(&sent, "t1"), pointer);
    assert_eq!(
        output_of(&sent, "all"),
        "[The tasks are in your context under [tasks], as they are now.]"
    );
    assert_eq!(
        output_of(&sent, "s1"),
        format!(
            "Saved shot/opening.\n[It is in your context under [focus] → ### [shot/opening]: no \
             call is needed to see it.]{HAND_OFF_NOW}"
        )
    );
    assert_eq!(output_of(&sent, "s2"), "There is no item");
}

#[test]
fn every_task_is_pointed_at_only_while_the_region_lists_some() {
    let history = vec![
        call("all", TASK_STATUS, json!({})),
        result("all", "No tasks yet."),
    ];
    let routed = Routed::of(&history);
    let empty = keyed_region(TASKS, "Tasks.", Volatility::Rewritten, 100, None);
    let sent = routed.pointed(history, &[empty], &Pointers::new());
    assert_eq!(output_of(&sent, "all"), "No tasks yet.");
}

#[test]
fn a_result_without_its_call_stays_as_it_is() {
    let history = vec![
        TurnItem::user("hi"),
        result("lost", "a result"),
        TurnItem::Agent {
            text: "hello".into(),
        },
    ];
    let routed = Routed::of(&history);
    assert_eq!(routed, Routed::default());
    assert_eq!(
        routed.pointed(history.clone(), &[], &Pointers::new()),
        history
    );
}
