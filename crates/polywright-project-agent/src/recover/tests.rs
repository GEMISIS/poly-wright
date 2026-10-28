//! Panels whose builder ended without an accepted submission, on the files
//! real builders left when they ran out of turns.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use polywright_backend::tools::PanelBrief;
use polywright_core::TaskId;
use polywright_core::landing::Lander;
use polywright_core::panel::PanelStorage;
use polywright_core::task::{TaskResult, TaskStatus};
use serde_json::{Value, json};

use super::*;
use crate::PanelValidator;
use crate::fence::Scope;
use crate::look_desk::{Judged, LookVerdict, panel_hash, write_verdict};
use crate::panel_check::{CLEAN, CheckSite, LAST_DIR, NOT_CLEAN, check, last_file};
use crate::panels::{POLISH, RECOVERED, UNFINISHED};
use crate::pipeline::Phase;
use crate::pipeline::tests::{known, live, record, task, track};
use crate::tests::designer::put;
use crate::tests::support::Rig;
use crate::verdict::{CHECK_DIR, REFUSED_FILE, REPAIRS_HEAD, UNFINISHED_HEAD};

/// The fixtures: panel files real builders left, each in a folder named for
/// what went wrong.
fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/recover/fixtures")
}

/// The JS sandbox, shared: making it compiles the engine once.
fn runner() -> &'static pipeui_wasm::WasmRunner {
    static RUNNER: OnceLock<pipeui_wasm::WasmRunner> = OnceLock::new();
    RUNNER.get_or_init(|| pipeui_wasm::WasmRunner::new(pipeui_wasm::RunnerOptions::default()))
}

/// PolyWright's own panel check, as it runs in the app.
fn real_validator() -> PanelValidator {
    let catalog = polywright_core::pipe_catalog::catalog();
    Arc::new(move |document, assets| pipeui_core::check(document, &catalog, assets, Some(runner())))
}

/// Copy the folder `from` into `to`, whole.
fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let target = to.join(path.file_name().unwrap());
        if path.is_dir() {
            copy(&path, &target);
        } else {
            std::fs::copy(&path, &target).unwrap();
        }
    }
}

/// Put the panels of the fixture `name` in the workspace at `work`.
fn left(work: &Path, name: &str) {
    let panels = work.join(".polywright/panels");
    copy(&fixtures().join(name).join("panels"), &panels);
    // The fixtures keep the builders' JSON as they wrote it; a panel's
    // file is `<id>.yaml` now, which reads JSON text too.
    for entry in std::fs::read_dir(&panels).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "json") {
            std::fs::rename(&path, path.with_extension("yaml")).unwrap();
        }
    }
}

/// A site whose workspace holds the panels of the fixture `name`.
fn site_of(root: &Path, name: &str) -> CheckSite {
    let work = root.join("work");
    left(&work, name);
    CheckSite {
        work,
        project: root.join("project"),
        storage: PanelStorage::Committed,
        look_wait: Duration::ZERO,
    }
}

/// What the check says of a panel that doesn't check, before its report.
fn not_clean(id: &str) -> String {
    format!("{id}: {NOT_CLEAN}\nits panel doesn't check:\n")
}

/// The id rule, as the check words it.
const RULE: &str = "1-64 lowercase letters, digits, \"-\" and \"_\", starting with a letter";

