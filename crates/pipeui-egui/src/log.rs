//! The log element: streamed text kept in a ring buffer of lines, ANSI
//! colors kept (the 16 basic ones and bold; other escapes dropped),
//! following the end, drawn virtualized so only the lines in view cost
//! anything.

use std::collections::VecDeque;

use egui::text::LayoutJob;
use egui::{Color32, Margin, Stroke, TextFormat, Ui};
use pipeui_core::payload::Signal;

use crate::decode;
use crate::elements::{Cx, El};
use crate::theme::Theme;

/// Lines kept when `max_lines` is not set (the catalog's default).
pub const DEFAULT_MAX_LINES: usize = 10_000;
/// The most lines kept, whatever `max_lines` says, to bound memory.
pub const MAX_LINES_CAP: usize = 50_000;
/// A log's height when it names none.
pub const DEFAULT_HEIGHT: f32 = 240.0;

/// The 16 basic ANSI colors: normal 0-7, then bright 8-15.
const PALETTE: [Color32; 16] = [
    Color32::from_rgb(0x55, 0x55, 0x5c),
    Color32::from_rgb(0xe0, 0x5a, 0x5a),
    Color32::from_rgb(0x4c, 0xb8, 0x6c),
    Color32::from_rgb(0xd0, 0xa8, 0x40),
    Color32::from_rgb(0x5c, 0x8c, 0xe8),
    Color32::from_rgb(0xb8, 0x6c, 0xd8),
    Color32::from_rgb(0x48, 0xb8, 0xc8),
    Color32::from_rgb(0xc8, 0xc8, 0xcc),
    Color32::from_rgb(0x80, 0x80, 0x88),
    Color32::from_rgb(0xff, 0x7c, 0x7c),
    Color32::from_rgb(0x6c, 0xe0, 0x8c),
    Color32::from_rgb(0xf0, 0xd0, 0x60),
    Color32::from_rgb(0x80, 0xac, 0xff),
    Color32::from_rgb(0xd8, 0x90, 0xf8),
    Color32::from_rgb(0x70, 0xe0, 0xf0),
    Color32::from_rgb(0xf4, 0xf4, 0xf6),
];

/// The SGR style in effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Style {
    /// A palette index, or the default color.
    pub color: Option<u8>,
    /// Bold.
    pub bold: bool,
}

/// A run of text in one style.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    /// The text, escapes removed.
    pub text: String,
    /// Its style.
    pub style: Style,
}

/// A log's lines.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LogBuffer {
    /// Complete lines, oldest first.
    lines: VecDeque<Vec<Run>>,
    /// The unfinished last line, raw.
    partial: String,
    /// The style at the start of `partial`.
    style: Style,
    /// The most lines kept.
    max: usize,
}

impl LogBuffer {
    /// An empty log keeping `max_lines` (default and cap as documented).
    pub fn new(max_lines: Option<u64>) -> Self {
        let max = max_lines.map_or(DEFAULT_MAX_LINES, |max| max as usize);
        Self {
            max: max.clamp(1, MAX_LINES_CAP),
            ..Self::default()
        }
    }

    /// Apply a signal on `port`: text on `append`, anything on `clear`.
    pub fn apply(&mut self, port: &str, signal: &Signal) {
        match (port, signal.payload()) {
            ("clear", _) => self.clear(),
            ("append", Some(payload)) => self.append(&decode::text_of(payload)),
            _ => {}
        }
    }

    /// Add text at the end.
    pub fn append(&mut self, text: &str) {
        self.partial.push_str(text);
        while let Some((line, rest)) = self.partial.split_once('\n') {
            let line = line.to_owned();
            self.partial = rest.to_owned();
            let runs = parse(overwritten(&line), &mut self.style);
            self.lines.push_back(runs);
            if self.lines.len() > self.max {
                self.lines.pop_front();
            }
        }
    }

    /// Empty it.
    pub fn clear(&mut self) {
        self.lines.clear();
        self.partial.clear();
        self.style = Style::default();
    }

    /// How many lines it shows, the unfinished one included.
    pub fn len(&self) -> usize {
        self.lines.len() + usize::from(!self.partial.is_empty())
    }

