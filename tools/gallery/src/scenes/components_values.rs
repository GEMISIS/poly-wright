//! The components that show a value that is no text and no file, one
//! scene per state a person meets them in.
//!
//! | Scene | Shows |
//! |---|---|
//! | `component-values` | `date`, `color` and `url` in a form to edit, over a table with a column of each |
//! | `component-values-empty` | the same form with nothing in it: each box says how its value is written |
//! | `component-values-wrong` | stored values that are none of them: each kept as it is, with what is wrong |
//! | `component-values-read` | the form where it cannot be edited: a date in words, a swatch, a link |

use serde_json::json;

use super::Scene;
use super::kit;

/// A release: when it goes out, the color it is marked in, where its
/// notes are.
const RELEASE: &str = r#"
id: release
name: Release
fields:
  type: object
  x-order: [title, day, at, accent, page]
  properties:
    title: { type: string }
    day: { type: string, format: date, title: Ships on }
    at: { type: string, format: date-time, title: Announced at }
    accent: { type: string, format: color }
    page: { type: string, format: uri, title: Notes page }
"#;

/// The releases every scene draws.
fn model() -> crate::model::Model {
    let model = crate::model::Model::new(&[RELEASE]);
    model.create(
        "release",
        "spring",
        json!({
            "title": "Spring",
            "day": "2026-03-20",
            "at": "2026-03-20T09:30",
            "accent": "#2f9e6e",
            "page": "https://example.org/releases/spring"
        }),
    );
    model.create(
        "release",
        "autumn",
        json!({
            "title": "Autumn",
            "day": "2026-09-22",
            "at": "2026-09-22T16:00Z",
            "accent": "#c2571a",
            "page": "https://example.org/releases/autumn"
        }),
    );
    model.create("release", "blank", json!({"title": "Untitled release"}));
    model.create(
        "release",
        "wrong",
        json!({
            "title": "Imported",
            "day": "next week",
            "at": "2026-03-20",
            "accent": "teal",
            "page": "example.org/releases"
        }),
    );
    model
}

/// A panel `id` of the release `item`: its form over the table of every
/// release, the form edited in place when `edits`.
fn panel(id: &str, title: &str, item: &str, edits: bool) -> String {
    let controllers = match edits {
        true => "    controllers: [ctl.field_edit]\n",
        false => "",
    };
    format!(
        "panel_id: {id}\ntitle: \"{title}\"\nlayout: {{ split: {{ direction: vertical, ratio: 0.6, \
         a: form, b: list }} }}\ncomponents:\n  - slot: form\n    component: view.field_grid\n    \
         bind: {{ item: release/{item} }}\n{controllers}  - slot: list\n    component: \
         view.table\n    bind: {{ items: [release] }}\n    props: {{ columns: [title, day, at, \
         accent, page] }}\n"
    )
}

/// One scene of the release `item`.
fn scene(name: &'static str, title: &'static str, item: &'static str, edits: bool) -> Scene {
    Scene::script(name, move |stage| {
        let yaml = panel(name, title, item, edits);
        kit::open(stage, model(), &[&yaml]);
    })
}

/// The value components' scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        scene("component-values", "Spring release", "spring", true),
        scene("component-values-empty", "New release", "blank", true),
        scene("component-values-wrong", "Imported release", "wrong", true),
        scene("component-values-read", "Autumn release", "autumn", false),
    ]
}
