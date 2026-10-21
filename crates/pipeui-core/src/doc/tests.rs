//! Tests for the document model: the plan's two designs parse and round
//! trip, and the small pure pieces behave.

use super::*;
use serde_json::json;

use crate::host::{CategoryName, CommandCategory, OldCategory};
use crate::payload::ContentHash;

/// The Test health design.
pub(crate) fn test_health() -> Value {
    json!({
        "pipeui": 1, "id": "test-health", "title": "Test health",
        "schemas": {"history": {"type": "array"}},
        "ui": {"kind": "column", "children": [
            {"kind": "row", "children": [
                {"kind": "button", "id": "run", "label": "Run tests"},
                {"kind": "badge", "id": "status"},
                {"kind": "progress", "id": "busy"}
            ]},
            {"kind": "table", "id": "failures"},
            {"kind": "chart", "id": "trend", "type": "line"},
            {"kind": "log", "id": "log", "height": 240}
        ]},
        "sources": {
            "history": {"kind": "state", "initial": [], "schema": "history"},
            "src": {"kind": "files", "globs": ["src/**"]}
        },
        "transforms": {
            "summarize": {"kind": "js", "src": "transforms/summarize.js",
                "in": {"report": "application/json",
                       "history": {"mime": "application/json; schema=history", "optional": true}},
                "out": {"status": "application/vnd.pipeui.status+json",
                        "failures": "application/vnd.pipeui.table+json",
                        "history": "application/json; schema=history"},
                "fire": ["report"],
                "tests": [{"name": "empty run",
                           "inputs": {"report": {"json": {"testResults": []}}, "history": {"json": []}},
                           "expect": {"status": {"json": {"level": "ok", "text": "0 failing"}}}}]},
            "to-series": {"kind": "builtin", "name": "to-series",
                "in": {"in": "application/json"}, "out": {"out": "application/vnd.pipeui.series+json"}}
        },
        "commands": {
            "jest": {"argv": ["npm", "test", "--", "--json"], "category": "check",
                     "on_busy": "restart", "timeout_s": 600,
                     "triggers": [{"from": "src.changed", "min_interval_ms": 2000}]}
        },
        "sinks": {"save-history": {"kind": "state", "key": "history"}},
        "pipes": [
            {"from": "run.click", "to": "jest.run"},
            {"from": "jest.stderr", "to": "log.append"},
            {"from": "jest.stdout", "to": "summarize.report", "collect": true},
            {"from": "jest.state", "to": "busy.value"},
            {"from": "history.value", "to": "summarize.history"},
            {"from": "summarize.status", "to": "status.value"},
            {"from": "summarize.failures", "to": "failures.value"},
            {"from": "summarize.history", "to": "save-history.set"},
            {"from": "history.value", "to": "trend.value", "via": ["to-series"]}
        ]
    })
}