    /// Whether it shows nothing.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Line `index`'s runs.
    pub fn line(&self, index: usize) -> Vec<Run> {
        match self.lines.get(index) {
            Some(runs) => runs.clone(),
            None => parse(overwritten(&self.partial), &mut self.style.clone()),
        }
    }

    /// Line `index` as plain text.
    pub fn text(&self, index: usize) -> String {
        self.line(index).into_iter().map(|run| run.text).collect()
    }
}

/// What a line shows after carriage returns: the text after the last one
/// (a progress bar redrawing itself), a trailing one ignored.
fn overwritten(line: &str) -> &str {
    let line = line.strip_suffix('\r').unwrap_or(line);
    line.rsplit_once('\r').map_or(line, |(_, last)| last)
}

/// Split `line` into styled runs, starting in `style` and leaving it as the
/// line's escapes set it.
pub fn parse(line: &str, style: &mut Style) -> Vec<Run> {
    let mut runs = Vec::new();
    let mut text = String::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            text.push(c);
            continue;
        }
        if chars.peek() != Some(&'[') {
            continue;
        }
        chars.next();
        let mut params = String::new();
        let mut end = None;
        for c in chars.by_ref() {
            if c.is_ascii_alphabetic() || c == '~' {
                end = Some(c);
                break;
            }
            params.push(c);
        }
        if end != Some('m') {
            continue;
        }
        if !text.is_empty() {
            runs.push(Run {
                text: std::mem::take(&mut text),
                style: *style,
            });
        }
        sgr(&params, style);
    }
    if !text.is_empty() {
        runs.push(Run {
            text,
            style: *style,
        });
    }
    runs
}

/// Apply an SGR parameter list to `style`.
fn sgr(params: &str, style: &mut Style) {
    for code in params.split(';') {
        match code.parse::<u8>().unwrap_or(0) {
            0 => *style = Style::default(),
            1 => style.bold = true,
            22 => style.bold = false,
            39 => style.color = None,
            code @ 30..=37 => style.color = Some(code - 30),
            code @ 90..=97 => style.color = Some(code - 90 + 8),
            _ => {}
        }
    }
}

/// Line `runs` as a layout job in mono type, in their colors (egui's
/// default fonts have no bold face, so bold shows as regular).
pub fn line_job(runs: &[Run], theme: &Theme) -> LayoutJob {
    let mut job = LayoutJob::default();
    for run in runs {
        let color = run
            .style
            .color
            .map_or(theme.text, |at| PALETTE[usize::from(at) % PALETTE.len()]);
        job.append(&run.text, 0.0, TextFormat::simple(theme.mono(), color));
    }
    job
}

/// Streaming output, following the end.
pub(crate) fn log(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let theme = cx.host.theme().clone();
    let max = el.f64("max_lines").map(|max| max as u64);
    let height = match el.f64("height") {
        Some(height) => height as f32,
        None if el.bool("fill", false) && ui.available_height().is_finite() => {
            ui.available_height()
        }
        None => DEFAULT_HEIGHT,
    };
    let follow = el.bool("follow", true);
    let wrap = el.bool("wrap", false);
    let buffer = cx
        .state(el.key)
        .log
        .get_or_insert_with(|| LogBuffer::new(max));
    let row = ui.fonts_mut(|fonts| fonts.row_height(&theme.mono()));
    egui::Frame::NONE
        .fill(theme.inset)
        .stroke(Stroke::new(1.0, theme.hairline))
        .corner_radius(theme.radius)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            let area = match wrap {
                true => egui::ScrollArea::vertical(),
                false => egui::ScrollArea::both(),
            };
            area.id_salt(el.id())
                .max_height(height)
                .min_scrolled_height(height)
                .auto_shrink([false, false])
                .stick_to_bottom(follow)
                .show_rows(ui, row, buffer.len(), |ui, shown| {
                    for index in shown {
                        let label = egui::Label::new(line_job(&buffer.line(index), &theme));
                        let label = match wrap {
                            true => label.truncate(),
                            false => label.extend(),
                        };
                        ui.add(label);
                    }
                });
        });
}