/// What the check said, for the panels real builders left: each root cause
/// once, with every place it shows in and how to fix it.
fn expected(name: &str) -> String {
    match name {
        // 8 errors, 1455 bytes, one per reference, each hint saying to add
        // the schema the builder had just renamed.
        "schema-renamed" => format!(
            "{}error[unknown-schema] there is no schema \"checklist\" in schemas (8 places) \
             hint: schemas defines only \"steps\": name that here, or rename that key to \
             \"checklist\"\n  at /transforms/add-item/in/items, /transforms/add-item/out/items, \
             /transforms/clear-done/in/items, /transforms/clear-done/out/items, \
             /transforms/count/in/items, /transforms/tick-item/in/items, \
             /transforms/tick-item/out/items, /sources/checklist-state/schema",
            not_clean("playtest-build")
        ),
        // 22 errors, 3628 bytes, for six camelCase names: the three on the
        // elements are renamed by PolyWright and said so; the three that
        // are a transform's ports are named, with the pipes (by id) that
        // use them, for its builder to rename in its code and tests.
        "camel-ids" => format!(
            "{}error[bad-id] 3 names are not ids ({RULE}): rename each everywhere it is used, in \
             the code and tests of a transform whose port it names too\n  \
             \"castOptions\" -> \"cast-options\" (4 places): pipe \"refs-labels.castOptions\" -> \
             \"cast-sel.options\", /transforms/refs-labels/out/castOptions, \
             /transforms/refs-labels/tests/0/expect/castOptions, \
             /transforms/refs-labels/tests/1/expect/castOptions\n  \
             \"tilesOptions\" -> \"tiles-options\" (4 places): pipe \
             \"refs-labels.tilesOptions\" -> \"tiles-sel.options\", \
             /transforms/refs-labels/out/tilesOptions, \
             /transforms/refs-labels/tests/0/expect/tilesOptions, \
             /transforms/refs-labels/tests/1/expect/tilesOptions\n  \
             \"audioOptions\" -> \"audio-options\" (4 places): pipe \
             \"refs-labels.audioOptions\" -> \"audio-sel.options\", \
             /transforms/refs-labels/out/audioOptions, \
             /transforms/refs-labels/tests/0/expect/audioOptions, \
             /transforms/refs-labels/tests/1/expect/audioOptions\n\
             PolyWright repaired these in your file (already done; check again, don't redo \
             them):\n\
             - renamed the id `audioSel` to `audio-sel` (ids are lowercase letters, digits, - and \
             _)\n\
             - renamed the id `castSel` to `cast-sel` (ids are lowercase letters, digits, - and \
             _)\n\
             - renamed the id `tilesSel` to `tiles-sel` (ids are lowercase letters, digits, - and \
             _)",
            not_clean("level-forge")
        ),
        // 8 errors: two sinks given their buttons' ids, and six pipes meant
        // for the sinks naming ports the buttons lack.
        _ => {
            let cause = |id: &str| {
                format!(
                    "hint: {id:?} is used twice (above): these pipes likely mean its other node"
                )
            };
            format!(
                "{}error[duplicate-id] 2 ids are used twice, and every node needs its own: \
                 rename one of each, and point the pipes meant for it at the new id\n  \
                 \"build\": /ui/children/0/children/2 and /sinks/build\n  \
                 \"remake\": /ui/children/0/children/3 and /sinks/remake\n\
                 error[unknown-port] build has none of the ports 3 pipes name {}\n  \
                 it accepts busy, label, disabled, enabled, not \"dispatch\" (pipe \
                 \"build.click\" -> \"build.dispatch\"; Patch: change this pipe's \"to\" to an \
                 end that exists)\n  \
                 it emits click, not \"started\" (pipe \"build.started\" -> \"status.value\" via \
                 started-note; Patch: change this pipe's \"from\" to an end that exists), \
                 \"error\" (pipe \"build.error\" -> \"errors.value\"; Patch: change this pipe's \
                 \"from\" to an end that exists)\n\
                 error[unknown-port] remake has none of the ports 3 pipes name {}\n  \
                 it accepts busy, label, disabled, enabled, not \"dispatch\" (pipe \
                 \"again.request\" -> \"remake.dispatch\"; Patch: change this pipe's \"to\" to an \
                 end that exists)\n  \
                 it emits click, not \"started\" (pipe \"remake.started\" -> \"status.value\" via \
                 started-note; Patch: change this pipe's \"from\" to an end that exists), \
                 \"error\" (pipe \"remake.error\" -> \"errors.value\"; Patch: change this pipe's \
                 \"from\" to an end that exists)\n\
                 warning[unused] /transforms/again: nothing reads again's output\n\
                 warning[unused] element \"errors\" (text): no pipe or param uses errors; an \
                 element needs an id only when one does\n\
                 warning[unused] /transforms/started-note: nothing reads started-note's output",
                not_clean("level-forge"),
                cause("build"),
                cause("remake")
            )
        }
    }
}

#[test]
fn what_real_builders_left_is_reported_once_per_root_cause() {
    // Each fixture: its panel, how many root causes it has, and how long the
    // report was when it said every place on a line of its own. (shared-ids
    // is allowed more: its pipes are now named by id, each with its patch.)
    for (name, id, causes, before) in [
        ("schema-renamed", "playtest-build", 1, 1455),
        ("camel-ids", "level-forge", 1, 3628),
        ("shared-ids", "level-forge", 3, 1700),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let site = site_of(temp.path(), name);
        let (text, error) = check(&real_validator(), None, &site, &json!({"id": id}));
        assert!(error, "{name}");
        assert_eq!(text, expected(name), "{name}");
        // An error line a root cause, never one a place.
        let errors = text.lines().filter(|line| line.starts_with("error["));
        assert_eq!(errors.count(), causes, "{name}: {text}");
        let report = text.split_once("doesn't check:\n").unwrap().1;
        assert!(report.len() < before, "{name}: {} bytes", report.len());
        // What it said is left for whoever finishes the panel.
        let last = std::fs::read_to_string(site.work.join(last_file(id))).unwrap();
        assert_eq!(last, text, "{name}");
    }
}

