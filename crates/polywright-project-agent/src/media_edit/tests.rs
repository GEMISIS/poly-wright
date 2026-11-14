//! Which file the media editor changes, on which models, and what the
//! Project Agent is told about a file the user asks about.

use leviath_core::mime::sha256_hex;
use polywright_backend::{AttachmentContent, BackendError};
use polywright_core::Event;
use polywright_core::capability::{ProviderAuth, ProviderInfo};
use polywright_core::store::StateStore as _;
use serde_json::json;

use super::*;
use crate::tests::kinds::{artist, key, muse, with_story};
use crate::tests::media_edit::{gpt_audio, gpt_image, picture};
use crate::tests::support::*;

/// `id`, a model of `provider` that takes and gives pictures.
fn painter(provider: &str, id: &str) -> ModelInfo {
    ModelInfo {
        provider: provider.to_owned(),
        model: id.to_owned(),
        ..gpt_image()
    }
}

/// `models`, with no providers known and no order.
fn snapshot(models: Vec<ModelInfo>) -> Snapshot {
    (models, Vec::new(), Vec::new())
}

/// The models `editors` found, and what it said of them.
fn found(editors: Editors) -> (Vec<String>, Option<String>) {
    match editors {
        Editors::Found { models, unverified } => (models, unverified),
        Editors::Missing(status) => panic!("none found: {status:?}"),
    }
}

#[test]
fn changing_a_file_needs_one_model_to_take_it_in_and_give_it_back_for_its_edit() {
    let needs = needs("image/png");
    assert_eq!(needs.len(), 2);
    assert_eq!(needs[0].direction, Direction::Read);
    assert_eq!(needs[0].purpose, None);
    assert_eq!(needs[0].mime, "image/png");
    assert_eq!(needs[1].direction, Direction::Write);
    // Any picture will do: PolyWright redraws it in the file's format.
    assert_eq!(needs[1].mime, "image/*");
    assert_eq!(needs[1].purpose.as_deref(), Some("image_edit"));
    // A sound must come back as the file's own type.
    let needs = super::needs("audio/wav");
    assert_eq!(
        (needs[1].mime.as_str(), needs[1].purpose.as_deref()),
        ("audio/wav", Some("audio_edit"))
    );
}

#[test]
fn a_picture_model_that_writes_one_format_edits_a_file_of_another() {
    let png_only = ModelInfo {
        output_types: vec!["image/png".to_owned()],
        ..gpt_image()
    };
    let (models, _) = found(editors(
        "image/jpeg",
        &snapshot(vec![png_only]),
        &UnfitMarks::default(),
    ));
    assert_eq!(models, ["gpt-image-1"]);
}

#[test]
fn a_model_known_to_edit_pictures_is_picked_and_those_unknown_wait_behind_it() {
    let unfit = UnfitMarks::default();
    // A picture model and a text model: the picture model, said nothing of.
    let (models, said) = found(editors(
        "image/png",
        &snapshot(vec![muse(), gpt_image()]),
        &unfit,
    ));
    assert_eq!((models, said), (vec!["gpt-image-1".to_owned()], None));
    // Two known to edit, the user's order first; one nothing is known of
    // is left out while they are there.
    let known = (
        vec![
            gpt_image(),
            painter("acme", "acme-paint-1"),
            painter("grok", "grok-imagine-image"),
        ],
        Vec::new(),
        vec!["grok".to_owned()],
    );
    let (models, said) = found(editors("image/png", &known, &unfit));
    assert_eq!(models, ["grok-imagine-image", "gpt-image-1"]);
    assert_eq!(said, None);
    // A vendor's prefix is never named, and one model on two routes is
    // named once.
    let gateway = snapshot(vec![
        painter("openrouter", "openai/gpt-image-1"),
        gpt_image(),
    ]);
    let (models, _) = found(editors("image/png", &gateway, &unfit));
    assert_eq!(models, ["gpt-image-1"]);
}

