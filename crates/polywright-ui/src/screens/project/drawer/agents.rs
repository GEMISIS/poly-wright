//! The Agents section of a task's details: the runs the task is made of (a
//! panel designer's Planner and Builder), the sub-agents each spawned, and
//! theirs, to any depth, as a tree.
//!
//! ```text
//! AGENTS
//! v Planner      Done                                 1m 12s
//!   Planning                         worked 50s - 12.3k tokens - $0.04
//! v Builder      Running                              3m 05s
//! | > build      Running   Checking - reading the project   [Stop]
//! | v docs       Done
//! | |   reviewer Done
//! ```
//!
//! A row says where its agent stands and what it is doing, how long it
//! has run, and what it worked, used and cost; a row with agents below it
//! adds theirs in. Opening a row shows the agents below it, what it handed
//! in and the end of its log, read only while it is open and again each
//! second while its agent works ([`Command::LoadAgentDetail`]). Stop on a
//! row asks first, then stops that one agent ([`Command::StopAgent`]): the
//! task goes on.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Align, Layout, Ui};
use polywright_core::agents::{AgentNode, AgentState, AgentTree, Rollup, Spend};
use polywright_core::progress::{stage_word, tool_phrase};
use polywright_core::task::TaskRecord;
use polywright_core::{Command, TaskId};

use crate::icons::Icon;
use crate::model::task_agents::{AgentKey, Detail, DetailState};
use crate::model::tasks::Tasks;
use crate::theme::{Text, Tone, colors, space};
use crate::views::Out;
use crate::views::messages::markdown;
use crate::views::task_card::{KEEP_GOING, STOP};
use crate::widgets::tree::{LINE, guides, indent};
use crate::widgets::{
    Confirm, IconButton, Size, TreeRow, confirm_popover_keep, section_label, tag, text_link,
    tree_row,
};

/// The section's label.
pub(crate) const AGENTS: &str = "Agents";

/// What an opened row says before it has read anything.
pub(crate) const READING: &str = "Reading...";

/// What an opened row says when its agent handed nothing in yet.
pub(crate) const NO_OUTPUT: &str = "Nothing handed in yet.";

/// What an opened row says when its agent's log is empty.
pub(crate) const NO_LOG: &str = "Nothing in its log yet.";

/// The label over what an agent handed in.
pub(crate) const HANDED_IN: &str = "Handed in";

/// The label over the end of an agent's log.
pub(crate) const LOG: &str = "Log";

/// The link that shows the whole of a long answer.
pub(crate) const SHOW_MORE: &str = "Show more";

/// The link that cuts a long answer short again.
pub(crate) const SHOW_LESS: &str = "Show less";

/// What a row says once its agent was asked to stop.
pub(crate) const STOPPING_AGENT: &str = "Stopping...";

/// What a cost says when some call went unpriced and none was priced.
pub(crate) const COST_UNKNOWN: &str = polywright_core::spend::UNKNOWN_COST;

/// What an answer the backend cut short adds.
pub(crate) const CUT: &str = "The backend kept only the start of it.";

/// What a row that could not read its agent says, before why.
pub(crate) const UNREAD: &str = "Couldn't read it: ";

/// What Stop's confirmation on a row says happens.
pub(crate) const STOP_AGENT_BODY: &str = "Only this agent stops; the rest of the task goes on.";

/// How often an open row of an agent at work reads it again, in seconds.
pub(crate) const TAIL_EVERY: f64 = 1.0;

/// How many of the last lines of a log a row shows.
pub(crate) const TAIL_LINES: usize = 200;

/// How much of an answer shows before Show more, in characters.
pub(crate) const SHORT_ANSWER: usize = 600;

/// The height of each line of a row under its first: what it is doing,
/// and what it spent.
const SUB_LINE: f32 = 17.0;

/// The tallest the log tail grows before it scrolls.
const LOG_HEIGHT: f32 = 160.0;

/// What screen readers call Stop on the row of the agent `label`.
pub(crate) fn stop_agent_name(label: &str) -> String {
    format!("{STOP} {label}")
}

/// What Stop's confirmation on the row of the agent `label` asks.
pub(crate) fn stop_agent_question(label: &str) -> String {
    format!("Stop {label}?")
}

/// When an open row last asked for its agent's detail.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Asked {
    /// egui's input time then, in seconds.
    pub(crate) at: f64,
    /// Whether its agent had ended by then, so that read was the last.
    pub(crate) ended: bool,
}