/// The Deploy to AWS design.
pub(crate) fn deploy() -> Value {
    json!({
        "pipeui": 1, "id": "deploy", "title": "Deploy to AWS",
        "description": "Edit deploy.config.json, then bootstrap, deploy and describe the stack.",
        "schemas": {"deploy-config": {"type": "object",
            "required": ["account", "region", "stack", "profile"],
            "properties": {"account": {"type": "string", "pattern": "^[0-9]{12}$"},
                           "region": {"type": "string"}, "stack": {"type": "string"},
                           "profile": {"type": "string"}}}},
        "ui": {"kind": "column", "children": [
            {"kind": "form", "id": "config", "schema": "deploy-config", "submit_label": "Save"},
            {"kind": "row", "children": [
                {"kind": "button", "id": "bootstrap-btn", "label": "Bootstrap"},
                {"kind": "button", "id": "deploy-btn", "label": "Deploy", "style": "primary",
                 "confirm": "Deploy the stack to AWS?"},
                {"kind": "button", "id": "describe-btn", "label": "Refresh"}
            ]},
            {"kind": "progress", "id": "progress"},
            {"kind": "badge", "id": "health"},
            {"kind": "table", "id": "outputs"},
            {"kind": "log", "id": "log", "height": 280}
        ]},
        "sources": {
            "config-file": {"kind": "file", "path": "deploy.config.json",
                            "mime": "application/json; schema=deploy-config",
                            "default": {"account": "", "region": "us-east-1", "stack": "", "profile": "default"}},
            "last-deploy": {"kind": "state", "attach": "deploy.config.json"}
        },
        "transforms": {
            "cfn-progress": {"kind": "js", "src": "transforms/cfn-progress.js", "mode": "lines",
                "in": {"lines": {"mime": "text/plain", "mode": "stream"}},
                "out": {"progress": "application/vnd.pipeui.progress+json"},
                "limits": {"time_ms": 5000}},
            "stack-view": {"kind": "js", "src": "transforms/stack-view.js",
                "in": {"stack": "application/json"},
                "out": {"outputs": "application/vnd.pipeui.table+json",
                        "health": "application/vnd.pipeui.status+json",
                        "last": "application/json"}}
        },
        "commands": {
            "bootstrap": {"argv": ["npx", "cdk", "bootstrap", "aws://{account}/{region}"],
                          "category": "external", "env": {"AWS_PROFILE": "{profile}"},
                          "params": {
                              "account": {"from": "config-file.value", "pointer": "/account", "pattern": "[0-9]{12}"},
                              "region": {"from": "config-file.value", "pointer": "/region", "pattern": "[a-z]{2}-[a-z]+-[0-9]"},
                              "profile": {"from": "config-file.value", "pointer": "/profile", "pattern": "[A-Za-z0-9_-]+"}}},
            "deploy": {"title": "Deploy stack", "argv": ["npx", "cdk", "deploy", "{stack}", "--require-approval", "never"],
                       "category": "external", "env": {"AWS_PROFILE": "{profile}"},
                       "params": {
                           "stack": {"from": "config-file.value", "pointer": "/stack", "pattern": "[A-Za-z][A-Za-z0-9-]*"},
                           "profile": {"from": "config-file.value", "pointer": "/profile", "enum": ["default", "prod"]}}},
            "describe": {"argv": ["aws", "cloudformation", "describe-stacks", "--stack-name", "{stack}"],
                         "category": "check",
                         "params": {"stack": {"from": "config-file.value", "pointer": "/stack", "pattern": "[A-Za-z][A-Za-z0-9-]*"}}}
        },
        "sinks": {
            "config-save": {"kind": "file", "path": "deploy.config.json",
                            "mime": "application/json; schema=deploy-config", "create": true},
            "save-last": {"kind": "state", "attach": "deploy.config.json", "key": "last-deploy"}
        },
        "pipes": [
            {"from": "config-file.value", "to": "config.value"},
            {"from": "config.submit", "to": "config-save.write"},
            {"from": "config-save.conflict", "to": "config.conflict"},
            {"from": "bootstrap-btn.click", "to": "bootstrap.run"},
            {"from": "deploy-btn.click", "to": "deploy.run"},
            {"from": "describe-btn.click", "to": "describe.run"},
            {"from": "deploy.exit", "to": "describe.run"},
            {"from": "bootstrap.output", "to": "log.append"},
            {"from": "deploy.output", "to": "log.append"},
            {"from": "deploy.stderr", "to": "cfn-progress.lines"},
            {"from": "cfn-progress.progress", "to": "progress.value"},
            {"from": "describe.stdout", "to": "stack-view.stack", "collect": true},
            {"from": "stack-view.outputs", "to": "outputs.value"},
            {"from": "stack-view.health", "to": "health.value"},
            {"from": "stack-view.last", "to": "save-last.set"}
        ]
    })
}

#[test]
fn both_designs_parse_and_round_trip() {
    for design in [test_health(), deploy()] {
        let doc = parse_value(&design).unwrap();
        let back = serde_json::to_value(&doc).unwrap();
        assert_eq!(parse_value(&back).unwrap(), doc);
        assert!(is_pipeui(&design));
        assert_eq!(parse(&design.to_string()).unwrap(), doc);
    }
}