#[test]
fn a_model_nothing_is_known_of_is_used_only_when_none_known_is_set_up_and_said_so() {
    let only = snapshot(vec![muse(), painter("acme", "acme-paint-1")]);
    let (models, said) = found(editors("image/webp", &only, &UnfitMarks::default()));
    assert_eq!(models, ["acme-paint-1"]);
    assert_eq!(
        said.as_deref(),
        Some(
            "PolyWright can't confirm acme-paint-1 is made for editing image files; it is the \
             only model set up that might do it."
        )
    );
}

#[test]
fn a_speech_model_never_edits_a_sound_and_a_model_marked_unfit_is_passed_over() {
    let speech = snapshot(vec![muse(), gpt_audio()]);
    let none = editors("audio/wav", &speech, &UnfitMarks::default());
    assert_eq!(none, Editors::Missing(CapabilityStatus::Unknown));
    // A run showed this picture model can't edit: it is passed over, and a
    // provider whose models do is offered instead.
    let mut unfit = UnfitMarks::default();
    unfit.mark_unfit("gpt-image-1", "image_edit", "it drew a new picture");
    let openai = ProviderInfo {
        id: "openai".to_owned(),
        name: "OpenAI".to_owned(),
        auth: ProviderAuth::ApiKey,
        configured: false,
    };
    let offered = (vec![gpt_image()], vec![openai], Vec::new());
    match editors("image/png", &offered, &unfit) {
        Editors::Missing(CapabilityStatus::NeedsProvider { offer }) => {
            assert_eq!(offer.provider.id, "openai");
        }
        other => panic!("{other:?}"),
    }
}

/// A unit of the story project, Leviath listing `models`.
fn story(models: Vec<ModelInfo>) -> Unit {
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    rig.store.inner.save_specialist(&artist()).unwrap();
    rig.backend.inner.on_models(Ok(models));
    rig.unit()
}

/// A dispatch of the media editor on `file`.
fn edit_args(file: Option<&str>) -> DispatchArgs {
    let mut args = crate::setup_flow::setup_args(MEDIA_EDITOR_ID, "Recolor", "Make it red.".into());
    args.file = file.map(str::to_owned);
    args
}

#[test]
fn the_file_must_be_one_picture_sound_or_video_inside_the_project() {
    let unit = story(vec![muse(), gpt_image()]);
    let root = &unit.rig.project.root;
    std::fs::create_dir_all(root.join("art/empty")).unwrap();
    let refused = |file: Option<&str>| unit.service.edit_file(file).unwrap_err();
    assert_eq!(refused(None), NO_FILE);
    assert_eq!(refused(Some("  ")), NO_FILE);
    assert!(refused(Some("../away.png")).contains("contains \"..\""));
    assert!(refused(Some("/etc/hosts")).contains("absolute path"));
    assert!(refused(Some("art/none.png")).contains("does not exist"));
    let own = refused(Some(".polywright/local/blobs/dropped"));
    assert!(own.contains("is inside .polywright/"), "{own}");
    let folder = refused(Some("art/empty"));
    assert!(
        folder.starts_with("PolyWright couldn't read art/empty as a file"),
        "{folder}"
    );
    // A name no row knows: its bytes say whether it is text.
    std::fs::write(root.join("art/notes.zzz"), "words, only words").unwrap();
    assert!(
        refused(Some("art/notes.zzz")).starts_with("art/notes.zzz is text/plain, which is text")
    );
    assert_eq!(
        refused(Some("src/app.js")),
        "src/app.js is text/javascript, which is text: the media editor changes pictures, \
         sounds and videos only. Dispatch the coder, or the agent that writes it, to change it."
    );
    // A picture is read by the head of its bytes, with the part it is.
    let mira = unit.service.edit_file(Some(" art/mira.png ")).unwrap();
    assert_eq!(mira.path, "art/mira.png");
    assert_eq!(mira.mime.as_str(), "image/png");
    let sheet = Some(FilePart {
        item: "character/mira".to_owned(),
        slot: "sheet".to_owned(),
    });
    assert_eq!(mira.part, sheet);
    // Named through a link, it is the file the project holds, and its part.
    std::fs::create_dir_all(root.join("links")).unwrap();
    std::os::unix::fs::symlink(root.join("art"), root.join("links/art")).unwrap();
    let linked = unit.service.edit_file(Some("links/art/mira.png")).unwrap();
    assert_eq!(
        (linked.path.as_str(), &linked.part),
        ("art/mira.png", &sheet)
    );
    // Named in other letters on a disk that doesn't mind them, likewise.
    if root.join("ART/MIRA.PNG").exists() {
        let cased = unit.service.edit_file(Some("ART/MIRA.PNG")).unwrap();
        assert_eq!((cased.path.as_str(), &cased.part), ("art/mira.png", &sheet));
    }
}