/// What the Agents tree keeps between frames.
#[derive(Debug, Default)]
pub(crate) struct TreeUi {
    /// The rows the user opened or closed; the others are as
    /// [`opens_at_first`] says.
    pub(crate) toggled: BTreeMap<AgentKey, bool>,
    /// The rows whose whole answer shows.
    pub(crate) more: BTreeSet<AgentKey>,
    /// When each open row last asked for its agent's detail.
    pub(crate) asked: BTreeMap<AgentKey, Asked>,
    /// The agent whose Stop waits for its confirmation, if one.
    pub(crate) confirm_stop: Option<AgentKey>,
    /// Bring the section into view the next time it is drawn, as the
    /// sub-agents link on a task's card asks.
    pub(crate) reveal: bool,
}

/// The time, twice over: egui's, for when to read again, and the wall
/// clock's, for how long agents have run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Clock {
    /// egui's input time, in seconds.
    pub(crate) now: f64,
    /// The wall clock, in unix seconds.
    pub(crate) wall: u64,
}

impl Clock {
    /// The clock at `now` (egui's) and `wall`.
    pub(crate) fn new(now: f64, wall: SystemTime) -> Self {
        let wall = wall
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        Self { now, wall }
    }
}

/// Whether a row the user has not opened or closed starts open: one of the
/// task's own runs with agents below it.
pub(crate) fn opens_at_first(depth: usize, children: usize) -> bool {
    depth == 0 && children > 0
}

/// Everything a row draws from and sends to.
struct Draw<'a, 'b> {
    task: &'a TaskId,
    tree: &'a AgentTree,
    tasks: &'a Tasks,
    tree_ui: &'a mut TreeUi,
    out: &'a mut Out<'b>,
    clock: Clock,
}

/// Draw `record`'s Agents section, when its task has agents: whether it
/// had any to draw.
pub(crate) fn section(
    ui: &mut Ui,
    record: &TaskRecord,
    tasks: &Tasks,
    tree_ui: &mut TreeUi,
    out: &mut Out<'_>,
    clock: Clock,
) -> bool {
    let Some(tree) = tasks.agents.tree(&record.id) else {
        return false;
    };
    ui.add_space(space::S20);
    if std::mem::take(&mut tree_ui.reveal) {
        ui.scroll_to_cursor(Some(Align::TOP));
    }
    section_label(ui, AGENTS);
    ui.add_space(space::S8);
    let mut draw = Draw {
        task: &record.id,
        tree,
        tasks,
        tree_ui,
        out,
        clock,
    };
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = space::S2;
        for root in tree.roots() {
            row(ui, &mut draw, root, 0);
        }
    });
    true
}

/// One agent's row, and when it is open, what it read and the agents below
/// it, each a level deeper.
fn row(ui: &mut Ui, draw: &mut Draw<'_, '_>, node: &AgentNode, depth: usize) {
    let key = (draw.task.clone(), node.run.clone());
    let tree = draw.tree;
    let children = tree.children(&node.run);
    let open = draw
        .tree_ui
        .toggled
        .get(&key)
        .copied()
        .unwrap_or_else(|| opens_at_first(depth, children.len()));
    let rollup = (!children.is_empty()).then(|| tree.rollup(&node.run, draw.clock.wall));
    let doing = doing(node);
    let lines = if doing.is_some() { 2.0 } else { 1.0 };
    let shape = TreeRow {
        key: &node.run,
        name: &node.label,
        depth,
        open,
        height: LINE + lines * SUB_LINE + space::S8,
    };
    let response = tree_row(ui, shape, &mut |ui| {
        content(ui, draw, node, doing.as_deref(), rollup.as_ref(), depth);
    });
    if response.clicked() {
        draw.tree_ui.toggled.insert(key.clone(), !open);
    }
    if !open {
        return;
    }
    body(ui, draw, &key, node, depth);
    for child in children {
        row(ui, draw, child, depth + 1);
    }
}

/// A status chip's tone for `state`.
pub(crate) fn tone(state: AgentState) -> Tone {
    match state {
        AgentState::Starting | AgentState::Running => Tone::Info,
        AgentState::Waiting | AgentState::Stopped => Tone::Neutral,
        AgentState::NeedsYou => Tone::Warning,
        AgentState::Done => Tone::Success,
        AgentState::Failed => Tone::Danger,
    }
}

/// What `node` is doing now, in words: its stage and its last tool while
/// it works, or what it waits for or went wrong with.
pub(crate) fn doing(node: &AgentNode) -> Option<String> {
    if let Some(note) = &node.note {
        return Some(note.clone());
    }
    if node.state.is_terminal() {
        return None;
    }
    let stage = node.stage.as_deref().map(stage_word);
    let tool = node.tool.as_deref().map(tool_phrase);
    let words: Vec<&str> = stage.into_iter().chain(tool).collect();
    (!words.is_empty()).then(|| words.join(" · "))
}

