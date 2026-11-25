use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;

use polywright_core::capability::ProviderInfo;
use polywright_core::task::{TaskResult, TaskStatus};
use polywright_testkit::{Recorder, with_silenced_panics};

use super::*;
use crate::Parameters;
use crate::reasoner::{BlobSource, CancelToken, StopReason, TurnItem, Usage};

/// Panic while holding `mutex`, so every later lock sees it poisoned: the
/// fakes are shared across test threads and must keep working after one of
/// those threads panicked.
fn poison<T>(mutex: &Mutex<T>) {
    with_silenced_panics(|| {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let _guard = mutex.lock().unwrap();
            panic!("poison the lock");
        }));
    });
    assert!(mutex.is_poisoned());
}

fn ready() -> BackendStatus {
    BackendStatus::Ready {
        version: "lev 0.6.4".to_string(),
    }
}

fn request(task: &str) -> TaskRequest {
    TaskRequest {
        inputs: Vec::new(),
        task: TaskId(task.to_string()),
        specialist: "coder".to_string(),
        title: "Add a button".to_string(),
        instructions: "Add a clear-done button".to_string(),
        constraints: vec![],
        acceptance: vec!["it clears done todos".to_string()],
        workdir: PathBuf::from("/p/.polywright/worktrees").join(task),
        graph: serde_json::json!({"nodes": []}),
        context: vec![("project".to_string(), "name = \"p\"".to_string())],
        metadata: [("polywright.task".to_string(), task.to_string())].into(),
        unattended: true,
        run_without_asking: false,
        allow: Vec::new(),
        attachments: Vec::new(),
        blueprint: None,
    }
}

fn task_sink() -> (TaskSink, Recorder<TaskEvent>) {
    let events = Recorder::new();
    let seen = events.clone();
    let sink: TaskSink = Arc::new(move |event| seen.push(event));
    (sink, events)
}

fn turn_sink() -> (TurnSink, Recorder<TurnEvent>) {
    let events = Recorder::new();
    let seen = events.clone();
    let sink: TurnSink = Arc::new(move |event| seen.push(event));
    (sink, events)
}

fn status(task: &str, status: TaskStatus) -> TaskEvent {
    TaskEvent::Status {
        task: TaskId(task.to_string()),
        status,
    }
}

fn finished(task: &str) -> TaskEvent {
    TaskEvent::Finished {
        task: TaskId(task.to_string()),
        status: TaskStatus::Succeeded,
        result: Some(TaskResult {
            summary: "Done".to_string(),
            ..TaskResult::default()
        }),
    }
}

fn turn_request(text: &str) -> TurnRequest {
    TurnRequest {
        instructions: "Be the Project Agent".to_string(),
        context: vec![],
        history: vec![TurnItem::user(text)],
        tools: vec![],
        models: vec!["claude-opus-5.5".to_string()],
        blobs: BlobSource::default(),
        effort: Some("low".to_string()),
        max_output_tokens: Some(8192),
        cancel: CancelToken::new(),
    }
}

fn outcome(text: &str) -> TurnOutcome {
    TurnOutcome {
        items: vec![TurnItem::Agent {
            text: text.to_string(),
        }],
        stop: StopReason::EndTurn,
        usage: Usage {
            input_tokens: 10,
            output_tokens: 2,
            ..Usage::default()
        },
    }
}

#[tokio::test]
async fn the_web_tools_are_not_ready_until_said_so() {
    let backend = FakeBackend::new(ready(), vec![]);
    assert_eq!(backend.web_tools_ready().await, Ok(false));
    backend.on_web_tools_ready(Ok(true));
    assert_eq!(backend.web_tools_ready().await, Ok(true));
    assert!(backend.calls().contains(&FakeBackendCall::WebToolsReady));
}

#[tokio::test]
async fn probe_reports_the_given_status() {
    let backend = FakeBackend::new(ready(), vec![]);
    assert_eq!(backend.probe().await, ready());
    assert_eq!(backend.calls(), vec![FakeBackendCall::Probe]);
    backend.set_status(BackendStatus::Unknown);
    assert_eq!(backend.probe().await, BackendStatus::Unknown);
}

#[tokio::test]
async fn a_scripted_task_plays_its_events_before_start_resolves() {
    let events = vec![
        TaskEvent::Accepted {
            task: TaskId("task_1".to_string()),
            run_id: "run_1".to_string(),
        },
        status("task_1", TaskStatus::Running { stage: None }),
    ];
    let backend = FakeBackend::new(ready(), vec![FakeTaskScript::Events(events.clone())]);
    let (sink, seen) = task_sink();

    backend.start(request("task_1"), sink).await.unwrap();
    assert_eq!(seen.take(), events);
    assert_eq!(
        backend.calls(),
        vec![FakeBackendCall::Start(Box::new(request("task_1")))]
    );

    // Later events go to the sink the task started with.
    assert!(backend.emit(&TaskId("task_1".to_string()), finished("task_1")));
    assert_eq!(seen.take(), vec![finished("task_1")]);
}

#[tokio::test]
async fn sub_agents_and_actions_can_be_scripted_and_sent_later() {
    let task = TaskId("task_1".to_string());
    let spawned = vec![
        TaskEvent::SubAgents {
            task: task.clone(),
            running: 2,
        },
        TaskEvent::Actions {
            task: task.clone(),
            count: 2,
        },
    ];
    let backend = FakeBackend::new(ready(), vec![FakeTaskScript::Events(spawned.clone())]);
    let (sink, seen) = task_sink();
    backend.start(request("task_1"), sink).await.unwrap();
    assert_eq!(seen.take(), spawned);
    let ended = TaskEvent::SubAgents {
        task: task.clone(),
        running: 0,
    };
    assert!(backend.emit(&task, ended.clone()));
    assert_eq!(seen.take(), vec![ended]);
}

