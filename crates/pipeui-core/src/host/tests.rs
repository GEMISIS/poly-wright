//! Tests for the small pure parts of the host ports.

use super::*;

#[test]
fn one_way_categories_always_ask() {
    let one_way: Vec<_> = CommandCategory::ALL
        .into_iter()
        .filter(|c| c.is_one_way())
        .collect();
    assert_eq!(
        one_way,
        [
            CommandCategory::External,
            CommandCategory::Spending,
            CommandCategory::Destructive
        ]
    );
    for category in CommandCategory::ALL {
        assert_eq!(
            serde_json::to_value(category).unwrap(),
            category.as_str(),
            "serde and as_str agree"
        );
    }
}

#[test]
fn a_host_that_adds_no_nodes_refuses_them() {
    let call = HostCall {
        panel: "p".to_owned(),
        node: "n".to_owned(),
        kind: "records".to_owned(),
        config: Map::new(),
        bound: Vec::new(),
        by_user: false,
    };
    let output: HostOutput = Arc::new(|_| {});
    let refused = NoHostNodes.subscribe(&call, output).err().unwrap();
    assert_eq!(refused.kind, PortErrorKind::Unsupported);
    assert_eq!(refused.message, "this app has no records node");
    let input = Named {
        port: "save".to_owned(),
        payload: Payload::json(&serde_json::json!(1)),
    };
    assert!(NoHostNodes.send(&call, &input).is_err());
}

fn request(category: CommandCategory) -> ApprovalRequest {
    ApprovalRequest {
        run: RunId(1),
        command: ResolvedCommand {
            panel: "deploy".to_owned(),
            node: "deploy".to_owned(),
            title: "Deploy".to_owned(),
            argv: vec!["npx".to_owned(), "cdk".to_owned(), "deploy".to_owned()],
            cwd: None,
            env: BTreeMap::new(),
            category,
            timeout_ms: None,
            template: ContentHash(7),
        },
    }
}

#[test]
fn only_two_way_requests_can_be_remembered() {
    assert!(request(CommandCategory::Check).can_remember());
    assert!(!request(CommandCategory::External).can_remember());
}

#[test]
fn cancel_tokens_share_their_flag() {
    let token = CancelToken::new();
    let clone = token.clone();
    assert!(!clone.is_cancelled());
    token.cancel();
    assert!(clone.is_cancelled());
}

#[test]
fn errors_display_their_message() {
    let port = PortError::new(PortErrorKind::Denied, "outside the fence");
    assert_eq!(port.to_string(), "outside the fence");
    assert_eq!(WriteError::Port(port).to_string(), "outside the fence");
    assert!(
        WriteError::Conflict { current: None }
            .to_string()
            .contains("changed on disk")
    );
    let mut error = TransformError::new(TransformErrorKind::Syntax, "unexpected token");
    assert_eq!(error.to_string(), "unexpected token");
    error.line = Some(3);
    assert_eq!(error.to_string(), "line 3: unexpected token");
    error.column = Some(9);
    assert_eq!(error.to_string(), "line 3, column 9: unexpected token");
}
