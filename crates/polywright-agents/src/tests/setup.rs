//! The job deriver: a read-only graph whose answer is a list of jobs.

use polywright_core::jobs::JobsDerived;

use super::*;

/// Jobs with every field the deriver writes set.
fn full_jobs() -> Value {
    json!({
        "jobs": [{
            "id": "tune-enemy",
            "title": "Tune an enemy",
            "what": "Adjust an enemy's stats and replay the level.",
            "frequency": "per_item",
            "need": "panel",
            "kinds": ["enemy"],
            "files": ["enemies/slime.toml"],
            "agents": ["sprite-artist"],
            "commands": ["godot --headless --quit"],
            "no_command": ""
        }],
        "notes": "Levels change most."
    })
}

/// The keys of the object `value`.
fn value_keys(value: &Value) -> BTreeSet<String> {
    value
        .as_object()
        .expect("an object")
        .keys()
        .cloned()
        .collect()
}

/// The output stage's schema of `definition`.
fn answer_schema(definition: &SpecialistDefinition) -> Value {
    terminal(&definition.graph)["output"]["schema"].clone()
}

#[test]
fn the_deriver_only_reads_and_answers_in_json_after_an_open_study() {
    let catalog = catalog();
    for (definition, id, first, last) in [(&catalog.job_deriver, JOB_DERIVER_ID, "study", "jobs")] {
        assert_eq!(definition.id, id);
        assert!(definition.read_only, "{id}");
        assert!(definition.name.is_ascii() && definition.description.is_ascii());
        let graph = &definition.graph;
        assert_eq!(stage_order(graph), [first, last], "{id}");
        for denied in ["write_file", "edit_file", "shell", "bash"] {
            assert_eq!(graph["tool_permissions"][denied], "deny", "{id}: {denied}");
        }
        assert_eq!(terminal(graph)["output"]["format"], "json", "{id}");
        assert_eq!(tools_of(terminal(graph)), ["submit_output"], "{id}");
        assert!(catalog.specialist(id).is_none(), "{id} is not dispatchable");
        let inputs: Vec<&str> = graph["inputs"]
            .as_array()
            .expect("inputs")
            .iter()
            .map(|input| input["name"].as_str().expect("a name"))
            .collect();
        assert_eq!(inputs[0], "task", "{id}");
        assert!(inputs.contains(&"autonomy"), "{id}");
        assert!(inputs.contains(&PROJECT_MAP_INPUT), "{id}");
    }
    let words = prompt_words(designer_stage(&catalog.job_deriver.graph, "study"));
    for phrase in [
        "how often",
        "\"panel\"",
        "\"agent\"",
        "Cover every kind and every agent",
        "A new project is blank",
    ] {
        assert!(words.contains(phrase), "the job deriver says {phrase:?}");
    }
    let inputs: Vec<&str> = catalog.job_deriver.graph["inputs"]
        .as_array()
        .expect("inputs")
        .iter()
        .map(|input| input["name"].as_str().expect("a name"))
        .collect();
    assert!(!inputs.contains(&"slice"), "no slice is built any more");
}

#[test]
fn the_deriver_is_given_the_jobs_there_are_and_told_to_keep_their_ids() {
    // Issue #358: worked out again, the jobs came back under other ids.
    let graph = &catalog().job_deriver.graph;
    let input = graph["inputs"]
        .as_array()
        .expect("inputs")
        .iter()
        .find(|input| input["name"] == "current_jobs")
        .expect("the jobs there are");
    assert_ne!(input["required"], true, "the first time there are none");
    assert_eq!(input["binds"][0]["region"], "current_jobs");
    let study = prompt_words(designer_stage(graph, "study"));
    for phrase in [
        "When `current_jobs` is there",
        "keep the id and title of every job that still stands",
        "change a job only where the project changed",
        "give a new id only to a job that is new",
        "leave a job out only when what it worked on is gone",
        "Record each job that still stands in `jobs_found` with the id and title \
         `current_jobs` gives it, and say which jobs are new",
    ] {
        assert!(study.contains(phrase), "{phrase:?} in {study}");
    }
    let jobs = prompt_words(designer_stage(graph, "jobs"));
    let phrase = "When `current_jobs` is there, a job `jobs_found` records under an id from it \
                  keeps that id and title exactly; only a job that is new gets a new id";
    assert!(jobs.contains(phrase), "{phrase:?} in {jobs}");
}

