//! Each step of first-run setup: its words, its choices and how it draws.
//!
//! | Step | Asks | Sets |
//! |---|---|---|
//! | Desk | Which desk feels most like yours? (three pictures) | the detail level |
//! | Hands | How much should the Project Agent check with you before acting? | the default autonomy level, and whether agents run commands without asking (Autonomous alone) |
//! | Watch | What do you want to see while agents work? | what shows while agents work |
//! | Look | How should PolyWright look? (three windows) | the appearance, at once |
//! | Sound | Play a soft sound when long work finishes in the background? | the background chime |

use eframe::egui::{self, Align, Layout, Rect, Sense, Ui, vec2};
use polywright_core::decision::AutonomyLevel;

use super::connect::{self, ConnectCtx};
use super::onboarding::{Ctx, Onboarding, Out, Step, primary};
use crate::detail::{AgentView, DetailLevel};
use crate::icons::{self, Icon};
use crate::illustrations::{self, Scene};
use crate::prefs::Prefs;
use crate::screens::creator::frame::problem;
use crate::theme::{Appearance, Text, Tone, colors, radius, space};
use crate::widgets::{
    Button, CardOpts, Picture, Size, card, link, option_row, picture_choice, section_label,
    warned_option_row,
};

/// One answer to a question: its value, its picture if it has one, its
/// name and what it means.
pub(crate) struct Choice<T> {
    /// What choosing it sets.
    pub(crate) value: T,
    /// Its picture, for a question answered with pictures.
    pub(crate) scene: Option<Scene>,
    /// Its name.
    pub(crate) title: &'static str,
    /// What it means, in a line.
    pub(crate) caption: &'static str,
    /// What it means once chosen, for the summary.
    pub(crate) meaning: &'static str,
    /// The risk it takes, if it takes one, shown under its caption beside a
    /// warning mark.
    pub(crate) warning: Option<&'static str>,
}

/// The desks.
pub(crate) const DESKS: [Choice<DetailLevel>; 3] = [
    Choice {
        value: DetailLevel::Focused,
        scene: Some(Scene::Focused),
        title: "Clean and simple",
        caption: "Just what I’m working on.",
        meaning: "A calm window. The Project Agent opens when you ask, and only counts that \
                  need you show.",
        warning: None,
    },
    Choice {
        value: DetailLevel::Balanced,
        scene: Some(Scene::Balanced),
        title: "One big screen",
        caption: "The essentials, close at hand.",
        meaning: "The Project Agent sits beside your work, with counts and a live activity line.",
        warning: None,
    },
    Choice {
        value: DetailLevel::Everything,
        scene: Some(Scene::Everything),
        title: "Command center",
        caption: "Every signal, all at once.",
        meaning: "Everything at a glance: who is working, how fast, and every count.",
        warning: None,
    },
];

/// What the Autonomous answer warns of: it lets agents run commands
/// without asking too.
pub(crate) const RUNS_WITHOUT_ASKING: &str =
    "Agents also run commands without asking: fastest, but a mistaken command runs too.";

/// What the summary calls the risky line, when agents run commands
/// without asking.
pub(crate) const RISKY_LINE: &str = "Agents run commands without asking";

/// What the risky line says of the risk.
pub(crate) const RISKY_MEANING: &str = "Fastest, but a mistaken command runs too. Changes still land where you can see and undo them in History.";

/// How hands-on the user wants to be.
pub(crate) const HANDS: [Choice<AutonomyLevel>; 3] = [
    Choice {
        value: AutonomyLevel::GuideMe,
        scene: None,
        title: "Ask me before most changes",
        caption: "You approve each step and see the options. Good while you get to know it.",
        meaning: "The Project Agent checks with you before it changes things.",
        warning: None,
    },
    Choice {
        value: AutonomyLevel::Balanced,
        scene: None,
        title: "Ask about big decisions only",
        caption: "It handles routine choices and checks in on the ones that matter.",
        meaning: "The Project Agent makes small choices itself and asks about the ones that \
                  matter.",
        warning: None,
    },
    Choice {
        value: AutonomyLevel::Autonomous,
        scene: None,
        title: "Just get it done, and show me what changed",
        caption: "It works on its own; you review the changes after. Decisions that are hard to \
                  undo are still yours.",
        meaning: "The Project Agent works on its own and shows you what changed.",
        warning: Some(RUNS_WITHOUT_ASKING),
    },
];

