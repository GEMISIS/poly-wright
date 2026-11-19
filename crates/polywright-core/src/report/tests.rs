use serde_json::{Value, json};

use super::*;

/// Whether `schema` describes `value` field for field: every object's
/// properties are its keys, all of them required and no others allowed,
/// each enum holds its value, and so on down.
fn agrees(schema: &Value, value: &Value, at: &str) {
    match value {
        Value::Object(fields) => {
            let mut keys: Vec<&String> = fields.keys().collect();
            keys.sort();
            let mut properties: Vec<&String> =
                schema["properties"].as_object().unwrap().keys().collect();
            properties.sort();
            assert_eq!(keys, properties, "{at}");
            let mut required: Vec<&str> = schema["required"]
                .as_array()
                .unwrap()
                .iter()
                .map(|key| key.as_str().unwrap())
                .collect();
            required.sort_unstable();
            let keys: Vec<&str> = keys.iter().map(|key| key.as_str()).collect();
            assert_eq!(required, keys, "{at}");
            assert_eq!(schema["additionalProperties"], false, "{at}");
            for (key, inner) in fields {
                agrees(&schema["properties"][key], inner, &format!("{at}.{key}"));
            }
        }
        Value::Array(items) => {
            assert_eq!(schema["type"], "array", "{at}");
            assert!(!items.is_empty(), "the example fills {at}");
            for item in items {
                agrees(&schema["items"], item, &format!("{at}[]"));
            }
        }
        Value::String(text) => {
            assert_eq!(schema["type"], "string", "{at}");
            if let Some(allowed) = schema["enum"].as_array() {
                assert!(allowed.contains(&json!(text)), "{at}: {text}");
            }
        }
        Value::Number(number) => {
            assert_eq!(schema["type"], "integer", "{at}");
            assert!(number.is_u64(), "{at}");
        }
        other => panic!("{at}: no field is {other}"),
    }
}

fn check(outcome: Outcome) -> Check {
    Check {
        outcome,
        command: "cargo test".to_string(),
        detail: "12 passed".to_string(),
    }
}

fn code() -> CodeReport {
    CodeReport {
        outcome: "The footer shows the year.".to_string(),
        files: vec![FileNote {
            path: "src/footer.html".to_string(),
            what: "Shows the year.".to_string(),
        }],
        verified: Verified {
            build: check(Outcome::Passed),
            tests: check(Outcome::Failed),
            run: Check {
                outcome: Outcome::NotRun,
                command: String::new(),
                detail: String::new(),
            },
            exercise: check(Outcome::Passed),
        },
        beyond_focus: vec![Beyond {
            path: "src/core.rs".to_string(),
            why: "Its save path was wrong.".to_string(),
        }],
        blocked: vec![Blocked {
            decision: "Which licence?".to_string(),
            options: vec!["MIT".to_string(), "GPL".to_string()],
            recommendation: "MIT, like the rest.".to_string(),
        }],
        caveats: vec!["The year is the machine's.".to_string()],
        bindings: vec![polywright_context::bound::reads::ReadSite {
            item: "page/home".to_string(),
            field: "year".to_string(),
            path: panel_spec::path::ProjectPath::new("src/footer.html").unwrap(),
            line: 2,
        }],
    }
}

fn checked(verdict: Verdict, findings: Vec<Finding>) -> CheckedReport {
    CheckedReport {
        verdict,
        findings,
        report: "## Done\nThe sheet.".to_string(),
        beyond_focus: vec![Beyond {
            path: "a.txt".to_string(),
            why: "It was stale.".to_string(),
        }],
    }
}

fn finding() -> Finding {
    Finding {
        part: "frog's sheet".to_string(),
        problem: "The hop has two frames.".to_string(),
        fix: "Draw four.".to_string(),
    }
}

#[test]
fn each_schema_says_its_type_field_for_field() {
    let mut whole = code();
    whole.verified.run = check(Outcome::NotRun);
    agrees(
        &CodeReport::schema(),
        &serde_json::to_value(&whole).unwrap(),
        "code",
    );
    let report = checked(Verdict::Fail, vec![finding()]);
    agrees(
        &CheckedReport::schema(),
        &serde_json::to_value(&report).unwrap(),
        "checked",
    );
    for outcome in [Outcome::Passed, Outcome::Failed, Outcome::NotRun] {
        let spelled = serde_json::to_value(outcome).unwrap();
        assert!(Outcome::NAMES.contains(&spelled.as_str().unwrap()));
    }
}

