//! What a change of an animated part is said to cost before it runs.

use polywright_context::testing::Seed as _;
use polywright_core::item::ItemKey;
use polywright_core::kind::animation::job::AnimationAsk;
use polywright_core::store::StateStore as _;

use super::*;
use crate::tests::animation::{animated_kinds, animator, knight_sheet};
use crate::tests::kinds::{handing, with_story};
use crate::tests::support::*;

/// A unit whose knight has a key pose, an idle of two frames and a walk of
/// three, kept as a sheet, and whose hero animator makes it.
fn knight() -> Unit {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    for kind in animated_kinds() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    rig.store.inner.save_specialist(&animator("hero")).unwrap();
    let (knight, _) = knight_sheet(&rig.project.root, [0, 0, 255, 255]);
    rig.store.inner.save_item(&knight).unwrap();
    rig.unit()
}

/// The animator's dispatch on the knight, asking `animation`.
fn args(animation: Option<AnimationAsk>) -> DispatchArgs {
    DispatchArgs {
        animation,
        slot: Some("sprite".to_owned()),
        ..handing("hero-animator", &[], Some("hero/knight"))
    }
}

fn change(state: Option<&str>, frame: Option<u32>) -> Option<AnimationAsk> {
    Some(AnimationAsk {
        state: state.map(str::to_owned),
        frame,
        change: true,
        ..AnimationAsk::default()
    })
}

#[test]
fn the_approval_of_a_change_says_how_many_pictures_it_redraws() {
    let unit = knight();
    let asked = |args: &DispatchArgs| unit.service.question_for(args).prompt;
    assert!(
        asked(&args(change(None, None))).ends_with(
            "\n\nThis change redraws 6 pictures, each paid for: its key pose, then each of the 5 \
             frames it changes."
        ),
        "{}",
        asked(&args(change(None, None)))
    );
    assert!(asked(&args(change(Some("walk"), None))).ends_with(
        "This change redraws 3 pictures, each paid for: each of the 3 frames it changes."
    ));
    assert!(
        asked(&args(change(Some("walk"), Some(2))))
            .ends_with("This change redraws 1 picture, paid for: the one frame it changes.")
    );
    // With no slot named, the target's animated part is the one.
    let mut bare = args(change(None, None));
    bare.slot = None;
    assert!(asked(&bare).contains("redraws 6 pictures"));
    // A remake, or a change that can't be planned, adds nothing: the
    // dispatch itself says why it can't run.
    for other in [
        args(None),
        args(change(Some("fly"), None)),
        DispatchArgs {
            target: Some("hero/nobody".to_owned()),
            ..args(change(None, None))
        },
        DispatchArgs {
            slot: Some("icon".to_owned()),
            ..args(change(None, None))
        },
        DispatchArgs {
            target: None,
            ..args(change(None, None))
        },
        DispatchArgs {
            target: Some("not a key".to_owned()),
            ..args(change(None, None))
        },
    ] {
        assert_eq!(asked(&other), dispatch_question(&other).prompt);
    }
    // An item whose own spec doesn't read, or kinds that can't be read,
    // add nothing either.
    let key = ItemKey::parse("hero/knight").unwrap();
    let mut odd = unit.service.item(&key).unwrap().unwrap();
    odd.fields
        .insert("states".to_owned(), serde_json::json!("walk"));
    unit.rig.store.inner.save_item(&odd).unwrap();
    let whole = args(change(None, None));
    assert_eq!(asked(&whole), dispatch_question(&whole).prompt);
    unit.rig.store.fail.set("load_kinds");
    assert_eq!(asked(&whole), dispatch_question(&whole).prompt);
}

#[test]
fn an_item_of_a_kind_the_project_no_longer_has_is_no_change() {
    let unit = knight();
    let ghost = crate::tests::kinds::item("ghost/casper");
    unit.rig.store.inner.save_item(&ghost).unwrap();
    let args = DispatchArgs {
        target: Some("ghost/casper".to_owned()),
        ..args(change(None, None))
    };
    assert_eq!(unit.service.change_job(&args), None);
}

#[test]
fn one_frame_is_said_as_one() {
    let unit = knight();
    let job = unit.service.change_job(&args(change(None, None))).unwrap();
    let mut one = job.clone();
    one.states.truncate(1);
    one.states[0].frames.truncate(1);
    assert_eq!(
        redraws(&one),
        "redraws 2 pictures, each paid for: its key pose, then the one frame it changes"
    );
    one.states[0].frames = vec![1, 2];
    assert_eq!(
        redraws(&one),
        "redraws 3 pictures, each paid for: its key pose, then each of the 2 frames it changes"
    );
}

