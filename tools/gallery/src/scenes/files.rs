//! The sidebar's file browser: Northstar's files with two folders open and
//! the editor's file selected, and the same files filtered.

use eframe::egui::accesskit::Role;
use polywright_core::Event;
use polywright_core::project_file::FileContent;

use super::common::{self, Startup};
use super::{Launch, Scene};
use crate::fixtures;
use crate::stage::Stage;

/// The file browser's scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("sidebar-files", Launch::Project, files),
        Scene::app("sidebar-files-filtered", Launch::Project, filtered),
    ]
}

/// The plan list, as the coder left it.
const PLAN_LIST: &str = r#"import type { Plan } from "../types";
import { PlanCard } from "./PlanCard";

// Every plan, newest first, each on its own card.
export function PlanList({ plans }: { plans: Plan[] }) {
  if (plans.length === 0) {
    return <p className="muted">No plans yet. Add one below.</p>;
  }
  return (
    <ul className="plans">
      {plans.map((plan) => (
        <li key={plan.id}>
          <PlanCard plan={plan} />
        </li>
      ))}
    </ul>
  );
}
"#;

/// Northstar with its usual panels, the drawer closed, and `src` and
/// `src/components` open.
fn opened(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    stage.click("Close the Project Agent");
    for dir in ["src", "src/components", "src/hooks"] {
        stage.emit(common::listed(dir));
    }
    stage.click("src");
    stage.click("components");
    stage.drain_commands();
}

fn files(stage: &mut Stage) {
    opened(stage);
    stage.click("PlanList.tsx");
    stage.emit(Event::FileOpened {
        path: "src/components/PlanList.tsx".to_owned(),
        content: FileContent::Text(PLAN_LIST.to_owned()),
    });
    stage.settle();
    stage.hover("QuickAdd.tsx");
}

fn filtered(stage: &mut Stage) {
    opened(stage);
    stage.click("hooks");
    stage.click("Filter files");
    stage.type_into(Role::TextInput, "Filter files", "plan");
}
