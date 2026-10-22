//! A panel run for real: its document compiled, its engine fed what the
//! view emits and its effects answered from memory (files, transforms
//! written in Rust), so a composition of elements is tested through its
//! pipes as a host runs it.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use egui::{Pos2, Rect, vec2};
use egui_kittest::kittest::Queryable;
use pipeui_core::builtins;
use pipeui_core::catalog::Catalog;
use pipeui_core::compile::compile;
use pipeui_core::doc::TransformEngine;
use pipeui_core::engine::{Effect, Engine, Input};
use pipeui_core::host::{AssetReader, CancelToken, Named, Transform, TransformCall};
use pipeui_core::payload::{ContentHash, Payload};
use pipeui_core::recipes;
use pipeui_core::wellknown::FileRef;
use serde_json::Value;

use super::*;
use crate::editor::view::View;

/// A transform written in Rust: the outputs for a call.
pub(crate) type Stand = fn(&TransformCall) -> Vec<Named>;

/// A panel, its engine, and what it did.
pub(crate) struct Live {
    /// The view, its host and what it emitted.
    pub harness: Harness<'static, Bench>,
    /// The engine.
    engine: Engine,
    /// The project's files.
    pub files: BTreeMap<String, Vec<u8>>,
    /// Every file written: path and bytes.
    pub writes: Vec<(String, Vec<u8>)>,
    /// Every message to the agent.
    pub agent: Vec<Value>,
    /// The transforms, by node.
    stands: BTreeMap<String, Stand>,
    /// The builtin transforms, run as the core runs them, by node.
    builtins: BTreeMap<String, Box<dyn Transform>>,
    /// The engine's clock.
    now: u64,
    /// When the engine next wants a tick.
    timer: Option<u64>,
}

impl Live {
    /// The recipe `name`, with `files` in the project and `stands` for its
    /// transforms, opened in a view of `size`.
    pub fn recipe(
        name: &str,
        files: &[(&str, &[u8])],
        stands: &[(&str, Stand)],
        size: egui::Vec2,
    ) -> Self {
        let recipe = recipes::get(name).unwrap();
        Self::document(&recipe.document(), &recipe.reader(), files, stands, size)
    }

    /// The panel `doc`, its assets read through `assets`, with `files` in
    /// the project and `stands` for its transforms (its builtins run as
    /// the core runs them), opened in a view of `size`.
    pub fn document(
        doc: &Value,
        assets: &dyn AssetReader,
        files: &[(&str, &[u8])],
        stands: &[(&str, Stand)],
        size: egui::Vec2,
    ) -> Self {
        let compiled = compile(doc, &Catalog::baseline(), assets).unwrap();
        let harness = sized(PanelView::new(&compiled), StandaloneHost::default(), size);
        let mut live = Self {
            harness,
            engine: Engine::new(compiled),
            files: files
                .iter()
                .map(|(path, bytes)| ((*path).to_owned(), bytes.to_vec()))
                .collect(),
            writes: Vec::new(),
            agent: Vec::new(),
            stands: stands
                .iter()
                .map(|(node, stand)| ((*node).to_owned(), *stand))
                .collect(),
            builtins: BTreeMap::new(),
            now: 0,
            timer: None,
        };
        live.input(Input::Open);
        live.settle();
        live
    }

    /// Feed `input` to the engine and carry out what it asks.
    fn input(&mut self, input: Input) {
        let mut queue = vec![Input::Tick { now_ms: self.now }, input];
        while !queue.is_empty() {
            for input in std::mem::take(&mut queue) {
                for effect in self.engine.input(input) {
                    queue.extend(self.effect(effect));
                }
            }
        }
    }

