use polywright_backend::tools::{ProposeProjectArgs, ProposedKind};
use polywright_context::testing::Seed;
use polywright_core::conversation::CreatorMode;
use polywright_core::creation::CreationRecord;
use polywright_core::kind::KindRef;
use polywright_core::store::StateStore;
use serde_json::json;

use super::*;
use crate::tests::routing::mine;
use crate::tests::support::Rig;

fn kind(value: serde_json::Value) -> ProposedKind {
    serde_json::from_value(value).unwrap()
}

fn proposal(value: serde_json::Value) -> ProposeProjectArgs {
    let mut base = json!({"name": "n", "description": "d", "kind": "k", "rationale": "r"});
    for (key, field) in value.as_object().unwrap() {
        base[key] = field.clone();
    }
    serde_json::from_value(base).unwrap()
}

#[test]
fn a_proposed_kind_reads_as_a_project_kind() {
    let (defs, problems) = kind_defs(&[kind(json!({
        "id": " recipe ",
        "name": "Recipe",
        "extends": "file",
        "fields": [{"name": "tags", "type": "list"}, {"name": "serves", "type": "integer"},
                   {"name": "vegan", "type": "boolean", "description": " "}],
        "parts": [{"name": "content", "accepts": "image/png, ,image/jpeg", "many": false,
                   "contract": " image@1 ",
                   "spec": {"width": 64, "height": 64, "alpha": true, "pixel_art": true}},
                  {"name": "plain", "accepts": "image/png", "contract": "image@1", "spec": {"width": 64, "height": 64}}],
        "refs": [{"name": "ingredients", "kind": "ingredient", "many": true}],
        "folder": "recipes/"
    }))]);
    assert!(problems.is_empty());
    let recipe = &defs[0];
    assert_eq!(recipe.id.as_str(), "recipe");
    assert_eq!(recipe.extends.as_ref().unwrap().as_str(), "file");
    assert_eq!(
        recipe.fields,
        Some(json!({"type": "object", "properties": {
            "tags": {"type": "array", "items": {"type": "string"}},
            "serves": {"type": "integer"},
            "vegan": {"type": "boolean"}
        }, "x-order": ["serves", "vegan", "tags"]}))
    );
    assert_eq!(recipe.parts[0].accepts, ["image/png", "image/jpeg"]);
    let image = recipe.parts[0].image().unwrap();
    assert_eq!(image.size(), (64, 64));
    assert!(image.alpha && image.pixel_art);
    assert_eq!(
        recipe.parts[1].contract.map(|c| c.to_string()).as_deref(),
        Some("image@1")
    );
    assert_eq!(recipe.refs[0].kind.as_ref().unwrap().as_str(), "ingredient");
    let layout = recipe.layout.as_ref().unwrap();
    assert_eq!(
        (layout.folder.as_str(), layout.file.as_str()),
        ("recipes", DEFAULT_LAYOUT_FILE)
    );
}

fn fields_of(fields: serde_json::Value) -> Result<serde_json::Value, String> {
    let proposed = kind(json!({"id": "character", "name": "Character", "fields": fields}));
    kind_def(&proposed).map(|def| def.fields.unwrap())
}

#[test]
fn a_field_carries_its_choices_bounds_default_title_and_unit() {
    let fields = fields_of(json!([
        {"name": "role", "type": "string", "options": "player, enemy ,, player", "title": "Role", "default": "player"},
        {"name": "traits", "type": "list", "options": "fast, tough", "default": "fast, tough"},
        {"name": "tags", "type": "list", "default": "a, b"},
        {"name": "health", "type": "integer", "minimum": 1.0, "maximum": 100.0, "default": "10", "unit": "hp", "title": " "},
        {"name": "gold", "type": "integer", "minimum": 0.0, "maximum": 5000.0, "default": "0"},
        {"name": "flat", "type": "integer", "minimum": 5.0, "maximum": 5.0, "default": "5"},
        {"name": "speed", "type": "number", "minimum": 0.5, "default": "1.5"},
        {"name": "alive", "type": "boolean", "default": "true"},
        {"name": "story", "type": "string", "multiline": true},
        {"name": "name", "type": "string", "default": " "}
    ]))
    .unwrap();
    let props = &fields["properties"];
    assert_eq!(
        props["role"],
        json!({"type": "string", "enum": ["player", "enemy"], "title": "Role", "default": "player"})
    );
    assert_eq!(
        props["traits"],
        json!({"type": "array", "items": {"type": "string", "enum": ["fast", "tough"]},
               "uniqueItems": true, "default": ["fast", "tough"]})
    );
    assert_eq!(props["tags"]["default"], json!(["a", "b"]));
    assert_eq!(
        props["health"],
        json!({"type": "integer", "minimum": 1, "maximum": 100, "x-widget": "slider",
               "format": "unit:hp", "default": 10})
    );
    // Only a small range is a slider.
    assert!(props["gold"].get("x-widget").is_none());
    assert!(props["flat"].get("x-widget").is_none());
    assert_eq!(props["speed"]["minimum"], json!(0.5));
    assert_eq!(props["speed"]["default"], json!(1.5));
    assert_eq!(props["alive"]["default"], json!(true));
    assert_eq!(props["story"]["format"], "textarea");
    assert_eq!(props["name"], json!({"type": "string"}));
    // Identity first, then short values, prose, numbers, switches, lists.
    assert_eq!(
        fields["x-order"],
        json!([
            "name", "role", "story", "health", "gold", "flat", "speed", "alive", "traits", "tags"
        ])
    );
}