#[tokio::test]
async fn scripts_are_used_one_per_start_in_order() {
    let backend = FakeBackend::new(
        ready(),
        vec![
            FakeTaskScript::Events(vec![finished("task_1")]),
            FakeTaskScript::Events(vec![finished("task_2")]),
        ],
    );
    let (sink, seen) = task_sink();
    backend
        .start(request("task_1"), sink.clone())
        .await
        .unwrap();
    backend.start(request("task_2"), sink).await.unwrap();
    assert_eq!(seen.take(), vec![finished("task_1"), finished("task_2")]);
}

#[tokio::test]
async fn a_refusing_script_fails_the_start_and_keeps_no_sink() {
    let refusal = BackendError::Rejected("invalid graph".to_string());
    let backend = FakeBackend::new(ready(), vec![FakeTaskScript::Refuse(refusal.clone())]);
    let (sink, seen) = task_sink();

    assert_eq!(backend.start(request("task_1"), sink).await, Err(refusal));
    assert!(!backend.emit(&TaskId("task_1".to_string()), finished("task_1")));
    assert!(seen.is_empty());
    assert_eq!(
        backend.calls(),
        vec![FakeBackendCall::Start(Box::new(request("task_1")))]
    );
}

#[tokio::test]
async fn a_start_with_no_script_left_is_accepted_quietly() {
    let backend = FakeBackend::new(ready(), vec![]);
    let (sink, seen) = task_sink();
    backend.start(request("task_1"), sink).await.unwrap();
    assert!(seen.is_empty());
    assert!(backend.emit(
        &TaskId("task_1".to_string()),
        status("task_1", TaskStatus::Starting)
    ));
    assert_eq!(seen.take(), vec![status("task_1", TaskStatus::Starting)]);
}

#[tokio::test]
async fn a_followed_task_is_recorded_and_its_later_events_reach_the_new_sink() {
    let backend = FakeBackend::new(
        ready(),
        vec![FakeTaskScript::Refuse(BackendError::Rejected(
            "a follow never uses a start's script".to_string(),
        ))],
    );
    let task = TaskId("task_1".to_string());
    let (sink, seen) = task_sink();

    backend
        .follow(task.clone(), "run_1".to_string(), sink)
        .await
        .unwrap();
    assert!(seen.is_empty(), "following emits nothing by itself");
    assert_eq!(
        backend.calls(),
        vec![FakeBackendCall::Follow {
            task: task.clone(),
            run_id: "run_1".to_string(),
        }]
    );
    assert!(backend.emit(&task, finished("task_1")));
    assert_eq!(seen.take(), vec![finished("task_1")]);

    // The script is still there for the next start.
    let (other, _) = task_sink();
    assert_eq!(
        backend.start(request("task_2"), other).await,
        Err(BackendError::Rejected(
            "a follow never uses a start's script".to_string()
        ))
    );
}

#[tokio::test]
async fn following_again_replaces_the_sink() {
    let backend = FakeBackend::new(BackendStatus::Unknown, vec![]);
    let task = TaskId("task_1".to_string());
    let (first, first_seen) = task_sink();
    let (second, second_seen) = task_sink();
    backend
        .follow(task.clone(), "run_1".to_string(), first)
        .await
        .unwrap();
    backend
        .follow(task.clone(), "run_1".to_string(), second)
        .await
        .unwrap();
    assert!(backend.emit(&task, status("task_1", TaskStatus::Starting)));
    assert!(first_seen.is_empty());
    assert_eq!(
        second_seen.take(),
        vec![status("task_1", TaskStatus::Starting)]
    );
    assert_eq!(backend.calls().len(), 2);
}

#[tokio::test]
async fn a_continued_run_is_recorded_and_followed_and_a_refused_one_is_not() {
    let backend = FakeBackend::new(ready(), vec![]);
    let task = TaskId("task_1".to_string());
    let (sink, seen) = task_sink();
    let told = ("make it 64 by 64".to_string(), Some("note".to_string()));
    backend
        .continue_run(task.clone(), "run_1".to_string(), told, sink)
        .await
        .unwrap();
    assert_eq!(
        backend.calls(),
        vec![FakeBackendCall::Continue {
            task: task.clone(),
            run_id: "run_1".to_string(),
            text: "make it 64 by 64".to_string(),
            region: Some("note".to_string()),
        }]
    );
    assert!(backend.emit(&task, finished("task_1")));
    assert_eq!(seen.take(), vec![finished("task_1")]);

    // A run Leviath won't continue is followed by nobody.
    let refusal = BackendError::Rejected("the run has not finished".to_string());
    backend.on_continue_run(Err(refusal.clone()));
    let other = TaskId("task_2".to_string());
    let (sink, _) = task_sink();
    let told = ("again".to_string(), None);
    assert_eq!(
        backend
            .continue_run(other.clone(), "run_2".to_string(), told, sink)
            .await,
        Err(refusal)
    );
    assert!(!backend.emit(&other, finished("task_2")));
}

#[tokio::test]
async fn emit_to_a_task_that_never_started_reports_false() {
    let backend = FakeBackend::new(ready(), vec![]);
    assert!(!backend.emit(&TaskId("task_never".to_string()), finished("task_never")));
    assert_eq!(backend.calls(), vec![]);
}

