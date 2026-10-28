//! `ctl.invoke` and `ctl.run`: asking an agent, and running a command.
//!
//! Both only ask. `ctl.invoke` returns an [`InvokeRequest`] (the agent,
//! the prompt, the bound items and the region) and `ctl.run` a
//! [`RunRequest`]; neither mutates, and neither starts anything: the host
//! does, from this one user gesture, behind its own approvals.

use egui::Ui;
use panel_spec::slice::{ModelSlice, ViewState};
use serde_json::{Value, json};

use crate::controls::{self, ButtonStyle};
use crate::fields::humanize;
use crate::pack::{
    ControllerPack, InvokeRequest, PackCx, PackOutput, RunRequest, bound_items, single_item,
};
use crate::packs::{pack_state, reason};

/// What the ask button says when the pack names no label: `Ask Brand Asset Maker`, say.
pub const ASK: &str = "Ask";
/// What the run button says when the pack names no label.
pub const RUN: &str = "Run";
/// Why a disabled ask button is off when nothing is bound.
pub const NOTHING_TO_ASK: &str = "Nothing here to ask about yet";
/// Why a disabled ask button is off when the prompt is empty.
pub const NEEDS_PROMPT: &str = "Say what you want first";
/// Why a disabled run button is off.
pub const NOTHING_TO_RUN: &str = "No command to run";

/// `ctl.invoke`: ask an agent to work on what the panel shows.
pub struct Invoke;

/// `ctl.run`: run the bound command item.
pub struct Run;

impl ControllerPack for Invoke {
    fn id(&self) -> &'static str {
        "ctl.invoke"
    }

    fn has_affordances(&self, _cx: &PackCx<'_>, _slice: &ModelSlice) -> bool {
        true
    }

    fn affordances(
        &self,
        ui: &mut Ui,
        cx: &PackCx<'_>,
        state: &mut ViewState,
        slice: &ModelSlice,
    ) -> PackOutput {
        let mut out = PackOutput::default();
        let agent = cx
            .attached
            .param_str("agent")
            .unwrap_or_default()
            .to_owned();
        let named = cx
            .attached
            .param_str("slice")
            .and_then(|name| name.strip_prefix('$'));
        let region = named.and_then(|name| state.region(name).cloned());
        // The subject: what the component is bound to, and the items an
        // item selection named as `slice` holds (a header button has no
        // binding of its own, only the selection).
        let mut items = bound_items(slice);
        for key in named.map_or(&[][..], |name| state.selected(name)) {
            if !items.contains(key) {
                items.push(key.clone());
            }
        }
        let hint = cx.attached.param_str("prompt");
        let label = cx
            .attached
            .param_str("label")
            .map_or_else(|| format!("{ASK} {}", humanize(&agent)), str::to_owned);
        let draft = pack_state(state, cx);
        let mut prompt = draft
            .get("prompt")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let missing = if agent.is_empty() {
            Some("This button names no agent")
        } else if items.is_empty() {
            Some(NOTHING_TO_ASK)
        } else if hint.is_some() && prompt.trim().is_empty() {
            Some(NEEDS_PROMPT)
        } else {
            None
        };
        ui.vertical(|ui| {
            if let Some(hint) = hint {
                controls::text_field(ui, cx.id.with("prompt"), "", hint, true, &mut prompt);
            }
            let press = controls::button(ui, &label, ButtonStyle::Primary, missing.is_none());
            if let Some(why) = missing {
                reason(ui, cx, why);
            }
            if press.clicked() && missing.is_none() {
                out.invoke = Some(InvokeRequest {
                    agent: agent.clone(),
                    prompt: prompt.trim().to_owned(),
                    items: items.clone(),
                    region: region.clone(),
                    halo: cx.attached.params.get("halo").and_then(Value::as_f64),
                    ..InvokeRequest::default()
                });
                prompt.clear();
            }
        });
        draft["prompt"] = json!(prompt);
        out
    }
}

impl ControllerPack for Run {
    fn id(&self) -> &'static str {
        "ctl.run"
    }

    fn has_affordances(&self, _cx: &PackCx<'_>, _slice: &ModelSlice) -> bool {
        true
    }

    fn affordances(
        &self,
        ui: &mut Ui,
        cx: &PackCx<'_>,
        _state: &mut ViewState,
        slice: &ModelSlice,
    ) -> PackOutput {
        let mut out = PackOutput::default();
        let target = cx
            .attached
            .param_str("command")
            .map(str::to_owned)
            .or_else(|| single_item(slice).map(|(item, _)| item.key.clone()));
        let label = cx.attached.param_str("label").unwrap_or(RUN);
        ui.horizontal_wrapped(|ui| {
            let press = controls::button(ui, label, ButtonStyle::Primary, target.is_some());
            if target.is_none() {
                reason(ui, cx, NOTHING_TO_RUN);
            }
            if press.clicked()
                && let Some(command) = target.clone()
            {
                out.run = Some(RunRequest {
                    command,
                    component: String::new(),
                });
            }
        });
        out
    }
}

#[cfg(test)]
mod tests;