#[test]
fn the_test_health_design_reads_as_typed() {
    let doc = parse_value(&test_health()).unwrap();
    let summarize = &doc.transforms["summarize"];
    assert_eq!(
        summarize.engine,
        TransformEngine::Js {
            src: "transforms/summarize.js".to_owned()
        }
    );
    assert!(summarize.inputs["history"].optional);
    assert_eq!(summarize.inputs["history"].mime.schema(), Some("history"));
    assert_eq!(summarize.fire.as_deref(), Some(&["report".to_owned()][..]));
    assert_eq!(
        summarize.tests[0].expect["status"],
        TestValue::Json(json!({"level": "ok", "text": "0 failing"}))
    );
    let jest = &doc.commands["jest"];
    assert_eq!((jest.on_busy, jest.timeout_s), (OnBusy::Restart, Some(600)));
    assert_eq!(jest.triggers[0].min_interval(), 2000);
    assert_eq!(doc.sources["history"].state_key("history"), Some("history"));
    assert_eq!(
        doc.sinks["save-history"].state_key("save-history"),
        Some("history")
    );
    assert_eq!(doc.sources["src"].state_key("src"), None);
    assert!(doc.pipes[2].collect);
    assert_eq!(doc.pipes[8].via, vec!["to-series".to_owned()]);
    assert_eq!(doc.ui.children[2].prop("type"), Some(&json!("line")));

    let mut seen = Vec::new();
    doc.ui.walk("/ui", &mut |at, element| {
        seen.push((at.to_owned(), element.id.clone()));
    });
    assert_eq!(seen.len(), 8);
    assert_eq!(
        seen[2],
        (
            "/ui/children/0/children/0".to_owned(),
            Some("run".to_owned())
        )
    );
}

#[test]
fn the_deploy_design_reads_as_typed() {
    let doc = parse_value(&deploy()).unwrap();
    let Sink::File { create, .. } = &doc.sinks["config-save"] else {
        unreachable!("config-save is a file sink")
    };
    assert!(*create);
    let deploy = &doc.commands["deploy"];
    assert_eq!(deploy.category.category(), CommandCategory::External);
    assert_eq!(
        deploy.params["profile"].one_of,
        Some(vec!["default".to_owned(), "prod".to_owned()])
    );
    assert_eq!(
        deploy.params["stack"].from,
        PortRef::new("config-file", "value")
    );
    assert_eq!(doc.transforms["cfn-progress"].mode, TransformMode::Lines);
    assert_eq!(
        doc.transforms["cfn-progress"].inputs["lines"].mode,
        PortMode::Stream
    );
    assert_eq!(
        doc.sources["last-deploy"],
        Source::State {
            key: None,
            storage: Storage::Local,
            attach: Some(ProjectPath::new("deploy.config.json").unwrap()),
            initial: None,
            schema: None,
        }
    );
}

#[test]
fn host_sources_and_sinks_read_and_write_as_written() {
    let written = json!({"kind": "records", "of": "shot", "query": {"done": false}});
    let source: Source = serde_json::from_value(written.clone()).unwrap();
    let Source::Host(node) = &source else {
        unreachable!("{source:?}")
    };
    assert_eq!(node.kind, "records");
    assert_eq!(node.config["of"], json!("shot"));
    assert_eq!(serde_json::to_value(&source).unwrap(), written);
    let sink: Sink = serde_json::from_value(json!({"kind": "dispatch", "agent": "a"})).unwrap();
    assert!(matches!(&sink, Sink::Host(node) if node.kind == "dispatch"));
    assert_eq!(
        serde_json::to_value(&sink).unwrap(),
        json!({"kind": "dispatch", "agent": "a"})
    );
    // A core kind is never the host's, and one with no kind is an error.
    let core: Sink = serde_json::from_value(json!({"kind": "notify"})).unwrap();
    assert_eq!(
        serde_json::to_value(&core).unwrap(),
        json!({"kind": "notify"})
    );
    assert!(serde_json::from_value::<Sink>(json!({"kind": "state", "storage": 1})).is_err());
    assert!(serde_json::from_value::<Source>(json!({"of": "shot"})).is_err());
    assert!(serde_json::from_value::<Source>(json!(1)).is_err());
}