#[tokio::test]
async fn cancel_answer_and_shutdown_are_recorded_in_order() {
    let backend = FakeBackend::new(BackendStatus::Unknown, vec![]);
    let task = TaskId("task_1".to_string());
    backend.cancel(task.clone()).await.unwrap();
    backend
        .answer(
            task.clone(),
            "int_1".to_string(),
            InteractionAnswer::Deny {
                feedback: Some("not now".to_string()),
            },
        )
        .await
        .unwrap();
    backend.shutdown().await;
    assert_eq!(
        backend.calls(),
        vec![
            FakeBackendCall::Cancel(task.clone()),
            FakeBackendCall::Answer {
                task,
                interaction: "int_1".to_string(),
                answer: InteractionAnswer::Deny {
                    feedback: Some("not now".to_string()),
                },
            },
            FakeBackendCall::Shutdown,
        ]
    );
}

#[tokio::test]
async fn messages_deliver_and_progress_is_quiet_until_scripted() {
    let backend = FakeBackend::new(ready(), vec![]);
    let task = TaskId("task_1".to_string());
    let send = |text: &str| backend.send_message(task.clone(), text.to_string(), Vec::new());
    assert_eq!(send("use port 3000").await, Ok(MessageDelivery::Delivered));
    assert_eq!(backend.progress(task.clone()).await, Ok(String::new()));
    backend
        .on_send_message(Ok(MessageDelivery::NotTaking))
        .on_send_message(Err(BackendError::Transport("reset".to_string())))
        .on_progress(Ok("Writing the panel.".to_string()));
    assert_eq!(send("a").await, Ok(MessageDelivery::NotTaking));
    let lost = Err(BackendError::Transport("reset".to_string()));
    assert_eq!(send("b").await, lost);
    assert_eq!(send("c").await, lost, "the last answer repeats");
    assert_eq!(
        backend.progress(task.clone()).await,
        Ok("Writing the panel.".to_string())
    );
    assert_eq!(
        backend.calls()[..2],
        [
            FakeBackendCall::Message {
                task: task.clone(),
                text: "use port 3000".to_string(),
                attachments: Vec::new(),
            },
            FakeBackendCall::Progress(task),
        ]
    );
}

#[tokio::test]
async fn a_run_s_files_are_missing_until_scripted() {
    let backend = FakeBackend::new(ready(), vec![]);
    let frame = RunFile::Artifact("frame".to_string());
    let missing = backend.run_file("run_1".to_string(), frame.clone()).await;
    assert_eq!(
        missing,
        Err(BackendError::NotFound(
            "run_1 has no Artifact(\"frame\")".to_string()
        ))
    );
    backend.on_run_file(Ok(b"png".to_vec()));
    let blob = RunFile::Blob("ab".repeat(32));
    assert_eq!(
        backend.run_file("run_1".to_string(), blob.clone()).await,
        Ok(b"png".to_vec())
    );
    assert_eq!(
        backend.calls(),
        [
            FakeBackendCall::RunFile {
                run_id: "run_1".to_string(),
                file: frame,
            },
            FakeBackendCall::RunFile {
                run_id: "run_1".to_string(),
                file: blob,
            },
        ]
    );
}

#[tokio::test]
async fn a_run_holds_no_parts_until_scripted() {
    let backend = FakeBackend::new(ready(), vec![]);
    assert_eq!(backend.run_parts("run_1".to_string()).await, Ok(vec![]));
    let part = crate::RunPart {
        sha256: "ab".repeat(32),
        name: Some("take.mp3".to_string()),
        mime_type: "audio/mpeg".to_string(),
    };
    backend.on_run_parts(Ok(vec![part.clone()]));
    assert_eq!(backend.run_parts("run_1".to_string()).await, Ok(vec![part]));
    assert_eq!(
        backend.calls(),
        [
            FakeBackendCall::RunParts("run_1".to_string()),
            FakeBackendCall::RunParts("run_1".to_string()),
        ]
    );
}

#[tokio::test]
async fn the_fake_backend_survives_poisoned_locks() {
    let backend = FakeBackend::new(
        ready(),
        vec![FakeTaskScript::Events(vec![finished("task_1")])],
    );
    poison(&backend.scripts);
    poison(&backend.calls);
    poison(&backend.sinks);
    let (sink, seen) = task_sink();

    assert_eq!(backend.probe().await, ready());
    backend
        .start(request("task_1"), sink.clone())
        .await
        .unwrap();
    assert!(backend.emit(&TaskId("task_1".to_string()), finished("task_1")));
    assert_eq!(seen.take(), vec![finished("task_1"), finished("task_1")]);
    backend
        .follow(TaskId("task_2".to_string()), "run_2".to_string(), sink)
        .await
        .unwrap();
    assert!(backend.emit(&TaskId("task_2".to_string()), finished("task_2")));
    assert_eq!(seen.take(), vec![finished("task_2")]);
    assert_eq!(backend.calls().len(), 3);
}

fn signed_in() -> ConnectOutcome {
    ConnectOutcome::OpenInBrowser {
        url: "http://127.0.0.1:1455/auth".to_string(),
    }
}

fn mesh_model() -> ModelInfo {
    ModelInfo {
        provider: "acme".to_string(),
        model: "mesh-1".to_string(),
        display_name: Some("Mesh 1".to_string()),
        input_types: vec!["model/*".to_string()],
        output_types: vec!["text/*".to_string()],
        supports_tools: true,
        context_window: None,
        configured: true,
        pricing: None,
    }
}

fn acme() -> ProviderInfo {
    ProviderInfo {
        id: "acme".to_string(),
        name: "Acme".to_string(),
        auth: polywright_core::capability::ProviderAuth::ApiKey,
        configured: false,
    }
}