/// What to see while agents work.
pub(crate) const WATCH: [Choice<AgentView>; 3] = [
    Choice {
        value: AgentView::Results,
        scene: None,
        title: "Just the results",
        caption: "A quiet window while agents work. You see what changed when they finish.",
        meaning: "Quiet while agents work; you see the results when they finish.",
        warning: None,
    },
    Choice {
        value: AgentView::Progress,
        scene: None,
        title: "Progress as it happens",
        caption: "What is running, how far along it is, and how busy things are.",
        meaning: "You see what is running and how far along it is.",
        warning: None,
    },
    Choice {
        value: AgentView::Everything,
        scene: None,
        title: "Everything, including the agent’s reasoning",
        caption: "Live progress, who is working, and the Project Agent’s thinking, open as it \
                  goes.",
        meaning: "Live progress, who is working, and the agent’s reasoning, open as it thinks.",
        warning: None,
    },
];

/// How PolyWright looks.
pub(crate) const LOOKS: [Choice<Appearance>; 3] = [
    Choice {
        value: Appearance::Light,
        scene: Some(Scene::Light),
        title: "Light",
        caption: "Bright and airy, day and night.",
        meaning: "PolyWright stays light.",
        warning: None,
    },
    Choice {
        value: Appearance::Dark,
        scene: Some(Scene::Dark),
        title: "Dark",
        caption: "Easy on the eyes, day and night.",
        meaning: "PolyWright stays dark.",
        warning: None,
    },
    Choice {
        value: Appearance::System,
        scene: Some(Scene::System),
        title: "Match my system",
        caption: "Light or dark, as your computer is.",
        meaning: "PolyWright follows your computer’s light or dark setting.",
        warning: None,
    },
];

/// Whether the background chime plays.
pub(crate) const SOUNDS: [Choice<bool>; 2] = [
    Choice {
        value: false,
        scene: Some(Scene::Quiet),
        title: "No, keep it silent",
        caption: "PolyWright never makes a sound.",
        meaning: "Everything stays silent.",
        warning: None,
    },
    Choice {
        value: true,
        scene: Some(Scene::Chime),
        title: "Yes, play a soft chime",
        caption: "Only when long work finishes while PolyWright is in the background.",
        meaning: "A soft chime when long work finishes while PolyWright is in the background.",
        warning: None,
    },
];

/// Where `value` is among `choices`, if it is chosen.
fn position<T: PartialEq + Copy>(value: Option<T>, choices: &[Choice<T>]) -> Option<usize> {
    let value = value?;
    choices.iter().position(|choice| choice.value == value)
}

/// How many choices `step` offers: none for a step that is not a question.
pub(crate) fn choices(step: Step) -> usize {
    match step {
        Step::Desk => DESKS.len(),
        Step::Hands => HANDS.len(),
        Step::Watch => WATCH.len(),
        Step::Look => LOOKS.len(),
        Step::Sound => SOUNDS.len(),
        Step::Welcome | Step::Summary | Step::Connect | Step::Done => 0,
    }
}

/// Which choice `step` has, if one is chosen.
pub(crate) fn chosen(answers: &super::onboarding::Answers, step: Step) -> Option<usize> {
    match step {
        Step::Desk => position(answers.desk, &DESKS),
        Step::Hands => position(answers.hands, &HANDS),
        Step::Watch => position(answers.watch, &WATCH),
        Step::Look => position(answers.look, &LOOKS),
        Step::Sound => position(answers.sound, &SOUNDS),
        Step::Welcome | Step::Summary | Step::Connect | Step::Done => None,
    }
}

/// Choose the `index`th answer to the question shown. The look applies at
/// once, so the user sees it.
pub(crate) fn choose(flow: &mut Onboarding, prefs: &mut Prefs, index: usize) {
    let answers = &mut flow.answers;
    match flow.step {
        Step::Desk => answers.desk = Some(DESKS[index].value),
        Step::Hands => {
            let level = HANDS[index].value;
            answers.hands = Some(level);
            answers.run_without_asking = Some(level == AutonomyLevel::Autonomous);
        }
        Step::Watch => answers.watch = Some(WATCH[index].value),
        Step::Look => {
            answers.look = Some(LOOKS[index].value);
            prefs.appearance = LOOKS[index].value;
        }
        Step::Sound => answers.sound = Some(SOUNDS[index].value),
        Step::Welcome | Step::Summary | Step::Connect | Step::Done => {}
    }
}

/// Draw the step shown.
pub(crate) fn show(ui: &mut Ui, flow: &mut Onboarding, ctx: &mut Ctx<'_>, out: &mut Out) {
    match flow.step {
        Step::Welcome => welcome(ui, flow, ctx, out),
        Step::Desk | Step::Hands | Step::Watch | Step::Look | Step::Sound => {
            question(ui, flow, ctx, out);
        }
        Step::Summary => summary(ui, flow),
        Step::Connect => connect(ui, ctx),
        Step::Done => done(ui, flow, ctx, out),
    }
}