#[test]
fn the_check_remembers_what_it_last_said_of_each_panel_s_own_file() {
    let _trace = polywright_testkit::tracing_guard();
    let temp = tempfile::tempdir().unwrap();
    let site = site_of(temp.path(), "schema-renamed");
    let validate = real_validator();
    // Another file, checked by path, is not the panel's own.
    let by_path = json!({"path": ".polywright/panels/playtest-build.yaml"});
    let (_, error) = check(&validate, None, &site, &by_path);
    assert!(error);
    assert_eq!(last_check(&site.work, "playtest-build"), None);
    // An id that names no file leaves nothing.
    let (_, error) = check(&validate, None, &site, &json!({"id": "Bad Id"}));
    assert!(error);
    assert!(!site.work.join(LAST_DIR).exists());
    // A workspace that can't hold it only logs.
    put(&site.work, LAST_DIR, "");
    let (text, _) = check(&validate, None, &site, &json!({"id": "playtest-build"}));
    assert!(text.starts_with(&not_clean("playtest-build")), "{text}");
    assert_eq!(last_check(&site.work, "playtest-build"), None);
}

/// A clean panel showing `docs/notes.md`.
fn notes() -> Value {
    json!({
        "pipeui": 1,
        "id": "notes",
        "title": "Notes",
        "description": "What is next",
        "ui": {"kind": "markdown", "id": "doc"},
        "sources": {"file": {"kind": "file", "path": "docs/notes.md"}},
        "pipes": [{"from": "file.value", "to": "doc.value"}]
    })
}

/// A planned panel.
fn brief(id: &str, title: &str) -> PanelBrief {
    PanelBrief {
        id: id.to_string(),
        title: title.to_string(),
        brief: format!("The {id} panel."),
        ..PanelBrief::default()
    }
}