#[test]
fn coarse_parse_errors() {
    let not_json = parse("{").unwrap_err();
    assert_eq!(not_json.errors[0].code, Code::Json);
    let no_marker = parse_value(&json!({"id": "x"})).unwrap_err();
    assert_eq!(no_marker.errors[0].code, Code::Version);
    assert!(!is_pipeui(&json!({"a2ui": 1})));
    let wrong_version = parse_value(&json!({"pipeui": 2})).unwrap_err();
    assert_eq!(wrong_version.errors[0].code, Code::Version);
    let shape = parse_value(&json!({"pipeui": 1, "id": "x"})).unwrap_err();
    assert_eq!(shape.errors[0].code, Code::WrongType);
    let bad_path = parse_value(
        &json!({"pipeui": 1, "id": "x", "title": "x", "ui": {"kind": "text"},
        "sources": {"f": {"kind": "file", "path": "../x"}}}),
    )
    .unwrap_err();
    assert!(
        bad_path.errors[0].message.contains("can't be used"),
        "{bad_path}"
    );
}

#[test]
fn port_refs_parse_strictly() {
    let port = PortRef::parse("save-history.set").unwrap();
    assert_eq!(port, PortRef::new("save-history", "set"));
    assert_eq!(port.to_string(), "save-history.set");
    assert_eq!("a.b".parse::<PortRef>().unwrap(), PortRef::new("a", "b"));
    assert!(
        PortRef::parse("run")
            .unwrap_err()
            .contains("write \"node.port\"")
    );
    assert!(
        PortRef::parse("Run.click")
            .unwrap_err()
            .contains("the node \"Run\"")
    );
    assert!(
        PortRef::parse("run.click.x")
            .unwrap_err()
            .contains("the port \"click.x\"")
    );
    assert_eq!(
        serde_json::to_value(&port).unwrap(),
        json!("save-history.set")
    );
    assert!(serde_json::from_value::<PortRef>(json!("x")).is_err());
}

#[test]
fn port_decls_use_the_short_form_when_they_can() {
    let short = PortDecl::value(Mime::json());
    assert_eq!(
        serde_json::to_value(&short).unwrap(),
        json!("application/json")
    );
    let stream = PortDecl {
        mime: Mime::text_plain(),
        mode: PortMode::Stream,
        optional: false,
    };
    assert_eq!(
        serde_json::to_value(&stream).unwrap(),
        json!({"mime": "text/plain", "mode": "stream"})
    );
    let optional: PortDecl =
        serde_json::from_value(json!({"mime": "application/json", "optional": true})).unwrap();
    assert_eq!((optional.mode, optional.optional), (PortMode::Value, true));
}

#[test]
fn placeholders_and_interpolation() {
    assert_eq!(
        placeholders("aws://{account}/{region}"),
        Ok(vec!["account", "region"])
    );
    assert_eq!(placeholders("plain"), Ok(vec![]));
    assert_eq!(placeholders("{{literal}}"), Ok(vec![]));
    assert!(placeholders("{open").unwrap_err().contains("no \"}\""));
    assert!(placeholders("close}").unwrap_err().contains("no \"{\""));
    assert!(
        placeholders("{Bad}")
            .unwrap_err()
            .contains("placeholder {Bad}")
    );
    let value = |name: &str| (name == "region").then(|| "us-east-1".to_owned());
    assert_eq!(
        interpolate("--region={region} {{x}}", &value),
        Ok("--region=us-east-1 {x}".to_owned())
    );
    assert_eq!(
        interpolate("{stack}-{other}", &value),
        Err("\"{stack}-{other}\" uses {stack}, which has no value".to_owned())
    );
    assert!(interpolate("{", &value).is_err());
}

#[test]
fn limits_default_and_clamp() {
    assert_eq!(Limits::default().resolve(), Limits::DEFAULT);
    assert!(Limits::default().is_default());
    let raised = Limits {
        fuel: Some(u64::MAX),
        time_ms: Some(5_000),
        memory_mb: Some(128),
        output_mb: Some(u64::MAX),
    };
    assert!(!raised.is_default());
    assert_eq!(
        raised.resolve(),
        ResolvedLimits {
            fuel: Limits::CAP.fuel,
            time_ms: 5_000,
            memory_bytes: 128 << 20,
            output_bytes: Limits::CAP.output_bytes,
        }
    );
}

