//! Believable data for scenes: a product called Northstar, its conversation,
//! tasks, decisions and panels.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use polywright_core::capability::ProviderAuth;
use polywright_core::conversation::{Message, MessageContent, Question, QuestionOption, Role};
use polywright_core::decision::{
    AutonomyLevel, DecidedBy, DecisionCategory, DecisionRecord, DecisionStatus, Door, Impact,
};
use polywright_core::landing::{self, LandRecord};
use polywright_core::setup::{
    BackendStatus, KeyOrigin, ProviderCredential, ProviderPreference, ProviderReport, SetupReport,
    SpecialistStanding,
};
use polywright_core::task::{
    ChangedFile, FileChange, OpenConflict, TaskDisposition, TaskLanding, TaskRecord, TaskResult,
};
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use polywright_core::{ConversationId, DecisionId, MessageId, QuestionId, TaskId, TaskStatus};

/// `minutes_ago` minutes before now: the app measures elapsed times against
/// the wall clock.
pub fn ago(minutes_ago: u64) -> SystemTime {
    SystemTime::now() - Duration::from_secs(minutes_ago * 60)
}

/// The conversation every scene uses.
pub fn conv() -> ConversationId {
    ConversationId("conv_northstar".to_string())
}

/// A message from `role`. Built through serde so fields added later with
/// defaults never break the gallery.
pub fn message(role: Role, content: MessageContent, minutes_ago: u64) -> Message {
    let at: polywright_core::clock::Timestamp = ago(minutes_ago).into();
    serde_json::from_value(serde_json::json!({
        "id": MessageId::generate(),
        "role": role,
        "at": at,
        "content": content,
    }))
    .expect("a message")
}

/// A text message.
pub fn text(role: Role, text: &str, minutes_ago: u64) -> Message {
    message(
        role,
        MessageContent::Text {
            text: text.to_string(),
        },
        minutes_ago,
    )
}

/// The stack question the Project Agent asks.
pub fn stack_question() -> Question {
    Question {
        id: QuestionId("q_sync".to_string()),
        prompt: "How should Northstar sync plans between teammates? You said plans must work \
                 offline, so local-first fits best."
            .to_string(),
        options: vec![
            QuestionOption {
                label: "Local-first with CRDTs".to_string(),
                description: "Works offline; merges edits automatically".to_string(),
            },
            QuestionOption {
                label: "Central server".to_string(),
                description: "Simpler, but needs a connection".to_string(),
            },
            QuestionOption {
                label: "Choose for me".to_string(),
                description: String::new(),
            },
        ],
        recommended: Some(0),
        allow_free_text: true,
        long_answer: false,
        door: Door::OneWay,
        category: DecisionCategory::Architecture,
        impact: Impact::High,
    }
}

/// A task record by `specialist`.
pub fn task(
    id: &str,
    title: &str,
    specialist: &str,
    status: TaskStatus,
    minutes_ago: u64,
) -> TaskRecord {
    TaskRecord {
        ambiguous: false,
        id: TaskId(id.to_string()),
        conversation: Some(conv()),
        specialist: specialist.to_string(),
        title: title.to_string(),
        instructions: "Add a keyboard-first quick-add bar to the roadmap.".to_string(),
        constraints: Vec::new(),
        workdir: PathBuf::from(format!(
            "/Users/sam/Library/Application Support/dev.polywright.app/landing/northstar/work/{id}"
        )),
        branch: None,
        base: None,
        created_at: ago(minutes_ago).into(),
        status,
        run_id: None,
        result: None,
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        runs_as: None,
        inputs: Default::default(),
        refused: Default::default(),
        never_launched: false,
    }
}

/// A finished task whose changes landed in `files`.
pub fn landed_task(id: &str, title: &str, minutes_ago: u64, files: &[&str]) -> TaskRecord {
    TaskRecord {
        landing: Some(TaskLanding {
            files: files.iter().map(ToString::to_string).collect(),
            ..TaskLanding::default()
        }),
        ..finished_task(id, title, minutes_ago)
    }
}

/// A finished task with `conflicts` still to settle, the rest landed.
pub fn conflicted_task(
    id: &str,
    title: &str,
    minutes_ago: u64,
    disposition: TaskDisposition,
    conflicts: Vec<OpenConflict>,
) -> TaskRecord {
    TaskRecord {
        disposition,
        landing: Some(TaskLanding {
            files: vec!["src/roadmap/QuickAdd.tsx".to_string()],
            conflicts,
            ..TaskLanding::default()
        }),
        ..finished_task(id, title, minutes_ago)
    }
}

