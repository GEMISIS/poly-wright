//! `text.code`: source colored by its language, where it is read and where
//! it is written. Every scene is drawn in light and in dark, so the colors
//! are seen to be the theme's.
//!
//! | Scene | Shows |
//! |---|---|
//! | `component-text-code` | a Rust piece read beside a GDScript piece in the box it is written in |
//! | `component-text-code-plain` | code that names no language beside an empty piece: one color, and the hint to write by |

use serde_json::json;

use super::Scene;
use super::kit;

/// A script: its source in two languages, and one that names none.
const SCRIPT: &str = r#"
id: script
name: Script
fields:
  type: object
  properties:
    title: { type: string }
    rust: { type: string, format: textarea }
    gdscript: { type: string, format: textarea }
    plain: { type: string, format: textarea }
    empty: { type: string, format: textarea }
  x-pieces:
    empty: { hint: "Paste the shader here" }
"#;

const RUST: &str = "// Counts the words of a line.\npub fn words(line: &str) -> usize {\n    let mut count = 0;\n    for word in line.split_whitespace() {\n        if !word.is_empty() {\n            count += 1;\n        }\n    }\n    count // \"a b\" is 2\n}\n";

const GDSCRIPT: &str = "# Moves the player and stops at the wall.\nextends CharacterBody2D\n\nconst SPEED = 120.0\nvar facing := \"right\"\n\nfunc _physics_process(delta):\n\tvar axis = Input.get_axis(\"left\", \"right\")\n\tif axis != 0:\n\t\tfacing = \"right\" if axis > 0 else \"left\"\n\tvelocity.x = axis * SPEED\n\tmove_and_slide()\n";

/// The script the scenes draw.
fn model() -> crate::model::Model {
    let model = crate::model::Model::new(&[SCRIPT]);
    model.create(
        "script",
        "player",
        json!({
            "title": "Player",
            "rust": RUST,
            "gdscript": GDSCRIPT,
            "plain": "[display]\nwindow/size/viewport_width=320\nwindow/stretch/mode=\"viewport\"\n"
        }),
    );
    model
}

/// A panel `id` of two code pieces side by side: `left` read, `right`
/// written in place, each in its language (none when empty).
fn panel(id: &str, title: &str, left: (&str, &str), right: (&str, &str)) -> String {
    let language = |language: &str| match language.is_empty() {
        true => String::new(),
        false => format!(", language: {language}"),
    };
    format!(
        "panel_id: {id}\ntitle: \"{title}\"\nlayout: {{ split: {{ direction: horizontal, a: read, \
         b: write }} }}\ncomponents:\n  - slot: read\n    component: view.text_doc\n    bind: {{ \
         item: script/player }}\n    props: {{ field: {}{} }}\n  - slot: write\n    component: \
         view.text_doc\n    bind: {{ item: script/player }}\n    props: {{ field: {}{} }}\n    \
         controllers: [{{ pack: ctl.text_edit, field: {} }}]\n",
        left.0,
        language(left.1),
        right.0,
        language(right.1),
        right.0,
    )
}

/// The code component's scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::script("component-text-code", |stage| {
            let yaml = panel(
                "code",
                "Player code",
                ("rust", "rust"),
                ("gdscript", "gdscript"),
            );
            kit::open(stage, model(), &[&yaml]);
        }),
        Scene::script("component-text-code-plain", |stage| {
            let yaml = panel(
                "code-plain",
                "Settings",
                ("plain", "text"),
                ("empty", "text"),
            );
            kit::open(stage, model(), &[&yaml]);
        }),
    ]
}
