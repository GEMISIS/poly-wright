use pipeui_core::payload::ContentHash;

use super::*;

#[test]
fn the_approval_strip_shows_variables_quoted_arguments_and_folder() {
    let mut command = pipeui_core::host::ResolvedCommand {
        panel: "p".to_owned(),
        node: "n".to_owned(),
        title: "T".to_owned(),
        argv: ["npm", "test", "a b", "it's", "", "--x=1"]
            .map(str::to_owned)
            .to_vec(),
        cwd: None,
        env: BTreeMap::new(),
        category: pipeui_core::host::CommandCategory::Testing,
        timeout_ms: None,
        template: ContentHash(1),
    };
    assert_eq!(
        host::command_line(&command),
        r"npm test 'a b' 'it'\''s' '' --x=1"
    );
    command.argv.truncate(2);
    command.env = [("NODE_OPTIONS", "--require ./x.js"), ("CI", "1")]
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .into();
    command.cwd = Some(pipeui_core::path::ProjectPath::new("web").unwrap());
    assert_eq!(
        host::command_line(&command),
        "CI=1 NODE_OPTIONS='--require ./x.js' npm test  (in web)"
    );
}

#[test]
fn a_problem_names_its_node_by_its_pointer() {
    for (pointer, node) in [
        ("/sources/src/globs", "src"),
        ("/transforms/sum", "sum"),
        ("/commands/jest/argv/0", "jest"),
        ("/sinks/save", "save"),
        ("/ui/children/0", ""),
        ("/commands", ""),
        ("", ""),
    ] {
        assert_eq!(node_of(pointer), node, "{pointer}");
    }
}

#[test]
fn panels_live_in_their_storage_s_folder() {
    assert_eq!(folder(PanelStorage::Committed, "a"), ".polywright/panels/a");
    assert_eq!(
        folder(PanelStorage::Local, "a"),
        ".polywright/local/panels/a"
    );
}

#[test]
fn pictures_are_keyed_by_path_or_content() {
    assert_eq!(image_key(&ImageKey::Path("a.png".to_owned())), "path:a.png");
    assert_eq!(
        image_key(&ImageKey::Hash(ContentHash(255))),
        "hash:00000000000000ff"
    );
}

#[test]
fn every_node_state_reads_in_words() {
    assert_eq!(
        state_text(&NodeState::Idle),
        ("idle".to_owned(), Tone::Neutral)
    );
    assert_eq!(
        state_text(&NodeState::Failed("exit 1".to_owned())),
        ("failed: exit 1".to_owned(), Tone::Danger)
    );
}

#[test]
fn a_project_going_behind_the_start_page_hides_its_panel_once() {
    let mut views = PipeViews {
        visible: Some("tests".to_owned()),
        ..PipeViews::default()
    };
    let mut outbox = Vec::new();
    views.hidden(&mut outbox);
    views.hidden(&mut outbox);
    assert_eq!(
        outbox,
        [Command::Pipe(PipeCommand::Visible {
            panel: "tests".to_owned(),
            visible: false,
        })]
    );
}

#[test]
fn a_diagram_s_details_keep_only_strings() {
    let details = host::details(Some(&serde_json::json!({
        "api": {"text": "Serves requests", "file": 3},
        "db": "not an object",
    })));
    assert_eq!(details["api"].text.as_deref(), Some("Serves requests"));
    assert_eq!(details["api"].file, None);
    assert_eq!(details["db"], crate::views::diagram::NodeDetail::default());
    assert!(host::details(Some(&serde_json::json!([]))).is_empty());
    assert!(host::details(None).is_empty());
}
