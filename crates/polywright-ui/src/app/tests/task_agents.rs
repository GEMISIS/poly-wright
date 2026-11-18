//! A task's Agents tree, in its details in the drawer: its runs, their
//! sub-agents and theirs at any depth, rows that open and close, what an
//! open row read and its live log, Stop on one agent, and the sub-agents
//! link on a task's card that opens the drawer at the tree.

use eframe::egui::accesskit::Role;
use polywright_core::agents::{AgentDetail, AgentNode, AgentState, AgentTree};
use polywright_core::conversation::{Message, MessageContent, Role as Who};
use polywright_core::task::TaskRecord;
use polywright_core::{Command, Event, TaskId, TaskStatus};
use polywright_testkit::tracing_guard;

use super::{Rig, startup_commands, summary};
use crate::screens::project::drawer::agents::page::{DETAILS, DOING};
use crate::screens::project::drawer::agents::{
    AGENTS, CUT, NO_OUTPUT, READING, SHOW_LESS, SHOW_MORE, STOP_AGENT_BODY, STOPPING_AGENT, UNREAD,
    stop_agent_name, stop_agent_question,
};
use crate::screens::project::drawer::tasks::BACK;
use crate::tests::fixtures::{message, ready_report, task};
use crate::views::DrawerTab;
use crate::views::task_card::{KEEP_GOING, STOP};
use egui_kittest::kittest::{NodeT, Queryable};

fn id() -> TaskId {
    TaskId("t1".to_string())
}

fn running() -> TaskRecord {
    let mut record = task(
        "t1",
        "Panels for magic",
        TaskStatus::Running {
            stage: Some("build".to_string()),
        },
    );
    record.sub_agents = 4;
    record
}

/// An agent `run` called `label` below `parent`, in `state`.
fn agent(run: &str, parent: Option<&str>, label: &str, state: AgentState) -> AgentNode {
    AgentNode {
        state,
        started_at: Some(100),
        ..AgentNode::new(run, parent, label)
    }
}

/// Planner (done), and Builder, with `build` (checking, reading) and
/// `docs` below it; `lint` below `build`, and `deep` below `lint`: four
/// levels. `build` is in `build_state`.
fn tree(build_state: AgentState) -> AgentTree {
    let mut planner = agent("p", None, "Planner", AgentState::Done);
    planner.ended_at = Some(172);
    planner.tokens = 1_200;
    let mut builder = agent("b", None, "Builder", AgentState::Waiting);
    builder.working_secs = 30;
    let mut build = agent("w1", Some("b"), "build", build_state);
    build.stage = Some("check".to_string());
    build.tool = Some("read_files".to_string());
    build.tokens = 12_300;
    build.cost_micros = Some(40_000);
    let docs = AgentNode {
        started_at: None,
        ..agent("w2", Some("b"), "docs", AgentState::Done)
    };
    let lint = agent("w3", Some("w1"), "lint", AgentState::Running);
    let deep = agent("w4", Some("w3"), "deep", AgentState::NeedsYou);
    AgentTree {
        nodes: vec![planner, builder, build, docs, lint, deep],
    }
}

fn started() -> Message {
    message(
        Who::System,
        MessageContent::TaskStarted {
            task: id(),
            specialist: "panel_designer".to_string(),
            title: "Panels for magic".to_string(),
        },
    )
}

/// A rig whose conversation opened with `messages`.
fn rig_with(messages: Vec<Message>) -> Rig {
    let mut rig = Rig::new();
    assert_eq!(rig.commands(), startup_commands(false));
    rig.answer_startup(ready_report(), messages);
    rig.emit(Event::SummaryLoaded(Ok(summary(Vec::new(), false))));
    rig.harness.run();
    rig
}

fn settle(rig: &mut Rig) {
    rig.harness.step();
    rig.harness.step();
}

/// A rig showing the running task's details, its agents as `tree` says.
fn detail(tree: AgentTree) -> Rig {
    let mut rig = rig_with(Vec::new());
    rig.emit(Event::Tasks(vec![running()]));
    rig.emit(Event::TaskAgents { task: id(), tree });
    rig.harness.run();
    let tab = super::tasks::tasks_tab(&rig);
    rig.click(&tab);
    rig.click("Panels for magic");
    rig
}

/// Whether the row `label` shows, as a tree item.
fn row_shows(rig: &Rig, label: &str) -> bool {
    rig.harness
        .query_all_by_label(label)
        .any(|node| node.accesskit_node().role() == Role::TreeItem)
}

/// Whether the row `label` is open, as screen readers hear it.
fn expanded(rig: &Rig, label: &str) -> Option<bool> {
    rig.control(label).accesskit_node().data().is_expanded()
}