#[test]
fn template_hashes_change_with_any_edit() {
    let doc = parse_value(&deploy()).unwrap();
    let deploy = doc.commands["deploy"].clone();
    let same = deploy.template_hash();
    assert_eq!(same, doc.commands["deploy"].template_hash());
    let mut edited = deploy.clone();
    edited.argv.push("--force".to_owned());
    assert_ne!(edited.template_hash(), same);
    let mut retitled = deploy;
    retitled.title = None;
    assert_ne!(retitled.template_hash(), same);
}

#[test]
fn a_live_view_command_reads_its_options_and_ports() {
    let command: Command = serde_json::from_value(json!({
        "argv": ["game"], "category": "make",
        "surface": {"profiles": ["file"], "max_fps": 120, "hidden": "pause",
                    "restart": "on_crash", "connect_timeout_s": 5},
        "ports": {"in": {"level": "text/plain"}, "out": {"pick": {"mime": "application/json", "mode": "event"}}}
    }))
    .unwrap();
    let surface = command.surface.clone().unwrap();
    assert_eq!(surface.profile_order(), [ProfileChoice::File]);
    assert_eq!(
        (surface.max_fps, surface.hidden, surface.restart),
        (Some(120), Hidden::Pause, Restart::OnCrash)
    );
    assert_eq!(surface.connect_timeout_s, Some(5));
    let ports = command.ports.clone().unwrap();
    assert_eq!(ports.outputs["pick"].mode, PortMode::Event);
    let plain = SurfaceOptions::default();
    assert_eq!(
        plain.profile_order(),
        [ProfileChoice::Gpu, ProfileChoice::File]
    );
    assert_eq!(
        (plain.hidden, plain.restart),
        (Hidden::Throttle, Restart::Manual)
    );
    assert_eq!(serde_json::to_value(Hidden::Stop).unwrap(), "stop");
    assert_eq!(DEFAULT_CONNECT_TIMEOUT_S, 20);
    let mut without = command.clone();
    without.surface = None;
    without.ports = None;
    assert_ne!(without.template_hash(), command.template_hash());
    let bare: Command =
        serde_json::from_value(json!({"argv": ["game"], "category": "make"})).unwrap();
    assert_eq!(bare.template_hash(), without.template_hash());
}

#[test]
fn only_state_nodes_have_state_keys() {
    let agent = Sink::Agent {
        label: None,
        mode: AgentMode::default(),
    };
    assert_eq!(agent.state_key("x"), None);
    assert_eq!(AgentMode::Ask.as_str(), "ask");
    assert_eq!(AgentMode::Change.as_str(), "change");
    assert_eq!(Sink::Notify { title: None }.state_key("x"), None);
}

#[test]
fn an_old_category_name_still_reads_and_keeps_its_hash() {
    for old in OldCategory::ALL {
        let command: Command =
            serde_json::from_value(json!({"argv": ["x"], "category": old.as_str()})).unwrap();
        assert_eq!(command.category, CategoryName::Old(old));
        assert_eq!(command.category.category(), old.now());
        // Hashed as written, as before the rename: an "always allow"
        // pinned to it still matches.
        let written = format!(
            "{{\"argv\":[\"x\"],\"category\":\"{}\",\"on_busy\":\"ignore\"}}",
            old.as_str()
        );
        assert_eq!(command.template_hash(), ContentHash::of(written.as_bytes()));
    }
    let now = |old: OldCategory| old.now();
    assert_eq!(
        OldCategory::ALL.map(now),
        [
            CommandCategory::Check,
            CommandCategory::Make,
            CommandCategory::Edit,
            CommandCategory::Check
        ]
    );
    let command: Command =
        serde_json::from_value(json!({"argv": ["x"], "category": "run"})).unwrap();
    assert_eq!(command.category, CategoryName::from(CommandCategory::Run));
    assert_eq!(command.category.category(), CommandCategory::Run);
}
