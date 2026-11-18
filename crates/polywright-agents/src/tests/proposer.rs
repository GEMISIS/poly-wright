//! The Panel Proposer: it reads the project and proposes, through tools
//! whose schemas match their argument types, and has no way to change the
//! project or start anything.

use polywright_backend::tools::{
    CHECK_ENVIRONMENT, CheckEnvironmentArgs, DESCRIBE_CATALOG, DRAFT_PANEL, DROP_PANEL,
    DescribeCatalogArgs, DraftPanelArgs, DropPanelArgs, FIND_ITEMS, LIST_DIR, PanelIdArgs,
    READ_FILE, READ_PANEL, SEARCH_FILES, SET_PROPOSAL, SetProposalArgs,
};
use polywright_core::panel_proposal::{FieldSketch, ItemSketch, Limit, Main, NeedFirst, Section};
use serde_json::{Value, json};

use super::{check, holds, holds_item, nesting, tool};
use crate::proposer::{PANEL_PROPOSER_ID, PROPOSER};
use crate::{catalog, guide};

/// One need of each kind, as the proposer writes them.
fn needs() -> Vec<Value> {
    vec![
        json!({"need": "kind", "id": "tuning", "why": "The physics numbers are constants.",
               "fields": [{"name": "gravity", "holds": "number", "about": "Pixels per frame, per frame."}]}),
        json!({"need": "items", "kind": "tuning", "why": "Today's values.",
               "items": [{"id": "default", "name": "Default"}]}),
        json!({"need": "command", "id": "play", "title": "Play", "argv": ["./build/game"],
               "why": "To run the game."}),
        json!({"need": "live_view", "command": "command/play", "why": "To play it in the panel."}),
        json!({"need": "task", "specialist": "coder", "title": "Read the tuning",
               "what": "Load gravity from the tuning item."}),
    ]
}

/// A whole proposal, every field written.
fn proposal() -> Value {
    json!({
        "title": "Gameplay",
        "panel_id": "gameplay",
        "purpose": "Play, tune and extend the game in one place.",
        "main": {"component": "view.preview_frame", "what": "the game, running"},
        "sections": [{"name": "Ask the coder", "shows": "The game coder's status.",
                      "controls": ["A request box"]}],
        "needs_first": needs(),
        "cant_do_yet": [{"what": "Step through frames", "why": "The live view only plays."}],
        "assumptions": ["Fiona is the mage to tune first."]
    })
}

#[test]
fn the_proposer_reads_and_proposes_and_can_change_nothing() {
    let proposer = catalog().panel_proposer;
    assert_eq!(proposer.id, PANEL_PROPOSER_ID);
    assert_eq!(proposer.name, "Panel Proposer");
    let names: Vec<&str> = proposer.tools.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(
        names,
        [
            READ_FILE,
            LIST_DIR,
            SEARCH_FILES,
            FIND_ITEMS,
            READ_PANEL,
            CHECK_ENVIRONMENT,
            DESCRIBE_CATALOG,
            SET_PROPOSAL,
            DRAFT_PANEL,
            DROP_PANEL,
        ]
    );
    // Every tool of the Project Agent's that changes the project or starts
    // work is one the proposer lacks: a proposal changes nothing until the
    // user builds it.
    let reads = [READ_FILE, LIST_DIR, SEARCH_FILES, FIND_ITEMS, READ_PANEL];
    for tool in catalog().project_agent.tools {
        let shared = names.contains(&tool.name.as_str());
        let harmless = reads.contains(&tool.name.as_str()) || tool.name == CHECK_ENVIRONMENT;
        assert_eq!(shared, harmless, "{}", tool.name);
    }
    // Its tools are ones a model API takes.
    for spec in &proposer.tools {
        let schema = spec.parameters.to_string();
        assert!(
            !schema.contains("\"$ref\"") && !schema.contains("oneOf"),
            "{}",
            spec.name
        );
        assert!(
            nesting(&spec.parameters) <= 6,
            "{} nests shallowly",
            spec.name
        );
    }
    // It reads a panel to rework it, never to dispatch its change.
    let read = &tool(&proposer.tools, READ_PANEL).description;
    assert!(read.contains("Read the panel a proposal reworks"), "{read}");
    assert!(!read.contains("dispatch"), "{read}");
}