/// Space above content of `height` that centers it in what is left.
fn center(ui: &mut Ui, height: f32) {
    ui.add_space(((ui.available_height() - height) / 2.0).max(space::S32));
}

/// Hello: the mark, what PolyWright is, and the three desks to come.
fn welcome(ui: &mut Ui, flow: &mut Onboarding, ctx: &mut Ctx<'_>, out: &mut Out) {
    let p = colors(ui);
    center(ui, 470.0);
    ui.vertical_centered(|ui| {
        icons::logo(ui, 72.0);
        ui.add_space(space::S24);
        ui.label(Text::Display.color("Welcome to PolyWright", p.text));
        ui.add_space(space::S8);
        let tagline = "An agentic environment that builds the workspace around your product.";
        ui.label(Text::Body.color(tagline, p.text_secondary));
        ui.add_space(space::S32);
        teaser(ui);
        ui.add_space(space::S32);
        let note = "A few quick questions so PolyWright fits the way you work. About two minutes.";
        ui.label(Text::Callout.color(note, p.text_tertiary));
        ui.add_space(space::S16);
        let start = Button::primary("Get started")
            .trailing_icon(Icon::ArrowRight)
            .size(Size::Large)
            .min_width(180.0)
            .show(ui);
        if start.clicked() {
            primary(flow, ctx, out);
        }
    });
}

/// The three desks, small, in a row.
fn teaser(ui: &mut Ui) {
    let (w, h, gap) = (150.0, 94.0, space::S12);
    let width = 3.0 * w + 2.0 * gap;
    let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    for (i, desk) in DESKS.iter().enumerate() {
        let left = rect.left() + i as f32 * (w + gap);
        let at = Rect::from_min_size(egui::pos2(left, rect.top()), vec2(w, h));
        illustrations::paint(ui.painter(), at, desk.scene.unwrap_or(Scene::Balanced));
    }
}

/// A question's words: which part of setup, the question and a line.
fn heading(ui: &mut Ui, label: &str, title: &str, subtitle: &str) {
    let p = colors(ui);
    // Roomy in a tall window, tighter in a short one.
    ui.add_space((ui.available_height() * 0.06).clamp(space::S16, space::S40));
    section_label(ui, label);
    ui.add_space(space::S12);
    ui.add(egui::Label::new(Text::Display.color(title, p.text)).wrap());
    ui.add_space(space::S8);
    ui.add(egui::Label::new(Text::Body.color(subtitle, p.text_secondary)).wrap());
    ui.add_space(space::S32);
}

/// A question and its choices.
fn question(ui: &mut Ui, flow: &mut Onboarding, ctx: &mut Ctx<'_>, out: &mut Out) {
    let number = Step::QUESTIONS
        .iter()
        .position(|step| *step == flow.step)
        .unwrap_or_default();
    let label = format!(
        "Make PolyWright yours · {} of {}",
        number + 1,
        Step::QUESTIONS.len()
    );
    let (title, subtitle) = words(flow.step);
    heading(ui, &label, title, subtitle);
    let picked = match flow.step {
        Step::Desk => pictures(ui, &DESKS, chosen(&flow.answers, flow.step)),
        Step::Look => pictures(ui, &LOOKS, chosen(&flow.answers, flow.step)),
        Step::Hands => rows(ui, &HANDS, chosen(&flow.answers, flow.step)),
        Step::Watch => rows(ui, &WATCH, chosen(&flow.answers, flow.step)),
        _ => rows(ui, &SOUNDS, chosen(&flow.answers, flow.step)),
    };
    if let Some(index) = picked {
        choose(flow, ctx.prefs, index);
    }
    if flow.step == Step::Sound {
        ui.add_space(space::S16);
        let preview = Button::secondary("Play a preview")
            .size(Size::Small)
            .name("Play the chime")
            .show(ui);
        out.preview = preview.clicked();
    }
}

/// A question's title and the line under it.
fn words(step: Step) -> (&'static str, &'static str) {
    match step {
        Step::Desk => (
            "Which desk feels most like yours?",
            "This sets how much PolyWright shows at once. You can change it later in Settings.",
        ),
        Step::Hands => (
            "How much should the Project Agent check with you before acting?",
            "Decisions that are hard to undo are always yours, whichever you pick.",
        ),
        Step::Watch => (
            "What do you want to see while agents work?",
            "Agents can work for a while. Choose how much of it you want to follow.",
        ),
        Step::Look => (
            "How should PolyWright look?",
            "It changes as you choose, so you can see.",
        ),
        _ => (
            "Play a soft sound when long work finishes in the background?",
            "Everything else is always silent: no clicks, no beeps.",
        ),
    }
}

