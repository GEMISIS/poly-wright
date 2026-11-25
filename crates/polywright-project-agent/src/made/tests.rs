//! Routing what a stage's model makes to where PolyWright reads it back.

use polywright_context::testing::Seed;
use polywright_core::task::MADE_REGION;

use super::*;

#[test]
fn a_sound_s_or_clip_s_length_is_sent_to_the_stage_that_makes_it_in_whole_seconds() {
    let mut graph = json!({"stages": [
        // Its own settings stay; a baked-in length gives way to the spec's.
        {"name": "music", "tools": [], "output_routing": {"audio/*": MADE_REGION},
         "model": {"models": [{"model": "lyria-3-clip-preview"}],
                   "params": {"extra": {"duration": 4, "voice": "verse"}}}},
        {"name": "film", "mode": "output", "tools": ["submit_output"],
         "model": {"models": [{"model": "veo-3"}]},
         "output_routing": {"video/*": "clips"}},
        {"name": "draw", "tools": [], "output_routing": {"image/*": MADE_REGION},
         "model": {"models": [{"model": "brush-1"}]}},
        {"name": "brief", "tools": ["context_write"],
         "model": {"models": [{"model": "muse-spark-1.3"}]}},
    ]});
    let registry = MimeRegistry::builtin();
    let takes = |model: &str| model != "brush-1";
    assert_eq!(
        set_length(&mut graph, &registry, 60.4, &takes),
        ["music", "film"]
    );
    assert_eq!(
        graph["stages"][0]["model"]["params"]["extra"],
        json!({"duration": 61.0, "voice": "verse"})
    );
    assert_eq!(
        graph["stages"][1]["model"]["params"]["extra"][DURATION],
        json!(61.0)
    );
    assert_eq!(graph["stages"][2]["model"]["params"], Value::Null);
    assert_eq!(graph["stages"][3]["model"]["params"], Value::Null);
    // Never under a second: a provider refuses nothing, which is its own
    // default length.
    assert_eq!(
        set_length(&mut graph, &registry, 0.3, &takes),
        ["music", "film"]
    );
    assert_eq!(
        graph["stages"][1]["model"]["params"]["extra"][DURATION],
        json!(1.0)
    );
    // A stage whose first model isn't known to take it is sent none, and
    // one that names no model is sent none.
    let mut graph = json!({"stages": [
        {"name": "music", "tools": [], "output_routing": {"audio/*": MADE_REGION},
         "model": {"models": [{"model": "lyria-3-clip-preview"}]}},
        {"name": "film", "tools": [], "output_routing": {"video/*": MADE_REGION}},
    ]});
    let nothing = |_: &str| false;
    assert_eq!(
        set_length(&mut graph, &registry, 60.0, &nothing),
        Vec::<String>::new()
    );
    let anything = |_: &str| true;
    assert_eq!(
        set_length(&mut graph, &registry, 60.0, &anything),
        ["music"]
    );
}

/// A song kind whose music asks `spec`.
fn song(spec: &str) -> polywright_core::kind::KindDef {
    let kind = format!(
        "id = \"song\"\nname = \"Song\"\ndescription = \"A song.\"\n[[parts]]\nname = \
         \"music\"\naccepts = [\"audio/*\"]\ndescription = \"It.\"\ncontract = \"audio@1\"\n\
         spec = {spec}\n"
    );
    toml::from_str(&kind).unwrap()
}

#[test]
fn a_task_s_length_is_its_target_s_spec_and_nothing_without_one() {
    let unit = crate::tests::support::Rig::new(Vec::new()).unit();
    unit.rig
        .store
        .inner
        .save_kind(&song("{ seconds = 30 }"))
        .unwrap();
    let length = |target: Option<&str>| unit.service.spec_length(target, None);
    assert_eq!(length(Some("song/a")), Some(30.0));
    assert_eq!(length(None), None);
    assert_eq!(length(Some("no key")), None);
    assert_eq!(length(Some("ghost/a")), None);
    // Sent to the stage that makes it, the models' parameters read or not.
    let mut graph = json!({"stages": [
        {"name": "music", "tools": [], "output_routing": {"audio/*": "made"},
         "model": {"models": [{"model": "lyria-3-clip-preview"}]}},
    ]});
    unit.rig.backend.fail.set("model_parameters");
    let sent = unit.service.length_to((Some("song/a"), None), &mut graph);
    assert_eq!(sent, Vec::<String>::new());
    // A spec its item's own values break says no length.
    let mut odd = polywright_core::item::ItemRecord::new(
        polywright_core::kind::KindId::new("song").unwrap(),
        polywright_core::ItemId("a".to_owned()),
    );
    odd.fields.insert("seconds".to_owned(), json!("long"));
    unit.rig.store.inner.save_item(&odd).unwrap();
    assert_eq!(length(Some("song/a")), None);
    // Nor does a project whose kinds can't be read.
    unit.rig.store.fail.set("load_kinds");
    assert_eq!(length(Some("song/a")), None);
}