#[test]
fn options_on_a_field_that_is_not_a_string_or_a_list_are_refused() {
    for kind_of in ["number", "integer", "boolean"] {
        let field = json!([{"name": "x", "type": kind_of, "options": "a, b"}]);
        let error = fields_of(field).unwrap_err();
        assert!(error.contains("no option can contain a comma"), "{error}");
    }
}

#[test]
fn a_default_that_does_not_fit_is_refused() {
    for (field, why) in [
        (
            json!({"type": "integer", "default": "x"}),
            "not a whole number",
        ),
        (json!({"type": "number", "default": "x"}), "not a number"),
        (json!({"type": "number", "default": "inf"}), "not a number"),
        (
            json!({"type": "boolean", "default": "yes"}),
            "not true or false",
        ),
        (
            json!({"type": "integer", "maximum": 5.0, "default": "9"}),
            "breaks its own schema",
        ),
        (
            json!({"type": "string", "options": "a, b", "default": "c"}),
            "breaks its own schema",
        ),
    ] {
        let mut field = field;
        field["name"] = json!("x");
        let error = fields_of(json!([field])).unwrap_err();
        assert!(error.contains(why), "{error}");
    }
}

#[test]
fn a_fractional_bound_stays_fractional_and_a_whole_one_is_whole() {
    assert_eq!(bound_json(2.0, false), json!(2));
    assert_eq!(bound_json(2.5, false), json!(2.5));
    assert_eq!(bound_json(2.5, true), json!(3));
}

#[test]
fn a_moving_part_names_its_contract_and_a_bad_contract_is_refused() {
    let proposed = kind(json!({"id": "character", "name": "Character", "parts": [
        {"name": "sprite", "accepts": "image/*", "contract": "sprite_animation@1",
         "spec": {"frame_size": "64x64", "fps": 12, "storage": "frames",
                  "states": [{"name": "idle", "frames": 4}, {"name": "attack", "frames": 3, "loop": false}]}}
    ]}));
    let def = kind_def(&proposed).unwrap();
    let sprite = def.parts[0].animation().unwrap();
    assert_eq!(sprite.frame_size, "64x64");
    assert_eq!(sprite.fps, 12);
    assert!(sprite.states[0].looping && !sprite.states[1].looping);
    let wrong = kind(json!({"id": "c", "name": "C", "parts": [
        {"name": "s", "accepts": "image/*", "contract": "sprite@1", "spec": {}}]}));
    let error = kind_def(&wrong).unwrap_err();
    assert!(error.contains("sprite_animation"), "{error}");
}

#[test]
fn a_proposal_s_parts_are_held_to_their_contracts_before_the_user_is_asked() {
    let rig = Rig::new(Vec::new());
    let unit = rig.unit();
    let args = proposal(json!({"kinds": [
        {"id": "level", "name": "Level", "parts": [
            {"name": "map", "accepts": "application/json"},
            {"name": "tilemap", "accepts": "application/json", "contract": "tile_map@1",
             "spec": {"width": 4, "height": 2, "tileset": "tileset"}}]}
    ]}));
    let problems = unit.service.proposal_problems(&args);
    assert!(
        problems.iter().any(|p| p.contains("at /parts/0/contract")),
        "{problems:?}"
    );
    assert!(
        problems
            .iter()
            .any(|p| p.contains("at /parts/1/spec/tileset")),
        "{problems:?}"
    );
}

