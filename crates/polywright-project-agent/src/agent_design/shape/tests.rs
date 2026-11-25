//! Each shape rule refuses with a sentence that says what is valid, and
//! the example the agent maker is shown keeps them all.

use polywright_agents::agent_maker::{EXAMPLE, EXAMPLE_PREFIX};
use serde_json::{Value, json};

use super::*;

const NAME: &str = "polywright-example-000000-frame-checker";

/// The blocks a stage may hand work to here.
fn workers() -> Vec<String> {
    ["polywright-make-image", "polywright-check"]
        .map(str::to_owned)
        .to_vec()
}

/// The example the maker is shown, read from TOML.
fn example() -> Value {
    let read: toml::Table = toml::from_str(EXAMPLE).unwrap();
    serde_json::to_value(read).unwrap()
}

/// What is wrong with `file` against the example's name and workers.
fn wrong(file: &Value) -> Vec<String> {
    let workers = workers();
    problems(
        file,
        &Allowed {
            name: NAME,
            workers: &workers,
        },
    )
}

/// The example with `change` made to it.
fn changed(change: &dyn Fn(&mut Value)) -> Value {
    let mut file = example();
    change(&mut file);
    file
}

/// The only problem `file` has.
fn only(file: &Value) -> String {
    let problems = wrong(file);
    assert_eq!(problems.len(), 1, "{problems:#?}");
    problems[0].clone()
}

#[test]
fn the_example_the_maker_is_shown_keeps_every_rule() {
    assert!(NAME.starts_with(EXAMPLE_PREFIX));
    assert_eq!(wrong(&example()), Vec::<String>::new());
}

#[test]
fn its_name_is_the_project_s_prefix_and_the_agent_s_id() {
    let other = changed(&|file| file["blueprint"]["name"] = json!("frame-checker"));
    assert_eq!(
        only(&other),
        format!(
            "`[blueprint] name` is `frame-checker`: it is `prefix` followed by the agent's id, \
             `{NAME}`, and `blueprint` says the same"
        )
    );
    let none = changed(&|file| file["blueprint"] = json!({}));
    assert!(only(&none).starts_with("`[blueprint]` has no `name`: it is `prefix`"));
}

#[test]
fn it_has_one_to_five_stages() {
    let none = changed(&|file| file["graph"]["stages"] = json!([]));
    let problems = wrong(&none);
    assert!(
        problems[0].starts_with("it has 0 stages: an agent's own blueprint has 1 to 5"),
        "{problems:?}"
    );
    let six = changed(&|file| {
        let stages = file["graph"]["stages"].as_array_mut().unwrap();
        let decide = stages[2].clone();
        stages.extend([decide.clone(), decide]);
    });
    assert!(
        wrong(&six)[0].starts_with("it has 6 stages"),
        "{:?}",
        wrong(&six)
    );
}

#[test]
fn each_stage_names_a_role_and_never_a_model() {
    let models = changed(&|file| {
        file["graph"]["stages"][2]["model"] = json!({"models": [{"model": "gpt-5"}]});
    });
    assert_eq!(
        only(&models),
        "the stage `decide` names its models: a stage names its `model_role`, one of defined, \
         open, review, design, vision, fast, and never a model"
    );
    let none = changed(&|file| {
        file["graph"]["stages"][2]
            .as_object_mut()
            .unwrap()
            .remove("model_role");
    });
    assert!(only(&none).starts_with("the stage `decide` names no `model_role`:"));
    let chat = changed(&|file| file["graph"]["stages"][2]["model_role"] = json!("chat"));
    assert!(only(&chat).starts_with("the stage `decide` names the role `chat`:"));
}

#[test]
fn its_tools_never_run_commands_or_write_files() {
    let shell = changed(&|file| {
        file["graph"]["stages"][2]["tools"] =
            json!(["shell", "context_export", "context_read", "ask_user_text"]);
    });
    let problems = wrong(&shell);
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert_eq!(
        problems[0],
        "the stage `decide` names the tool `shell`: a stage's tools are only fan_out, \
         spawn_agent, submit_output, the context_ tools but context_export, and the ask_user_ \
         tools"
    );
    assert!(problems[1].starts_with("the stage `decide` names the tool `context_export`"));
}

#[test]
fn a_stage_that_spawns_agents_waits_for_them_and_never_spawns_a_raw_graph() {
    let spawning = changed(&|file| file["graph"]["stages"][2]["tools"] = json!(["spawn_agent"]));
    let problems = wrong(&spawning);
    assert_eq!(
        problems,
        [
            "the stage `decide` spawns agents and doesn't wait for them: set \
             `requires_children = true`",
            "the stage `decide` spawns agents, and a raw graph could be one of them: set \
             `spawn_raw_graph = \"deny\"` in `[graph] tool_permissions`",
        ]
    );
    let waiting = changed(&|file| {
        let stage = &mut file["graph"]["stages"][2];
        stage["tools"] = json!(["spawn_agent"]);
        stage["requires_children"] = json!(true);
        file["graph"]["tool_permissions"] = json!({"spawn_raw_graph": "deny"});
    });
    assert_eq!(wrong(&waiting), Vec::<String>::new());
}