fn load(run: &str) -> Command {
    Command::LoadAgentDetail {
        task: id(),
        run: run.to_string(),
    }
}

fn read(run: &str, detail: Result<AgentDetail, String>) -> Event {
    Event::AgentDetail {
        task: id(),
        run: run.to_string(),
        detail,
    }
}

/// Step until the rig has sent a command, or give up after `steps`.
fn sent_within(rig: &mut Rig, steps: usize) -> Vec<Command> {
    for _ in 0..steps {
        rig.harness.step();
        let commands = rig.commands();
        if !commands.is_empty() {
            return commands;
        }
    }
    Vec::new()
}

#[test]
fn a_task_s_agents_show_as_a_tree_nested_to_any_depth() {
    let _trace = tracing_guard();
    let mut rig = detail(tree(AgentState::Running));
    assert!(rig.has_label("AGENTS"), "{AGENTS}, as a section label");
    assert!(!rig.has_label_containing("sub-agents are helping"));
    // The task's runs; the Builder, with agents below it, starts open and
    // reads what it handed in.
    assert!(row_shows(&rig, "Planner") && row_shows(&rig, "Builder"));
    assert_eq!(expanded(&rig, "Planner"), Some(false));
    assert_eq!(expanded(&rig, "Builder"), Some(true));
    assert_eq!(rig.commands(), [load("b")]);
    assert!(row_shows(&rig, "build") && row_shows(&rig, "docs"));
    assert!(!row_shows(&rig, "lint"), "build starts closed");
    // Each row: its state, what it does, and what it and those below spent.
    assert!(rig.has_label("Checking · reading the project"));
    assert!(rig.has_label("Needs you") || rig.has_label("Running"));
    assert!(rig.has_label("5 agents · worked 30s · 12.3k tokens · $0.04"));
    assert!(
        rig.has_label("worked 0s · 1.2k tokens"),
        "the Planner's own"
    );
    assert!(rig.has_label("1m 12s"), "the Planner ran 72 seconds");

    rig.reveal_and_click("build");
    assert_eq!(expanded(&rig, "build"), Some(true));
    assert!(row_shows(&rig, "lint"));
    assert!(!row_shows(&rig, "deep"));
    rig.reveal_and_click("lint");
    assert!(row_shows(&rig, "deep"), "four levels down");
    assert_eq!(rig.commands(), [load("w1"), load("w3")]);

    rig.reveal_and_click("build");
    assert_eq!(expanded(&rig, "build"), Some(false));
    assert!(!row_shows(&rig, "lint") && !row_shows(&rig, "deep"));
    rig.reveal_and_click("Builder");
    assert!(!row_shows(&rig, "build"), "the Builder closed");
    rig.reveal_and_click("Planner");
    assert_eq!(expanded(&rig, "Planner"), Some(true));
}

#[test]
fn stop_on_a_row_asks_first_then_stops_only_that_agent() {
    let _trace = tracing_guard();
    let mut rig = detail(tree(AgentState::Running));
    rig.commands();
    assert!(
        !rig.has_label(&stop_agent_name("Builder")),
        "a run has none"
    );
    assert!(!rig.has_label(&stop_agent_name("docs")), "it ended");
    let stop = stop_agent_name("build");
    rig.reveal_and_click(&stop);
    assert!(rig.has_label(&stop_agent_question("build")));
    assert!(rig.has_label(STOP_AGENT_BODY));
    rig.click(KEEP_GOING);
    assert!(!rig.has_label(STOP_AGENT_BODY));
    assert!(rig.commands().is_empty(), "kept going");

    rig.reveal_and_click(&stop);
    rig.harness
        .query_all_by_label(STOP)
        .rfind(|node| node.accesskit_node().role() == Role::Button)
        .expect("the confirmation's button")
        .click();
    settle(&mut rig);
    let stop_build = Command::StopAgent {
        task: id(),
        run: "w1".to_string(),
    };
    assert_eq!(rig.commands(), [stop_build]);
    assert!(rig.has_label(STOPPING_AGENT));
    assert!(rig.has_label(BACK), "the task's details stay open");

    // A refusal settles it; the agent ending does too.
    rig.emit(Event::Refused {
        subject: polywright_core::Subject::Task(id()),
        message: "offline".to_string(),
    });
    settle(&mut rig);
    assert!(!rig.has_label(STOPPING_AGENT));
    rig.emit(Event::TaskAgents {
        task: id(),
        tree: tree(AgentState::Stopped),
    });
    settle(&mut rig);
    assert!(rig.has_label("Stopped"));
    assert!(!rig.has_label(&stop));
}

