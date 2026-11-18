//! `ctl.navigate` and `ctl.select`: moving around, and picking.
//!
//! Neither mutates anything. Selection and pan/zoom are view state:
//! never logged, never broadcast, never undone.

use panel_spec::PackRef;
use panel_spec::slice::{ModelSlice, ViewState};

use crate::pack::{ControllerPack, PackCx, PackOutput};
use crate::packs::pick;
use crate::view::{ViewNeeds, ViewResponse};
use crate::views::flow;

/// `ctl.navigate`: pan and zoom where the view has a canvas (and fit it
/// again), and, with `into:`, a click that writes the picked item to a
/// selection.
pub struct Navigate;

/// `ctl.select`: a click on a row, tile, node or thumbnail writes the
/// item to the selection named by `into:`.
pub struct Select;

impl ControllerPack for Navigate {
    fn id(&self) -> &'static str {
        "ctl.navigate"
    }

    fn configure(&self, attached: &PackRef, needs: &mut ViewNeeds) {
        needs.navigate = true;
        needs.pick |= attached.param_str("into").is_some();
    }

    fn handle_input(
        &self,
        cx: &PackCx<'_>,
        state: &mut ViewState,
        _slice: &ModelSlice,
        response: &ViewResponse,
    ) -> PackOutput {
        let mut out = PackOutput::default();
        if response.fit {
            let here = state
                .components
                .entry(cx.instance.to_owned())
                .or_insert(serde_json::Value::Null);
            flow::save_view(here, [0.0, 0.0], 1.0);
        }
        if response.pan.is_some() || response.zoom.is_some() {
            let here = state
                .components
                .entry(cx.instance.to_owned())
                .or_insert(serde_json::Value::Null);
            // Read as kept, without the least zoom a factor is held to: a
            // chart shown whole may be kept under it.
            let (mut pan, mut zoom) = flow::chart_view(here);
            if let Some(delta) = response.pan {
                pan = [pan[0] + delta[0], pan[1] + delta[1]];
            }
            if let Some(factor) = response.zoom {
                zoom = (zoom * factor).clamp(flow::ZOOM.0, flow::ZOOM.1);
            }
            flow::save_view(here, pan, zoom);
        }
        if let Some((pan, zoom)) = response.view {
            let here = state
                .components
                .entry(cx.instance.to_owned())
                .or_insert(serde_json::Value::Null);
            flow::save_view(here, pan, zoom);
        }
        if let (Some(key), Some(into)) = (&response.clicked, cx.attached.param_str("into")) {
            out.selection_writes.push(pick(cx, state, into, key));
        }
        out
    }
}

impl ControllerPack for Select {
    fn id(&self) -> &'static str {
        "ctl.select"
    }

    fn configure(&self, _attached: &PackRef, needs: &mut ViewNeeds) {
        needs.pick = true;
    }

    fn handle_input(
        &self,
        cx: &PackCx<'_>,
        state: &mut ViewState,
        _slice: &ModelSlice,
        response: &ViewResponse,
    ) -> PackOutput {
        let mut out = PackOutput::default();
        if let (Some(key), Some(into)) = (&response.clicked, cx.attached.param_str("into")) {
            out.selection_writes.push(pick(cx, state, into, key));
        }
        out
    }
}

#[cfg(test)]
mod tests;
