//! Live app views: the session a surface command's run asks for, what
//! reaches its app's ports, what the session reports back, and its end.

use super::lifecycle::typed;
use super::{Effect, Engine, RunId};
use crate::doc::{Command, PortRef};
use crate::host::{LogLevel, SurfaceEvent, SurfaceRequest};
use crate::mime::MimePattern;
use crate::payload::{Payload, PortMode, Signal};
use crate::schema;
use crate::wellknown::{self, SurfaceDescriptor, SurfaceStatus};

/// The port that carries the user's input to the app.
const INPUT: &str = "input";

/// The port that carries the offered frame size to the app.
const SIZE: &str = "size";

/// The port a surface command shows its live view on.
const SURFACE: &str = "surface";

/// Whether `port` is one of `def`'s app ports: `input`, `size` or a
/// declared `ports.in`.
fn app_port(def: &Command, port: &str) -> bool {
    port == INPUT
        || port == SIZE
        || def
            .ports
            .as_ref()
            .is_some_and(|ports| ports.inputs.contains_key(port))
}

impl Engine {
    /// The session `def`'s run `run` asks for, when it has `surface`.
    pub(super) fn surface_request(
        &self,
        node: &str,
        run: RunId,
        def: &Command,
    ) -> Option<SurfaceRequest> {
        let options = def.surface.clone()?;
        Some(SurfaceRequest {
            panel: self.panel(),
            node: node.to_owned(),
            run,
            options,
            ports: def.ports.clone().unwrap_or_default(),
        })
    }

    /// Send what reached `node`'s app ports to its app, once its run is
    /// live (what came before is sent when it goes live).
    pub(super) fn surface_inputs(&mut self, node: &str, deliveries: &[(String, Signal)]) {
        let state = &self.commands[node];
        let (true, Some(run)) = (state.live, state.run) else {
            return;
        };
        let sends: Vec<Effect> = deliveries
            .iter()
            .filter(|(port, _)| app_port(&state.def, port))
            .filter_map(|(port, signal)| {
                signal.payload().map(|payload| Effect::SurfaceSend {
                    run,
                    port: port.clone(),
                    payload: payload.clone(),
                })
            })
            .collect();
        self.out.extend(sends);
    }

    /// What `run`'s session reported.
    pub(super) fn surface_event(&mut self, run: RunId, event: SurfaceEvent) {
        let Some(node) = self.command_of(run) else {
            return;
        };
        match event {
            SurfaceEvent::Descriptor(descriptor) => {
                self.show(&node, &descriptor);
                self.go_live(&node, run);
            }
            SurfaceEvent::Emit { port, payload } => self.app_emit(&node, &port, payload),
            SurfaceEvent::Title(title) => {
                self.emit(&node, "title", Signal::Value(Payload::text(&title)));
            }
            SurfaceEvent::Cursor(cursor) => {
                let value = serde_json::to_value(cursor).unwrap_or_default();
                self.emit(&node, "cursor", Signal::Value(Payload::json(&value)));
            }
            SurfaceEvent::Log { level, text } => {
                let text = text.trim_end_matches('\n');
                let line = match level {
                    LogLevel::Info => format!("{text}\n"),
                    LogLevel::Warn => format!("warning: {text}\n"),
                    LogLevel::Error => format!("error: {text}\n"),
                };
                let payload = Payload::text(&line);
                self.emit(&node, "stderr", Signal::Chunk(payload.clone()));
                self.emit(&node, "output", Signal::Chunk(payload));
            }
            SurfaceEvent::Error(error) => {
                self.issue(&node, format!("the live view failed: {}", error.message));
            }
        }
    }

    /// Emit `descriptor` on `node`'s `surface`.
    fn show(&mut self, node: &str, descriptor: &SurfaceDescriptor) {
        let value = serde_json::to_value(descriptor).unwrap_or_default();
        let payload = Payload::json_as(typed(wellknown::SURFACE), &value);
        self.emit(node, SURFACE, Signal::Value(payload));
    }

    /// `node`'s run `run` reported its first descriptor: send its app the
    /// latest `size` and value-mode `ports.in` it was given before.
    fn go_live(&mut self, node: &str, run: RunId) {
        let state = self.command(node);
        if std::mem::replace(&mut state.live, true) {
            return;
        }
        let declared = state.def.ports.iter().flat_map(|ports| &ports.inputs);
        let ports: Vec<String> = std::iter::once(SIZE.to_owned())
            .chain(
                declared
                    .filter(|(_, decl)| decl.mode == PortMode::Value)
                    .map(|(name, _)| name.clone()),
            )
            .collect();
        for port in ports {
            let at = PortRef::new(node, &port);
            if let Some(payload) = self.inputs.get(&at).and_then(Signal::payload) {
                let payload = payload.clone();
                self.out.push(Effect::SurfaceSend { run, port, payload });
            }
        }
    }

    /// The app emitted on `port`: checked against `node`'s `ports.out`.
    fn app_emit(&mut self, node: &str, port: &str, payload: Payload) {
        let decl = self.commands[node]
            .def
            .ports
            .as_ref()
            .and_then(|ports| ports.outputs.get(port))
            .cloned();
        let Some(decl) = decl else {
            let message =
                format!("the app emitted on {port:?}, which isn't one of {node}'s ports.out");
            return self.issue(node, message);
        };
        if !MimePattern::Exact(decl.mime.clone()).matches(&payload.mime) {
            let message = format!(
                "the app emitted {} on {port}, which is declared as {}",
                payload.mime, decl.mime
            );
            return self.issue(node, message);
        }
        let typed = Payload::new(decl.mime.clone(), payload.data);
        let schemas = &self.compiled.doc.schemas;
        let errors = schema::validate_payload(&typed, &|name| schemas.get(name).cloned());
        if let Some(problem) = errors.first() {
            let message = format!(
                "the app's {port} doesn't fit {}: {} at {:?}",
                decl.mime, problem.message, problem.pointer
            );
            return self.issue(node, message);
        }
        let signal = match decl.mode {
            PortMode::Value => Signal::Value(typed),
            PortMode::Event => Signal::Event(typed),
            PortMode::Stream => Signal::Chunk(typed),
        };
        self.emit(node, port, signal);
    }

    /// `node`'s run `run` is over: its last descriptor shows `ended`, and
    /// the session closes.
    pub(super) fn end_surface(&mut self, node: &str, run: RunId) {
        let state = self.command(node);
        if state.def.surface.is_none() {
            return;
        }
        state.live = false;
        let last = self
            .values
            .get(&PortRef::new(node, SURFACE))
            .and_then(Signal::payload)
            .and_then(|payload| payload.from_json::<SurfaceDescriptor>().ok());
        if let Some(mut descriptor) = last.filter(|d| d.status != SurfaceStatus::Ended) {
            descriptor.status = SurfaceStatus::Ended;
            self.show(node, &descriptor);
        }
        self.out.push(Effect::CloseSurface { run });
    }
}
