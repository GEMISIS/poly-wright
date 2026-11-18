//! Bug reports about PolyWright, end to end: the Project Agent drafting
//! one, finding a GitHub MCP server, and filing a confirmed report through
//! the bug filer, with conversations kept out unless the user chose them.

use std::path::{Path, PathBuf};

use polywright_backend::fake::FakeBackendCall;
use polywright_backend::tools::{BUG_FILER_STAGE, REPORT_BUG};
use polywright_backend::{BackendError, McpServer, TaskRequest};
use polywright_core::clock::Timestamp;
use polywright_core::conversation::MessageContent;
use polywright_core::decision::{DecisionCategory, Door};
use polywright_core::diagnostics::{BugDraft, BundleFile, BundleResult, issue_body};
use polywright_core::setup::BackendStatus;
use polywright_core::store::StateStore;
use polywright_core::task::{TaskDisposition, TaskRecord, TaskStatus};
use polywright_core::{Command, Event, Subject, TaskId};
use serde_json::{Value, json};

use super::routing::answer;
use super::support::*;
use crate::bugs::tests::write_zip;
use crate::bugs::{
    CONVERSATION_LEFT_OUT, DRAFTED, NO_GITHUB, NOT_FILED, WITH_CONVERSATION, filer_task, gist_text,
};
use crate::calls::NO_STATE;

/// Something said in the conversation that must never leave it.
const SECRET: &str = "the-user-said-PINEAPPLE-42";

fn github() -> McpServer {
    McpServer {
        name: "github".into(),
        command: Some("docker".into()),
        args: vec!["run".into(), "ghcr.io/github/github-mcp-server".into()],
        url: None,
    }
}

fn files() -> McpServer {
    McpServer {
        name: "files".into(),
        command: Some("npx".into()),
        args: vec!["@modelcontextprotocol/server-filesystem".into()],
        url: None,
    }
}

fn draft(include_conversation: bool) -> BugDraft {
    BugDraft {
        title: "The drawer closes by itself".to_string(),
        description: "It closed when the coder finished.".to_string(),
        include_conversation,
        runs: Vec::new(),
    }
}

fn bundle(path: &Path) -> BundleResult {
    BundleResult {
        path: path.to_path_buf(),
        summary_markdown: "## System info\nmacos aarch64".to_string(),
        included: vec!["System info".to_string(), "PolyWright logs".to_string()],
        excluded: Vec::new(),
    }
}

/// A report's zip in a fresh folder, with a log and, when asked, the
/// conversation.
fn report(conversation: bool) -> (tempfile::TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("polywright-report.zip");
    let chat = format!("user: {SECRET}\n");
    let mut entries: Vec<(&str, &[u8])> = vec![
        ("README.md", b"# PolyWright report\n"),
        ("logs/polywright.log", b"ERROR drawer: closed\n"),
    ];
    if conversation {
        entries.push(("conversations/conv_1.md", chat.as_bytes()));
    }
    write_zip(&path, &entries);
    (temp, path)
}

/// A rig whose backend has `servers`.
fn rig(servers: Vec<McpServer>) -> Rig {
    let rig = Rig::new(Vec::new());
    rig.backend.inner.on_mcp_servers(Ok(servers));
    rig
}

fn file(h: &Harness, draft: BugDraft, path: &Path) {
    h.send(Command::FileBugReport {
        draft,
        bundle: bundle(path),
    });
}

/// The bug filer's request, once it started.
fn filer(h: &mut Harness) -> (TaskId, TaskRequest) {
    let task = h.task_started();
    let request = h.rig.backend.wait_started(1)[0].clone();
    assert_eq!(request.specialist, "bug-filer");
    (task, request)
}

fn context<'a>(request: &'a TaskRequest, name: &str) -> &'a str {
    request
        .context
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, text)| text.as_str())
        .unwrap_or_else(|| panic!("no {name} context"))
}

// ── Drafting ─────────────────────────────────────────────────────────────

/// The Project Agent calls report_bug with `args`; the call's result, and
/// every draft it opened.
fn drafted(rig: Rig, args: Value) -> ((String, bool), Vec<BugDraft>) {
    rig.reasoner
        .push(calls(vec![call("bug", REPORT_BUG, args)]));
    rig.reasoner.push(reply("Done."));
    let mut h = rig.start();
    let conversation = h.open();
    h.say(
        &conversation,
        &format!("The drawer keeps closing. {SECRET}"),
    );
    h.message(
        "the reply",
        &|c| matches!(c, MessageContent::Text { text } if text == "Done."),
    );
    let request = h.requests(2)[1].clone();
    let drafts = h
        .all()
        .into_iter()
        .filter_map(|e| match e {
            Event::BugReportDraft(draft) => Some(draft),
            _ => None,
        })
        .collect();
    h.stop();
    (result_of(&request, "bug"), drafts)
}