#[test]
fn a_file_the_ignore_files_leave_out_is_never_changed() {
    let unit = story(vec![muse(), gpt_image()]);
    let root = &unit.rig.project.root;
    std::fs::write(root.join(".gitignore"), "build/\n").unwrap();
    std::fs::create_dir_all(root.join("build")).unwrap();
    std::fs::write(root.join("build/cover.png"), picture(2, 2, [1, 2, 3, 255])).unwrap();
    assert_eq!(
        unit.service.edit_file(Some("build/cover.png")).unwrap_err(),
        "build/cover.png is left out by the project's ignore files, so PolyWright can't change \
         it in place and keep the change in History. Nothing ran."
    );
    let line = unit
        .service
        .file_line(&FileContext::media("build/cover.png", "image/png", None));
    assert!(
        line.ends_with("tell the user so, and dispatch nothing for it."),
        "{line}"
    );
    assert!(unit.rig.backend.started().is_empty());
}

#[test]
fn text_is_told_by_its_head_even_cut_mid_character() {
    assert!(texty(b"plain"));
    assert!(texty("caf\u{e9}".as_bytes().split_last().unwrap().1));
    assert!(!texty(b"\xff\xfe\x00"));
    assert_eq!(slashed(Path::new("/art/./cover.png")), "art/cover.png");
}

#[test]
fn a_dispatch_of_the_editor_is_resolved_once_with_its_models() {
    let unit = story(vec![muse(), gpt_image()]);
    let conversation = ConversationId("c".to_owned());
    let prepared = unit
        .service
        .prepare_edit(&conversation, &edit_args(Some("art/mira.png")))
        .unwrap()
        .unwrap();
    assert_eq!(prepared.file.path, "art/mira.png");
    assert_eq!(prepared.models, ["gpt-image-1"]);
    assert_eq!(prepared.unverified, None);
    assert_eq!(
        unit.service.prepare_edit(&conversation, &edit_args(None)),
        Err(NO_FILE.to_owned())
    );
    // Leviath can't be read: nothing is checked against it.
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    let down = Err(BackendError::Unavailable("down".to_owned()));
    rig.backend.inner.on_models(down);
    let unit = rig.unit();
    let down = unit
        .service
        .prepare_edit(&conversation, &edit_args(Some("art/mira.png")));
    assert!(down.unwrap_err().contains("down"));
}

#[test]
fn with_no_model_that_edits_the_type_nothing_runs_and_the_user_is_asked_once() {
    let unit = story(vec![muse(), gpt_audio()]);
    let root = &unit.rig.project.root;
    std::fs::write(
        root.join("art/theme.wav"),
        crate::tests::wrong_files::wav(1.0),
    )
    .unwrap();
    let conversation = ConversationId("c".to_owned());
    let args = edit_args(Some("art/theme.wav"));
    let said = unit
        .service
        .prepare_edit(&conversation, &args)
        .unwrap()
        .unwrap_err();
    assert_eq!(
        said,
        "Nothing ran: no model the user has set up can change audio/wav files in place, so \
         art/theme.wav is as it was. Nothing PolyWright knows of can read audio/wav (it takes \
         the file in), write audio/wav for audio_edit (it gives the changed file back). \
         PolyWright is asking the user whether its provider scout may search the web for a \
         model that can."
    );
    let raised = unit.events();
    let asked = raised.iter().filter(
        |e| matches!(e, Event::CapabilityNeeded { for_what, .. } if for_what == EDITOR_NAME),
    );
    assert_eq!(asked.count(), 1);
    // The user said no: they are not asked again, and the agent is told.
    unit.service.remember_declined(needs("audio/wav"));
    unit.service.state().capabilities.clear();
    let again = unit
        .service
        .prepare_edit(&conversation, &args)
        .unwrap()
        .unwrap_err();
    assert!(again.ends_with(DECLINED_BEFORE), "{again}");
    // Started anyway, it starts nothing.
    let service = Arc::clone(&unit.service);
    let began = service.begin_edit((&conversation, "d"), args, After::Report);
    assert!(matches!(began, Ok(Began::Unmet(words)) if words.starts_with("Nothing ran")));
    assert!(unit.rig.backend.started().is_empty());
}