#[test]
fn every_proposer_tool_matches_its_argument_type() {
    let tools = catalog().panel_proposer.tools;
    holds::<SetProposalArgs>(&tools, SET_PROPOSAL, proposal());
    holds::<DraftPanelArgs>(&tools, DRAFT_PANEL, json!({"spec": "panel_id: gameplay"}));
    holds::<DropPanelArgs>(&tools, DROP_PANEL, json!({"panel_id": "sprites"}));
    holds::<DescribeCatalogArgs>(&tools, DESCRIBE_CATALOG, json!({}));
    holds::<CheckEnvironmentArgs>(&tools, CHECK_ENVIRONMENT, json!({}));
    holds::<PanelIdArgs>(&tools, READ_PANEL, json!({"id": "gameplay"}));
    let set = &tool(&tools, SET_PROPOSAL).parameters["properties"];
    holds_item::<Main>(
        &set["main"],
        json!({"component": "view.preview_frame", "what": "the game"}),
    );
    holds_item::<Section>(
        &set["sections"]["items"],
        json!({"name": "Tuning", "shows": "The tuning item.", "controls": ["Edit each value"]}),
    );
    holds_item::<Limit>(
        &set["cant_do_yet"]["items"],
        json!({"what": "Step through frames", "why": "The live view only plays."}),
    );
    let need = &set["needs_first"]["items"];
    holds_item::<FieldSketch>(
        &need["properties"]["fields"]["items"],
        json!({"name": "gravity", "holds": "number", "about": "How fast things fall."}),
    );
    holds_item::<ItemSketch>(
        &need["properties"]["items"]["items"],
        json!({
            "id": "default", "name": "Default",
            "fields": {"gravity": 0.5}, "links": {"stage": "stage/first"},
        }),
    );
    // Each need the schema names is one the type reads, with the fields
    // the schema gives it, and no other need is named.
    let named: Vec<&str> = need["properties"]["need"]["enum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|name| name.as_str().unwrap())
        .collect();
    let mut read = Vec::new();
    for value in needs() {
        assert_eq!(check(need, &value, "need"), Ok(()), "{value}");
        let parsed: NeedFirst = serde_json::from_value(value.clone()).unwrap();
        // Written back, it has only the fields the schema lists.
        let written = serde_json::to_value(&parsed).unwrap();
        assert_eq!(written, value);
        read.push(written["need"].as_str().unwrap().to_owned());
    }
    assert_eq!(read, named);
    // A need the type doesn't know, or one missing what it holds, is
    // refused when it is read.
    for bad in [
        json!({"need": "wish", "why": "w"}),
        json!({"need": "kind", "id": "tuning", "why": "w"}),
    ] {
        assert!(
            serde_json::from_value::<NeedFirst>(bad.clone()).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn the_proposer_is_told_to_propose_a_place_to_work_and_draft_it() {
    let instructions = catalog().panel_proposer.instructions;
    assert!(instructions.starts_with(PROPOSER));
    // The panel format the designer is given follows: its draft is a spec.
    assert!(instructions.ends_with(&guide::panel_guide()));
    for said in [
        "Nothing is built yet, and nothing will be until they press \"Build it\"",
        "Call set_proposal with the whole proposal, then draft_panel with the whole spec: both, \
         in this turn.",
        "ask the one or two questions whose answers would change the panel most",
        "Never ask what the project's files answer",
        "A panel a person works in (making, tuning or playing what the project makes) is a \
         workspace",
        "Never stand in for the thing with its source files or a document about it",
        "give the agent one request box, never a row of buttons with prompts you guessed",
        "`needs_first`: what the project lacks that the best panel needs. Use it rather than \
         proposing less.",
        "never a panel with nothing to tune",
        "`cant_do_yet`: what was asked that no component does",
        "It may bind a kind, an item or a command you listed under needs_first, as if it were \
         there",
        "You have no tool that writes a file, changes an item or starts an agent or a command",
    ] {
        assert!(instructions.contains(said), "{said}");
    }
}

#[test]
fn the_proposer_is_told_to_write_each_item_s_values_itself() {
    let said = catalog().panel_proposer.instructions;
    for told in [
        "An item you list is made exactly as you write it, so write its values (`fields`)",
        "No agent fills an item in later (a coder cannot change items), so never list a task \
         for that.",
        "A field's `about` says what it is, never what it is today.",
        "is view.graph over those items, with the dependency a link between them",
        "A list of a kind the project has no items of shows nothing to pick",
        "The draft then shows the picked item's own with `item: $system.tuning`.",
        "A task that makes the code read values the panel edits names those items in `reads`.",
        "never tell it to read an item's record or anything under `.polywright/`",
        "give the kind a link (`holds`: link:<kind>) and link each item to its own",
        "an item you listed is drawn with the values you gave it",
    ] {
        assert!(said.contains(told), "{told}");
    }
}

#[test]
fn the_proposer_is_told_how_a_set_of_panels_is_proposed() {
    for phrase in [
        "# A set of panels",
        "one set_proposal and one draft_panel for each, told apart by `panel_id`",
        "List what the project needs first once, in the first panel that uses it",
        "drop_panel takes one out when the user doesn't want it",
        "never fold two into one tabbed panel",
    ] {
        assert!(PROPOSER.contains(phrase), "says {phrase:?}");
    }
    let tools = catalog().panel_proposer.tools;
    let drop = &tool(&tools, DROP_PANEL).description;
    assert!(drop.contains("The set keeps at least one panel"), "{drop}");
}