#[test]
fn the_project_agent_drafts_a_report_for_the_dialog_and_files_nothing() {
    let rig = Rig::new(Vec::new());
    let record = TaskRecord {
        id: TaskId("task_7".to_string()),
        conversation: None,
        specialist: "coder".to_string(),
        title: "Make it blue".to_string(),
        instructions: "Do it".to_string(),
        constraints: Vec::new(),
        workdir: PathBuf::from("/work/task_7"),
        branch: None,
        base: None,
        created_at: Timestamp::now(),
        status: TaskStatus::Succeeded,
        run_id: None,
        result: None,
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
        runs_as: None,
        inputs: Default::default(),
        refused: Default::default(),
        never_launched: false,
    };
    rig.store.inner.save_task(&record).unwrap();
    let (result, drafts) = drafted(
        rig,
        json!({
            "title": " The drawer closes by itself ",
            "description": "It closed when the coder finished.",
            "steps": ["Dispatch the coder", "Wait"],
            "expected": "It stays open",
            "actual": "It closed",
            "runs": ["task_7"]
        }),
    );
    assert_eq!(result, (DRAFTED.to_string(), false));
    assert_eq!(
        drafts,
        [BugDraft {
            title: "The drawer closes by itself".to_string(),
            description: "It closed when the coder finished.\n\n### Steps to reproduce\n\
                          1. Dispatch the coder\n2. Wait\n\n### Expected\nIt stays open\n\n\
                          ### What happened\nIt closed"
                .to_string(),
            include_conversation: false,
            runs: vec![TaskId("task_7".to_string())],
        }]
    );
}

#[test]
fn a_draft_that_proposes_the_conversation_says_so() {
    let (result, drafts) = drafted(
        Rig::new(Vec::new()),
        json!({
            "title": "Replies vanish",
            "description": "My last message disappeared.",
            "include_conversation": true
        }),
    );
    assert_eq!(result, (format!("{DRAFTED}{WITH_CONVERSATION}"), false));
    assert!(drafts[0].include_conversation);
}

#[test]
fn a_draft_needs_a_title_a_description_and_known_runs() {
    let (result, drafts) = drafted(
        Rig::new(Vec::new()),
        json!({"title": "  ", "description": "x"}),
    );
    assert!(result.1, "{result:?}");
    assert!(result.0.contains("needs a title and a description"));
    assert!(drafts.is_empty());
    let (result, drafts) = drafted(
        Rig::new(Vec::new()).without_state(),
        json!({"title": "t", "description": "d", "runs": ["task_9"]}),
    );
    assert!(result.1, "{result:?}");
    assert!(
        result.0.contains("no task with the id \"task_9\""),
        "{result:?}"
    );
    assert!(drafts.is_empty());
}

// ── Finding GitHub ───────────────────────────────────────────────────────

fn integrations(h: &mut Harness) -> bool {
    match h.next("the integrations", &|e| {
        matches!(e, Event::Integrations { .. })
    }) {
        Event::Integrations { github_mcp } => github_mcp,
        other => unreachable!("{other:?}"),
    }
}

#[test]
fn setup_says_whether_the_task_runner_has_a_github_server() {
    let mut h = rig(vec![files(), github()]).start();
    h.send(Command::LoadSetup);
    assert!(integrations(&mut h));
    h.stop();

    let mut h = rig(vec![files()]).start();
    h.send(Command::LoadSetup);
    assert!(!integrations(&mut h));
    h.stop();

    // A server not serving yet (right after a key is stored) and one that
    // refuses read the same: no GitHub server, said quietly for the first.
    for error in [
        BackendError::Transport("connection refused: /graphql".to_string()),
        BackendError::Rejected("no such query".to_string()),
    ] {
        let rig = Rig::new(Vec::new());
        rig.backend.inner.on_mcp_servers(Err(error));
        let mut h = rig.start();
        h.send(Command::LoadSetup);
        assert!(!integrations(&mut h));
        h.stop();
    }

    let rig = Rig::with(
        Vec::new(),
        Vec::new(),
        BackendStatus::NotInstalled {
            hint: "brew install leviath".to_string(),
        },
    );
    rig.backend.inner.on_mcp_servers(Ok(vec![github()]));
    let mut h = rig.start();
    h.send(Command::LoadSetup);
    assert!(!integrations(&mut h));
    let asked = h.rig.backend.calls();
    assert!(
        !asked.contains(&FakeBackendCall::McpServers),
        "not before it is ready"
    );
    h.stop();
}

// ── Filing ───────────────────────────────────────────────────────────────

#[test]
fn without_a_github_server_filing_is_refused_for_the_browser() {
    let (_temp, path) = report(false);
    let mut h = rig(vec![files()]).start();
    file(&h, draft(false), &path);
    // It looked again, and says what it found.
    assert!(!integrations(&mut h));
    assert_eq!(h.refused(&Subject::BugReport), NO_GITHUB);
    assert!(h.rig.backend.started().is_empty());
    h.stop();
}