#[test]
fn the_editor_is_handed_its_one_file_and_for_a_part_the_plan_that_lands_it_there() {
    let unit = story(vec![muse(), gpt_image()]);
    let copy = tempfile::tempdir().unwrap();
    let graph = media_editor(&["gpt-image-1".to_owned()], "image/png").graph;
    // A loose picture goes by its path; its hash is of the copy's bytes.
    std::fs::create_dir_all(copy.path().join("art")).unwrap();
    std::fs::write(copy.path().join("art/cover.png"), b"copy").unwrap();
    let mut args = edit_args(Some("art/cover.png"));
    let handed = unit.service.hand_edit(&args, &graph, copy.path()).unwrap();
    assert_eq!(handed.attachments.len(), 1);
    let attached = &handed.attachments[0];
    assert_eq!(attached.name, "cover.png");
    assert_eq!(
        attached.content,
        AttachmentContent::Path("art/cover.png".to_owned())
    );
    assert_eq!(
        attached.sha256.as_deref(),
        Some(sha256_hex(b"copy").as_str())
    );
    assert_eq!(attached.mime, "image/png");
    assert_eq!(attached.region.as_deref(), Some(ATTACHMENTS));
    assert_eq!(handed.plan, None);
    let (name, text) = handed.context.clone().unwrap();
    assert_eq!(name, ITEMS);
    assert_eq!(text, "- art/cover.png (image/png, 4 bytes), attached");
    let landing = handed.landing().unwrap();
    assert_eq!(
        landing.edit,
        Some(FileEdit {
            path: "art/cover.png".to_owned(),
            mime: "image/png".to_owned(),
            handed: None,
        })
    );
    assert_eq!(landing.items, None);
    // A part: the plan that lands it there.
    std::fs::write(copy.path().join("art/mira.png"), png()).unwrap();
    args.file = Some("art/mira.png".to_owned());
    args.target = Some("character/mira".to_owned());
    args.slot = Some("sheet".to_owned());
    let handed = unit.service.hand_edit(&args, &graph, copy.path()).unwrap();
    // A one pixel picture goes as its copy enlarged 1024 times, said once,
    // from that copy: its caption, its line and this run's constraint.
    let said = "The attached picture is art/mira.png as it is now, enlarged 1024 times: each \
                square is one pixel of the real picture, so keep the squares' grid.";
    assert_eq!(handed.constraints, [said]);
    assert_eq!(handed.attachments[0].caption.as_deref(), Some(said));
    let AttachmentContent::Bytes(sent) = &handed.attachments[0].content else {
        panic!("{:?}", handed.attachments[0].content);
    };
    let edit = handed.edit.clone().unwrap();
    assert_eq!(edit.handed, Some(sha256_hex(sent)));
    assert!(
        handed
            .context
            .clone()
            .unwrap()
            .1
            .contains("attached, enlarged 1024 times")
    );
    let plan = handed.plan.unwrap();
    assert_eq!(plan.agent, MEDIA_EDITOR_ID);
    assert_eq!(plan.target, Some(key("character/mira")));
    assert_eq!(plan.slot.as_deref(), Some("sheet"));
    assert_eq!(plan.makes, ["image/*"]);
    assert_eq!(plan.prompt, "Make it red.");
    assert!(
        handed
            .context
            .unwrap()
            .1
            .ends_with("; it is character/mira's sheet")
    );
    // A part whose item names no item has no plan.
    args.target = Some("no key".to_owned());
    assert_eq!(
        unit.service
            .hand_edit(&args, &graph, copy.path())
            .unwrap()
            .plan,
        None
    );
    // Without a file, or one its copy lacks, nothing is handed.
    let refused = |args: &DispatchArgs, graph: &serde_json::Value| {
        unit.service
            .hand_edit(args, graph, copy.path())
            .err()
            .unwrap()
    };
    assert_eq!(refused(&edit_args(None), &graph), NO_FILE);
    let gone = refused(&edit_args(Some("art/gone.png")), &graph);
    assert!(
        gone.starts_with("PolyWright couldn't read art/gone.png as a file"),
        "{gone}"
    );
    // As it ships, the editor is never handed a file: a panel's button.
    let shipped = polywright_agents::catalog();
    let shipped = shipped.specialist(MEDIA_EDITOR_ID).unwrap();
    assert_eq!(
        refused(&edit_args(Some("art/mira.png")), &shipped.graph),
        NOT_ITS_GRAPH
    );
}