/// A span of seconds, briefly: `45s`, `1m 12s`, `2h 05m`.
pub(crate) fn duration(secs: u64) -> String {
    match secs {
        0..60 => format!("{secs}s"),
        60..3600 => format!("{}m {:02}s", secs / 60, secs % 60),
        _ => format!("{}h {:02}m", secs / 3600, secs % 3600 / 60),
    }
}

/// A count of tokens, briefly: `950 tokens`, `12.3k tokens`, `1.2M tokens`.
pub(crate) fn tokens(count: u64) -> String {
    match count {
        0..1_000 => format!("{count} tokens"),
        1_000..1_000_000 => format!("{:.1}k tokens", count as f64 / 1_000.0),
        _ => format!("{:.1}M tokens", count as f64 / 1_000_000.0),
    }
}

/// A cost in millionths of a dollar, to the cent: `$0.04`.
pub(crate) fn cost(micros: u64) -> String {
    format!("${:.2}", micros as f64 / 1_000_000.0)
}

/// What a cost says on a row: the whole of it; at least the priced part,
/// when some call went unpriced; or that it is not known. `None` before the
/// backend has said anything.
pub(crate) fn spend(total: &Spend) -> Option<String> {
    match (total.micros(), total.unpriced, total.priced_micros) {
        (Some(micros), ..) => Some(cost(micros)),
        (None, true, 0) => Some(COST_UNKNOWN.to_string()),
        (None, true, micros) => Some(format!("\u{2265} {}", cost(micros))),
        (None, false, _) => None,
    }
}

/// What a row adds up on its second line: how many agents it holds when
/// it holds more than itself, and what they worked, used and cost.
pub(crate) fn spent(node: &AgentNode, rollup: Option<&Rollup>, wall: u64) -> String {
    let own = Rollup {
        agents: 1,
        running: 0,
        working_secs: node.working(wall),
        tokens: node.tokens,
        cost: node.spend(),
    };
    let sum = rollup.copied().unwrap_or(own);
    let mut parts = Vec::new();
    if sum.agents > 1 {
        parts.push(format!("{} agents", sum.agents));
    }
    parts.push(format!("worked {}", duration(sum.working_secs)));
    if sum.tokens > 0 {
        parts.push(tokens(sum.tokens));
    }
    parts.extend(spend(&sum.cost));
    parts.join(" · ")
}

/// A row's content: its name, state, time and Stop, then what it is doing,
/// when it is doing something, and what it spent.
fn content(
    ui: &mut Ui,
    draw: &mut Draw<'_, '_>,
    node: &AgentNode,
    doing: Option<&str>,
    rollup: Option<&Rollup>,
    depth: usize,
) {
    let p = colors(ui);
    let wall = draw.clock.wall;
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), LINE),
        Layout::right_to_left(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            if depth > 0 && !node.state.is_terminal() {
                stop(ui, draw, node);
            }
            if let Some(elapsed) = node.elapsed(wall) {
                ui.label(Text::MonoSmall.color(duration(elapsed), p.text_tertiary));
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                ui.add(egui::Label::new(Text::BodyStrong.color(&node.label, p.text)).truncate());
                tag(ui, node.state.word(), tone(node.state));
            });
        },
    );
    ui.spacing_mut().item_spacing.y = 0.0;
    if let Some(doing) = doing {
        sub_line(ui, Text::Caption.color(doing, p.text_secondary));
    }
    sub_line(
        ui,
        Text::Caption.color(spent(node, rollup, wall), p.text_tertiary),
    );
}

/// One line of a row under its first, cut to fit.
fn sub_line(ui: &mut Ui, text: egui::RichText) {
    let size = egui::vec2(ui.available_width(), SUB_LINE);
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        ui.add(egui::Label::new(text).truncate());
    });
}

/// Stop on the row of `node`, an agent below the task's own runs: it asks
/// first, then stops just that agent. Once sent it reads "Stopping..."
/// until the agent ends or the stop is refused.
fn stop(ui: &mut Ui, draw: &mut Draw<'_, '_>, node: &AgentNode) {
    let p = colors(ui);
    if draw.tasks.agents.is_stopping(draw.task, &node.run) {
        ui.label(Text::Caption.color(STOPPING_AGENT, p.text_tertiary));
        return;
    }
    let key = (draw.task.clone(), node.run.clone());
    let name = stop_agent_name(&node.label);
    let button = IconButton::new(Icon::Stop, name).size(Size::Small).show(ui);
    if button.clicked() {
        draw.tree_ui.confirm_stop = Some(key.clone());
    }
    let mine = draw.tree_ui.confirm_stop.as_ref() == Some(&key);
    let mut open = mine;
    let question = stop_agent_question(&node.label);
    let confirm = Confirm {
        title: &question,
        body: STOP_AGENT_BODY,
        confirm: STOP,
        destructive: true,
    };
    if confirm_popover_keep(&button, &mut open, confirm, KEEP_GOING) == Some(true) {
        draw.out.outbox.push(Command::StopAgent {
            task: draw.task.clone(),
            run: node.run.clone(),
        });
    }
    if mine && !open {
        draw.tree_ui.confirm_stop = None;
    }
}

