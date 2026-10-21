//! Tool call helpers.

use super::*;
use crate::tests::support::catalog;

#[test]
fn an_unknown_tool_lists_the_ones_the_agent_has() {
    let catalog = catalog();
    assert_eq!(
        unknown_tool("fly", &catalog.project_creator),
        "There is no tool called \"fly\". The tools you can call are: ask_user, \
         propose_project, read_file, list_dir, check_environment, check_capability, propose_version_control."
    );
}
