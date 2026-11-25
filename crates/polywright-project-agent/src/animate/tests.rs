use image::RgbaImage;
use leviath_core::mime::MimeRegistry;
use polywright_core::kind::Layout;
use polywright_core::kind::animation::files::{Animation, Strip};
use polywright_core::kind::animation::job::AnimationAsk;

use super::*;
use crate::tests::animation::{animated_kinds, animator};
use crate::tests::kinds::*;
use polywright_backend::tools::DispatchArgs;
use polywright_core::item::ItemRecord;

fn catalog() -> KindCatalog {
    KindCatalog::with_project(animated_kinds()).0
}

fn asking(animation: Option<AnimationAsk>) -> DispatchArgs {
    DispatchArgs {
        animation,
        ..handing("hero-animator", &[], Some("hero/knight"))
    }
}

fn walk() -> AnimationAsk {
    AnimationAsk {
        state: Some("walk".to_owned()),
        frame: None,
        redraw: None,
        ..AnimationAsk::default()
    }
}

/// The knight, with a key pose and a walk of three frames, in `root`.
fn knight(root: &Path) -> ItemRecord {
    let mut knight = item("hero/knight");
    let catalog = catalog();
    let spec = catalog.slot("hero", "sprite").unwrap().animation().unwrap();
    let frame = || RgbaImage::new(4, 4);
    let animation = Animation {
        key: Some(frame()),
        states: vec![Strip {
            name: "walk".to_owned(),
            fps: None,
            looping: true,
            frames: vec![frame(), frame(), frame()],
        }],
    };
    let layout = Layout::new("art/heroes", "{id}/{slot}.{ext}");
    let registry = MimeRegistry::builtin();
    files::write(
        root,
        &mut knight,
        ("sprite", &spec),
        &layout,
        &animation,
        &registry,
    )
    .unwrap();
    knight
}

#[test]
fn a_job_is_planned_against_the_target_s_part_and_seeded() {
    let (root, copy) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let knight = knight(root.path());
    let mut ask = walk();
    ask.frame = Some(2);
    let at = (root.path(), copy.path());
    let job = prepare(
        &animator("hero"),
        &asking(Some(ask)),
        (&catalog(), Some(&knight.key()), Some(&knight)),
        at,
    )
    .unwrap()
    .unwrap();
    assert_eq!(job.key, KeyPose::Keep);
    assert_eq!(job.rules, "4x4 pixels, pixel art, transparent background");
    // An item whose own states break its spec can't be animated.
    let mut odd = knight.clone();
    odd.fields
        .insert("states".to_owned(), serde_json::json!("walk"));
    let refused = prepare(
        &animator("hero"),
        &asking(None),
        (&catalog(), Some(&odd.key()), Some(&odd)),
        at,
    )
    .unwrap_err()
    .to_string();
    assert!(refused.contains("/states"), "{refused}");
    assert_eq!(job.states[0].count, 3);
    assert!(copy.path().join(".pw-animation/key.png").exists());
    assert!(copy.path().join(".pw-animation/previous.png").exists());
    // Another kind's item is no target of the animation.
    let other = item("shot/opening");
    let whole = prepare(
        &animator("hero"),
        &asking(None),
        (&catalog(), Some(&other.key()), Some(&other)),
        at,
    )
    .unwrap()
    .unwrap();
    assert_eq!(whole.key, KeyPose::Draw);
    // A kind that names no rules of its own keeps the contract's: frames of
    // their size on a transparent background.
    let slime = prepare(
        &animator("slime"),
        &asking(None),
        (&catalog(), None, None),
        at,
    )
    .unwrap()
    .unwrap();
    assert_eq!(slime.rules, "4x4 pixels, transparent background");
    // An agent that makes nothing animated has no job, and a wrong ask is
    // refused.
    assert_eq!(
        prepare(&artist(), &asking(None), (&catalog(), None, None), at),
        Ok(None)
    );
    let mut wrong = walk();
    wrong.state = Some("fly".to_owned());
    assert!(
        prepare(
            &animator("hero"),
            &asking(Some(wrong)),
            (&catalog(), None, None),
            at
        )
        .is_err()
    );
}

#[test]
fn a_panel_s_remake_of_a_part_redraws_the_states_it_has() {
    // A panel's Regenerate names no states (live run 7): the knight's walk
    // is remade, never the idle its kind declares and it never had.
    let (root, copy) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let knight = knight(root.path());
    let job = prepare(
        &animator("hero"),
        &asking(None),
        (&catalog(), Some(&knight.key()), Some(&knight)),
        (root.path(), copy.path()),
    )
    .unwrap()
    .unwrap();
    let states: Vec<&str> = job.states.iter().map(|state| state.name.as_str()).collect();
    assert_eq!(states, ["walk"]);
    assert_eq!(job.key, KeyPose::Draw);
}