/// Choices as a row of pictures. Returns the one clicked.
fn pictures<T>(ui: &mut Ui, choices: &[Choice<T>], selected: Option<usize>) -> Option<usize> {
    let gap = space::S16;
    let count = choices.len() as f32;
    let width = ((ui.available_width() - gap * (count - 1.0)) / count).floor();
    let art = ((width - 2.0 * space::S8) * 0.625).round();
    let mut clicked = None;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (index, choice) in choices.iter().enumerate() {
            let scene = choice.scene.unwrap_or(Scene::Balanced);
            let picture = Picture {
                title: choice.title,
                caption: choice.caption,
                selected: selected == Some(index),
                name: choice.title,
            };
            let response = ui
                .allocate_ui_with_layout(vec2(width, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(width);
                    picture_choice(ui, picture, art, &|painter, rect| {
                        illustrations::paint(painter, rect, scene);
                    })
                })
                .inner;
            if response.clicked() {
                clicked = Some(index);
            }
        }
    });
    clicked
}

/// Choices as rows, each explained. Returns the one clicked.
fn rows<T>(ui: &mut Ui, choices: &[Choice<T>], selected: Option<usize>) -> Option<usize> {
    let mut clicked = None;
    for (index, choice) in choices.iter().enumerate() {
        let chosen = selected == Some(index);
        let response = row(ui, choice.title, choice.caption, choice.warning, chosen);
        if response.clicked() {
            clicked = Some(index);
        }
        ui.add_space(space::S8);
    }
    clicked
}

/// One choice's row, `title` over `caption`, flagged with its `warning`
/// when it has one. Kept out of [`rows`] so every kind of choice draws
/// through the same code.
fn row(
    ui: &mut Ui,
    title: &str,
    caption: &str,
    warning: Option<&str>,
    chosen: bool,
) -> egui::Response {
    match warning {
        Some(warning) => warned_option_row(ui, title, caption, warning, chosen, title),
        None => option_row(ui, title, caption, chosen, title),
    }
}

/// One line of the summary: a picture or mark, what it is about, the
/// answer and what it means, and Change.
struct Line {
    /// What the line is about, such as "Your desk".
    about: &'static str,
    /// The answer's name.
    answer: &'static str,
    /// What it means.
    meaning: &'static str,
    /// Its picture, or `None` for the risky line's warning mark.
    scene: Option<Scene>,
    /// The question to go back to.
    step: Step,
}

/// The summary's lines, from the answers.
fn lines(flow: &Onboarding) -> Vec<Line> {
    let answers = &flow.answers;
    let line = |about, step, choice: (&'static str, &'static str, Option<Scene>), scene| Line {
        about,
        answer: choice.0,
        meaning: choice.1,
        scene: Some(choice.2.unwrap_or(scene)),
        step,
    };
    let mut lines = vec![
        line(
            "Your desk",
            Step::Desk,
            pick(&DESKS, answers.desk),
            Scene::Balanced,
        ),
        line(
            "The Project Agent",
            Step::Hands,
            pick(&HANDS, answers.hands),
            Scene::Agent,
        ),
        line(
            "While agents work",
            Step::Watch,
            pick(&WATCH, answers.watch),
            Scene::Activity,
        ),
        line(
            "Look",
            Step::Look,
            pick(&LOOKS, answers.look),
            Scene::System,
        ),
        line(
            "Sound",
            Step::Sound,
            pick(&SOUNDS, answers.sound),
            Scene::Quiet,
        ),
    ];
    if answers.runs_without_asking() {
        lines.insert(
            2,
            Line {
                about: "Commands",
                answer: RISKY_LINE,
                meaning: RISKY_MEANING,
                scene: None,
                step: Step::Hands,
            },
        );
    }
    lines
}

/// The chosen answer's name, meaning and picture; the default's when none
/// is chosen.
fn pick<T: PartialEq + Copy + Default>(
    choices: &[Choice<T>],
    value: Option<T>,
) -> (&'static str, &'static str, Option<Scene>) {
    let value = value.unwrap_or_default();
    let choice = choices
        .iter()
        .find(|choice| choice.value == value)
        .unwrap_or(&choices[0]);
    (choice.title, choice.meaning, choice.scene)
}