/// A file a task and the user both changed: waiting for the user with the
/// resolver's reason `why`, or with the resolver while `why` is `None`.
pub fn open_conflict(path: &str, why: Option<&str>) -> OpenConflict {
    OpenConflict {
        path: path.to_string(),
        binary: false,
        unresolved: why.map(str::to_string),
        compare: format!(
            "diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n\
             @@ -12,9 +12,10 @@ export function App() {{\n\
             \x20  return (\n\
             \x20    <div className=\"app\">\n\
             -      <Header compact />\n\
             -      <Roadmap quarters={{4}} />\n\
             +      <Header sticky showSearch />\n\
             +      <Roadmap quarters={{4}} quickAdd />\n\
             +      <QuickAddHint />\n\
             \x20      <Footer />\n\
             \x20    </div>\n\
             \x20  );\n"
        ),
        theirs: Some("export function App() {}\n".to_string()),
        ours: Some("0123".to_string()),
    }
}

/// What the history says task `id` landed `minutes_ago`: each of `files`,
/// changed as its letter says (`A`, `M` or `D`, then a space).
pub fn land_record(id: &str, minutes_ago: u64, files: &[&str]) -> LandRecord {
    LandRecord {
        task: TaskId(id.to_string()),
        at: ago(minutes_ago).into(),
        files: files
            .iter()
            .map(|file| match file.split_once(' ') {
                Some(("A", path)) => landing::FileChange::Added(path.to_string()),
                Some(("D", path)) => landing::FileChange::Deleted(path.to_string()),
                Some((_, path)) => landing::FileChange::Modified(path.to_string()),
                None => landing::FileChange::Modified(file.to_string()),
            })
            .collect(),
        undone: false,
    }
}

/// A finished task whose two files landed in the project.
pub fn finished_task(id: &str, title: &str, minutes_ago: u64) -> TaskRecord {
    TaskRecord {
        disposition: TaskDisposition::Landed,
        landing: Some(TaskLanding {
            files: vec![
                "src/roadmap/QuickAdd.tsx".to_string(),
                "src/roadmap/Roadmap.tsx".to_string(),
            ],
            ..TaskLanding::default()
        }),
        result: Some(TaskResult {
            areas: Vec::new(),
            summary: "Added a quick-add bar above the roadmap. Press N to focus it; Enter adds a \
                      goal to the current quarter."
                .to_string(),
            changed_files: vec![
                ChangedFile {
                    path: "src/roadmap/QuickAdd.tsx".to_string(),
                    change: FileChange::Added,
                },
                ChangedFile {
                    path: "src/roadmap/Roadmap.tsx".to_string(),
                    change: FileChange::Modified,
                },
            ],
            artifacts: Vec::new(),
            outputs: Vec::new(),
            cost_micros: None,
            priced_micros: 0,
            notes: Vec::new(),
            report: None,
        }),
        ..task(id, title, "coder", TaskStatus::Succeeded, minutes_ago)
    }
}