#[test]
fn a_confirmed_report_is_filed_word_for_word_through_the_github_server() {
    let (_temp, path) = report(false);
    let mut h = rig(vec![files(), github()]).start();
    let conversation = h.open();
    file(&h, draft(false), &path);
    let decision = match h.next("the decision", &|e| matches!(e, Event::DecisionRecorded(_))) {
        Event::DecisionRecorded(record) => record,
        other => unreachable!("{other:?}"),
    };
    assert_eq!(
        (decision.door, decision.category),
        (Door::OneWay, DecisionCategory::External)
    );
    assert_eq!(decision.conversation, Some(conversation));
    let (task, request) = filer(&mut h);
    let tools = [
        "github__create_issue",
        "github__issue_write",
        "github__create_gist",
    ];
    assert_eq!(request.allow, tools);
    assert_eq!(
        request.graph["stages"][0],
        json!({"name": BUG_FILER_STAGE, "tools": ["context_append", tools[0], tools[1], tools[2]]})
    );
    assert!(!request.unattended, "it changes no files");
    assert_eq!(request.instructions, filer_task());
    let read = vec![
        BundleFile {
            name: "README.md".to_string(),
            text: "# PolyWright report\n".to_string(),
        },
        BundleFile {
            name: "logs/polywright.log".to_string(),
            text: "ERROR drawer: closed\n".to_string(),
        },
    ];
    assert_eq!(context(&request, "issue_title"), draft(false).title);
    assert_eq!(
        context(&request, "issue_body"),
        issue_body(&draft(false), &bundle(&path), &read)
    );
    assert_eq!(context(&request, "gist_files"), gist_text(&read));
    let names: Vec<&str> = request.context.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(
        names,
        ["issue_title", "issue_body", "gist_files", "autonomy"]
    );

    let url = "https://github.com/GEMISIS/poly-wright/issues/12";
    let answer_json = json!({"issue_url": url, "gist_url": "https://gist.github.com/x/1"});
    answer(&h, &task, TaskStatus::Succeeded, &answer_json.to_string());
    h.next("the issue", &|e| {
        *e == Event::BugReportFiled {
            url: url.to_string(),
        }
    });
    h.stop();
}

#[test]
fn a_filer_that_brings_back_no_issue_is_refused() {
    for (status, summary) in [
        (
            TaskStatus::Succeeded,
            json!({"issue_url": "https://github.com/someone/else/issues/1"}).to_string(),
        ),
        (TaskStatus::Succeeded, "I filed it.".to_string()),
        (
            TaskStatus::Failed {
                message: "no token".to_string(),
            },
            String::new(),
        ),
    ] {
        let (_temp, path) = report(false);
        // No conversation is open: filing opens one for the task.
        let mut h = rig(vec![github()]).start();
        file(&h, draft(false), &path);
        let (task, _) = filer(&mut h);
        answer(&h, &task, status, &summary);
        assert_eq!(h.refused(&Subject::BugReport), NOT_FILED);
        h.stop();
    }
}

#[test]
fn filing_needs_project_state_and_a_readable_report() {
    let (_temp, path) = report(false);
    let mut h = rig(vec![github()]).without_state().start();
    file(&h, draft(false), &path);
    assert_eq!(h.refused(&Subject::BugReport), NO_STATE);
    h.stop();

    let mut h = rig(vec![github()]).start();
    file(&h, draft(false), &path.with_file_name("gone.zip"));
    let message = h.refused(&Subject::BugReport);
    assert!(
        message.starts_with("Couldn't read the report's zip: "),
        "{message}"
    );
    assert!(h.rig.backend.started().is_empty());
    h.stop();
}

// ── Conversations stay out unless the user chose them ────────────────────

/// Every text the bug filer's run is given.
fn sent(request: &TaskRequest) -> String {
    format!("{request:?}")
}

#[test]
fn a_report_left_without_the_conversation_sends_none_of_it() {
    let (_temp, path) = report(false);
    let rig = rig(vec![github()]);
    rig.reasoner.push(reply("Sorry to hear that."));
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, &format!("The drawer closed. {SECRET}"));
    h.turn_finished();
    file(&h, draft(false), &path);
    let (_, request) = filer(&mut h);
    assert!(!sent(&request).contains(SECRET), "{request:?}");
    assert!(!sent(&request).contains("conversations/"));
    h.stop();
}

#[test]
fn a_report_holding_a_conversation_the_draft_leaves_out_is_never_sent() {
    let (_temp, path) = report(true);
    let mut h = rig(vec![github()]).start();
    file(&h, draft(false), &path);
    assert_eq!(h.refused(&Subject::BugReport), CONVERSATION_LEFT_OUT);
    h.sync();
    assert!(h.rig.backend.started().is_empty());
    h.stop();
}

#[test]
fn a_conversation_the_user_chose_goes_into_the_gist() {
    let (_temp, path) = report(true);
    let mut h = rig(vec![github()]).start();
    file(&h, draft(true), &path);
    let (_, request) = filer(&mut h);
    assert!(context(&request, "gist_files").contains(SECRET));
    assert!(context(&request, "issue_body").contains("conversations/conv_1.md"));
    h.stop();
}

#[test]
fn the_test_store_lists_conversations_as_its_inner_store_does() {
    let rig = Rig::new(Vec::new());
    assert_eq!(
        rig.store.list_conversations().unwrap(),
        rig.store.inner.list_conversations().unwrap()
    );
}