#[tokio::test]
async fn capability_methods_find_nothing_and_succeed_until_scripted() {
    let backend = FakeBackend::new(ready(), vec![]);
    let how = ConnectHow::ApiKey {
        provider: "acme".to_string(),
        get_key_url: None,
        steps: Vec::new(),
    };
    let key = Some(Secret::new("sk-acme".to_string()));
    let graph = serde_json::json!({"entry": "a"});
    assert_eq!(backend.models().await, Ok(vec![]));
    // A backend that lists no parameters answers none.
    assert_eq!(backend.model_parameters().await, Ok(Parameters::new()));
    assert_eq!(backend.providers().await, Ok((vec![], vec![])));
    assert_eq!(
        backend.connect(how.clone(), key.clone()).await,
        Ok(ConnectOutcome::Done)
    );
    let preferred = Ok(PreferenceChange::unchanged(ProviderPreference::Preferred));
    let or_key = Secret::new("sk-or".to_string());
    assert_eq!(
        backend
            .share_key("openrouter".to_string(), or_key.clone())
            .await,
        preferred
    );
    assert_eq!(
        backend.append_provider("codex".to_string()).await,
        preferred
    );
    assert_eq!(
        backend.withdraw_provider("openrouter".to_string()).await,
        Ok(false)
    );
    assert_eq!(backend.forget_key("openrouter".to_string()).await, Ok(()));
    assert_eq!(backend.sign_out("codex".to_string()).await, Ok(()));
    assert_eq!(backend.provider_states().await, Ok(vec![]));
    assert_eq!(backend.install_web_tools(None).await, Ok(()));
    assert_eq!(backend.validate_graph(graph.clone()).await, Ok(vec![]));
    assert_eq!(backend.mcp_servers().await, Ok(vec![]));
    assert_eq!(
        backend.worker_outputs("run_1".to_string()).await,
        Ok(vec![])
    );
    assert_eq!(backend.cancel_run("run_2".to_string()).await, Ok(()));
    assert_eq!(
        backend
            .run_region("run_3".to_string(), "plan".to_string())
            .await,
        Ok(None)
    );
    assert_eq!(backend.stage_times("run_4".to_string()).await, Ok(vec![]));
    assert_eq!(
        backend.agent_detail("run_5".to_string()).await,
        Ok(AgentDetail::default())
    );
    assert_eq!(
        backend.calls(),
        vec![
            FakeBackendCall::Models,
            FakeBackendCall::Providers,
            FakeBackendCall::Connect { how, key },
            FakeBackendCall::ShareKey {
                provider: "openrouter".to_string(),
                key: or_key,
            },
            FakeBackendCall::AppendProvider("codex".to_string()),
            FakeBackendCall::WithdrawProvider("openrouter".to_string()),
            FakeBackendCall::ForgetKey("openrouter".to_string()),
            FakeBackendCall::SignOut("codex".to_string()),
            FakeBackendCall::ProviderStates,
            FakeBackendCall::InstallWebTools { brave_key: None },
            FakeBackendCall::ValidateGraph(graph),
            FakeBackendCall::McpServers,
            FakeBackendCall::WorkerOutputs("run_1".to_string()),
            FakeBackendCall::CancelRun("run_2".to_string()),
            FakeBackendCall::RunRegion {
                run_id: "run_3".to_string(),
                region: "plan".to_string(),
            },
            FakeBackendCall::StageTimes("run_4".to_string()),
            FakeBackendCall::AgentDetail("run_5".to_string()),
        ]
    );
}

#[tokio::test]
async fn agent_details_play_in_order_and_the_last_repeats() {
    let backend = FakeBackend::new(ready(), vec![]);
    let down = BackendError::Unavailable("lev is not running".to_string());
    let read = AgentDetail {
        output: Some("built it".to_string()),
        output_cut: false,
        log: "checking\n".to_string(),
    };
    backend
        .on_agent_detail(Err(down.clone()))
        .on_agent_detail(Ok(read.clone()));
    let run = || "run_1".to_string();
    assert_eq!(backend.agent_detail(run()).await, Err(down));
    assert_eq!(backend.agent_detail(run()).await, Ok(read.clone()));
    assert_eq!(backend.agent_detail(run()).await, Ok(read));
}

fn panel_output() -> WorkerOutput {
    WorkerOutput {
        run_id: "run_2".to_string(),
        stage: "build_panel".to_string(),
        content: "{}".to_string(),
        running: false,
    }
}

fn plan_time() -> StageTime {
    StageTime {
        stage: "plan".to_string(),
        wall_ms: Some(39_000),
        model_ms: 31_000,
        calls: 4,
    }
}

fn github() -> McpServer {
    McpServer {
        name: "github".to_string(),
        url: Some("https://api.githubcopilot.com/mcp/".to_string()),
        ..McpServer::default()
    }
}