#[test]
fn panels_builders_left_unfinished_go_to_the_repair_round_then_are_finished_or_named() {
    let rig = Rig::new(Vec::new())
        .with_lander()
        .with_validator(real_validator());
    let unit = rig.unit();
    let lander = unit.rig.fs_lander.clone().unwrap();
    let workspace = lander.open(&task()).unwrap();
    let dir = workspace.dir.clone();
    // A builder ran out of turns with its level editor still wrong, another
    // fixed its notes but had no turn left to submit, a third wrote nothing.
    left(&dir, "shared-ids");
    put(&dir, "docs/notes.md", "# Next\n");
    put(
        &dir,
        ".polywright/panels/notes.yaml",
        &serde_json::to_string_pretty(&notes()).unwrap(),
    );
    let site = CheckSite {
        work: dir.clone(),
        project: unit.rig.project.root.clone(),
        storage: PanelStorage::Committed,
        look_wait: Duration::ZERO,
    };
    let (said, _) = check(
        &real_validator(),
        None,
        &site,
        &json!({"id": "level-forge"}),
    );
    let briefs = [
        brief("level-forge", "Levels"),
        brief("notes", "Notes"),
        brief("missing", "Missing"),
        brief("board", "Board"),
        brief("done", "Done"),
    ];
    let scope = Scope {
        new: 5,
        ..Scope::default()
    };
    let mut building = Building::new(5, PanelStorage::Committed, scope).planning(&briefs);
    building.owned = briefs.iter().map(|brief| brief.id.clone()).collect();
    building
        .built
        .push(("done".to_string(), "Done".to_string()));
    building
        .workers
        .insert("run_done".to_string(), Answer::Built);
    building.workers.insert(
        "run_board".to_string(),
        Answer::Refused {
            content: "{}".to_string(),
            panel: None,
            id: "board".to_string(),
            why: "not a panel".to_string(),
            outside: false,
            ended: true,
        },
    );
    live(&unit, record(&dir, Some("run_build")));
    track(&unit, Phase::Building(Box::new(building)), false);
    unit.rig.backend.inner.set_worker_outputs(Ok(Vec::new()));

    // The level editor's builder submitted three times, all refused.
    for reason in ["first", "second", "the list has no items"] {
        crate::refusals::record(&dir, "level-forge", None, reason);
    }
    // While they work, the check stage is told what is unfinished, with
    // what its builder did and what the check last said of each, beside
    // what PolyWright refused.
    unit.service.pop_in(&task());
    let list = dir.join(CHECK_DIR).join(REFUSED_FILE);
    let told = std::fs::read_to_string(&list).unwrap();
    assert!(told.contains("\n## board\n\nnot a panel\n"), "{told}");
    let refused =
        "Its builder submitted 3 times, all refused; last refusal: the list has no items.";
    let ran_out = format!("Its builder {}.", crate::refusals::NEVER_SUBMITTED);
    let unfinished = format!(
        "\n{UNFINISHED_HEAD}\n## level-forge (unfinished)\n\n{refused}\n\n{}\n\n\
         ## notes (unfinished)\n\n{ran_out}\n\n{NEVER_CHECKED}\n\n\
         ## missing (unfinished)\n\n{ran_out}\n\n{NO_FILE_SAID}\n\n{REPAIRS_HEAD}\n\
         - board: refused: not a panel\n- level-forge: unfinished: {refused}\n\
         - notes: unfinished: {ran_out}\n- missing: unfinished: {ran_out}\n",
        said.trim()
    );
    assert!(told.ends_with(&unfinished), "{told}");
    // Told again as it was, the list is left alone.
    let when = std::fs::metadata(&list).unwrap().modified().unwrap();
    unit.service.pop_in(&task());
    assert_eq!(std::fs::metadata(&list).unwrap().modified().unwrap(), when);

    // When the run ends, the notes check clean and are brought in; the
    // level editor still doesn't, and is named with why.
    unit.service
        .builder_finished(&task(), &TaskStatus::Succeeded);
    let now = known(&unit);
    assert_eq!(
        now.built,
        [
            ("done".to_string(), "Done".to_string()),
            ("notes".to_string(), "Notes".to_string())
        ]
    );
    assert_eq!(now.recovered, ["notes".to_string()].into());
    assert!(
        unit.rig
            .project
            .root
            .join(".polywright/panels/notes.yaml")
            .exists()
    );
    let report = expected("shared-ids");
    let report = report.split_once("doesn't check:\n").unwrap().1;
    assert_eq!(
        now.unfinished,
        [
            (
                "level-forge".to_string(),
                format!("{STILL_WRONG}its panel doesn't check:\n{report}")
            ),
            ("missing".to_string(), NO_FILE.to_string()),
        ]
    );
    assert!(!now.workers.contains_key("recovered:level-forge"));
    assert_eq!(now.workers["recovered:notes"], Answer::Built);

    // The summary says which were finished from what was left, and which
    // were not, with why.
    let mut result = TaskResult::default();
    let mut gathered = now.gathered();
    gathered.explain(&dir, None);
    gathered.report(&mut result);
    assert!(
        result
            .summary
            .contains(&format!("Added Done and Notes.\n\n{RECOVERED} Notes.")),
        "{}",
        result.summary
    );
    for line in [
        "- board: refused: not a panel".to_string(),
        format!("- level-forge: {UNFINISHED}: {STILL_WRONG}its panel doesn't check:\n"),
        format!(
            "- missing: {UNFINISHED}: {NO_FILE}; its builder {}",
            crate::refusals::NEVER_SUBMITTED
        ),
        "its builder submitted 3 times, all refused; last refusal: the list has no items"
            .to_string(),
    ] {
        assert!(result.summary.contains(&line), "{line}: {}", result.summary);
    }
    // Nothing is told of a task that isn't building.
    unit.service.recover(&TaskId("task_none".to_string()));
    assert!(CLEAN.starts_with("Clean"));
}

/// A workspace whose builder left the clean `notes` panel, judged by its
/// look as `verdict`, planned as the one panel; and what the check says of
/// it now.
fn judged_notes(unit: &crate::tests::support::Unit, verdict: LookVerdict) -> (PathBuf, String) {
    let lander = unit.rig.fs_lander.clone().unwrap();
    let dir = lander.open(&task()).unwrap().dir;
    put(&dir, "docs/notes.md", "# Next\n");
    let text = serde_json::to_string_pretty(&notes()).unwrap();
    put(&dir, ".polywright/panels/notes.yaml", &text);
    let verdict = LookVerdict {
        hash: panel_hash(&text),
        ..verdict
    };
    write_verdict(&dir, "notes", &verdict);
    let site = CheckSite {
        work: dir.clone(),
        project: unit.rig.project.root.clone(),
        storage: PanelStorage::Committed,
        look_wait: Duration::ZERO,
    };
    let asked = json!({"id": "notes", "title": "Notes", "description": "What is next"});
    let (said, _) = check(&real_validator(), Some(runner()), &site, &asked);
    let briefs = [brief("notes", "Notes")];
    let scope = Scope {
        new: 1,
        ..Scope::default()
    };
    let mut building = Building::new(1, PanelStorage::Committed, scope).planning(&briefs);
    building.owned = ["notes".to_string()].into();
    live(unit, record(&dir, Some("run_build")));
    track(unit, Phase::Building(Box::new(building)), false);
    unit.rig.backend.inner.set_worker_outputs(Ok(Vec::new()));
    (dir, said)
}