/// The unified diff of the finished task.
pub const DIFF: &str = "diff --git a/src/roadmap/QuickAdd.tsx b/src/roadmap/QuickAdd.tsx
new file mode 100644
--- /dev/null
+++ b/src/roadmap/QuickAdd.tsx
@@ -0,0 +1,14 @@
+import { useState } from \"react\";
+import { useRoadmap } from \"./store\";
+
+export function QuickAdd() {
+  const [title, setTitle] = useState(\"\");
+  const add = useRoadmap((s) => s.addGoal);
+  return (
+    <input
+      placeholder=\"Add a goal…\"
+      value={title}
+      onChange={(e) => setTitle(e.target.value)}
+    />
+  );
+}
diff --git a/src/roadmap/Roadmap.tsx b/src/roadmap/Roadmap.tsx
--- a/src/roadmap/Roadmap.tsx
+++ b/src/roadmap/Roadmap.tsx
@@ -1,9 +1,11 @@
 import { Quarter } from \"./Quarter\";
+import { QuickAdd } from \"./QuickAdd\";

 export function Roadmap() {
   const quarters = useQuarters();
   return (
     <main>
-      <h1>Roadmap</h1>
+      <h1>Northstar roadmap</h1>
+      <QuickAdd />
       {quarters.map((q) => <Quarter key={q.id} quarter={q} />)}
     </main>
   );
";

/// A decision.
pub fn decision(
    id: &str,
    summary: &str,
    choice: &str,
    door: Door,
    by: DecidedBy,
    category: DecisionCategory,
    minutes_ago: u64,
) -> DecisionRecord {
    DecisionRecord {
        id: DecisionId(id.to_string()),
        at: ago(minutes_ago).into(),
        conversation: Some(conv()),
        task: None,
        summary: summary.to_string(),
        choice: choice.to_string(),
        rationale: "Teams plan on flights and trains; edits must merge without a server."
            .to_string(),
        door,
        category,
        impact: Impact::High,
        decided_by: by,
        status: DecisionStatus::Accepted,
        revert: Some("Ask the Project Agent to switch the sync model.".to_string()),
    }
}

/// The ledger the Decisions scene shows.
pub fn decisions() -> Vec<DecisionRecord> {
    vec![
        decision(
            "d1",
            "Sync plans local-first with CRDTs",
            "Local-first with CRDTs",
            Door::OneWay,
            DecidedBy::User,
            DecisionCategory::Architecture,
            30,
        ),
        decision(
            "d2",
            "Use Tauri with TypeScript for the desktop client",
            "Tauri + TypeScript",
            Door::OneWay,
            DecidedBy::User,
            DecisionCategory::Dependencies,
            90,
        ),
        decision(
            "d3",
            "Name quarters Q1–Q4 instead of by month",
            "Q1–Q4",
            Door::TwoWay,
            DecidedBy::Agent,
            DecisionCategory::Design,
            180,
        ),
    ]
}

/// Nothing set up for a provider.
pub fn not_connected() -> ProviderCredential {
    ProviderCredential::Missing {
        detail: "Add a key in Settings.".to_string(),
    }
}

/// An OpenRouter key in Leviath's own settings.
pub fn openrouter_key() -> ProviderCredential {
    ProviderCredential::Key {
        origin: KeyOrigin::LeviathKeychain,
    }
}

/// A ChatGPT sign-in, with its account and plan.
pub fn chatgpt_signed_in() -> ProviderCredential {
    ProviderCredential::Grant {
        account: Some("maya@northstar.app".to_string()),
        plan: Some("Plus".to_string()),
    }
}

/// The two shown providers' rows: OpenRouter in `openrouter` (the
/// default), ChatGPT in `chatgpt`.
pub fn provider_rows(
    openrouter: ProviderCredential,
    chatgpt: ProviderCredential,
) -> Vec<ProviderReport> {
    vec![
        ProviderReport {
            id: "openrouter".to_string(),
            name: "OpenRouter".to_string(),
            auth: ProviderAuth::ApiKey,
            state: openrouter,
            is_default: true,
            is_ready_for_specialists: true,
        },
        ProviderReport {
            id: "codex".to_string(),
            name: "ChatGPT (OpenAI)".to_string(),
            auth: ProviderAuth::SignIn,
            state: chatgpt,
            is_default: false,
            is_ready_for_specialists: false,
        },
    ]
}

/// A setup report with everything ready: an OpenRouter key.
pub fn ready_report() -> SetupReport {
    SetupReport {
        backend: BackendStatus::Ready {
            version: "lev 0.6.4".to_string(),
        },
        model_override: None,
        project_state: true,
        git_repo: true,
        show_version_control: true,
        git_note: None,
        autonomy: AutonomyLevel::Balanced,
        autonomy_from_project: false,
        default_autonomy: AutonomyLevel::Balanced,
        run_without_asking: false,
        panel_storage: Default::default(),
        commit_landed: false,
        connected: true,
        providers: provider_rows(openrouter_key(), not_connected()),
        default_provider: "openrouter".to_string(),
        specialists: Vec::new(),
    }
}

/// A provider set up in Leviath that its preference, Anthropic then
/// OpenAI, leaves out.
pub fn left_out(provider: &str, name: &str) -> SpecialistStanding {
    SpecialistStanding {
        provider: provider.to_string(),
        name: name.to_string(),
        standing: ProviderPreference::LeftOut {
            preference: vec!["anthropic".to_string(), "openai".to_string()],
        },
    }
}

/// A ready project whose Leviath leaves OpenRouter out of its preference.
pub fn left_out_report() -> SetupReport {
    SetupReport {
        specialists: vec![left_out("openrouter", "OpenRouter")],
        ..ready_report()
    }
}

/// A project with an OpenRouter key from the environment, a ChatGPT
/// sign-in, and ChatGPT the default.
pub fn both_connected_report() -> SetupReport {
    let key = ProviderCredential::Key {
        origin: KeyOrigin::Environment("OPENROUTER_API_KEY".to_string()),
    };
    let mut providers = provider_rows(key, chatgpt_signed_in());
    providers[0].is_default = false;
    providers[1].is_default = true;
    SetupReport {
        providers,
        default_provider: "codex".to_string(),
        ..ready_report()
    }
}

/// Northstar's own configuration.
pub fn config() -> polywright_core::manifest::ProjectManifest {
    polywright_core::manifest::ProjectManifest {
        description: "A local-first planning app for small product teams.".to_string(),
        kind: Some("desktop app".to_string()),
        tools: vec!["Tauri".to_string(), "TypeScript".to_string()],
        ..polywright_core::manifest::ProjectManifest::named("Northstar")
    }
}

/// A setup report for a folder PolyWright has not set up yet.
pub fn fresh_report() -> SetupReport {
    SetupReport {
        project_state: false,
        ..ready_report()
    }
}

/// A setup report with no key and no task runner.
pub fn missing_report() -> SetupReport {
    SetupReport {
        connected: false,
        providers: provider_rows(not_connected(), not_connected()),
        backend: BackendStatus::NotInstalled {
            hint: "Install the task runner with `cargo install leviath`.".to_string(),
        },
        project_state: true,
        ..ready_report()
    }
}

/// The roadmap panel: the goals as a table, the picked one's fields
/// beside it.
pub const ROADMAP: &str = r#"
panel_id: roadmap
title: "Roadmap"
layout: { template: browser, list: goals, detail: [details] }
selections:
  goal: { kind: issue, cardinality: one, default: first }
components:
  - slot: goals
    component: view.table
    bind: { items: [issue] }
    props: { columns: [title, status, owner] }
    controllers: [{ pack: ctl.select, into: goal }]
  - slot: details
    component: view.field_grid
    bind: { item: $goal }
    controllers: [ctl.field_edit]
"#;

/// A generated panel.
pub fn view(id: &str, title: &str, description: &str, document: &str, accepted: bool) -> ViewSpec {
    ViewSpec {
        id: id.to_string(),
        title: title.to_string(),
        description: description.to_string(),
        doc: panel_spec::from_yaml(document).expect("a panel spec"),
        accepted,
        storage: Default::default(),
        error: None,
    }
}

/// Northstar's panels.
pub fn workspace() -> WorkspaceManifest {
    WorkspaceManifest {
        views: vec![
            view(
                "roadmap",
                "Roadmap",
                "Quarterly goals and what ships next.",
                ROADMAP,
                true,
            ),
            view(
                "architecture",
                "Architecture",
                "How the desktop client, local store and sync fit together.",
                ROADMAP,
                true,
            ),
            view(
                "release",
                "Release checklist",
                "What must be true before each release.",
                ROADMAP,
                false,
            ),
        ],
    }
}

/// Northstar's panels after a busy quarter: twelve of them.
pub fn many_panels() -> WorkspaceManifest {
    let mut workspace = workspace();
    let more = [
        ("onboarding", "Onboarding flow"),
        ("pricing", "Pricing tiers"),
        ("research", "User research"),
        ("support", "Support queue"),
        ("brand", "Brand assets"),
        ("metrics", "Weekly metrics"),
        ("hiring", "Hiring plan"),
        ("sync", "Sync conflicts"),
        ("ideas", "Ideas backlog"),
    ];
    for (id, title) in more {
        let about = format!("{title} for the Northstar team.");
        workspace.views.push(view(id, title, &about, ROADMAP, true));
    }
    workspace
}

/// What a user who finished first-run setup has: a key, the task runner,
/// Balanced autonomy.
pub fn ready_user() -> polywright_core::launcher::UserSetup {
    let report = ready_report();
    polywright_core::launcher::UserSetup {
        task_runner: report.backend,
        autonomy: AutonomyLevel::Balanced,
        run_without_asking: false,
        onboarding: Some(polywright_core::settings::ONBOARDING_VERSION),
        connected: report.connected,
        providers: report.providers,
        default_provider: report.default_provider,
        specialists: report.specialists,
    }
}

/// What a brand-new user has: no key found, the task runner not checked
/// yet, and first-run setup to do.
pub fn new_user() -> polywright_core::launcher::UserSetup {
    polywright_core::launcher::UserSetup {
        connected: false,
        providers: provider_rows(not_connected(), not_connected()),
        task_runner: BackendStatus::Unknown,
        onboarding: None,
        ..ready_user()
    }
}

/// The task runner as a machine without it reports it.
pub fn runner_missing() -> BackendStatus {
    BackendStatus::NotInstalled {
        hint: "Install Leviath with `cargo install leviath-cli` (see https://leviath.dev), then \
               check again."
            .to_string(),
    }
}

/// The command the scaffolder asked to run when the permission bug was
/// found: long enough to overflow any single line.
pub const SCAFFOLD_COMMAND: &str = "npm pkg set devDependencies.vite=^5.4.10 \
    devDependencies.@vitejs/plugin-react=^4.3.3 devDependencies.vitest=^2.1.4 && npm install \
    --no-audit --no-fund && npm test -- --run && npm run build && npx playwright install \
    --with-deps chromium";

/// A setup command of many lines, well past 1,000 characters.
pub const LONG_COMMAND: &str = r#"set -e
cd "$PROJECT_DIR" && mkdir -p .cache/setup logs
npm pkg set devDependencies.vite=^5.4.10 devDependencies.vitest=^2.1.4 devDependencies.@vitejs/plugin-react=^4.3.3
npm install --no-audit --no-fund 2>&1 | tee logs/install.log | tail -n 20
npm test -- --run 2>&1 | tee logs/test.log | grep -E 'passed|failed'
npm run build 2>&1 | tee logs/build.log | tail -n 5
npx playwright install --with-deps chromium && npx playwright --version | tee logs/playwright.log
for dir in src/roadmap src/store src/sync src/ui; do ls -la "$dir" | wc -l | xargs echo "$dir files:"; done
node scripts/check-config.mjs --strict --report .cache/setup/config.json || echo 'config check failed'
git status --short | head -n 40 | tee .cache/setup/status.txt
find . -name '*.log' -not -path './node_modules/*' -newer package.json -print0 | xargs -0 wc -c | sort -n | tail -n 10
curl -fsSL https://registry.npmjs.org/-/ping > .cache/setup/ping.txt; cat .cache/setup/ping.txt
echo "setup finished at $(date -u +%FT%TZ)" >> logs/setup.log"#;

/// What the project service sends for the task runner's request to use
/// `tool` with `arguments`: the runner's own question (its copy cut
/// short), the tool line, and what Allow does.
pub fn tool_prompt(tool: &str, arguments: &str) -> String {
    let short: String = arguments.chars().take(72).collect();
    let line = format!("{tool}: {arguments}");
    format!("Allow tool call: `{tool}` - `{short}…`?\n{line}\nApprove runs \"{line}\" once")
}

/// Every answer Leviath lists for a tool approval, in its order.
pub fn approval_options() -> Vec<polywright_core::AnswerChoice> {
    [
        ("allow", "Allow once"),
        ("allow-stage", "Allow for the rest of this stage"),
        ("allow-run", "Allow for the rest of the run"),
        ("deny", "Deny"),
        ("deny-feedback", "Deny, and say why"),
    ]
    .iter()
    .map(|(id, label)| polywright_core::AnswerChoice::new(id, label))
    .collect()
}

/// Leviath's answers, in its own words, for a tool approval whose wider
/// scopes keep `covers`, or nothing at all ("nothing reusable").
pub fn leviath_approval_options(covers: Option<&str>) -> Vec<polywright_core::AnswerChoice> {
    let scope = |scope: &str| match covers {
        Some(what) => format!("Allow {what} for this {scope}"),
        None => format!("Allow for this {scope} (nothing reusable - it will ask again)"),
    };
    vec![
        polywright_core::AnswerChoice::new("allow", "Allow once"),
        polywright_core::AnswerChoice::new("allow-stage", &scope("stage")),
        polywright_core::AnswerChoice::new("allow-run", &scope("run")),
        polywright_core::AnswerChoice::new("deny", "Deny"),
        polywright_core::AnswerChoice::new("deny-feedback", "Deny with feedback"),
    ]
}

/// [`tool_prompt`] for the shell.
pub fn shell_prompt(command: &str) -> String {
    tool_prompt("shell", command)
}