#[tokio::test]
async fn capability_answers_play_in_order_and_the_last_repeats() {
    let backend = FakeBackend::new(ready(), vec![]);
    let down = BackendError::Unavailable("lev is not running".to_string());
    let refused = BackendError::Rejected("it does not compile".to_string());
    backend
        .on_models(Err(down.clone()))
        .on_models(Ok(vec![mesh_model()]))
        .on_providers(Err(down.clone()))
        .on_providers(Ok((vec![acme()], vec!["acme".to_string()])))
        .on_connect(Err(refused.clone()))
        .on_connect(Ok(signed_in()))
        .on_share_key(Err(down.clone()))
        .on_share_key(Ok(appended()))
        .on_append_provider(Err(refused.clone()))
        .on_append_provider(Ok(not_set_up()))
        .on_forget_key(Err(down.clone()))
        .on_forget_key(Ok(()))
        .on_withdraw_provider(Err(refused.clone()))
        .on_withdraw_provider(Ok(true))
        .on_sign_out(Err(refused.clone()))
        .on_sign_out(Ok(()))
        .on_provider_states(Err(down.clone()))
        .on_provider_states(Ok(vec![codex_state()]))
        .on_install_web_tools(Err(refused.clone()))
        .on_install_web_tools(Ok(()))
        .on_validate_graph(Err(down.clone()))
        .on_validate_graph(Ok(vec!["stages: missing".to_string()]))
        .on_mcp_servers(Err(down.clone()))
        .on_mcp_servers(Ok(vec![github()]))
        .on_worker_outputs(Err(down.clone()))
        .on_worker_outputs(Ok(vec![panel_output()]))
        .on_cancel_run(Err(down.clone()))
        .on_cancel_run(Ok(()))
        .on_run_region(Err(down.clone()))
        .on_run_region(Ok(Some("the plan".to_string())))
        .on_stage_times(Err(down.clone()))
        .on_stage_times(Ok(vec![plan_time()]));
    let how = ConnectHow::SignIn {
        provider: "acme".to_string(),
    };
    let graph = serde_json::json!({});
    for round in 0..3 {
        let first = round == 0;
        let models = backend.models().await;
        let providers = backend.providers().await;
        let connected = backend.connect(how.clone(), None).await;
        let shared = backend
            .share_key("openrouter".to_string(), Secret::new("sk".to_string()))
            .await;
        let preferred = backend.append_provider("openrouter".to_string()).await;
        let forgot = backend.forget_key("openrouter".to_string()).await;
        let withdrawn = backend.withdraw_provider("openrouter".to_string()).await;
        let signed_out = backend.sign_out("codex".to_string()).await;
        let states = backend.provider_states().await;
        let brave = Some(Secret::new("brave".to_string()));
        let installed = backend.install_web_tools(brave).await;
        let validated = backend.validate_graph(graph.clone()).await;
        let servers = backend.mcp_servers().await;
        let outputs = backend.worker_outputs("run_1".to_string()).await;
        let cancelled = backend.cancel_run("run_2".to_string()).await;
        let region = backend
            .run_region("run_1".to_string(), "plan".to_string())
            .await;
        let times = backend.stage_times("run_1".to_string()).await;
        if first {
            assert_eq!(models, Err(down.clone()));
            assert_eq!(providers, Err(down.clone()));
            assert_eq!(connected, Err(refused.clone()));
            assert_eq!(shared, Err(down.clone()));
            assert_eq!(preferred, Err(refused.clone()));
            assert_eq!(forgot, Err(down.clone()));
            assert_eq!(withdrawn, Err(refused.clone()));
            assert_eq!(signed_out, Err(refused.clone()));
            assert_eq!(states, Err(down.clone()));
            assert_eq!(installed, Err(refused.clone()));
            assert_eq!(validated, Err(down.clone()));
            assert_eq!(servers, Err(down.clone()));
            assert_eq!(outputs, Err(down.clone()));
            assert_eq!(cancelled, Err(down.clone()));
            assert_eq!(region, Err(down.clone()));
            assert_eq!(times, Err(down.clone()));
        } else {
            assert_eq!(models, Ok(vec![mesh_model()]));
            assert_eq!(providers, Ok((vec![acme()], vec!["acme".to_string()])));
            assert_eq!(connected, Ok(signed_in()));
            assert_eq!(shared, Ok(appended()));
            assert_eq!(preferred, Ok(not_set_up()));
            assert_eq!(forgot, Ok(()));
            assert_eq!(withdrawn, Ok(true));
            assert_eq!(signed_out, Ok(()));
            assert_eq!(states, Ok(vec![codex_state()]));
            assert_eq!(installed, Ok(()));
            assert_eq!(validated, Ok(vec!["stages: missing".to_string()]));
            assert_eq!(servers, Ok(vec![github()]));
            assert_eq!(outputs, Ok(vec![panel_output()]));
            assert_eq!(cancelled, Ok(()));
            assert_eq!(region, Ok(Some("the plan".to_string())));
            assert_eq!(times, Ok(vec![plan_time()]));
        }
    }
    assert_eq!(backend.calls().len(), 48);
    // Set, it drops what was queued and repeats.
    backend
        .on_worker_outputs(Err(down.clone()))
        .set_worker_outputs(Ok(Vec::new()));
    for _ in 0..2 {
        assert_eq!(
            backend.worker_outputs("run_1".to_string()).await,
            Ok(vec![])
        );
    }
}

fn appended() -> PreferenceChange {
    PreferenceChange {
        standing: ProviderPreference::Preferred,
        added: vec!["openrouter".to_string()],
    }
}

fn not_set_up() -> PreferenceChange {
    PreferenceChange::unchanged(ProviderPreference::NotSetUp)
}

fn codex_state() -> polywright_core::capability::ProviderState {
    polywright_core::capability::ProviderState {
        provider: "codex".to_string(),
        enabled: true,
        signed_in: true,
        account: None,
        plan: None,
    }
}

#[tokio::test]
async fn capability_answers_survive_a_poisoned_lock() {
    let backend = FakeBackend::new(ready(), vec![]);
    poison(&backend.replies);
    backend.on_models(Ok(vec![mesh_model()]));
    assert_eq!(backend.models().await, Ok(vec![mesh_model()]));
}