#[test]
fn the_verdict_says_what_it_judges_and_what_never_fails_it_alone() {
    let said = CheckedReport::schema()["properties"]["verdict"]["description"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(said.ends_with(VERDICT_SCOPE), "{said}");
    // It judges the part asked for, by the request and its contract, and a
    // part that breaks either still fails.
    for must in [
        "judges the part the task asked for",
        "the request and the part's stated contract",
        "a part that breaks either fails",
        "a link the item does not have",
        "make the part without it and say so in the report",
        "outside the task's focus",
        "never as a finding",
        "a check that could not be run",
        "say it was not run",
        "A fail fails the task.",
    ] {
        assert!(said.contains(must), "{must:?} missing from {said}");
    }
    // Nothing in it lets a broken part through, or turns what could not be
    // checked into a fail.
    for never in [
        "unresolved",
        "blocker",
        "lenient",
        "fail when a check could not",
    ] {
        assert!(!said.contains(never), "{never:?} in {said}");
    }
}

#[test]
fn a_usable_take_that_misses_a_detail_passes_with_the_miss_listed() {
    // Live, a storyboard frame that was the scene asked for was failed over
    // a gesture, and one that held as it would land over the size its model
    // drew it at: each cost the user the run and left the part empty.
    for must in [
        "Four things never fail it by themselves",
        "details of the request that a picture, sound or clip misses",
        "pass and list each miss in `findings`",
        "Only a take that is unusable, or of something else, fails.",
        "A part items__check_made says holds, holds its contract as it will land",
        "its size, format or channels as its model made it are never a finding",
    ] {
        assert!(
            VERDICT_SCOPE.contains(must),
            "{must:?} missing from {VERDICT_SCOPE}"
        );
    }
}

#[test]
fn each_example_is_an_answer_its_schema_takes() {
    let code = CodeReport::example();
    assert!(CodeReport::parse(&code).is_ok(), "{code}");
    let code = serde_json::from_str(&code).unwrap();
    agrees(&CodeReport::schema(), &code, "code example");
    let report = CheckedReport::example();
    assert!(CheckedReport::parse(&report).is_ok(), "{report}");
    let report = serde_json::from_str(&report).unwrap();
    agrees(&CheckedReport::schema(), &report, "checked example");
    assert!(WHOLE_IN_CONTENT.contains("`content`"));
}

#[test]
fn a_report_parses_from_its_answer_and_nothing_else_does() {
    let text = serde_json::to_string(&code()).unwrap();
    assert_eq!(CodeReport::parse(&format!("  {text}\n")), Ok(code()));
    let report = checked(Verdict::Pass, Vec::new());
    let text = serde_json::to_string(&report).unwrap();
    assert_eq!(CheckedReport::parse(&text), Ok(report));
    // An unknown field, a missing one, a verdict out of the enum and prose
    // are each refused, never half-read.
    let mut extra = serde_json::to_value(code()).unwrap();
    extra["notes"] = json!("more");
    assert!(CodeReport::parse(&extra.to_string()).is_err());
    let mut missing = serde_json::to_value(code()).unwrap();
    missing["verified"].as_object_mut().unwrap().remove("run");
    assert!(CodeReport::parse(&missing.to_string()).is_err());
    let mut partial = serde_json::to_value(checked(Verdict::Pass, Vec::new())).unwrap();
    partial["verdict"] = json!("partial pass");
    assert!(CheckedReport::parse(&partial.to_string()).is_err());
    assert!(CheckedReport::parse("Verdict: PASS\nAll good.").is_err());
}

#[test]
fn a_code_report_says_itself_step_by_step() {
    let said = code().said();
    assert_eq!(
        said,
        "The footer shows the year.\n\
         Blocked: Which licence? Options: MIT; GPL. Recommended: MIT, like the rest.\n\
         - src/footer.html: Shows the year.\n\
         build: passed (cargo test): 12 passed\n\
         tests: failed (cargo test): 12 passed\n\
         run: not run\n\
         exercise: passed (cargo test): 12 passed\n\
         Caveat: The year is the machine's."
    );
    let report = TaskReport::Code(Box::new(code()));
    assert_eq!(report.beyond_focus(), code().beyond_focus.as_slice());
}

#[test]
fn a_fail_says_what_its_findings_found() {
    assert_eq!(checked(Verdict::Pass, vec![finding()]).failure(), None);
    assert_eq!(
        checked(Verdict::Fail, Vec::new()).failure().as_deref(),
        Some("The agent's own check of its work failed.")
    );
    assert_eq!(
        checked(Verdict::Fail, vec![finding()]).failure().as_deref(),
        Some(
            "The agent's own check of its work failed: frog's sheet: The hop has two frames \
             (fix: Draw four)."
        )
    );
    let report = TaskReport::Checked(checked(Verdict::Pass, Vec::new()));
    assert_eq!(report.beyond_focus()[0].path, "a.txt");
}

#[test]
fn a_task_s_result_says_what_its_report_changed_beyond_its_focus() {
    let mut result = crate::task::TaskResult::default();
    assert!(result.beyond_focus().is_empty());
    result.report = Some(TaskReport::Code(Box::new(code())));
    assert_eq!(result.beyond_focus()[0].path, "src/core.rs");
    // A result saved when the section was prose still reads, without it.
    let older = json!({"summary": "Done.", "beyond_focus": "the docs"});
    let read: crate::task::TaskResult = serde_json::from_value(older).unwrap();
    assert_eq!((read.summary.as_str(), read.report), ("Done.", None));
}