#[test]
fn an_open_row_tails_its_agent_s_log_while_it_works() {
    let _trace = tracing_guard();
    let mut rig = detail(tree(AgentState::Running));
    assert_eq!(rig.commands(), [load("b")]);
    assert!(rig.has_label(READING));
    // Nothing more is asked until the read is in.
    assert_eq!(sent_within(&mut rig, 8), Vec::<Command>::new());
    let long = "word ".repeat(150);
    let first = AgentDetail {
        output: Some(long.clone()),
        output_cut: true,
        log: "one\ntwo\n".to_string(),
    };
    rig.emit(read("b", Ok(first)));
    settle(&mut rig);
    assert!(!rig.has_label(READING));
    // While it works, the end of its log shows in the open.
    assert!(rig.has_label(DOING) && rig.has_label("one\ntwo"));
    assert!(rig.has_label(CUT));
    rig.reveal_and_click(SHOW_MORE);
    assert!(rig.has_label(SHOW_LESS));
    rig.reveal_and_click(SHOW_LESS);
    assert!(rig.has_label(SHOW_MORE));

    // Read again within a second, and the new lines show.
    assert_eq!(sent_within(&mut rig, 8), [load("b")]);
    let short = AgentDetail {
        output: Some("Built the roadmap.".to_string()),
        output_cut: false,
        log: "one\ntwo\n".to_string(),
    };
    rig.emit(read("b", Ok(short)));
    settle(&mut rig);
    assert!(rig.has_label("Built the roadmap."));
    assert!(!rig.has_label(SHOW_MORE) && !rig.has_label(CUT));
    rig.commands();
    let second = AgentDetail {
        output: None,
        output_cut: false,
        log: "one\ntwo\nthree\n".to_string(),
    };
    rig.emit(read("b", Ok(second)));
    // It ends meanwhile: one last read, and then no more.
    let mut done = tree(AgentState::Running);
    done.nodes[1].state = AgentState::Done;
    rig.emit(Event::TaskAgents {
        task: id(),
        tree: done,
    });
    settle(&mut rig);
    // Once it has finished, its log moves behind Details.
    assert!(!rig.has_label(DOING) && !rig.has_label("one\ntwo\nthree"));
    rig.reveal_and_click(DETAILS);
    assert!(rig.has_label("one\ntwo\nthree"));
    assert!(rig.has_label(NO_OUTPUT));
    let mut last = rig.commands();
    last.extend(sent_within(&mut rig, 8));
    assert_eq!(last, [load("b")]);
    rig.emit(read("b", Ok(AgentDetail::default())));
    settle(&mut rig);
    assert!(!rig.has_label(DETAILS), "nothing to show behind it");
    assert_eq!(sent_within(&mut rig, 8), Vec::<Command>::new());
}

#[test]
fn a_row_that_cannot_be_read_says_why() {
    let _trace = tracing_guard();
    let mut rig = detail(tree(AgentState::Running));
    rig.commands();
    rig.emit(read("b", Err("Leviath is offline".to_string())));
    settle(&mut rig);
    assert!(rig.has_label(&format!("{UNREAD}Leviath is offline")));
}

#[test]
fn the_card_s_sub_agents_link_opens_the_drawer_at_the_tree() {
    let _trace = tracing_guard();
    let mut rig = rig_with(vec![started()]);
    rig.emit(Event::TaskUpdated(Box::new(running())));
    settle(&mut rig);
    let roles: Vec<Role> = rig
        .harness
        .query_all_by_label("+4 sub-agents")
        .map(|node| node.accesskit_node().role())
        .collect();
    assert_eq!(roles, [Role::Label], "plain words until the tree is known");
    rig.emit(Event::TaskAgents {
        task: id(),
        tree: tree(AgentState::Running),
    });
    settle(&mut rig);
    assert_eq!(rig.project_screen().ui_state.drawer_tab, DrawerTab::Chat);
    rig.click("+4 sub-agents");
    rig.harness.run();
    let ui_state = &rig.project_screen().ui_state;
    assert!(ui_state.drawer_open);
    assert_eq!(ui_state.drawer_tab, DrawerTab::Tasks);
    assert_eq!(ui_state.chat.task, Some(id()));
    assert!(!ui_state.chat.agents.reveal, "it was brought into view");
    assert!(row_shows(&rig, "Builder"));

    // In the details, the header's link brings the tree into view again.
    rig.reveal_and_click("+4 sub-agents");
    assert!(!rig.project_screen().ui_state.chat.agents.reveal);

    // From the list of tasks, too.
    rig.click(BACK);
    rig.reveal_and_click("+4 sub-agents");
    rig.harness.run();
    assert_eq!(rig.project_screen().ui_state.chat.task, Some(id()));
    assert!(row_shows(&rig, "Builder"));
}