#[tokio::test]
async fn scripted_turns_stream_their_events_and_record_the_request() {
    let reasoner = ScriptedReasoner::new(vec![
        ScriptedTurn {
            events: vec![
                TurnEvent::ThinkingDelta("Reading".to_string()),
                TurnEvent::ToolCallStarted {
                    id: "call_1".to_string(),
                    name: "read_file".to_string(),
                },
                TurnEvent::TextDelta("Hello".to_string()),
            ],
            outcome: Ok(outcome("Hello")),
        },
        ScriptedTurn {
            events: vec![],
            outcome: Err(ReasonerError::RateLimited("slow down".to_string())),
        },
    ]);
    let (sink, seen) = turn_sink();

    assert_eq!(
        reasoner.turn(turn_request("hi"), sink.clone()).await,
        Ok(outcome("Hello"))
    );
    assert_eq!(
        seen.take(),
        vec![
            TurnEvent::ThinkingDelta("Reading".to_string()),
            TurnEvent::ToolCallStarted {
                id: "call_1".to_string(),
                name: "read_file".to_string(),
            },
            TurnEvent::TextDelta("Hello".to_string()),
        ]
    );
    assert_eq!(
        reasoner.turn(turn_request("again"), sink).await,
        Err(ReasonerError::RateLimited("slow down".to_string()).into())
    );
    let requests = reasoner.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[1].history, turn_request("again").history);
}

#[tokio::test]
async fn a_reasoner_out_of_turns_fails_with_a_protocol_error() {
    let reasoner = ScriptedReasoner::new(vec![]);
    let (sink, seen) = turn_sink();
    assert_eq!(
        reasoner.turn(turn_request("hi"), sink).await,
        Err(ReasonerError::Protocol(OUT_OF_TURNS.to_string()).into())
    );
    assert!(seen.is_empty());
    assert_eq!(
        reasoner.requests().len(),
        1,
        "the request is still recorded"
    );
}

#[tokio::test]
async fn the_scripted_reasoner_survives_poisoned_locks() {
    let reasoner = ScriptedReasoner::new(vec![ScriptedTurn {
        events: vec![],
        outcome: Ok(outcome("ok")),
    }]);
    poison(&reasoner.turns);
    poison(&reasoner.requests);
    let (sink, _seen) = turn_sink();
    assert_eq!(
        reasoner.turn(turn_request("hi"), sink).await,
        Ok(outcome("ok"))
    );
    let requests = reasoner.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].history, turn_request("hi").history);
    poison(&reasoner.forgotten);
    reasoner.forget_credentials();
    assert_eq!(reasoner.forgotten(), 1);
}

#[test]
fn the_scripted_reasoner_counts_forgotten_credentials() {
    let reasoner = ScriptedReasoner::new(vec![]);
    assert_eq!(reasoner.forgotten(), 0);
    reasoner.forget_credentials();
    reasoner.forget_credentials();
    assert_eq!(reasoner.forgotten(), 2);
}

#[test]
fn fake_credentials_made_with_a_key_hold_it_for_the_default_provider() {
    let key = Secret::new("sk-fake".to_string());
    let credentials = FakeCredentials::new(Some(key.clone()));
    assert_eq!(credentials.provider_key("openrouter"), Ok(key.clone()));
    assert_eq!(credentials.all_keys(), vec![key]);
}

#[test]
fn fake_credentials_keep_a_key_per_provider() {
    use polywright_core::setup::ProviderCredential;
    let credentials = FakeCredentials::new(None);
    assert!(matches!(
        credentials.provider_status("openrouter"),
        ProviderCredential::Missing { .. }
    ));
    assert_eq!(
        credentials.provider_key("openrouter"),
        Err(CredentialError::Missing(
            "no fake key for openrouter".to_string()
        ))
    );
    assert_eq!(credentials.forget("openrouter"), Ok(false));
    assert!(credentials.all_keys().is_empty());
    let key = Secret::new("sk-1".to_string());
    assert_eq!(
        credentials.store_for("openrouter", &key),
        Ok(KeyOrigin::PolyWrightKeychain)
    );
    assert_eq!(
        credentials.provider_status("openrouter"),
        ProviderCredential::Key {
            origin: KeyOrigin::PolyWrightKeychain
        }
    );
    assert!(matches!(
        credentials.provider_status("codex"),
        ProviderCredential::Missing { .. }
    ));
    assert_eq!(credentials.provider_key("openrouter"), Ok(key.clone()));
    assert_eq!(credentials.all_keys(), vec![key]);
    assert_eq!(credentials.forget("openrouter"), Ok(true));
    assert!(credentials.all_keys().is_empty());
}

#[test]
fn the_fake_credentials_survive_poisoned_locks() {
    let credentials = FakeCredentials::new(None);
    poison(&credentials.by_provider);
    assert_eq!(credentials.forget("openrouter"), Ok(false));
    poison(&credentials.announce);
    credentials.announce_slow_reads(Arc::new(|_| {}));
    assert!(credentials.read_slowly("still heard"));
}

#[test]
fn fake_credentials_announce_a_slow_read_once_asked_to() {
    let credentials = FakeCredentials::new(None);
    assert!(!credentials.read_slowly("nobody hears this"));
    let heard = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&heard);
    credentials.announce_slow_reads(Arc::new(move |text| sink.lock().unwrap().push(text)));
    assert!(credentials.read_slowly("approve the prompt"));
    assert_eq!(*heard.lock().unwrap(), ["approve the prompt"]);
}