/// What the Project Agent is told of a part: a change that keeps the rest
/// is the editor's, making it again its maker's.
const PART_WORDS: &str = "A change to it that keeps the rest is the media editor's, whether or \
    not an agent makes that part; making it again, from the item's fields or new ones, is the \
    work of the agent that makes it, with `target` and `slot`. Tell them apart by what the user \
    asks, and dispatch the agent they name when they name one.";

#[test]
fn a_part_whose_maker_takes_pictures_in_is_still_changed_in_place_by_the_editor() {
    // The storyboard artist draws shots' frames on brush-1, which takes
    // pictures in: a change that keeps the rest is still the editor's,
    // and making the frame again stays the artist's.
    let unit = story(vec![muse(), crate::tests::kinds::brush(), gpt_image()]);
    let frame = FilePart {
        item: "shot/opening".to_owned(),
        slot: "frame".to_owned(),
    };
    let path = "art/shots/opening-frame.png";
    let said = unit
        .service
        .file_line(&FileContext::media(path, "image/png", Some(frame)));
    assert!(
        said.contains(&format!(
            "It is the `frame` part of `shot/opening`. {PART_WORDS}"
        )),
        "{said}"
    );
    assert!(
        said.ends_with(&format!(
            "To change it and keep the rest, dispatch `media-editor` with `file` set to \
             `{path}`, and what to change in `task`: it changes the file in place, and the \
             item's part with it."
        )),
        "{said}"
    );
    assert!(!said.contains("that part's agent's work"), "{said}");
}

