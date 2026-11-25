//! The agents a live run's creator designed (run 15's hop game, kept as
//! `polywright_testkit::projects::hop_run15`), each saved into a project
//! and dispatched the way the Project Agent dispatches one, through the
//! real launch: the fake backend resolves it as Leviath would, so a design
//! the launch sends something it does not take, or that Leviath's reader
//! does not take, fails to start here.

use polywright_testkit::projects::hop_run15;

/// The five designs, as the run saved them: each agent's id and its
/// file, the composer first.
pub(crate) fn designs() -> Vec<(String, String)> {
    let dir = hop_run15().join(".polywright/agents");
    let mut designs: Vec<(String, String)> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .map(|path| {
            let id = path.file_stem().unwrap().to_string_lossy().into_owned();
            (id, std::fs::read_to_string(&path).unwrap())
        })
        .collect();
    designs.sort();
    assert_eq!(
        designs
            .iter()
            .map(|(id, _)| id.as_str())
            .collect::<Vec<_>>(),
        [
            "composer",
            "godot-developer",
            "level-designer",
            "sound-designer",
            "sprite-artist",
        ]
    );
    designs
}

/// Nothing of the run's machine came along with the designs.
#[test]
fn the_designs_carry_nothing_of_the_machine_they_were_made_on() {
    for (id, text) in designs() {
        for secret in ["/Users/", "api_key", "API_KEY", "token=", "sk-"] {
            assert!(!text.contains(secret), "{id} holds {secret}");
        }
    }
}