#[test]
fn a_proposal_s_kinds_are_linted_applied_and_advised() {
    let kinds = [kind(
        json!({"id": "character", "name": "Character", "fields": [
            {"name": "role", "type": "string", "description": "player, enemy, boss or npc"},
            {"name": "kind_of", "type": "string", "description": "music or sfx"},
            {"name": "health", "type": "integer", "default": "5"},
            {"name": "speed", "type": "number"}
        ]}),
    )];
    let (defs, problems) = kind_defs(&kinds);
    assert!(problems.is_empty());
    let role = &defs[0].fields.as_ref().unwrap()["properties"]["role"];
    assert_eq!(role["enum"], json!(["player", "enemy", "boss", "npc"]));
    let advice = kind_advice(&kinds);
    assert_eq!(advice.len(), 2, "{advice:?}");
    assert!(advice[0].contains("kind_of") && advice[0].contains("music, sfx"));
    assert!(advice[1].contains("speed") && advice[1].contains("no default"));
    // A kind that can't be read is not advised about.
    let broken = kind(json!({"id": "Bad Id", "name": "B"}));
    assert!(kind_advice(&[broken]).is_empty());
}

#[test]
fn a_reserved_field_name_is_a_problem_with_the_proposal() {
    let rig = Rig::new(Vec::new()).unit();
    let args = proposal(json!({"kinds": [
        {"id": "character", "name": "Character", "fields": [{"name": "id", "type": "string"}]}]}));
    let problems = rig.service.proposal_problems(&args);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("keeps for itself"), "{problems:?}");
}

#[test]
fn the_lint_s_advice_goes_back_to_the_creator_once_with_the_format_advice() {
    let unit = Rig::new(Vec::new()).unit();
    let id = polywright_core::ConversationId("lint".to_string());
    let args = proposal(json!({"kinds": [
        {"id": "level", "name": "Level", "fields": [{"name": "length", "type": "number"}],
         "parts": [{"name": "plan", "accepts": "text/markdown", "contract": "text@1", "spec": {}}]}]}));
    let advice = unit.service.format_advice(&id, &args);
    assert!(advice.starts_with(REVISE_FORMATS), "{advice}");
    assert!(
        advice.contains(KIND_DESIGN)
            && advice.ends_with("and its \"minimum\" and \"maximum\" when it has them."),
        "{advice}"
    );
    assert_eq!(unit.service.format_advice(&id, &args), "");
    let only = proposal(json!({"kinds": [
        {"id": "level", "name": "Level", "fields": [{"name": "length", "type": "number"}]}]}));
    let other = polywright_core::ConversationId("lint2".to_string());
    let advice = unit.service.format_advice(&other, &only);
    assert!(advice.starts_with(KIND_DESIGN), "{advice}");
}

#[test]
fn a_workflow_reads_in_words() {
    let args = proposal(json!({}));
    assert_eq!(workflow_words(&args, &[]), None);
    let args = proposal(json!({
        "agents": [{"id": "a", "name": "A", "purpose": " Draws. ", "why": "w",
                    "produces": [{"kind": "page"}]}]
    }));
    assert_eq!(
        workflow_words(&args, &[]).unwrap(),
        "- a (A): consumes none named; produces page (being set up): Draws."
    );
    let args = proposal(json!({
        "workflow": [{"step": " sort ", "from": ["a", "b"], "to": ["c"], "by": "user"}]
    }));
    assert_eq!(
        workflow_words(&args, &[]).unwrap(),
        "- sort: a, b -> c, by the user"
    );
}

