use super::*;
use crate::pieces::tests::{hop_catalog, sprite_artist, sprite_artist_graph};

/// The Sprite Artist's stages as its design declares them: each media
/// stage with the kind it makes.
fn declared() -> Vec<StageDecl> {
    sprite_artist().stages
}

fn routed(graph: &mut Value) -> Vec<String> {
    routed_as(graph, &declared())
}

fn routed_as(graph: &mut Value, stages: &[StageDecl]) -> Vec<String> {
    let agent = sprite_artist();
    crate::repair::route_by_kind(graph, stages, (&agent.produces, &hop_catalog()))
}

/// Each plain edge of `graph`, as from, to and its hint.
fn plain_edges(graph: &Value) -> Vec<(String, String, String)> {
    edges(graph)
        .into_iter()
        .filter(plain)
        .map(|edge| {
            let said = |field: &str| edge[field].as_str().unwrap_or_default().to_owned();
            (said("from"), said("to"), said("hint"))
        })
        .collect()
}

#[test]
fn live_run_6_s_sprite_artist_branches_from_its_brief_by_the_task() {
    // Live run 6: brief, then the character sheets, then the tiles, then
    // the check, in one line, so a tile set's task drew a character sheet.
    let mut graph = sprite_artist_graph();
    let notes = routed(&mut graph);
    assert_eq!(
        notes,
        [
            "make_character_sheets went straight on to make_tiles, so a task for one kind made \
          both: brief_and_style now picks one by the task, and each goes on to deliver."
        ]
    );
    let hinted = |hint: &str| hint.to_owned();
    assert_eq!(
        plain_edges(&graph),
        [
            (
                "brief_and_style".to_owned(),
                "make_character_sheets".to_owned(),
                hinted("The task is for a Character's sprite")
            ),
            (
                "make_tiles".to_owned(),
                "deliver".to_owned(),
                hinted("Art done, verify and report")
            ),
            (
                "brief_and_style".to_owned(),
                "make_tiles".to_owned(),
                hinted("The task is for a Tile Set's tiles")
            ),
            (
                "make_character_sheets".to_owned(),
                "deliver".to_owned(),
                hinted("Art done, verify and report")
            ),
        ]
    );
    // The branch waits for the brief as the first one does.
    let branch = edges(&graph)
        .into_iter()
        .find(|edge| edge["name"] == "brief_and_style_to_make_tiles")
        .unwrap();
    assert_eq!(branch["gate"]["require_regions"], json!(["brief"]));
    // A first media stage that already goes on there gets no second way.
    let mut already = sprite_artist_graph();
    let edges_of = already["edges"].as_array_mut().unwrap();
    edges_of.push(json!({"name": "sheets_done", "from": "make_character_sheets", "to": "deliver"}));
    assert_eq!(routed(&mut already).len(), 1);
    let onward = plain_edges(&already).into_iter();
    let onward = onward.filter(|(from, to, _)| from == "make_character_sheets" && to == "deliver");
    assert_eq!(onward.count(), 1);
    // A second pass finds nothing more to split.
    assert!(routed(&mut graph).is_empty());
    // And Leviath takes the graph.
    graph["layout"]["total_budget_tokens"] = json!(100_000);
    let parsed: leviath_runtime::spec::graph::RunGraph =
        serde_json::from_value(graph).expect("Leviath reads the graph");
    let root = leviath_runtime::spec::issues::SpecPath::root();
    let checked = parsed.validate(&root.field("graph"));
    assert!(checked.is_ok(), "{checked:?}");
}

#[test]
fn a_design_is_left_as_it_is_where_the_route_isn_t_clear() {
    let before = sprite_artist_graph();
    let unchanged = |edit: &dyn Fn(&mut Value)| {
        let mut graph = before.clone();
        edit(&mut graph);
        let edited = graph.clone();
        assert!(routed(&mut graph).is_empty());
        assert_eq!(graph, edited);
    };
    // A stage the declarations don't name.
    unchanged(&|graph| {
        graph["stages"][2]["name"] = json!("make_more");
        graph["stages"][2]["description"] = json!("More art");
        for edge in graph["edges"].as_array_mut().unwrap() {
            for end in ["from", "to"] {
                if edge[end] == "make_tiles" {
                    edge[end] = json!("make_more");
                }
            }
        }
    });
    // A first media stage entered from two planning stages.
    unchanged(&|graph| {
        let mut again = graph["edges"][0].clone();
        again["from"] = json!("deliver");
        again["name"] = json!("again");
        graph["edges"].as_array_mut().unwrap().push(again);
    });
    // A second media stage that leads on to nothing.
    unchanged(&|graph| {
        let edges = graph["edges"].as_array_mut().unwrap();
        edges.retain(|edge| !(edge["from"] == "make_tiles" && plain(edge)));
    });
    // An agent that makes one kind.
    let mut graph = before.clone();
    let agent = sprite_artist();
    let one = &agent.produces[..1];
    let notes = crate::repair::route_by_kind(&mut graph, &declared(), (one, &hop_catalog()));
    assert!(notes.is_empty());
    // A media stage that declares no kind, or one it doesn't produce, and
    // a saved agent that declares nothing: words never say which.
    let mut graph = before.clone();
    let mut unsaid = declared();
    unsaid[2].kind = None;
    assert!(routed_as(&mut graph, &unsaid).is_empty());
    unsaid[2].kind = Some(KindRef {
        kind: polywright_core::kind::KindId::new("level").unwrap(),
        slot: None,
    });
    assert!(routed_as(&mut graph, &unsaid).is_empty());
    assert!(routed_as(&mut graph, &[]).is_empty());
    assert_eq!(graph, before);
}

#[test]
fn a_stage_makes_the_kind_its_declaration_names() {
    let agent = sprite_artist();
    let produces: Vec<&KindRef> = agent.produces.iter().collect();
    let stages = declared();
    let at = |name: &str| serves(&stages, name, &produces);
    assert_eq!(at("make_character_sheets"), Some(0));
    assert_eq!(at("make_tiles"), Some(1));
    assert_eq!(at("brief_and_style"), None);
    assert_eq!(at("nowhere"), None);
}

#[test]
fn a_kind_with_no_slot_named_is_hinted_by_its_name_and_a_taken_edge_name_is_numbered() {
    let catalog = hop_catalog();
    let set = KindRef {
        kind: polywright_core::kind::KindId::new("tileset").unwrap(),
        slot: None,
    };
    assert_eq!(hint(&set, &catalog), "The task is for a Tile Set");
    let edges = vec![
        json!({"from": "a", "to": "b", "name": "a_to_b"}),
        json!({"from": "a", "to": "b", "name": "a_to_b_2"}),
    ];
    assert_eq!(free_name(&edges, &json!("a"), &json!("b")), "a_to_b_3");
    assert_eq!(free_name(&edges, &json!("c"), &json!("b")), "c_to_b");
}