    /// Carry out `effect`; what it answers.
    fn effect(&mut self, effect: Effect) -> Option<Input> {
        match effect {
            Effect::Present(updates) => {
                self.harness.state_mut().view.apply(updates);
                None
            }
            Effect::ReadFile { node, path } => {
                let bytes = self.files.get(path.as_str()).map(|b| Arc::from(&b[..]));
                Some(Input::FileRead {
                    node,
                    path,
                    result: Ok(bytes),
                })
            }
            Effect::ListFiles { node, globs } => {
                let listed = |path: &&String| {
                    globs
                        .iter()
                        .any(|glob| path.starts_with(glob.trim_end_matches('*')))
                };
                let files = self.files.keys().filter(listed).map(|path| FileRef {
                    path: path.clone(),
                    mime: None,
                    size: None,
                    modified_ms: None,
                    change: None,
                    from: None,
                });
                Some(Input::FilesListed {
                    node,
                    result: Ok(files.collect()),
                })
            }
            Effect::WriteFile {
                node, path, data, ..
            } => {
                self.files.insert(path.as_str().to_owned(), data.to_vec());
                self.writes.push((path.as_str().to_owned(), data.to_vec()));
                Some(Input::FileWritten {
                    node,
                    path,
                    result: Ok(ContentHash::of(&data)),
                })
            }
            Effect::LoadState { node, .. } => Some(Input::StateLoaded {
                node,
                result: Ok(None),
            }),
            Effect::PrepareTransform(spec) => {
                if let TransformEngine::Builtin { name } = &spec.def.engine {
                    let made = builtins::prepare(name, &spec).unwrap();
                    self.builtins.insert(spec.node.clone(), made);
                }
                Some(Input::TransformReady {
                    node: spec.node,
                    error: None,
                })
            }
            Effect::RunTransform { run, node, call } => {
                if let Some(builtin) = self.builtins.get_mut(&node) {
                    let result = builtin.run(call, &CancelToken::new());
                    return Some(Input::TransformDone { run, result });
                }
                let outputs = self.stands.get(&node).map_or(Vec::new(), |f| f(&call));
                Some(Input::TransformDone {
                    run,
                    result: Ok(outputs),
                })
            }
            Effect::SetTimer { at_ms } => {
                self.timer = Some(at_ms);
                None
            }
            Effect::Agent { message, .. } => {
                self.agent.push(message.as_json().unwrap());
                None
            }
            _ => None,
        }
    }

    /// Draw, and hand what the view emitted to the engine, until nothing
    /// more happens; then let due timers fire.
    pub fn settle(&mut self) {
        for _ in 0..16 {
            self.harness.run_ok();
            let events = std::mem::take(&mut self.harness.state_mut().events);
            if events.is_empty() {
                if let Some(at) = self.timer.take() {
                    self.now = self.now.max(at);
                    self.input(Input::Tick { now_ms: self.now });
                    continue;
                }
                return;
            }
            for event in events {
                self.input(Input::Element(event));
            }
        }
    }

    /// Settle until `done` holds, waiting for work off the UI thread (PNG
    /// encoding).
    pub fn until(&mut self, done: impl Fn(&Self) -> bool) {
        for _ in 0..500 {
            self.settle();
            if done(self) {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
            self.now += 50;
        }
        unreachable!("never settled");
    }

    /// Click the widget called `name`.
    pub fn press(&mut self, name: &str) {
        self.harness.get_by_label(name).click();
        self.settle();
    }

    /// The rect of the widget called `name`.
    pub fn rect(&self, name: &str) -> Rect {
        self.harness.get_by_label(name).rect()
    }

    /// The center of cell `at` of a grid of `size` fitted to the canvas
    /// called `name`.
    pub fn cell(&self, name: &str, size: [usize; 2], at: [usize; 2]) -> Pos2 {
        let rect = self.rect(name);
        let view = View::fit(rect, vec2(size[0] as f32, size[1] as f32));
        view.screen(rect, egui::pos2(at[0] as f32 + 0.5, at[1] as f32 + 0.5))
    }

    /// Click `pos`.
    pub fn click(&mut self, pos: Pos2) {
        click_at(&mut self.harness, pos);
        self.settle();
    }

    /// Drag from `from` to `to`.
    pub fn drag(&mut self, from: Pos2, to: Pos2) {
        super::editing::drag(&mut self.harness, from, to);
        self.settle();
    }
}

/// The JSON on input `port` of a value call.
pub(crate) fn input(call: &TransformCall, port: &str) -> Value {
    match call {
        TransformCall::Value(inputs) => inputs
            .iter()
            .find(|named| named.port == port)
            .and_then(|named| named.payload.as_json().ok())
            .unwrap_or(Value::Null),
        TransformCall::Lines { .. } => Value::Null,
    }
}

/// A JSON output on `port`.
pub(crate) fn out(port: &str, value: Value) -> Named {
    Named {
        port: port.to_owned(),
        payload: Payload::json(&value),
    }
}

/// A JSON output of media type `mime` on `port`.
pub(crate) fn out_as(port: &str, mime: &str, value: Value) -> Named {
    Named {
        port: port.to_owned(),
        payload: Payload::json_as(decode::mime(mime), &value),
    }
}