#[test]
fn the_designer_hears_the_project_s_agents_and_what_they_make_from_what() {
    let rig = Rig::new(Vec::new());
    let page = kind(json!({"id": "page", "name": "Page",
        "fields": [{"name": "title", "type": "string"}],
        "parts": [{"name": "text", "accepts": "text/markdown", "contract": "text@1", "spec": {}}]}));
    let note = kind(json!({"id": "note", "name": "Note"}));
    for def in kind_defs(&[page, note]).0 {
        rig.store.inner.save_kind(&def).unwrap();
    }
    let mut writer = mine("writer", Vec::new(), true);
    writer.produces = vec![KindRef {
        kind: KindId::new("page").unwrap(),
        slot: None,
    }];
    rig.store.inner.save_specialist(&writer).unwrap();
    rig.store
        .inner
        .save_specialist(&mine("tidy", Vec::new(), true))
        .unwrap();
    let unit = rig.unit();
    let kinds = unit.service.kinds_input();
    assert!(
        kinds.contains("\n- page fields: {\"properties\""),
        "{kinds}"
    );
    assert!(!kinds.contains("- note fields"), "{kinds}");
    assert!(
        kinds.ends_with("Agents:\n- writer (writer name): consumes none named; produces page"),
        "{kinds}"
    );
    assert_eq!(
        unit.service.workflow_input(),
        "- writer name: none named -> page, by the agent writer"
    );

    // While setting up runs, the workflow the user accepted is the input;
    // once it is over, what the agents make is.
    let mut record = CreationRecord::started(
        CreatorMode::NewProject,
        "n",
        &polywright_core::ConversationId("c".to_string()),
        "p",
    );
    record.workflow = Some("- the accepted workflow".to_string());
    unit.service.begin_record(record);
    assert_eq!(unit.service.workflow_input(), "- the accepted workflow");
    unit.service
        .change_record(&mut |record| record.finished = true);
    assert!(unit.service.workflow_input().starts_with("- writer name"));
    unit.service.change_record(&mut |record| {
        record.finished = false;
        record.workflow = None;
    });
    assert!(unit.service.workflow_input().starts_with("- writer name"));
    assert!(unit.rig.store.inner.load_creation().unwrap().is_some());
}

#[test]
fn a_kind_laid_out_in_space_or_time_kept_as_free_text_is_flagged() {
    let kinds = [
        // By its name, id, description or a slot's description.
        kind(
            json!({"id": "stage", "name": "Level", "parts": [{"name": "plan", "accepts": "text/markdown", "contract": "text@1", "spec": {}}]}),
        ),
        kind(
            json!({"id": "route", "name": "Route", "description": "A map of stops.",
            "parts": [{"name": "plan", "accepts": "text/plain, text/markdown", "contract": "text@1", "spec": {}}]}),
        ),
        kind(json!({"id": "show", "name": "Show",
            "parts": [{"name": "plan", "accepts": "text/*", "description": "The timeline.", "contract": "text@1", "spec": {}}]})),
        kind(
            json!({"id": "boards", "name": "Boards", "parts": [{"name": "plan", "accepts": "text/*", "contract": "text@1", "spec": {}}]}),
        ),
        // A structured or picture part, a part that also takes data, prose,
        // and a kind with no parts are fine.
        kind(
            json!({"id": "tile-map", "name": "Map", "parts": [{"name": "data", "accepts": "application/json", "contract": "data@1", "spec": {"schema": {"type": "object"}}}]}),
        ),
        kind(
            json!({"id": "grid", "name": "Grid", "parts": [{"name": "data", "accepts": "text/csv, application/json"}]}),
        ),
        kind(
            json!({"id": "floor", "name": "Floor", "parts": [{"name": "pic", "accepts": "image/*", "contract": "image@1", "spec": {"width": 64, "height": 64}}]}),
        ),
        kind(
            json!({"id": "script", "name": "Script", "parts": [{"name": "text", "accepts": "text/markdown", "contract": "text@1", "spec": {}}]}),
        ),
        kind(
            json!({"id": "roadmap", "name": "Roadmap", "parts": [{"name": "text", "accepts": "text/markdown", "contract": "text@1", "spec": {}}]}),
        ),
        kind(json!({"id": "map-note", "name": "Map note"})),
        kind(json!({"id": "lane", "name": "Lane", "parts": [{"name": "empty", "accepts": ""}]})),
    ];
    let flagged = free_text_layouts(&kinds);
    assert_eq!(
        flagged,
        [
            "Level (stage): its part \"plan\" takes text/markdown",
            "Route (route): its part \"plan\" takes text/plain, text/markdown",
            "Show (show): its part \"plan\" takes text/*",
            "Boards (boards): its part \"plan\" takes text/*",
        ]
    );
}