#[tokio::test]
async fn mime_rows_and_row_writes_play_in_order_and_are_recorded() {
    let backend = FakeBackend::new(ready(), vec![]);
    let toml = MimeRow {
        text: Some(true),
        ..MimeRow::default()
    };
    assert_eq!(backend.mime_rows().await, Ok(MimeRows::new()));
    let key = || "application/x-thing".to_string();
    assert_eq!(
        backend.upsert_mime_row(key(), toml.clone()).await,
        Ok(toml.clone())
    );
    let down = BackendError::Unavailable("lev is not running".to_string());
    let rows = MimeRows::from([(key(), toml.clone())]);
    backend
        .on_mime_rows(Err(down.clone()))
        .on_mime_rows(Ok(rows.clone()))
        .on_upsert_mime_row(Err(down.clone()));
    assert_eq!(backend.mime_rows().await, Err(down.clone()));
    assert_eq!(backend.mime_rows().await, Ok(rows.clone()));
    assert_eq!(backend.mime_rows().await, Ok(rows));
    assert_eq!(
        backend.upsert_mime_row(key(), MimeRow::default()).await,
        Err(down)
    );
    let calls = backend.calls();
    assert_eq!(calls[0], FakeBackendCall::MimeRows);
    assert_eq!(
        calls[1],
        FakeBackendCall::UpsertMimeRow {
            mime_type: key(),
            row: toml,
        }
    );
    assert_eq!(calls.len(), 6);
}

#[tokio::test]
async fn reading_providers_fails_when_either_read_fails() {
    let down = BackendError::Unavailable("down".to_string());
    let backend = FakeBackend::new(ready(), vec![]);
    assert_eq!(
        backend.read_providers().await,
        Ok(((Vec::new(), Vec::new()), Vec::new())),
        "the default reads both in turn"
    );
    backend.on_providers(Err(down.clone()));
    assert_eq!(backend.read_providers().await, Err(down.clone()));
    let backend = FakeBackend::new(ready(), vec![]);
    backend.on_provider_states(Err(down.clone()));
    assert_eq!(backend.read_providers().await, Err(down));
}

#[tokio::test]
async fn a_fake_keeps_blueprints_as_leviath_does() {
    let backend = FakeBackend::new(ready(), vec![]);
    assert!(!backend.keeps_blueprints());
    assert!(backend.keep_blueprints().keeps_blueprints());
    let coder = || vec!["polywright-coder".to_string()];
    assert_eq!(backend.blueprints(coder()).await, Ok(Vec::new()));
    let manifest = "# header\n[blueprint]\nname = \"polywright-coder\"\nversion = \"1.0.0\"\n";
    let installed = backend
        .install_blueprint("polywright-coder".into(), manifest.into())
        .await
        .expect("installed");
    assert_eq!(installed.version, "1.0.0");
    assert_eq!(
        installed.digest,
        polywright_core::blueprints::digest(manifest)
    );
    // A name already installed is never replaced by an install.
    let again = backend
        .install_blueprint("polywright-coder".into(), "other".into())
        .await;
    assert!(matches!(again, Err(BackendError::Rejected(_))), "{again:?}");
    // An update is pinned to the revision it replaces.
    let stale = backend
        .update_blueprint("polywright-coder".into(), "old".into(), "new".into())
        .await;
    assert!(matches!(stale, Err(BackendError::Rejected(_))), "{stale:?}");
    let missing = backend
        .update_blueprint("polywright-nobody".into(), "d".into(), "new".into())
        .await;
    assert!(
        matches!(missing, Err(BackendError::NotFound(_))),
        "{missing:?}"
    );
    let updated = backend
        .update_blueprint(
            "polywright-coder".into(),
            installed.digest.clone(),
            "new".into(),
        )
        .await
        .expect("updated");
    assert_eq!(updated.version, "");
    assert_eq!(backend.installed_blueprints(), vec![updated.clone()]);
    let seeded = backend.seed_blueprint("polywright-coder", "edited");
    backend.seed_blueprint("polywright-other", "theirs");
    assert_eq!(backend.blueprints(coder()).await, Ok(vec![seeded]));
    // Queued answers come first.
    let down = BackendError::Unavailable("down".into());
    backend.on_blueprints(Err(down.clone()));
    backend.on_install_blueprint(Err(down.clone()));
    backend.on_update_blueprint(Err(down.clone()));
    assert_eq!(backend.blueprints(coder()).await, Err(down.clone()));
    let install = backend.install_blueprint("x".into(), "m".into()).await;
    assert_eq!(install, Err(down.clone()));
    let update = backend
        .update_blueprint("x".into(), "d".into(), "m".into())
        .await;
    assert_eq!(update, Err(down));
    assert_eq!(
        backend.calls()[..2],
        [
            FakeBackendCall::Blueprints(coder()),
            FakeBackendCall::InstallBlueprint {
                name: "polywright-coder".into(),
                manifest: manifest.into(),
            },
        ]
    );
    assert!(backend.calls().contains(&FakeBackendCall::UpdateBlueprint {
        name: "x".into(),
        digest: "d".into(),
        manifest: "m".into(),
    }));
    poison(&backend.store);
    assert!(backend.keeps_blueprints());
}