#[test]
fn the_deriver_asks_for_one_job_per_action_with_whole_command_lines() {
    // Issue #268: one job "Build and run the game" with the commands
    // `cmake`, `c++` and `run`, and a job for the tasks the app shows.
    let graph = &catalog().job_deriver.graph;
    let study = prompt_words(designer_stage(graph, "study"));
    for phrase in [
        "One job per action, named by its verb: Build, Run, Test, Export, never \"Build and run\".",
        "Its commands are the lines one press runs, in the order they run (configure, then \
         build).",
        // A README's `a && b` came back as one line, which no button ran.
        "They run without a shell: where the files join steps with `&&` (`cmake -S . -B build \
         && cmake --build build`), give each step as a line of its own, in that order, and \
         never a line with a pipe, a redirect or a variable.",
        "Each is a whole line that does the job when run as it is from the project root, taken \
         from the project's own files: a build preset, a script (by its path), a target its \
         build file defines, a step its README states",
        "A tool's name alone only when running it alone does the job (`make` in a project with \
         a Makefile), never one that only prints how to use it (`cmake`, `c++`, `npm`); and \
         never a guess",
        "list no command, and say in `jobs_found` which job has none and why",
        "Give no job to what PolyWright already shows (its tasks, decisions and agents' work",
    ] {
        assert!(study.contains(phrase), "{phrase:?} in {study}");
    }
    // Its examples come from more than one kind of project.
    for example in [
        "`cmake --build --preset debug`",
        "`npm run dev`",
        "`./tools/render.sh chapter-3`",
        "`make docs`",
    ] {
        assert!(study.contains(example), "{example}");
    }
    let jobs = prompt_words(designer_stage(graph, "jobs"));
    assert!(
        jobs.contains("commands the whole lines `jobs_found` holds, none when it found none"),
        "{jobs}"
    );
    assert!(jobs.contains("with each job that has no command and why"));
    assert!(!jobs.contains("commands exactly as the inputs give them"));
}

#[test]
fn the_deriver_reads_the_starting_setup_and_says_why_a_job_has_no_command() {
    // Issue #308: the jobs were worked out on an empty tree, so the run
    // and test jobs came back with no command and nothing said why.
    let graph = &catalog().job_deriver.graph;
    let inputs = graph["inputs"].as_array().expect("inputs");
    let proposal = inputs
        .iter()
        .find(|input| input["name"] == "proposal")
        .expect("a proposal input");
    assert_eq!(proposal["binds"][0]["region"], "proposal");
    let study = prompt_words(designer_stage(graph, "study"));
    for phrase in [
        "through `kinds`, `workflow`, `project_map`, `proposal` and the files.",
        // Review of #308: the proposal is what was asked for, not what
        // was made.
        "A line the starting setup in `proposal` names counts when what it runs is in the \
         files (its script in the package file, its target in the build file, its program \
         there); where they differ the files win, and with no files to check it against it \
         counts as it stands.",
        "when neither the files nor `proposal` name such a line, list no command",
        "(its `no_command`, such as \"no project file names a run line\")",
    ] {
        assert!(study.contains(phrase), "{phrase:?} in {study}");
    }
    let jobs = prompt_words(designer_stage(graph, "jobs"));
    assert!(
        jobs.contains(
            "no_command, for a job that runs a command (a build, a run, the tests) and has none, \
             why in a few words (\"no project file names a run line\"), \"\" for any other job."
        ),
        "{jobs}"
    );
}

#[test]
fn the_jobs_schema_matches_their_type() {
    let schema = answer_schema(&catalog().job_deriver);
    let full = full_jobs();
    check(&schema, &full, "jobs").expect("full jobs fit");
    let derived: JobsDerived = serde_json::from_value(full.clone()).expect("they read");
    assert_eq!(serde_json::to_value(&derived).unwrap(), full);
    let job = &schema["properties"]["jobs"]["items"];
    assert_eq!(
        properties(job),
        value_keys(&serde_json::to_value(&derived.jobs[0]).unwrap())
    );
    let wrong = json!({"jobs": [{"id": "a", "title": "A", "frequency": "hourly", "need": "panel",
                                  "no_command": ""}]});
    assert!(
        check(&schema, &wrong, "jobs").is_err(),
        "frequencies are closed"
    );
    // Review of #308: the deriver must say why a job has no command, or
    // that it doesn't apply ("").
    assert!(required(job).contains("no_command"), "{job}");
    let unsaid =
        json!({"jobs": [{"id": "a", "title": "A", "frequency": "daily", "need": "panel"}]});
    assert!(check(&schema, &unsaid, "jobs").is_err());
    let said = json!({"jobs": [{"id": "a", "title": "A", "frequency": "daily", "need": "panel",
                                "no_command": ""}]});
    check(&schema, &said, "jobs").expect("\"\" when it doesn't apply");
}

