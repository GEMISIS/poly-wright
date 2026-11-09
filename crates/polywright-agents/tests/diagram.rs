//! The agent graphs' Markdown is well formed, and `cargo xtask agents`
//! writes it where `POLYWRIGHT_WRITE_DIAGRAMS` says.

use polywright_agents::diagram::{agents, markdown};
use polywright_core::capability::roles::{self, Role};

#[test]
fn every_stage_appears_once_and_every_role_list_is_the_tables() {
    let doc = markdown();
    for agent in agents() {
        let section = doc
            .split("\n## ")
            .find(|part| part.starts_with(&format!("{}\n", agent.name)))
            .unwrap_or_else(|| panic!("no section for {}", agent.name));
        let section = section.split("\n## ").next().unwrap();
        for stage in agent.graph["stages"].as_array().unwrap() {
            let name = stage["name"].as_str().unwrap();
            let rows = section
                .lines()
                .filter(|line| line.starts_with(&format!("| {name} |")))
                .count();
            assert_eq!(rows, 1, "{} stage {name}", agent.name);
            assert!(
                section.contains(&format!("\"{name}<br/>")),
                "{} draws {name}",
                agent.name
            );
        }
    }
    for role in Role::ALL {
        let list = roles::table().names(role);
        let line = list
            .iter()
            .enumerate()
            .map(|(rank, id)| format!("{}. {id}", rank + 1))
            .collect::<Vec<_>>()
            .join(" → ");
        assert!(doc.contains(&line), "{} list", role.word());
    }
}

/// Writes the Markdown to the file `POLYWRIGHT_WRITE_DIAGRAMS` names, when
/// it is set (`cargo xtask agents`).
#[test]
fn the_markdown_is_written_when_asked() {
    if let Some(path) = std::env::var_os("POLYWRIGHT_WRITE_DIAGRAMS") {
        let path = std::path::PathBuf::from(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, markdown()).unwrap();
    }
}