#[test]
fn a_new_project_s_creator_is_sent_back_once_about_formats() {
    let unit = Rig::new(Vec::new()).unit();
    let id = polywright_core::ConversationId("c".to_string());
    let text = proposal(json!({"kinds": [
        {"id": "level", "name": "Level", "parts": [{"name": "plan", "accepts": "text/markdown", "contract": "text@1", "spec": {}}]}
    ]}));
    let advice = unit.service.format_advice(&id, &text);
    assert!(advice.starts_with(REVISE_FORMATS), "{advice}");
    assert!(advice.ends_with("- Level (level): its part \"plan\" takes text/markdown"));
    // The second time it is the creator's last word.
    assert_eq!(unit.service.format_advice(&id, &text), "");
    // Another interview is advised on its own, and a proposal that has
    // nothing to say never uses the round up.
    let other = polywright_core::ConversationId("d".to_string());
    assert_eq!(unit.service.format_advice(&other, &proposal(json!({}))), "");
    assert!(!unit.service.format_advice(&other, &text).is_empty());
}

#[test]
fn a_proposed_live_view_is_in_the_question_s_lines() {
    let unit = Rig::new(Vec::new()).unit();
    let none = unit.service.proposal_lines(&proposal(json!({})));
    assert!(!none.contains("Live view"), "{none}");
    let lines = unit.service.proposal_lines(&proposal(
        json!({"live_view": " the game, run with ./game, in C++ "}),
    ));
    assert!(
        lines.contains(
            "Live view:\n- the game, run with ./game, in C++. Once the starting setup lands"
        ),
        "{lines}"
    );
}

#[test]
fn media_two_of_an_agent_s_kinds_take_is_one_need_saying_both() {
    let rig = Rig::new(Vec::new());
    let sprite = kind(json!({"id": "sprite", "name": "Sprite",
        "parts": [{"name": "sheet", "accepts": "image/png", "contract": "image@1", "spec": {"width": 64, "height": 64}}]}));
    let tile = kind(json!({"id": "tile", "name": "Tile",
        "parts": [{"name": "art", "accepts": "image/png", "contract": "image@1", "spec": {"width": 64, "height": 64}}, {"name": "notes", "accepts": "text/markdown", "contract": "text@1", "spec": {}}]}));
    for def in kind_defs(&[sprite, tile]).0 {
        rig.store.inner.save_kind(&def).unwrap();
    }
    let unit = rig.unit();
    let (catalog, registry) = unit.service.kinds().unwrap();
    let agent: ProposedAgent = serde_json::from_value(json!({
        "id": "artist", "name": "Artist", "purpose": "Draws.", "why": "pictures",
        "produces": [{"kind": "sprite"}, {"kind": "tile"}]
    }))
    .unwrap();
    let needs = made_needs(&agent, &catalog, &registry);
    assert_eq!(needs.len(), 1, "{needs:?}");
    assert_eq!(needs[0].mime, "image/png");
    assert_eq!(needs[0].why, "it makes a sprite's sheet and a tile's art");
}

/// A record setting up `args`, kept as the creator keeps it, each agent
/// started and come out as `outcome` gives it by id.
fn accepted_record(
    args: &ProposeProjectArgs,
    outcome: &dyn Fn(&str) -> AgentOutcome,
) -> CreationRecord {
    let mut record = CreationRecord::started(
        CreatorMode::NewProject,
        "n",
        &polywright_core::ConversationId("c".to_string()),
        "p",
    );
    record.workflow = workflow_words(args, &[]);
    record.accepted = Some(accepted_work(args, &[]));
    for agent in &args.agents {
        let kept = polywright_core::creation::SetupAgent {
            name: agent.name.clone(),
            proposal: serde_json::to_value(agent).unwrap(),
            outcome: outcome(&agent.id),
        };
        record.agents.insert(agent.id.clone(), kept);
    }
    record
}

/// A proposal with a step by each of `agents` (by id), and each of them.
fn work_by(agents: &[&str]) -> ProposeProjectArgs {
    let steps: Vec<serde_json::Value> = agents
        .iter()
        .map(|id| json!({"step": format!("{id} work"), "to": ["page"], "by": "agent", "who": format!(" {id} ")}))
        .chain([json!({"step": "read", "from": ["page"], "by": "user"})])
        .collect();
    let briefs: Vec<serde_json::Value> = agents
        .iter()
        .map(|id| json!({"id": id, "name": id.to_uppercase(), "purpose": format!(" Does {id}. "), "why": "w"}))
        .collect();
    proposal(json!({"workflow": steps, "agents": briefs}))
}