#[test]
fn work_goes_only_to_blocks_and_every_fan_out_is_capped() {
    let other = changed(&|file| {
        let fan_out = &mut file["graph"]["stages"][1]["mode"]["fan_out"];
        fan_out["workers_available"] = json!([
            {"name": "judge", "blueprint": "tidy-reviewer@abc", "use_for": "Judging"},
            {"name": "inside", "stage": "decide", "use_for": "Deciding"},
        ]);
        fan_out.as_object_mut().unwrap().remove("max_items");
        fan_out.as_object_mut().unwrap().remove("max_attempts");
    });
    assert_eq!(
        wrong(&other),
        [
            "the stage `check` hands work to `tidy-reviewer`: a worker names one of these by \
             `blueprint`: polywright-make-image, polywright-check",
            "the stage `check` hands work to a worker that names no blueprint: a worker names \
             one of these by `blueprint`: polywright-make-image, polywright-check",
            "the fan-out of the stage `check` sets no `max_items`: set it, so the work it hands \
             out is capped",
            "the fan-out of the stage `check` sets no `max_attempts`: set it, so the work it \
             hands out is capped",
        ]
    );
    // A block named at a revision is that block.
    let pinned = changed(&|file| {
        let fan_out = &mut file["graph"]["stages"][1]["mode"]["fan_out"];
        fan_out["workers_available"][0]["blueprint"] = json!("polywright-check@1a2b");
    });
    assert_eq!(wrong(&pinned), Vec::<String>::new());
}

#[test]
fn it_asks_nothing_of_the_machine_a_block_wouldn_t() {
    let asking = changed(&|file| {
        let graph = &mut file["graph"];
        graph["mcp_servers"] = json!([{"name": "items", "command": "items"}]);
        graph["dependencies"] = json!([{"command": "ffmpeg"}]);
        graph["write_paths"] = json!(["out"]);
        graph["safe_commands"] = json!({"allow": ["ls"]});
        graph["sandbox"] = json!({"network": true});
        graph["tool_permissions"] = json!({"shell": "allow", "write_file": "deny"});
        graph["layout"]["regions"][0]["seed"] = json!({"command": "cat notes"});
        graph["layout"]["regions"][1]["seed"] = json!({"literal": "fine"});
    });
    let problems = wrong(&asking);
    assert_eq!(problems.len(), 7, "{problems:#?}");
    assert_eq!(
        problems[0],
        "`[graph] mcp_servers` asks for an MCP server: an agent's own blueprint runs nothing \
         and writes no file; leave it out"
    );
    for (n, key) in ["dependencies", "write_paths", "safe_commands", "sandbox"]
        .iter()
        .enumerate()
    {
        assert!(problems[n + 1].starts_with(&format!("`[graph] {key}` asks for")));
    }
    assert_eq!(
        problems[5],
        "`tool_permissions` says `shell = \"allow\"`: it may only say `deny`"
    );
    assert_eq!(
        problems[6],
        "the region `task` is seeded with something other than text: a region is seeded only \
         with `{ literal = \"...\" }`, or not at all"
    );
    // Empty lists ask for nothing.
    let empty = changed(&|file| file["graph"]["mcp_servers"] = json!([]));
    assert_eq!(wrong(&empty), Vec::<String>::new());
}

#[test]
fn its_inputs_are_text_and_paths() {
    let typed = changed(&|file| {
        let inputs = file["graph"]["inputs"].as_array_mut().unwrap();
        inputs.push(json!({"name": "made", "type": {"kind": "file", "accepts": ["image/*"]}}));
        inputs.push(json!({"name": "frames", "type": {"kind": "list", "item": "record"}}));
        inputs.push(json!({"name": "count", "type": "int"}));
        inputs.push(json!({"name": "odd"}));
        inputs.push(json!({"name": "lines", "type": {"kind": "list", "item": "text"}}));
    });
    let problems = wrong(&typed);
    assert_eq!(problems.len(), 4, "{problems:#?}");
    assert_eq!(
        problems[0],
        "the input `made` is of type `file`: an agent's own blueprint takes text and paths of the \
         working directory, or lists of them; for a file, declare a path (`{ kind = \"path\", \
         names = \"file\", must_exist = true }`), which a file piece fills"
    );
    assert!(problems[1].starts_with("the input `frames` is of type `record`:"));
    assert!(problems[2].starts_with("the input `count` is of type `int`:"));
    assert!(problems[3].starts_with("the input `odd` declares no type:"));
}

#[test]
fn an_output_stage_declares_the_files_it_makes() {
    let undeclared = changed(&|file| {
        let stage = &mut file["graph"]["stages"][3];
        stage["output"].as_object_mut().unwrap().remove("artifacts");
    });
    assert_eq!(
        only(&undeclared),
        "no output stage declares a file: its last stage has `mode = \"output\"` and declares \
         each file the agent makes in `[graph.stages.output] artifacts`"
    );
    let empty = changed(&|file| file["graph"]["stages"][3]["output"]["artifacts"] = json!([]));
    assert!(only(&empty).starts_with("no output stage declares a file"));
}
