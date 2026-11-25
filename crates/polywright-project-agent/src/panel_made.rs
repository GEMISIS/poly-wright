//! The card a conversation gets when a panel is made or changed there
//! ([`MessageContent::PanelMade`]): by the Project Agent's `set_panel`, or
//! by the panel builder for whoever asked.
//!
//! The panel is saved already when the card is posted: the card shows it
//! to be looked at, and opens it. What it shows is also said in words
//! ([`outline`]), for a chat that draws nothing and for a panel that is no
//! longer there to draw.

use panel_spec::arrange::{Area, Arrangement};
use polywright_core::ConversationId;
use polywright_core::conversation::{MessageContent, PanelMade, Role};

use crate::service::Service;

impl Service {
    /// Post the card of the panel `arrangement` made, or changed
    /// (`changed`), in the conversation `id`.
    pub(crate) fn post_panel_made(
        &self,
        id: &ConversationId,
        arrangement: &Arrangement,
        changed: bool,
    ) {
        let made = MessageContent::PanelMade(Box::new(PanelMade {
            panel: arrangement.id.clone(),
            title: arrangement.title.clone(),
            changed,
            shows: outline(arrangement),
            version: self.panel_hash(&arrangement.id),
        }));
        let mut state = self.state();
        let conversation = crate::turn::conversation(&mut state, id);
        self.post(id, conversation, Role::System, made);
    }
}

/// What `arrangement` shows, a line for each area, in words: how its areas
/// share the panel, then each list, item, button and project area, the
/// areas inside an area indented under it.
pub(crate) fn outline(arrangement: &Arrangement) -> Vec<String> {
    let mut lines = vec![format!("In {}:", arrangement.layout)];
    areas(&arrangement.areas, 1, &mut lines);
    lines
}

/// A line for each of `areas`, indented `depth` levels, into `lines`.
fn areas(listed: &[Area], depth: usize, lines: &mut Vec<String>) {
    let indent = "  ".repeat(depth);
    for area in listed {
        lines.push(format!("{indent}{}", said(area)));
        areas(&area.areas, depth + 1, lines);
    }
}

/// `area` in words.
fn said(area: &Area) -> String {
    let pieces = area.show.as_deref().unwrap_or_default().join(", ");
    let shown = match pieces.is_empty() {
        true => String::new(),
        false => format!(": {pieces}"),
    };
    let way = area.shown_as.as_deref();
    let way = way.map_or_else(String::new, |way| format!(" as a {way}"));
    let (list, item) = (area.list.as_deref(), area.item.as_deref());
    let (action, web) = (area.action.as_deref(), area.web.as_deref());
    match (list, item, action, web) {
        (Some(kind), _, _, _) => {
            let of = area.of.as_deref();
            let of = of.map_or_else(String::new, |of| format!(" of the picked {of}"));
            format!("The {kind} items{of}{way}{shown}")
        }
        (_, Some(kind), _, _) => format!("The picked {kind}{way}{shown}"),
        (_, _, Some(id), _) => format!("A button for {id}"),
        (_, _, _, Some(path)) => format!("The page {path}"),
        _ if area.live => "The running project".to_owned(),
        _ if area.history => "What changed, newest first".to_owned(),
        _ => {
            let layout = area.layout.as_deref().unwrap_or("columns");
            format!("In {layout}:")
        }
    }
}

#[cfg(test)]
mod tests;