#[test]
fn the_accepted_workflow_says_how_each_agent_stands_when_it_is_read() {
    let rig = Rig::new(Vec::new());
    rig.store
        .inner
        .save_specialist(&mine("artist", Vec::new(), true))
        .unwrap();
    let unit = rig.unit();
    let args = work_by(&["artist", "composer", "editor", "keeper", "narrator"]);
    let outcome = |id: &str| match id {
        "artist" | "keeper" => AgentOutcome::Made,
        "composer" => AgentOutcome::Failed("no model".to_string()),
        "editor" => AgentOutcome::Failed(crate::setup_agents::DECLINED.to_string()),
        _ => AgentOutcome::AwaitingApproval,
    };
    unit.service.begin_record(accepted_record(&args, &outcome));
    // A made agent the project has is a plain line; one whose setup failed,
    // whose design was declined, or that the project no longer has says
    // so, and so does its step; one waiting for the user's OK is still
    // being set up.
    assert_eq!(
        unit.service.workflow_input(),
        "- artist work:  -> page, by the agent artist\n\
         - composer work:  -> page, by the agent composer (not available: its setup failed)\n\
         - editor work:  -> page, by the agent editor (not wanted: its design was declined)\n\
         - keeper work:  -> page, by the agent keeper (not available: it is no longer in the \
         project)\n\
         - narrator work:  -> page, by the agent narrator\n\
         - read: page -> , by the user\n\
         - artist (ARTIST): consumes none named; produces none named: Does artist.\n\
         - composer (COMPOSER): consumes none named; produces none named (not available: its \
         setup failed): Does composer.\n\
         - editor (EDITOR): consumes none named; produces none named (not wanted: its design \
         was declined): Does editor.\n\
         - keeper (KEEPER): consumes none named; produces none named (not available: it is no \
         longer in the project): Does keeper.\n\
         - narrator (NARRATOR): consumes none named; produces none named (being set up): Does \
         narrator."
    );
    // Tried again, it is being set up once more.
    unit.service.change_record(&mut |record| {
        let composer = record.agents.get_mut("composer").unwrap();
        composer.outcome = AgentOutcome::Designing;
    });
    let workflow = unit.service.workflow_input();
    assert!(!workflow.contains(standing::SETUP_FAILED), "{workflow}");
    assert!(
        workflow.contains("none named (being set up): Does composer."),
        "{workflow}"
    );
}

#[test]
fn a_step_by_an_agent_left_out_of_the_plan_says_it_is_not_wanted() {
    let unit = Rig::new(Vec::new()).unit();
    // The plan as accepted: the composer was taken out of its agents, and
    // its step stays.
    let mut args = work_by(&["artist", "composer"]);
    args.agents.retain(|agent| agent.id != "composer");
    let left_out = ["composer".to_string()];
    // The words kept when it is accepted say so already.
    let words = workflow_words(&args, &left_out).unwrap();
    assert_eq!(
        words,
        "- artist work:  -> page, by the agent artist\n\
         - composer work:  -> page, by the agent composer (not wanted: left out of the plan)\n\
         - read: page -> , by the user\n\
         - artist (ARTIST): consumes none named; produces none named (being set up): Does \
         artist."
    );
    let mut record = accepted_record(&args, &|_| AgentOutcome::Designing);
    record.workflow = Some(words.clone());
    record.accepted = Some(accepted_work(&args, &left_out));
    assert!(!record.agents.contains_key("composer"));
    unit.service.begin_record(record.clone());
    // Built from the record, it says the same: the one left out is not an
    // agent still being set up, and has no line among the agents.
    assert_eq!(unit.service.workflow_input(), words);
    // Before the agents start there are only the words, which say it too.
    record.agents.clear();
    unit.service.begin_record(record);
    assert_eq!(unit.service.workflow_input(), words);
}

#[test]
fn an_agent_left_out_of_the_plan_and_made_since_does_its_step() {
    let rig = Rig::new(Vec::new());
    rig.store
        .inner
        .save_specialist(&mine("composer", Vec::new(), true))
        .unwrap();
    let unit = rig.unit();
    let mut args = work_by(&["composer"]);
    args.agents.clear();
    let mut record = accepted_record(&args, &|_| AgentOutcome::Made);
    record.accepted = Some(accepted_work(&args, &["composer".to_string()]));
    unit.service.begin_record(record);
    // The user asked for it after all: the project has it, so its step is
    // an agent's like any other.
    assert_eq!(
        unit.service.workflow_input(),
        "- composer work:  -> page, by the agent composer\n- read: page -> , by the user"
    );
}

