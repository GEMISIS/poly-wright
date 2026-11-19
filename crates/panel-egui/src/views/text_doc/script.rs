//! A screenplay drawn as a script page: scene headings bold in capitals,
//! action flush left, a character's name and what they say set in toward
//! the middle, transitions against the right edge. What each line is
//! comes from [`crate::screenplay`]; this only places it.

use std::sync::Arc;

use egui::{Align, Layout, RichText, Ui, vec2};

use crate::screenplay::{self, Element};
use crate::theme::Theme;

/// The widest a script page is drawn, however wide its pane.
pub const PAGE: f32 = 620.0;

/// Where a character's name starts and ends, as shares of the page.
const CUE: (f32, f32) = (0.4, 1.0);
/// Where a parenthetical starts and ends.
const ASIDE: (f32, f32) = (0.3, 0.75);
/// Where what is said starts and ends.
const SAID: (f32, f32) = (0.2, 0.8);

/// Parses screenplays for [`parsed`]'s cache.
#[derive(Default)]
struct Parser;

impl egui::cache::ComputerMut<&str, Arc<Vec<Element>>> for Parser {
    fn compute(&mut self, source: &str) -> Arc<Vec<Element>> {
        Arc::new(screenplay::parse(source))
    }
}

/// `source`'s parts, parsed once while it is shown unchanged rather than
/// every frame.
pub fn parsed(ctx: &egui::Context, source: &str) -> Arc<Vec<Element>> {
    ctx.memory_mut(|memory| {
        memory
            .caches
            .cache::<egui::cache::FrameCache<Arc<Vec<Element>>, Parser>>()
            .get(source)
            .clone()
    })
}

/// `source` (a screenplay as plain text) laid out as a script page.
pub fn screenplay(ui: &mut Ui, theme: &Theme, source: &str) {
    let parts = parsed(ui.ctx(), source);
    let page = ui.available_width().min(PAGE);
    let body = theme.font(theme.body_size);
    let bold = theme
        .strong_font(ui.ctx(), theme.body_size)
        .unwrap_or_else(|| body.clone());
    let text = |text: &str| RichText::new(text).font(body.clone()).color(theme.text);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for (index, part) in parts.iter().enumerate() {
            // What a character says stays under their name; anything else
            // starts apart from what is over it.
            let follows = matches!(part, Element::Dialogue(_) | Element::Parenthetical(_));
            if index > 0 && !follows {
                ui.add_space(theme.field_gap);
            }
            match part {
                Element::Scene(heading) => {
                    let heading = RichText::new(heading.to_uppercase())
                        .font(bold.clone())
                        .color(theme.text.gamma_multiply(1.1));
                    set_in(ui, page, (0.0, 1.0), heading);
                }
                Element::Action(action) => set_in(ui, page, (0.0, 1.0), text(action)),
                Element::Character(name) => set_in(ui, page, CUE, text(name)),
                Element::Parenthetical(aside) => {
                    set_in(ui, page, ASIDE, text(aside).color(theme.text_secondary));
                }
                Element::Dialogue(said) => set_in(ui, page, SAID, text(said)),
                Element::Transition(transition) => {
                    let layout = Layout::right_to_left(Align::Min);
                    ui.allocate_ui_with_layout(vec2(page, 0.0), layout, |ui| {
                        ui.add(egui::Label::new(text(transition)).wrap());
                    });
                }
            }
        }
    });
}

/// `text` wrapped between the shares `from` and `to` of a `page` wide.
fn set_in(ui: &mut Ui, page: f32, (from, to): (f32, f32), text: RichText) {
    let width = page * (to - from);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(page * from);
        let layout = Layout::top_down(Align::Min);
        ui.allocate_ui_with_layout(vec2(width, 0.0), layout, |ui| {
            ui.set_max_width(width);
            ui.add(egui::Label::new(text).wrap());
        });
    });
}