#[test]
fn a_dispatch_of_the_editor_changes_a_frame_s_own_picture_and_never_the_sheet() {
    use crate::tests::animation::{animated_kinds, animator, knight_sheet};
    use polywright_context::testing::Seed as _;
    let rig = Rig::new(Vec::new()).with_lander();
    with_story(&rig);
    for kind in animated_kinds() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    // The hero animator makes the knight's sprite on brush-1, which takes
    // pictures in.
    rig.store.inner.save_specialist(&animator("hero")).unwrap();
    let (knight, sheet) = knight_sheet(&rig.project.root, [0, 0, 255, 255]);
    rig.store.inner.save_item(&knight).unwrap();
    let models = vec![muse(), crate::tests::kinds::brush(), gpt_image()];
    rig.backend.inner.on_models(Ok(models));
    let unit = rig.unit();
    let service = Arc::clone(&unit.service);
    let conversation = service.open_conversation();
    // Live run 10: the sheet went to the editor, and every answer came
    // back another size. It is refused before anything runs, naming the
    // agent that changes it.
    let mut args = edit_args(Some(&sheet));
    args.task = "Make the outline two pixels thicker.".to_owned();
    let refused = service.begin_edit((&conversation, "d"), args, After::Report);
    let refused = refused.err().unwrap_or_default();
    assert!(refused.contains("Dispatch `hero-animator`"), "{refused}");
    assert!(refused.ends_with("Nothing ran."), "{refused}");
    assert!(unit.rig.backend.started().is_empty());
    // The key pose, one frame's own picture, is the editor's, on the part,
    // told the frame's size.
    let pose = knight
        .parts
        .iter()
        .find(|part| part.path.as_str() != sheet && part.blob.mime_type.kind() == "image")
        .map(|part| part.path.as_str().to_owned())
        .unwrap();
    let began = service.begin_edit((&conversation, "e"), edit_args(Some(&pose)), After::Report);
    assert!(matches!(began, Ok(Began::Started(_))), "{began:?}");
    let request = unit.rig.backend.wait_started(1)[0].clone();
    assert_eq!(request.specialist, MEDIA_EDITOR_ID);
    let stage = &request.graph["stages"][0];
    assert_eq!(stage["model"]["models"], json!([{"model": "gpt-image-1"}]));
    let rule = request.constraints.iter().rev().nth(1).cloned();
    let rule = rule.unwrap_or_default();
    assert!(
        rule.starts_with("The picture is one frame of an animation, 4x4 pixels"),
        "{:?}",
        request.constraints
    );
    // Issue #356: the 4x4 pose goes as its copy enlarged 256 times, and
    // the model is told what that copy is.
    assert_eq!(
        request.constraints.last().map(String::as_str),
        Some(
            format!(
                "The attached picture is {pose} as it is now, enlarged 256 times: each square \
                 is one pixel of the real picture, so keep the squares' grid."
            )
            .as_str()
        )
    );
    let AttachmentContent::Bytes(copy) = &request.attachments[0].content else {
        panic!("{:?}", request.attachments[0].content);
    };
    let copy = image::load_from_memory(copy).unwrap().to_rgba8();
    assert_eq!(copy.dimensions(), (1024, 1024));
    assert!(copy.pixels().all(|pixel| pixel.0 == [0, 0, 255, 255]));
    // The pose in the project is as it was.
    let on_disk = image::open(unit.rig.project.root.join(&pose)).unwrap();
    assert_eq!((on_disk.width(), on_disk.height()), (4, 4));
    let task = &unit.rig.store.inner.load_tasks().unwrap()[0];
    // The record keeps the frame rule alone: a repair is told of its own copy.
    assert_eq!(task.constraints.last(), Some(&rule));
    assert!(
        !task
            .constraints
            .iter()
            .any(|said| said.contains("enlarged"))
    );
    let plan = task.landing.as_ref().unwrap().items.clone().unwrap();
    assert_eq!(plan.agent, MEDIA_EDITOR_ID);
    assert_eq!(plan.target, Some(key("hero/knight")));
    assert_eq!(plan.slot.as_deref(), Some("sprite"));
    assert_eq!(plan.animation, None);
}

#[test]
fn the_project_agent_is_told_who_changes_the_file_it_is_asked_about() {
    let unit = story(vec![muse(), crate::tests::kinds::brush(), gpt_image()]);
    let line = |file: FileContext| unit.service.file_line(&file);
    let asked = "The user is asking from the editor, about `art/cover.png`: it is in \
                 [file_refs] → ### [art/cover.png].";
    // A text file, or a type the registry says is text, is as before.
    assert_eq!(
        line(FileContext::whole("src/app.js")),
        crate::context::file_line(&FileContext::whole("src/app.js"))
    );
    let text = FileContext::media("notes.md", "text/markdown", None);
    assert_eq!(line(text.clone()), crate::context::file_line(&text));
    // A loose picture: the media editor, named with the file.
    assert_eq!(
        line(FileContext::media("art/cover.png", "image/png", None)),
        format!(
            "{asked} To change it and keep the rest, dispatch `media-editor` with `file` set to \
             `art/cover.png`, and what to change in `task`: it changes the file in place."
        )
    );
    // A part no agent of the project makes: the editor, and its part.
    let sheet = FilePart {
        item: "character/mira".to_owned(),
        slot: "sheet".to_owned(),
    };
    let said = line(FileContext::media("art/mira.png", "image/png", Some(sheet)));
    assert!(
        said.contains(&format!(
            "It is the `sheet` part of `character/mira`. {PART_WORDS}"
        )),
        "{said}"
    );
    assert!(said.ends_with("it changes the file in place, and the item's part with it."));
    // A type no model set up edits: said in words, and how to offer one.
    let sound = line(FileContext::media("sounds/theme.wav", "audio/wav", None));
    assert!(
        sound.ends_with(
            "No model the user has set up can change audio/wav files in place. When they ask \
             for a change, dispatch `media-editor` with `file` set to `sounds/theme.wav` \
             anyway: nothing runs, and PolyWright tells them so and offers to connect a \
             provider whose model can."
        ),
        "{sound}"
    );
}

