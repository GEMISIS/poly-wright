//! Old agents brought to the new kind of agent: the Agents page's card for
//! every one PolyWright can convert, and an agent's own note that updates
//! it, recreates it through the Project Agent, or goes back.

use polywright_core::agent_page::{AgentPage, AgentPageEvent};
use polywright_core::specialist::{AgentSummary, AgentUpdate};
use polywright_core::{Command, Event, Subject};
use polywright_testkit::tracing_guard;

use super::Rig;
use crate::tests::fixtures::{agent, agent_page, video_maker};
use crate::views::agents::update::{ALL_NOTE, CANT_RUN, UPDATED, all_title, recreate_ask};

/// `agent` offered to be converted.
fn convertible(id: &str, name: &str) -> AgentSummary {
    AgentSummary {
        update: Some(AgentUpdate::Convert {
            block: "polywright-make-image".to_owned(),
            makes: "frame.picture".to_owned(),
        }),
        ..agent(id, name)
    }
}

/// A loaded project on the Agents page listing `list`.
fn listing(list: Vec<AgentSummary>) -> Rig {
    let mut rig = Rig::new().loaded();
    rig.show("Agents");
    rig.commands();
    rig.emit(Event::Agents(list));
    rig.harness.run();
    rig
}

#[test]
fn the_agents_page_offers_every_agent_it_can_convert_on_one_click() {
    let _trace = tracing_guard();
    let recreate = AgentSummary {
        update: Some(AgentUpdate::Recreate {
            why: "it makes more than one piece".to_owned(),
        }),
        ..agent("sprites", "Sprite artist")
    };
    let mut rig = listing(vec![
        convertible("storyboard", "Storyboard artist"),
        recreate,
        convertible("reference", "Reference artist"),
        agent("level", "Level designer"),
    ]);
    assert!(rig.has_label(&all_title(2)));
    assert!(rig.has_label(ALL_NOTE));
    // Each old one says on its card that it can't run; the others don't.
    assert!(rig.has_label(CANT_RUN));
    rig.click("Update all 2");
    assert_eq!(
        rig.commands(),
        [Command::UpdateAgents(vec![
            "storyboard".to_owned(),
            "reference".to_owned()
        ])]
    );
    // Its pending state shows at once, until the list comes back.
    assert!(rig.has_label("Updating…"));
    rig.emit(Event::Agents(vec![agent(
        "storyboard",
        "Storyboard artist",
    )]));
    rig.harness.run();
    assert!(!rig.has_label("Updating…"));
    assert!(!rig.has_label(&all_title(1)));
}

#[test]
fn one_agent_to_convert_is_offered_alone_and_a_refusal_clears_its_pending_state() {
    let _trace = tracing_guard();
    let mut rig = listing(vec![convertible("storyboard", "Storyboard artist")]);
    assert!(rig.has_label(&all_title(1)));
    rig.click("Update it");
    assert_eq!(
        rig.commands(),
        [Command::UpdateAgents(vec!["storyboard".to_owned()])]
    );
    assert!(rig.has_label("Updating…"));
    rig.emit(Event::Refused {
        subject: Subject::Settings,
        message: "The Storyboard artist agent wasn't updated.".to_owned(),
    });
    rig.harness.run();
    assert!(!rig.has_label("Updating…"));
    assert!(rig.has_label("Update it"));
}

/// A loaded project on the video maker's page, read with `update`.
fn on_page(update: Option<AgentUpdate>) -> Rig {
    let mut rig = listing(vec![agent("video-maker", "Video maker")]);
    rig.click("Open Video maker");
    let mut page: AgentPage = agent_page(video_maker());
    page.summary.update = update;
    rig.emit(Event::AgentPage(AgentPageEvent::Loaded(Box::new(page))));
    rig.harness.run();
    rig.commands();
    rig
}

#[test]
fn an_agent_s_page_says_what_it_becomes_and_updates_it() {
    let _trace = tracing_guard();
    let mut rig = on_page(Some(AgentUpdate::Convert {
        block: "polywright-make-video".to_owned(),
        makes: "post.video".to_owned(),
    }));
    assert!(rig.has_label("This agent can't run until it's updated"));
    assert!(rig.has_label(
        "It was saved in the old format, which no longer runs. Updating it makes it a hookup \
         of polywright-make-video that makes post.video, with what it is for as its \
         instructions. Its old file is kept, so you can go back here."
    ));
    rig.click("Update it: Video maker");
    assert_eq!(
        rig.commands(),
        [Command::UpdateAgents(vec!["video-maker".to_owned()])]
    );
    assert!(rig.has_label("Updating…"));
}

#[test]
fn an_agent_that_can_t_be_converted_is_recreated_through_the_project_agent() {
    let _trace = tracing_guard();
    let mut rig = on_page(Some(AgentUpdate::Recreate {
        why: "it makes more than one piece".to_owned(),
    }));
    assert!(rig.has_label("This agent can't run until it's recreated"));
    assert!(rig.has_label(
        "It was saved in the old format, which no longer runs, and PolyWright can't update it \
         by itself, because it makes more than one piece. Recreate asks the Project Agent to \
         set it up again as the new kind of agent from what it is for; this one stays until \
         you remove it."
    ));
    rig.click("Recreate: Video maker");
    let ui_state = &rig.project_screen().ui_state;
    assert!(ui_state.drawer_open);
    let listed = AgentSummary {
        description: "Makes one short vertical video for a post.".to_owned(),
        ..agent("video-maker", "Video maker")
    };
    assert_eq!(ui_state.composer, recreate_ask(&listed));
    assert!(
        ui_state
            .composer
            .contains("one agent for each piece it makes")
    );
    assert!(rig.commands().is_empty(), "the user sends it");
}

#[test]
fn an_updated_agent_s_page_goes_back_on_one_click() {
    let _trace = tracing_guard();
    let mut rig = on_page(Some(AgentUpdate::Undo));
    assert!(rig.has_label(UPDATED));
    rig.click("Go back: Video maker");
    assert_eq!(
        rig.commands(),
        [Command::UndoAgentUpdate("video-maker".to_owned())]
    );
    assert!(rig.has_label("Updating…"));
}

#[test]
fn a_page_with_nothing_to_update_says_nothing_of_it() {
    let _trace = tracing_guard();
    let rig = on_page(None);
    assert!(!rig.has_label(UPDATED));
    assert!(!rig.has_label("This agent can't run until it's updated"));
}
