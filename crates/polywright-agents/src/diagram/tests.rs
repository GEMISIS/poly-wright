//! The diagram's tests: it draws the real graphs.

use super::*;

#[test]
fn every_agent_has_a_section_with_a_diagram_and_a_table() {
    let doc = markdown();
    for agent in agents() {
        assert!(
            doc.contains(&format!("## {}\n", agent.name)),
            "{}",
            agent.name
        );
        for stage in stages(&agent.graph) {
            let row = format!("| {} |", text(stage, "name"));
            assert!(doc.contains(&row), "{row}");
        }
    }
    assert_eq!(doc.matches("```mermaid").count(), agents().len());
    assert_eq!(doc.matches("flowchart TD").count(), agents().len());
}

#[test]
fn the_legend_lists_each_role_as_the_table_has_it() {
    let doc = legend();
    for role in Role::ALL {
        let names = roles::table().names(role);
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        assert!(doc.contains(&priority(&names)), "{}", role.word());
    }
    assert!(doc.contains("Project Agent only"));
    assert!(doc.contains("setup interview"));
    assert!(doc.contains("panels"));
}

#[test]
fn reviews_fan_out_and_conditions_are_drawn() {
    let doc = markdown();
    assert!(doc.contains("reviews implement"));
    assert!(doc.contains("re-ordered at dispatch"));
    assert!(doc.contains("subgraph workers"));
    assert!(doc.contains("==>|\"fan out\"|"));
    assert!(doc.contains("==>|\"results\"|"));
    assert!(doc.contains("-. \"error_recovery (error)\" .->"));
    assert!(doc.contains(", gated"));
    assert!(doc.contains("picked from the catalog by the file's type"));
    assert!(doc.contains("([\""));
}

#[test]
fn a_graph_without_edges_or_stages_draws_nothing_and_a_bad_edge_is_skipped() {
    let empty = json!({});
    assert_eq!(flowchart(&empty, &[]), "flowchart TD\n");
    assert!(table(&empty, &[]).ends_with("| --- | --- | --- | --- |\n"));
    let graph = json!({
        "stages": [{"name": "a", "model": {}}],
        "edges": [{"name": "x", "from": "a", "to": "gone"}],
    });
    let drawn = flowchart(&graph, &[]);
    assert!(drawn.contains("s0[\"a<br/>by file type · default\"]"));
    assert!(!drawn.contains("-->"));
    let fan = json!({
        "stages": [{"name": "a", "mode": {"fan_out": {
            "merge_stage": "gone", "workers_available": [{"stage": "gone"}]}}}],
    });
    assert!(!flowchart(&fan, &[]).contains("fan out"));
    assert_eq!(quoted("a\"b"), "\"a'b\"");
}