/// A look that found `problems` blocking and `polish` beside them.
fn look(judged: Judged, problems: &[&str], polish: &[&str]) -> LookVerdict {
    LookVerdict {
        hash: String::new(),
        judged,
        problems: problems.iter().map(|p| p.to_string()).collect(),
        polish: polish.iter().map(|p| p.to_string()).collect(),
        summary: "The notes look off.".to_string(),
    }
}

#[test]
fn a_working_panel_refused_for_its_look_at_the_turn_cap_is_repaired_with_its_findings() {
    let rig = Rig::new(Vec::new())
        .with_lander()
        .with_validator(real_validator());
    let unit = rig.unit();
    let blocking = "empty: `doc` shows nothing: feed it the notes.";
    let polish = "heading: `doc` repeats the title.";
    let verdict = look(Judged::Repair, &[blocking], &[polish]);
    let (dir, said) = judged_notes(&unit, verdict);
    // Checked again after its submission was refused, the check says what
    // blocks its look once more, never that it is clean: what it last said
    // keeps the findings.
    assert!(said.starts_with("notes: Not clean yet: it works"), "{said}");
    assert!(said.contains(&format!("- {blocking}")), "{said}");
    assert_eq!(last_check(&dir, "notes").unwrap(), said);
    // Its builder submitted twice, both refused for its look, then ran out.
    crate::refusals::record(&dir, "notes", None, &said);
    crate::refusals::record(&dir, "notes", None, &said);
    unit.service.pop_in(&task());
    let told = std::fs::read_to_string(dir.join(CHECK_DIR).join(REFUSED_FILE)).unwrap();
    // The repair round gets it, with the exact findings to fix.
    assert!(told.contains("## notes (unfinished)"), "{told}");
    assert!(told.contains(&format!("- {blocking}")), "{told}");
    assert!(
        told.contains(
            "- notes: unfinished: Its builder submitted 2 times, all refused; last refusal: \
             notes: Not clean yet: it works, but PolyWright drew it"
        ),
        "{told}"
    );
    // Nobody fixed it: it doesn't land as it is, and says why.
    unit.service
        .builder_finished(&task(), &TaskStatus::Succeeded);
    let now = known(&unit);
    assert!(now.built.is_empty());
    assert_eq!(now.unfinished.len(), 1);
    assert!(now.unfinished[0].1.starts_with(STILL_WRONG));
    assert!(now.unfinished[0].1.contains(blocking));
}

#[test]
fn a_working_panel_whose_look_found_only_polish_lands_with_its_notes() {
    let rig = Rig::new(Vec::new())
        .with_lander()
        .with_validator(real_validator());
    let unit = rig.unit();
    let polish = [
        "heading: `doc` repeats its card's title.",
        "emphasis: the open action doesn't look primary.",
    ];
    let (dir, said) = judged_notes(&unit, look(Judged::Good, &[], &polish));
    assert!(said.starts_with(&format!("notes: {CLEAN}")), "{said}");
    unit.service
        .builder_finished(&task(), &TaskStatus::Succeeded);
    let now = known(&unit);
    assert_eq!(now.built, [("notes".to_string(), "Notes".to_string())]);
    assert!(
        unit.rig
            .project
            .root
            .join(".polywright/panels/notes.yaml")
            .exists()
    );
    assert_eq!(now.polish["notes"], polish);
    // The summary keeps its polish, for a later pass or the user.
    let mut result = TaskResult::default();
    let mut gathered = now.gathered();
    gathered.explain(&dir, None);
    gathered.report(&mut result);
    let kept = format!(
        "{POLISH}\n- notes: heading: `doc` repeats its card's title.\n- notes: emphasis: the \
         open action doesn't look primary."
    );
    assert!(result.summary.contains(&kept), "{}", result.summary);
}