#[test]
fn a_workflow_that_can_t_be_built_reads_as_the_words_it_was_accepted_with() {
    let unit = Rig::new(Vec::new()).unit();
    let words = "- a (A): consumes none named; produces page (being set up): Draws.";
    // Written before 2026-11-11: only the words, every agent being set up,
    // whatever has become of it since.
    let old: CreationRecord = serde_json::from_value(json!({
        "name": "n",
        "workflow": words,
        "agents": {"a": {"name": "A", "proposal": null, "outcome": "made"}}
    }))
    .unwrap();
    assert_eq!(old.accepted, None);
    unit.service.begin_record(old);
    assert_eq!(unit.service.workflow_input(), words);
    // An agent not started yet has no brief in the record: every agent is
    // still being set up, as the words say.
    let args = work_by(&["a"]);
    let mut record = accepted_record(&args, &|_| AgentOutcome::Made);
    record.agents.clear();
    record.workflow = Some(words.to_string());
    unit.service.begin_record(record.clone());
    assert_eq!(unit.service.workflow_input(), words);
    // A brief, or a step, that can't be read back is logged, and read as
    // the words too.
    let mut unreadable = accepted_record(&args, &|_| AgentOutcome::Made);
    unreadable.workflow = Some(words.to_string());
    unreadable.agents.get_mut("a").unwrap().proposal = json!(null);
    unit.service.begin_record(unreadable.clone());
    assert_eq!(unit.service.workflow_input(), words);
    let mut bad_step = accepted_record(&args, &|_| AgentOutcome::Made);
    bad_step.workflow = Some(words.to_string());
    bad_step.accepted.as_mut().unwrap().steps = vec![json!("a step")];
    unit.service.begin_record(bad_step);
    assert_eq!(unit.service.workflow_input(), words);
    // Work that names no step and no agent leaves the input to the
    // project's agents, as the words did.
    let none = accepted_record(&proposal(json!({})), &|_| AgentOutcome::Made);
    assert!(none.accepted.is_some());
    unit.service.begin_record(none);
    assert_eq!(unit.service.workflow_input(), NO_WORKFLOW);
}

#[test]
fn an_agent_saved_before_it_leaves_starting_is_listed_once() {
    let rig = Rig::new(Vec::new());
    let page = kind(json!({"id": "page", "name": "Page"}));
    for def in kind_defs(&[page]).0 {
        rig.store.inner.save_kind(&def).unwrap();
    }
    let mut writer = mine("writer", Vec::new(), true);
    writer.produces = vec![KindRef {
        kind: KindId::new("page").unwrap(),
        slot: None,
    }];
    rig.store.inner.save_specialist(&writer).unwrap();
    // Saved with no kinds, it is not in the saved list.
    rig.store
        .inner
        .save_specialist(&mine("quiet", Vec::new(), true))
        .unwrap();
    let unit = rig.unit();
    let brief =
        |value: serde_json::Value| -> ProposedAgent { serde_json::from_value(value).unwrap() };
    {
        let mut state = unit.service.state();
        let starting = &mut state.starting_agents;
        starting.insert(
            "writer".to_string(),
            brief(
                json!({"id": "writer", "name": "Writer", "purpose": "Writes.", "why": "w",
                         "produces": [{"kind": "page"}]}),
            ),
        );
        starting.insert(
            "reader".to_string(),
            brief(
                json!({"id": "reader", "name": "Reader", "purpose": "Reads.", "why": "w",
                         "consumes": [{"kind": "page"}]}),
            ),
        );
        starting.insert(
            "quiet".to_string(),
            brief(json!({"id": "quiet", "name": "Quiet", "purpose": "Waits.", "why": "w"})),
        );
    }
    // While it is saved and not yet out of `starting`, the writer is listed
    // once, as saved; one the saved list leaves out is still listed, as
    // being set up.
    let kinds = unit.service.kinds_input();
    assert!(
        kinds.ends_with(
            "Agents:\n- writer (writer name): consumes none named; produces page\n- quiet \
             (Quiet): consumes none named; produces none named (being set up)\n- reader \
             (Reader): consumes page; produces none named (being set up)"
        ),
        "{kinds}"
    );
}