/// A kind with two animated parts: a body of two idle frames, then an
/// aura of four glow frames.
const DUO: &str = r#"
id = "duo"
name = "Duo"
[[parts]]
name = "body"
accepts = ["image/*"]
contract = "sprite_animation@1"
[parts.spec]
frame_size = "4x4"
states = [{ name = "idle", frames = 2 }]
[[parts]]
name = "aura"
accepts = ["image/*"]
contract = "sprite_animation@1"
[parts.spec]
frame_size = "4x4"
states = [{ name = "glow", frames = 4 }]
"#;

#[test]
fn the_count_asked_about_is_of_the_part_the_run_redraws() {
    use polywright_core::kind::animation::files::{self, Animation, Strip};
    let unit = knight();
    let duo: polywright_core::kind::KindDef = toml::from_str(DUO).unwrap();
    unit.rig.store.inner.save_kind(&duo).unwrap();
    // The agent makes the aura, the second animated part.
    let mut aura = animator("duo");
    aura.id = "aura-animator".to_owned();
    aura.produces[0].slot = Some("aura".to_owned());
    unit.rig.store.inner.save_specialist(&aura).unwrap();
    let mut pair = crate::tests::kinds::item("duo/pair");
    let catalog = polywright_core::kind::KindCatalog::with_project(vec![duo]).0;
    let layout = polywright_core::kind::Layout::new("art/duo", "{id}/{slot}.{ext}");
    let registry = leviath_core::mime::MimeRegistry::builtin();
    for (slot, state, count) in [("body", "idle", 2), ("aura", "glow", 4)] {
        let spec = catalog.slot("duo", slot).unwrap().animation().unwrap();
        let frame = || image::RgbaImage::from_pixel(4, 4, image::Rgba([9, 9, 9, 255]));
        let animation = Animation {
            key: Some(frame()),
            states: vec![Strip {
                name: state.to_owned(),
                fps: None,
                looping: true,
                frames: (0..count).map(|_| frame()).collect(),
            }],
        };
        let root = &unit.rig.project.root;
        files::write(
            root,
            &mut pair,
            (slot, &spec),
            &layout,
            &animation,
            &registry,
        )
        .unwrap();
    }
    unit.rig.store.inner.save_item(&pair).unwrap();
    let args = DispatchArgs {
        slot: None,
        ..handing("aura-animator", &[], Some("duo/pair"))
    };
    let args = DispatchArgs {
        animation: change(None, None),
        ..args
    };
    // The aura's four frames and its key pose, not the body's two.
    let asked = unit.service.question_for(&args).prompt;
    assert!(
        asked.ends_with(
            "This change redraws 5 pictures, each paid for: its key pose, then each of the 4 \
             frames it changes."
        ),
        "{asked}"
    );
}

#[test]
fn a_change_that_can_t_run_is_refused_before_it_is_asked_about() {
    let unit = knight();
    let mut none = args(change(None, None));
    none.target = None;
    let refused = unit.service.items_problem(&none).unwrap();
    assert!(refused.starts_with("A change of what an animated part has names the item"));
    assert_eq!(unit.service.change_refusal(&none), Some(refused));
    // A remake, or a change that can run, is not refused here.
    assert_eq!(unit.service.change_refusal(&args(None)), None);
    assert_eq!(unit.service.change_refusal(&args(change(None, None))), None);
    assert_eq!(unit.service.items_problem(&args(change(None, None))), None);
    // Nor is one of an agent PolyWright doesn't plan; a target that is no
    // key is refused as one.
    let mut built_in = args(change(None, None));
    built_in.specialist = "coder".to_owned();
    assert_eq!(unit.service.change_refusal(&built_in), None);
    let mut unkeyed = args(change(None, None));
    unkeyed.target = Some("not a key".to_owned());
    assert!(unit.service.change_refusal(&unkeyed).is_some());
    // An item that can't be read is said as one.
    unit.rig.store.fail.set("load_item");
    let unread = unit.service.change_refusal(&args(change(None, None)));
    assert!(
        unread
            .unwrap()
            .starts_with("PolyWright couldn't read the item hero/knight")
    );
    assert!(unit.rig.backend.started().is_empty());
}