#[test]
fn with_leviath_unread_the_editor_is_named_and_its_dispatch_finds_out() {
    let rig = Rig::new(Vec::new());
    rig.backend
        .inner
        .on_models(Err(BackendError::Unavailable("down".to_owned())));
    let unit = rig.unit();
    let said = unit
        .service
        .file_line(&FileContext::media("art/cover.png", "image/png", None));
    assert!(said.contains("dispatch `media-editor`"), "{said}");
}

#[test]
fn a_repair_of_the_editor_s_part_runs_it_again_on_the_models_that_edit_its_type() {
    let unit = story(vec![muse(), gpt_image()]);
    let editor = unit.service.edit_definition("art/mira.png").unwrap();
    assert_eq!(editor.id, MEDIA_EDITOR_ID);
    let stage = &editor.graph["stages"][0];
    assert_eq!(stage["model"]["models"], json!([{"model": "gpt-image-1"}]));
    assert!(unit.service.edit_definition("art/none.png").is_err());
    let unit = story(vec![muse()]);
    assert_eq!(
        unit.service
            .edit_definition("art/mira.png")
            .err()
            .as_deref(),
        Some("no model set up can change image/png files in place any more")
    );
}

#[test]
fn an_editor_that_can_t_start_says_why_and_starts_nothing() {
    let begin = |unit: &Unit, file: Option<&str>| {
        let service = Arc::clone(&unit.service);
        let conversation = service.open_conversation();
        service.begin_edit((&conversation, "d"), edit_args(file), After::Report)
    };
    // No file named.
    let unit = story(vec![muse(), gpt_image()]);
    assert_eq!(begin(&unit, None), Err(NO_FILE.to_owned()));
    // Its copy of the project can't be made.
    unit.rig.lander.fail("open");
    let refused = begin(&unit, Some("art/mira.png")).unwrap_err();
    assert!(refused.contains("private copy"), "{refused}");
    assert!(unit.rig.backend.started().is_empty());
    // Leviath can't be read.
    let rig = Rig::new(Vec::new());
    with_story(&rig);
    rig.backend
        .inner
        .on_models(Err(BackendError::Unavailable("down".to_owned())));
    let unit = rig.unit();
    assert!(
        begin(&unit, Some("art/mira.png"))
            .unwrap_err()
            .contains("down")
    );
    assert!(
        unit.service
            .edit_definition("art/mira.png")
            .unwrap_err()
            .contains("down")
    );
}

#[test]
fn with_the_project_s_kinds_unread_types_are_read_by_leviath_s_registry() {
    let unit = story(vec![muse(), gpt_image()]);
    unit.rig.store.fail.set("load_kinds");
    let mira = unit.service.edit_file(Some("art/mira.png")).unwrap();
    assert_eq!(mira.mime.as_str(), "image/png");
}

#[test]
fn a_picture_that_moves_is_never_dispatched_to_the_editor() {
    use super::frames::tests::{moving_gif, moving_png, moving_webp};
    let unit = story(vec![muse(), gpt_image()]);
    let root = &unit.rig.project.root;
    for (path, bytes) in [
        ("art/wave.gif", moving_gif(2, 2)),
        ("art/wave.png", moving_png(2, 2)),
        ("art/wave.webp", moving_webp(2, 2)),
    ] {
        std::fs::write(root.join(path), bytes).unwrap();
        assert_eq!(
            unit.service.edit_file(Some(path)).unwrap_err(),
            format!(
                "{path} is an animated picture: the models that change pictures answer with one \
                 still frame, so changing it would lose its animation. Nothing ran."
            )
        );
        let mime = format!("image/{}", path.rsplit('.').next().unwrap());
        let line = unit
            .service
            .file_line(&FileContext::media(path, &mime, None));
        assert!(
            line.ends_with("Tell the user so, and dispatch nothing for it."),
            "{line}"
        );
    }
    // A still picture is the editor's as before.
    assert!(unit.service.edit_file(Some("art/mira.png")).is_ok());
    assert!(unit.rig.backend.started().is_empty());
}