#[tokio::test]
async fn a_fake_lists_its_blueprints_as_agents_and_removes_one_at_the_revision_seen() {
    let backend = FakeBackend::new(ready(), vec![]);
    let lint = backend.seed_blueprint(
        "lint",
        "[blueprint]\ndescription = \"Lints.\"\n[graph]\ntitle = \"Linter\"\n",
    );
    backend.seed_blueprint("odd", "not toml [");
    let agents = backend.installed_agents().await.expect("listed");
    assert_eq!(agents.len(), 2);
    assert_eq!(agents[0].name, "lint");
    assert_eq!(agents[0].description, "Lints.");
    assert_eq!(agents[0].graph, serde_json::json!({ "title": "Linter" }));
    assert_eq!(agents[1].graph, serde_json::json!({ "title": "odd" }));
    let stale = backend.remove_blueprint("lint".into(), "old".into()).await;
    assert!(matches!(stale, Err(BackendError::Rejected(_))), "{stale:?}");
    let gone = backend.remove_blueprint("nobody".into(), "d".into()).await;
    assert!(matches!(gone, Err(BackendError::NotFound(_))), "{gone:?}");
    let removed = backend
        .remove_blueprint("lint".into(), lint.digest.clone())
        .await;
    assert_eq!(removed, Ok(()));
    assert_eq!(backend.installed_blueprints().len(), 1);
    let down = BackendError::Unavailable("down".into());
    backend.on_installed_agents(Err(down.clone()));
    backend.on_remove_blueprint(Err(down.clone()));
    assert_eq!(backend.installed_agents().await, Err(down.clone()));
    let refused = backend.remove_blueprint("odd".into(), "d".into()).await;
    assert_eq!(refused, Err(down));
    assert!(backend.calls().contains(&FakeBackendCall::InstalledAgents));
    assert!(backend.calls().contains(&FakeBackendCall::RemoveBlueprint {
        name: "lint".into(),
        digest: lint.digest,
    }));
}

#[tokio::test]
async fn the_models_that_answered_a_stage_are_none_until_queued_then_play_in_order() {
    let backend = FakeBackend::new(ready(), vec![]);
    let ask = || backend.answered_models("run_1".to_string(), "compose".to_string());
    assert_eq!(ask().await, Ok(Some(Vec::new())));
    let down = BackendError::Unavailable("lev is not running".to_string());
    let one = vec!["acme/long-form".to_string()];
    backend
        .on_answered_models(Err(down.clone()))
        .on_answered_models(Ok(Some(one.clone())));
    assert_eq!(ask().await, Err(down));
    assert_eq!(ask().await, Ok(Some(one.clone())));
    assert_eq!(ask().await, Ok(Some(one)));
    let asked = FakeBackendCall::AnsweredModels {
        run_id: "run_1".to_string(),
        stage: "compose".to_string(),
    };
    assert_eq!(backend.calls(), vec![asked; 4]);
}

#[tokio::test]
async fn the_model_a_stage_failed_on_is_none_until_queued_then_plays_in_order() {
    let backend = FakeBackend::new(ready(), vec![]);
    let ask = || backend.failed_on("run_1".to_string(), "compose".to_string());
    assert_eq!(ask().await, Ok(None));
    let down = BackendError::Unavailable("lev is not running".to_string());
    backend
        .on_failed_on(Err(down.clone()))
        .on_failed_on(Ok(Some("short-clip".to_string())));
    assert_eq!(ask().await, Err(down));
    assert_eq!(ask().await, Ok(Some("short-clip".to_string())));
    let asked = FakeBackendCall::FailedOn {
        run_id: "run_1".to_string(),
        stage: "compose".to_string(),
    };
    assert_eq!(backend.calls(), vec![asked; 3]);
}

#[tokio::test]
async fn a_run_s_outputs_and_the_outputs_below_it_are_scripted() {
    let backend = FakeBackend::new(ready(), Vec::new());
    // Nothing queued: a finished run that handed back nothing, with none
    // below it.
    let nothing = RunOutputs {
        run_id: "run_1".to_string(),
        standing: RunStanding::Done,
        answer: None,
        artifacts: Vec::new(),
        segment: 1,
        segment_artifacts: Vec::new(),
    };
    assert_eq!(
        backend.run_outputs("run_1".to_string()).await,
        Ok(nothing.clone())
    );
    assert_eq!(backend.child_outputs("run_1".to_string()).await, Ok(vec![]));
    let image = crate::RunArtifact {
        name: "image".to_string(),
        mime_type: "image/png".to_string(),
        path: "out/image.png".to_string(),
        sha256: None,
        size: Some(9),
    };
    let drawn = RunOutputs {
        artifacts: vec![image],
        segment_artifacts: vec!["image".to_string()],
        ..nothing
    };
    let worker = ChildOutputs {
        parent_id: "run_1".to_string(),
        work_item: Some("walk_1".to_string()),
        blueprint: "polywright-make-sprite".to_string(),
        outputs: RunOutputs {
            run_id: "run_a".to_string(),
            ..drawn.clone()
        },
    };
    let down = BackendError::Transport("reset".to_string());
    backend
        .on_run_outputs(Ok(drawn.clone()))
        .on_child_outputs(Err(down.clone()))
        .on_child_outputs(Ok(vec![worker.clone()]));
    assert_eq!(backend.run_outputs("run_1".to_string()).await, Ok(drawn));
    assert_eq!(backend.child_outputs("run_1".to_string()).await, Err(down));
    assert_eq!(
        backend.child_outputs("run_1".to_string()).await,
        Ok(vec![worker])
    );
    assert_eq!(
        backend.calls(),
        vec![
            FakeBackendCall::RunOutputs("run_1".to_string()),
            FakeBackendCall::ChildOutputs("run_1".to_string()),
            FakeBackendCall::RunOutputs("run_1".to_string()),
            FakeBackendCall::ChildOutputs("run_1".to_string()),
            FakeBackendCall::ChildOutputs("run_1".to_string()),
        ]
    );
}
