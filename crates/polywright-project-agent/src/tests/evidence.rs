//! The Project Creator's evidence: check_environment, and the version
//! control question, which is asked only when the creator decides the
//! project needs it, and acted on only on the user's yes.

use std::sync::atomic::Ordering;

use polywright_backend::tools::{CHECK_ENVIRONMENT, PROPOSE_VERSION_CONTROL};
use polywright_core::conversation::{Answer, CreatorMode};
use polywright_core::decision::{DecisionCategory, DecisionStatus, Door};
use polywright_core::settings::UserSettings;
use polywright_core::{Command, ConversationId, Event};
use serde_json::json;

use super::creator::start_creator;
use super::support::*;
use crate::evidence::{ALREADY_GIT, GIT_SET_UP, VCS_TITLE};

/// A new-project interview whose creator checks the environment and asks
/// about version control, then replies `then`.
fn asking(then: &str) -> Rig {
    let rig = Rig::new(vec![
        calls(vec![
            call("env", CHECK_ENVIRONMENT, json!({})),
            call(
                "vc",
                PROPOSE_VERSION_CONTROL,
                json!({"reason": " The code needs a history. "}),
            ),
        ]),
        reply(then),
    ])
    .without_state();
    rig.vcs.repo.store(false, Ordering::SeqCst);
    rig
}

/// Start the interview, and return it with the version control question.
fn asked(h: &mut Harness) -> (ConversationId, polywright_core::conversation::Question) {
    let creator = start_creator(h, CreatorMode::NewProject);
    h.say(&creator, "A notes app");
    let question = h.question();
    (creator, question)
}

fn answer(
    h: &Harness,
    creator: &ConversationId,
    question: polywright_core::QuestionId,
    pick: usize,
) {
    h.send(Command::AnswerQuestion {
        conversation: creator.clone(),
        question,
        answer: Answer::Option(pick),
    });
}

fn decision(h: &mut Harness) -> polywright_core::decision::DecisionRecord {
    match h.next("the decision", &|e| matches!(e, Event::DecisionRecorded(_))) {
        Event::DecisionRecorded(record) => record,
        other => unreachable!("{other:?}"),
    }
}

#[test]
fn the_question_shows_what_was_found_and_git_is_set_up_on_yes() {
    let rig = asking("Done.");
    let home = rig.surroundings().home.unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join(".gitconfig"), "[user]\n\tname = Ada\n").unwrap();
    std::fs::create_dir_all(home.join("bin")).unwrap();
    std::fs::write(home.join("bin/git"), "").unwrap();
    // A program, one the system can run.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(home.join("bin/git"), mode).unwrap();
    }
    let mut h = rig.start();
    let (creator, question) = asked(&mut h);
    assert_eq!(question.prompt.lines().next(), Some(VCS_TITLE));
    for line in [
        "The code needs a history.\n",
        "- Git knows who you are: a global name or email is set.\n",
        "- git is installed.\n",
    ] {
        assert!(question.prompt.contains(line), "{}", question.prompt);
    }
    let labels: Vec<&str> = question.options.iter().map(|o| o.label.as_str()).collect();
    assert_eq!(labels, ["Use git", "Not now"]);
    assert!(!question.allow_free_text);
    answer(&h, &creator, question.id, 0);
    let record = decision(&mut h);
    assert_eq!(
        (record.door, record.category, record.status),
        (
            Door::OneWay,
            DecisionCategory::Environment,
            DecisionStatus::Accepted
        )
    );
    assert_eq!(record.summary, VCS_TITLE);
    h.message("the reply", &|c| {
        matches!(c, polywright_core::conversation::MessageContent::Text { text } if text == "Done.")
    });
    assert_eq!(h.rig.vcs.calls(), ["init"]);
    assert_eq!(
        result_of(&h.requests(2)[1], "vc"),
        (GIT_SET_UP.to_string(), false)
    );
    // The setup check runs again, so the checklist sees the repository.
    h.until("the setup report", &|seen| {
        seen.iter()
            .any(|e| matches!(e, Event::Setup(report) if report.git_repo))
    });
    h.stop();
}

#[test]
fn declining_leaves_the_folder_alone() {
    let mut h = asking("Fine, no git.").start();
    let (creator, question) = asked(&mut h);
    answer(&h, &creator, question.id, 1);
    assert_eq!(decision(&mut h).status, DecisionStatus::Rejected);
    h.turn_finished();
    let (text, is_error) = result_of(&h.requests(2)[1], "vc");
    assert!(!is_error);
    assert!(
        text.starts_with("The user doesn't want version control for this project now (Not now)"),
        "{text}"
    );
    assert!(h.rig.vcs.calls().is_empty());
    h.stop();
}

#[test]
fn git_that_cannot_be_set_up_is_said_plainly() {
    let rig = asking("Sorry.");
    rig.vcs.fail.set("init");
    let mut h = rig.start();
    let (creator, question) = asked(&mut h);
    answer(&h, &creator, question.id, 0);
    h.turn_finished();
    let (text, is_error) = result_of(&h.requests(2)[1], "vc");
    assert!(is_error);
    assert!(
        text.starts_with("Couldn't make this folder a git repository: "),
        "{text}"
    );
    h.stop();
}

#[test]
fn a_folder_already_under_version_control_is_not_asked_about() {
    // git already tracks it.
    let mut h = asking("It has git.").start();
    h.rig.vcs.repo.store(true, Ordering::SeqCst);
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A notes app");
    h.turn_finished();
    assert_eq!(
        result_of(&h.requests(2)[1], "vc"),
        (ALREADY_GIT.to_string(), true)
    );
    assert_eq!(h.count(&|e| question_of(e).is_some()), 0);
    h.stop();

    // Another system tracks it.
    let rig = asking("It has Mercurial.");
    std::fs::create_dir_all(rig.project.root.join(".hg")).unwrap();
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A notes app");
    h.turn_finished();
    let (text, is_error) = result_of(&h.requests(2)[1], "vc");
    assert!(is_error);
    assert!(
        text.starts_with("This folder is already under version control (Mercurial at "),
        "{text}"
    );
    assert!(h.rig.vcs.calls().is_empty());
    h.stop();
}

#[test]
fn the_environment_report_looks_where_the_user_keeps_projects() {
    let rig = asking("Noted.");
    let chosen = rig.world.path().join("Elsewhere");
    std::fs::create_dir_all(chosen.join("site/.git")).unwrap();
    let rig = rig.settings(UserSettings {
        projects_folder: Some(chosen.clone()),
        ..UserSettings::default()
    });
    let mut h = rig.start();
    let (_, question) = asked(&mut h);
    assert!(
        question
            .prompt
            .contains("- All 1 of your other projects use git.\n"),
        "{}",
        question.prompt
    );
    h.stop();
}

#[test]
fn check_environment_takes_no_arguments_but_reads_any_object() {
    let unit = Rig::new(Vec::new()).without_state().unit();
    let report = unit.service.check_environment();
    assert!(report.starts_with("Version control:\n"), "{report}");
    assert!(
        report.contains("Installed tools: none of the common ones"),
        "{report}"
    );
}