/// An agent that makes both `kinds`, in that order, as one illustrator
/// draws a level's background and a spell's effect.
fn of_two(kinds: [&str; 2]) -> ProjectSpecialist {
    let mut agent = animator(kinds[0]);
    agent.produces.extend(animator(kinds[1]).produces);
    agent
}

#[test]
fn a_task_aimed_at_one_kind_animates_only_that_kind() {
    let (root, copy) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let at = (root.path(), copy.path());
    let mut kinds = animated_kinds();
    kinds.extend(story_kinds());
    let catalog = KindCatalog::with_project(kinds).0;
    // A shot's frame is still: a task for one draws no hero's animation,
    // though its agent animates heroes too.
    let agent = of_two(["shot", "hero"]);
    let shot = key("shot/opening");
    let aimed = (&catalog, Some(&shot), None);
    assert_eq!(prepare(&agent, &asking(None), aimed, at), Ok(None));
    // With no target, the agent's animated kind is the job's.
    let job = prepare(&agent, &asking(None), (&catalog, None, None), at);
    assert_eq!(job.unwrap().unwrap().kind, kind("hero"));
    // Aimed at the second of two animated kinds, that one is drawn.
    let agent = of_two(["slime", "hero"]);
    let knight = key("hero/knight");
    let job = prepare(&agent, &asking(None), (&catalog, Some(&knight), None), at);
    assert_eq!(job.unwrap().unwrap().kind, kind("hero"));
}

#[test]
fn a_task_that_fills_a_still_slot_of_its_target_animates_nothing() {
    // A spell keeps a still icon and an animated effect: the icon's task
    // draws one picture, and only the effect's draws frames.
    let (root, copy) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let at = (root.path(), copy.path());
    let spell: polywright_core::kind::KindDef = toml::from_str(
        "id = \"spell\"\nname = \"Spell\"\n[[parts]]\nname = \"icon\"\naccepts = [\"image/*\"]\n\
         [[parts]]\nname = \"effect\"\naccepts = [\"image/*\"]\ncontract = \"sprite_animation@1\"\n[parts.spec]\n\
         frame_size = \"4x4\"\nstates = [{ name = \"cast\", frames = 2 }]\n",
    )
    .unwrap();
    let catalog = KindCatalog::with_project(vec![spell]).0;
    let agent = animator("spell");
    let ember = key("spell/ember");
    let mut args = handing("spell-animator", &[], Some("spell/ember"));
    args.slot = Some("icon".to_owned());
    let aimed = (&catalog, Some(&ember), None);
    assert_eq!(prepare(&agent, &args, aimed, at), Ok(None));
    args.slot = Some("effect".to_owned());
    let job = prepare(&agent, &args, aimed, at).unwrap().unwrap();
    assert_eq!(job.slot, "effect");
    // With no target, a slot names nothing: the animated one is drawn.
    let job = prepare(&agent, &args, (&catalog, None, None), at);
    assert_eq!(job.unwrap().unwrap().slot, "effect");
}

#[test]
fn a_seed_that_cannot_be_written_is_never_said_to_be_staged() {
    let root = tempfile::tempdir().unwrap();
    let knight = knight(root.path());
    // The task's copy is a file, so nothing can be written under it.
    let copy = root.path().join("not-a-folder");
    std::fs::write(&copy, "in the way").unwrap();
    let job = prepare(
        &animator("hero"),
        &asking(Some(walk())),
        (&catalog(), Some(&knight.key()), Some(&knight)),
        (root.path(), &copy),
    )
    .unwrap()
    .unwrap();
    let staged = prepare(
        &animator("hero"),
        &asking(Some(walk())),
        (&catalog(), Some(&knight.key()), Some(&knight)),
        (root.path(), root.path()),
    )
    .unwrap()
    .unwrap();
    assert_ne!(job.brief(), staged.brief());
}

#[test]
fn a_key_pose_whose_file_is_gone_is_drawn_anew() {
    let (root, copy) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let knight = knight(root.path());
    std::fs::remove_file(root.path().join("art/heroes/knight/sprite-key.png")).unwrap();
    let at = (root.path(), copy.path());
    let job = prepare(
        &animator("hero"),
        &asking(Some(walk())),
        (&catalog(), Some(&knight.key()), Some(&knight)),
        at,
    )
    .unwrap()
    .unwrap();
    assert_eq!((job.key, job.key_missing), (KeyPose::Draw, true));
    assert!(
        job.brief()
            .contains("Key pose: the part has none, so draw it first")
    );
    assert!(!copy.path().join(".pw-animation/key.png").exists());
}
