//! The editor: a TypeScript file opened from a link in the conversation,
//! highlighted; a selection with its right-click menu open; a newer
//! version on disk while there are unsaved edits; and a Markdown file's
//! preview with a Mermaid diagram.

use eframe::egui::accesskit::Role;
use eframe::egui::{self, Id, PointerButton, Pos2, pos2};
use egui_kittest::kittest::Queryable;
use polywright_core::Event;
use polywright_core::conversation::Role as Speaker;
use polywright_core::project_file::FileContent;

use super::common::{self, Startup};
use super::{Launch, Scene};
use crate::fixtures;
use crate::stage::Stage;

/// The editor's scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("editor-file", Launch::Project, file),
        Scene::app("editor-context-menu", Launch::Project, context_menu),
        Scene::app("editor-changed-on-disk", Launch::Project, changed_on_disk),
        Scene::app("editor-markdown-preview", Launch::Project, markdown_preview),
    ]
}

/// The app's shell, as the coder left it.
pub const APP_TSX: &str = r#"import { useEffect, useState } from "react";
import { PlanList } from "./components/PlanList";
import { usePlans } from "./hooks/usePlans";
import type { Plan } from "./types";

// The app's shell: the plan list, and the quick-add bar under it.
export function App() {
  const { plans, addPlan, loading } = usePlans();
  const [draft, setDraft] = useState("");

  useEffect(() => {
    document.title = `Northstar · ${plans.length} plans`;
  }, [plans.length]);

  async function submit(event: React.FormEvent) {
    event.preventDefault();
    if (!draft.trim()) return;
    await addPlan({ title: draft.trim(), done: false } satisfies Partial<Plan>);
    setDraft("");
  }

  return (
    <main className="app">
      <h1>Northstar</h1>
      {loading ? <p className="muted">Loading your plans…</p> : <PlanList plans={plans} />}
      <form onSubmit={submit}>
        <input value={draft} onChange={(e) => setDraft(e.target.value)} placeholder="Add a plan" />
        <button type="submit" disabled={!draft.trim()}>Add</button>
      </form>
    </main>
  );
}
"#;

/// How a plan reaches the other devices, as an agent documented it.
pub const ARCHITECTURE_MD: &str = r#"# Sync

Every plan lives in the **local store** first, so Northstar works offline.
The sync relay only ever sees encrypted changes.

## How a change travels

```mermaid
flowchart LR
  edit([Edit a plan]) --> store[(Local store)]
  store --> online{Online?}
  online -->|yes| relay["Sync relay<br/>encrypted"]
  online -->|no| queue[[Outbox]]
  queue -.->|reconnect| relay
  relay --> devices([Other devices])
```

- Edits are saved before they are sent.
- The outbox retries with backoff, oldest first.
"#;

/// Northstar with the Project Agent's reply linking two files, the drawer
/// open on it.
fn with_links(stage: &mut Stage) {
    let reply = "I added the quick-add bar to [App.tsx](src/App.tsx) and wrote down how a \
                 change syncs in [docs/architecture.md](docs/architecture.md).";
    common::answer(
        stage,
        Startup {
            workspace: fixtures::workspace(),
            messages: vec![
                fixtures::text(Speaker::User, "Add a quick-add bar to the plan list", 6),
                fixtures::text(Speaker::Agent, reply, 2),
            ],
            ..Startup::default()
        },
    );
}

/// Open `path` from the reply's link named `link`, as read with `content`,
/// and close the drawer.
fn open(stage: &mut Stage, link: &str, path: &str, content: &str) {
    stage.click(link);
    stage.emit(Event::FileOpened {
        path: path.to_owned(),
        content: FileContent::Text(content.to_owned()),
    });
    stage.settle();
    stage.click("Close the Project Agent");
    stage.drain_commands();
}

fn file(stage: &mut Stage) {
    with_links(stage);
    open(stage, "App.tsx", "src/App.tsx", APP_TSX);
}

/// Where line `line` (from 1) of the code field starts, `column`
/// characters in.
fn at(stage: &Stage, line: usize, column: usize) -> Pos2 {
    let field = stage
        .harness
        .get_by_role_and_label(Role::MultilineTextInput, "App.tsx contents")
        .rect();
    // The gutter and the field's margins, then one 20-point line each.
    let left = field.left() + 48.0 + 7.8 * column as f32;
    let top = field.top() + 10.0 + 20.0 * (line as f32 - 0.5);
    pos2(left, top)
}

fn context_menu(stage: &mut Stage) {
    file(stage);
    let from = at(stage, 8, 2);
    let to = at(stage, 9, 39);
    let harness = &mut stage.harness;
    harness.hover_at(from);
    harness.drag_at(from);
    harness.run_steps(2);
    harness.hover_at(to);
    harness.run_steps(2);
    harness.event(egui::Event::PointerButton {
        pos: to,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(2);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: to,
            button: PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    stage.settle();
    stage.hover("Chat with agent about this");
}

fn changed_on_disk(stage: &mut Stage) {
    file(stage);
    // At the top of the file: focus the field, go to its start, then type.
    let field = stage
        .harness
        .get_by_role_and_label(Role::MultilineTextInput, "App.tsx contents");
    field.focus();
    stage.settle();
    stage
        .harness
        .key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::ArrowUp);
    stage.settle();
    stage.type_into(
        Role::MultilineTextInput,
        "App.tsx contents",
        "// Draft: an empty-state hint for new users\n",
    );
    let theirs = APP_TSX.replace(
        "  const { plans, addPlan, loading } = usePlans();",
        "  const { user } = useSession();\n  const { plans, addPlan, loading } = usePlans(user);",
    );
    stage.emit(Event::FileChanged {
        path: "src/App.tsx".to_owned(),
        content: FileContent::Text(theirs),
        by: Some("Add auth".to_owned()),
    });
    stage.settle();
    // The field gives the keyboard back, so the banner shows at rest.
    stage.harness.ctx.memory_mut(|memory| {
        memory.surrender_focus(Id::unique(("polywright-editor", "src/App.tsx")));
    });
    stage.settle();
}

fn markdown_preview(stage: &mut Stage) {
    with_links(stage);
    open(
        stage,
        "docs/architecture.md",
        "docs/architecture.md",
        ARCHITECTURE_MD,
    );
    stage.click("Preview");
}