/// What an open row shows under it, a level in, with the guides running
/// on: what its agent handed in and the end of its log.
fn body(ui: &mut Ui, draw: &mut Draw<'_, '_>, key: &AgentKey, node: &AgentNode, depth: usize) {
    tail(ui, draw, key, node);
    let detail = draw.tasks.agents.detail(&key.0, &key.1);
    let shown = ui.horizontal_top(|ui| {
        ui.add_space(indent(depth + 1) + 20.0);
        ui.vertical(|ui| {
            ui.add_space(space::S4);
            read(ui, draw.tree_ui, key, detail);
            ui.add_space(space::S8);
        });
    });
    guides(ui, shown.response.rect, depth + 1);
}

/// Ask for `node`'s detail when its open row has not, or a second after it
/// last did while its agent works, once that read is in; one more read
/// follows the agent's end.
fn tail(ui: &Ui, draw: &mut Draw<'_, '_>, key: &AgentKey, node: &AgentNode) {
    let asking = draw
        .tasks
        .agents
        .detail(&key.0, &key.1)
        .is_some_and(|detail| detail.asking);
    let now = draw.clock.now;
    let due = match draw.tree_ui.asked.get(key) {
        _ if asking => return,
        None => now,
        Some(asked) if asked.ended => return,
        Some(asked) => asked.at + TAIL_EVERY,
    };
    if now < due {
        ui.ctx().request_repaint_after_secs((due - now) as f32);
        return;
    }
    let ended = node.state.is_terminal();
    draw.tree_ui
        .asked
        .insert(key.clone(), Asked { at: now, ended });
    draw.out.outbox.push(Command::LoadAgentDetail {
        task: key.0.clone(),
        run: key.1.clone(),
    });
}

/// `text` cut to `max` characters, and whether it was.
pub(crate) fn shorten(text: &str, max: usize) -> (&str, bool) {
    match text.char_indices().nth(max) {
        Some((end, _)) => (text.get(..end).unwrap_or(text), true),
        None => (text, false),
    }
}

/// The last `lines` lines of `log`.
pub(crate) fn last_lines(log: &str, lines: usize) -> String {
    let all: Vec<&str> = log.trim_end().lines().collect();
    let from = all.len().saturating_sub(lines);
    all.get(from..).unwrap_or_default().join("\n")
}

/// What an open row read: its agent's answer, cut short until Show more,
/// and the end of its log, which follows new lines unless scrolled up.
fn read(ui: &mut Ui, tree_ui: &mut TreeUi, key: &AgentKey, detail: Option<&Detail>) {
    let p = colors(ui);
    let detail = match detail.map(|detail| &detail.state) {
        None | Some(DetailState::Loading) => {
            ui.label(Text::Caption.color(READING, p.text_tertiary));
            return;
        }
        Some(DetailState::Failed(problem)) => {
            let why = Text::Caption.color(format!("{UNREAD}{problem}"), p.danger);
            ui.add(egui::Label::new(why).wrap());
            return;
        }
        Some(DetailState::Loaded(detail)) => detail,
    };
    ui.label(Text::Caption.color(HANDED_IN, p.text_tertiary));
    match detail
        .output
        .as_deref()
        .filter(|output| !output.trim().is_empty())
    {
        Some(output) => {
            let whole = tree_ui.more.contains(key);
            let (shown, cut) = shorten(output, SHORT_ANSWER);
            markdown(ui, if whole { output } else { shown });
            if cut {
                let label = if whole { SHOW_LESS } else { SHOW_MORE };
                if text_link(ui, label, Text::Caption).clicked() {
                    match whole {
                        true => tree_ui.more.remove(key),
                        false => tree_ui.more.insert(key.clone()),
                    };
                }
            }
            if detail.output_cut {
                ui.label(Text::Caption.color(CUT, p.text_tertiary));
            }
        }
        None => {
            ui.label(Text::Caption.color(NO_OUTPUT, p.text_tertiary));
        }
    }
    ui.add_space(space::S8);
    ui.label(Text::Caption.color(LOG, p.text_tertiary));
    let log = last_lines(&detail.log, TAIL_LINES);
    if log.is_empty() {
        ui.label(Text::Caption.color(NO_LOG, p.text_tertiary));
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt(("polywright-agent-log", key))
        .max_height(LOG_HEIGHT)
        .stick_to_bottom(true)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            let text = Text::MonoSmall.color(log, p.text_secondary);
            ui.add(egui::Label::new(text).wrap());
        });
}

#[cfg(test)]
mod tests;