/// What was decided, each with Change.
fn summary(ui: &mut Ui, flow: &mut Onboarding) {
    heading(
        ui,
        "Make PolyWright yours",
        "Here’s your PolyWright",
        "This is what your answers set up. Keep it, change any part, or view all settings to \
         fine-tune it.",
    );
    let mut change = None;
    let opts = CardOpts {
        padding: 0.0,
        ..CardOpts::default()
    };
    let lines = lines(flow);
    card(ui, opts, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (index, line) in lines.iter().enumerate() {
            if index > 0 {
                crate::views::settings_view::row_divider(ui);
            }
            if summary_line(ui, line) {
                change = Some(line.step);
            }
        }
    });
    if let Some(step) = change {
        flow.change(step);
    }
}

/// One line of the summary. Returns whether Change was clicked.
fn summary_line(ui: &mut Ui, line: &Line) -> bool {
    let p = colors(ui);
    let mut change = false;
    let risky = line.scene.is_none();
    let fill = if risky {
        p.warning_subtle
    } else {
        egui::Color32::TRANSPARENT
    };
    egui::Frame::NONE
        .fill(fill)
        .inner_margin(egui::Margin::symmetric(space::S16 as i8, space::S12 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S16;
                let (rect, _) = ui.allocate_exact_size(vec2(80.0, 50.0), Sense::hover());
                match line.scene {
                    Some(scene) => illustrations::paint(ui.painter(), rect, scene),
                    None => warning_mark(ui, rect),
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    change = link(ui, "Change")
                        .on_hover_text(format!("Change: {}", line.about))
                        .clicked();
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = space::S2;
                        let (about, meaning) = if risky {
                            (p.tone(Tone::Warning), p.text)
                        } else {
                            (p.text_tertiary, p.text_secondary)
                        };
                        ui.label(Text::Label.color(line.about, about));
                        ui.label(Text::BodyStrong.color(line.answer, p.text));
                        let meaning = Text::Callout.color(line.meaning, meaning);
                        ui.add(egui::Label::new(meaning).wrap());
                    });
                });
            });
        });
    change
}

/// The risky line's mark, in the place of a picture: a warning sign on a
/// warm tile.
fn warning_mark(ui: &Ui, rect: Rect) {
    let p = colors(ui);
    let tile = Rect::from_center_size(rect.center(), vec2(40.0, 40.0));
    ui.painter().rect_filled(tile, radius::CARD, p.overlay);
    let mark = Rect::from_center_size(rect.center(), vec2(22.0, 22.0));
    icons::paint(ui.painter(), mark, Icon::Warning, p.tone(Tone::Warning));
}

/// "Get connected": the model's key, and the task runner when it needs
/// the user.
fn connect(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let runner = ctx.connect.show_runner || !connect::runner_found(ctx.setup);
    ctx.connect.show_runner = runner;
    let subtitle = if runner {
        "PolyWright needs a model to talk with you, and specialists need the task runner to make \
         changes."
    } else {
        "Connect a model so the Project Agent can talk with you."
    };
    heading(ui, "Get connected", "Almost there", subtitle);
    if let Some(why) = ctx.refusal {
        problem(ui, why);
        ui.add_space(space::S12);
    }
    let mut cards = ConnectCtx {
        setup: ctx.setup,
        state: ctx.connect,
        prefs: ctx.prefs,
        launcher: ctx.launcher,
        now: ctx.now,
    };
    connect::model_card(ui, &mut cards);
    connect::specialists_card(ui, &mut cards);
    if runner {
        ui.add_space(space::S12);
        connect::runner_card(ui, &mut cards);
    }
}

/// All set.
fn done(ui: &mut Ui, flow: &mut Onboarding, ctx: &mut Ctx<'_>, out: &mut Out) {
    let p = colors(ui);
    center(ui, 260.0);
    ui.vertical_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(72.0, 72.0), Sense::hover());
        ui.painter()
            .rect_filled(rect, radius::DIALOG + 4, p.tone_subtle(Tone::Success));
        let mark = Rect::from_center_size(rect.center(), vec2(36.0, 36.0));
        icons::paint(ui.painter(), mark, Icon::Check, p.success);
        ui.add_space(space::S24);
        ui.label(Text::Display.color("You’re all set", p.text));
        ui.add_space(space::S8);
        let (line, button) = if flow.first_run {
            (
                "PolyWright is ready. Start a project, or open one you already have.",
                "Start using PolyWright",
            )
        } else {
            ("Your settings are saved.", "Done")
        };
        ui.label(Text::Body.color(line, p.text_secondary));
        ui.add_space(space::S32);
        let go = Button::primary(button)
            .size(Size::Large)
            .min_width(200.0)
            .show(ui);
        if go.clicked() {
            primary(flow, ctx, out);
        }
    });
}
