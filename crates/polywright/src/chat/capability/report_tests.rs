use std::path::PathBuf;

use super::super::NO_REQUESTS;
use super::*;
use crate::fakes::bug_draft as draft;

fn say(text: &str) -> Act {
    Act::Say(text.to_string())
}

fn bundle() -> BundleResult {
    BundleResult {
        path: PathBuf::from("/reports/report.zip"),
        summary_markdown: "## System\nv1".to_string(),
        included: vec!["System info".to_string(), "PolyWright logs".to_string()],
        excluded: Vec::new(),
    }
}

/// The draft as filed with the report: its run is not in it.
fn filed_draft() -> BugDraft {
    BugDraft {
        runs: Vec::new(),
        ..build().draft
    }
}

fn made() -> Made {
    Ok(Report {
        draft: filed_draft(),
        bundle: bundle(),
        files: Vec::new(),
    })
}

/// What `/report send 1` asks the session to make.
fn build() -> Build {
    Build {
        number: 1,
        draft: BugDraft {
            include_conversation: false,
            ..draft("Export fails")
        },
    }
}

const SHOWN: &str = "\
bug report draft 1, from the Project Agent: Export fails
  It stops.
  Every time.
  With the runs of tasks task_1.
  It proposes including this conversation; the chat leaves it out (the window's Report dialog can include it).
  /report send 1 makes the report and shows exactly what would be filed, as a public issue on GitHub, in GEMISIS/poly-wright, before anything is sent; /report drop 1 drops it.
";

#[test]
fn a_draft_prints_as_the_dialog_fills_it_in_once() {
    let mut requests = Requests::default();
    assert_eq!(requests.drafted(draft("Export fails")), SHOWN);
    assert_eq!(requests.also_waiting(), ["bug report draft 1"]);
    assert!(!requests.holds_setup());
    assert_eq!(requests.list(), SHOWN);
    assert_eq!(requests.drafted(draft("Export fails")), "", "a repeat");
    // A new draft replaces the one waiting, as the dialog does.
    let next = requests.drafted(BugDraft {
        include_conversation: false,
        runs: Vec::new(),
        ..draft("Import fails")
    });
    assert!(
        next.starts_with(
            "bug report draft 1 is replaced by the one below.\nbug report draft 2, from the \
             Project Agent: Import fails\n  It stops.\n  Every time.\n  /report send 2 makes"
        ),
        "{next}"
    );
    assert_eq!(
        requests.report(Some(1), true),
        say("Bug report draft 1 isn't waiting now.\n")
    );
    assert_eq!(
        requests.report(None, false),
        say("bug report draft 2 dropped; nothing was sent.\n")
    );
    assert!(requests.also_waiting().is_empty());
    assert_eq!(requests.list(), NO_REQUESTS);
    assert_eq!(
        requests.report(None, true),
        say("No bug report draft is waiting.\n")
    );
    // With none waiting, a new draft replaces nothing.
    let third = requests.drafted(draft("Save fails"));
    assert!(
        third.starts_with("bug report draft 3, from the Project Agent: Save fails\n"),
        "{third}"
    );
    assert_eq!(
        requests.report(Some(9), true),
        say("There is no bug report draft 9; /requests lists what is open.\n")
    );
}

#[test]
fn send_makes_the_report_without_the_conversation() {
    let mut requests = Requests::default();
    requests.drafted(draft("Export fails"));
    assert_eq!(requests.report(None, true), Act::Build(build()));
    assert!(requests.busy(), "the report is being made");
    assert!(requests.also_waiting().is_empty());
    // It could not be made: the draft waits again.
    assert_eq!(
        requests.built(build(), Err("no room".to_string())),
        "bug report draft 1: the report couldn't be made: no room\n  /report send 1 tries \
         again; /report drop 1 drops it.\n"
    );
    assert!(!requests.also_waiting().is_empty());
}

#[test]
fn without_github_a_made_report_is_left_for_the_browser() {
    let mut requests = Requests::default();
    requests.drafted(draft("Export fails"));
    let _ = requests.report(None, true);
    let text = requests.built(build(), made());
    let url = issue_url("Export fails", "## System\nv1");
    assert_eq!(
        text,
        format!(
            "bug report draft 1: the report is saved at /reports/report.zip. PolyWright can't \
             file it itself, since the task runner has no GitHub server set up. To file it as a \
             public issue on GitHub, in GEMISIS/poly-wright, open this address in your browser \
             and attach that file:\n  {url}\n"
        )
    );
    assert!(requests.also_waiting().is_empty());
    assert!(!requests.busy());
    assert_eq!(requests.confirming, None);
}

#[test]
fn with_github_the_exact_issue_is_shown_and_only_yes_files_it() {
    let mut requests = Requests {
        github: true,
        ..Requests::default()
    };
    requests.drafted(draft("Export fails"));
    let _ = requests.report(None, true);
    let text = requests.built(build(), made());
    assert_eq!(
        text,
        format!(
            "bug report draft 1: this is exactly what would be filed, as a public issue on \
             GitHub, in GEMISIS/poly-wright:\n  Title: Export fails\n  It stops.\n  Every \
             time.\n\n  ## System\n  v1\n  Then one last line linking the report's files, or: \
             {LOCAL_LINE}\n  The report's files hold: System info, PolyWright logs.\nType yes to \
             file it; once filed, it can't be taken back. Anything else keeps the draft.\n"
        )
    );
    assert!(requests.drafts_wait(), "it waits for the yes");
    // Anything but yes keeps the draft.
    let confirm = requests.confirming.take().expect("asked");
    assert_eq!(
        requests.confirmed(confirm, false),
        say("Not filed. /report send 1 makes it again; /report drop 1 drops it.\n")
    );
    let _ = requests.report(None, true);
    let _ = requests.built(build(), made());
    let confirm = requests.confirming.take().expect("asked");
    assert_eq!(
        requests.confirmed(confirm, true),
        Act::Send(
            vec![Command::FileBugReport {
                draft: filed_draft(),
                bundle: bundle(),
            }],
            "bug report draft 1: filing it as a public issue on GitHub, in \
             GEMISIS/poly-wright.\n"
                .to_string()
        )
    );
    assert!(requests.busy());
    let url = "https://github.com/GEMISIS/poly-wright/issues/7";
    assert_eq!(
        requests.report_filed(url),
        format!("bug report draft 1 filed: {url}\n")
    );
    assert_eq!(requests.report_filed(url), "", "said once");
    assert!(!requests.busy());
}

#[test]
fn a_refused_filing_falls_back_to_the_browser() {
    let mut requests = Requests {
        github: true,
        ..Requests::default()
    };
    assert_eq!(requests.report_refused(), "", "nothing was being filed");
    requests.drafted(draft("Export fails"));
    let _ = requests.report(None, true);
    let _ = requests.built(build(), made());
    let confirm = requests.confirming.take().expect("asked");
    let _ = requests.confirmed(confirm, true);
    let url = issue_url("Export fails", "## System\nv1");
    assert_eq!(
        requests.report_refused(),
        format!(
            "bug report draft 1 wasn't filed. To file it yourself, open this address in your \
             browser: {url}\n"
        )
    );
    assert!(!requests.busy());
    assert!(requests.also_waiting().is_empty());
    assert_eq!(requests.report_refused(), "", "said once");
}

#[test]
fn the_same_draft_is_new_again_once_it_was_dealt_with() {
    let mut requests = Requests {
        github: true,
        ..Requests::default()
    };
    requests.drafted(draft("Export fails"));
    let _ = requests.report(None, true);
    assert_eq!(requests.drafted(draft("Export fails")), "", "being made");
    let _ = requests.built(build(), made());
    assert_eq!(
        requests.drafted(draft("Export fails")),
        "",
        "waiting for yes"
    );
    let confirm = requests.confirming.take().expect("asked");
    let _ = requests.confirmed(confirm, true);
    assert_eq!(requests.drafted(draft("Export fails")), "", "being filed");
    requests.report_refused();
    // Refused, it is dealt with: the same draft is offered again.
    let again = requests.drafted(draft("Export fails"));
    assert!(again.starts_with("bug report draft 2, from"), "{again}");
    let _ = requests.report(Some(2), false);
    let third = requests.drafted(draft("Export fails"));
    assert!(third.starts_with("bug report draft 3, from"), "{third}");
    assert_eq!(
        requests.decline(Some(3)),
        say(
            "/decline answers model requests and agent proposals; 3 is a bug report draft: \
             /report drop 3 drops it.\n"
        )
    );
}