#[test]
fn no_agent_the_project_does_not_have_is_started_given_a_job_or_handed_work() {
    let catalog = catalog();
    // The job deriver gives it no job, and the agent creator hands it no
    // work.
    let deriver = prompt_words(designer_stage(&catalog.job_deriver.graph, "study"));
    let rule = "An agent `workflow` marks \"(not available: ...)\" or \"(not wanted: ...)\" is \
                not one the project has: give it no job, and no job only it was to do.";
    assert!(deriver.contains(rule), "{deriver}");
    let creator = prompt_words(designer_stage(&catalog.agent_creator.graph, "study"));
    let rule = "An agent `setup` marks \"(not available: ...)\" or \"(not wanted: ...)\" is not \
                in the project: plan no hand-off to or from it.";
    assert!(creator.contains(rule), "{creator}");
}

#[test]
fn the_model_designer_names_a_field_that_sets_a_spec_value_as_the_spec_reads_it() {
    // Live run 9: the designer gave a music kind a `length` field and its
    // part a fixed `seconds`, so the field set nothing.
    let catalog = catalog();
    let design = prompt_words(designer_stage(&catalog.model_designer.graph, "design"));
    for rule in [
        // PolyWright gives the field; the value goes in the spec.
        "PolyWright gives a kind a field for every value its parts' specs give, under the name \
         the spec reads it from: the parameter's own name (`seconds`, `width`), or \
         `<part>_<parameter>` when two of the kind's parts take a parameter of that name. Each \
         item starts from the spec's value and may set its own.",
        "put the value in the part's spec; you need not declare the field.",
        // One declared is held to the name, the type and the kind's value.
        "When you do declare one (for its description), use that name, the contract's type for \
         it and no default of its own.",
        "Never another word for it (`length`, `duration`), and never a field for a value the \
         spec doesn't give: such a field sets nothing, and check_model refuses it.",
    ] {
        assert!(design.contains(rule), "{rule}\n{design}");
    }
    // It sits with the part-spec guidance, before the refs.
    let at = |words: &str| design.find(words).expect(words);
    let says = at("PolyWright gives a kind a field");
    assert!(at("- `spec`:") < says && says < at("A ref is"));
    assert!(!design.contains("give the kind that field under that name"));
}

#[test]
fn the_model_s_schema_matches_its_type_and_its_stages_are_held_to_the_check() {
    use polywright_backend::tools::ModelDesigned;
    let designer = &catalog().model_designer;
    let schema = answer_schema(designer);
    let full = json!({
        "verdict": "revise",
        "kinds": [{"id": "hero", "name": "Hero", "parts": [
            {"name": "sprite", "accepts": "image/*", "contract": "image@1",
             "spec": {"width": 32, "height": 32}}]}],
        "findings": [{"kind": "hero", "part": "sprite", "problem": "p", "fix": "f"}]
    });
    check(&schema, &full, "model").expect("a full answer fits");
    let designed: ModelDesigned = serde_json::from_value(full.clone()).expect("it reads");
    assert_eq!(designed.kinds[0].parts[0].contract, "image@1");
    assert_eq!(
        properties(&schema),
        value_keys(&serde_json::to_value(&designed).unwrap())
    );
    // The design stage checks its model; the output's validator checks it
    // again; the edges wait for the model and the findings.
    let graph = &designer.graph;
    let design = designer_stage(graph, "design");
    let tools = design["tools"].as_array().unwrap();
    assert!(tools.contains(&json!("items__check_model")));
    assert_eq!(design["max_revisits"], 2);
    let done = designer_stage(graph, "done");
    assert_eq!(
        done["output"]["validator_tool"]["tool"],
        "items__check_model"
    );
    let edges = graph["edges"].as_array().unwrap();
    let gate = |name: &str| {
        let edge = edges.iter().find(|edge| edge["name"] == name).unwrap();
        edge["gate"]["require_regions"].clone()
    };
    assert_eq!(gate("review"), json!(["model"]));
    assert_eq!(gate("revise"), json!(["findings"]));
}
