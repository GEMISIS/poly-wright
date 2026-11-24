//! A video stage is handed its frames by the item graph: on a movie's
//! beat and its storyboard frames, and on the saved Campaign Video Maker.

use polywright_backend::AttachmentContent;
use polywright_backend::tools::DISPATCH_SPECIALIST;
use polywright_context::testing::Seed;
use polywright_core::capability::ModelInfo;
use polywright_core::decision::AutonomyLevel;
use polywright_core::kind::{KindDef, KindRef};
use polywright_core::settings::UserSettings;
use polywright_core::store::StateStore;
use serde_json::{Value, json};

use super::*;
use crate::tests::kinds::*;
use crate::tests::support::*;

/// The saved Campaign Video Maker's graph, exactly.
fn campaign_graph() -> Value {
    let text = include_str!("../tests/fixtures/campaign_video_maker_graph.json");
    serde_json::from_str(text).unwrap()
}

fn stage<'a>(graph: &'a Value, name: &str) -> &'a Value {
    let stages = graph["stages"].as_array().unwrap();
    stages.iter().find(|stage| stage["name"] == name).unwrap()
}

fn hidden(graph: &Value, name: &str) -> Vec<String> {
    let hide = stage(graph, name)["hide"].as_array();
    let names = hide.into_iter().flatten().filter_map(Value::as_str);
    names.map(str::to_owned).collect()
}

fn region<'a>(layout: &'a Value, name: &str) -> Option<&'a Value> {
    let regions = layout["regions"].as_array().unwrap();
    regions.iter().find(|region| region["name"] == name)
}

/// A picture's bytes, `byte` telling it from every other.
fn drawn(byte: u8) -> Vec<u8> {
    [png(), vec![byte]].concat()
}

/// A picture of `item`'s `slot`, `byte` telling it from every other.
fn picture(item: &str, slot: &str, byte: u8) -> (ItemKey, PartRef) {
    let path = format!("art/{}-{slot}.png", item.replace('/', "-"));
    (key(item), part(slot, &path, "image/png", &drawn(byte)))
}

/// A file as a task attaches it, in `region`.
fn attached((key, part): &(ItemKey, PartRef), region: Option<&str>) -> TaskAttachment {
    TaskAttachment {
        name: part.path.as_str().to_owned(),
        content: AttachmentContent::Path(part.path.as_str().to_owned()),
        mime: part.blob.mime_type.as_str().to_owned(),
        sha256: Some(part.blob.sha256.clone()),
        region: region.map(str::to_owned),
        caption: Some(caption(key, part)),
    }
}

/// Where each of `files` went, by its caption.
fn placed(files: &[TaskAttachment]) -> Vec<(String, Option<String>)> {
    let each = files.iter();
    each.map(|file| (file.caption.clone().unwrap(), file.region.clone()))
        .collect()
}

#[test]
fn the_campaign_video_maker_films_from_the_frames_and_briefs_from_the_brand_assets() {
    let mut graph = campaign_graph();
    assert_eq!(video_stages(&graph), [1]);
    let before = hidden(&graph, "generate");
    let logo = attached(&picture("brand_asset/logo", "file", 1), Some("brand_asset"));
    hand_frames(&mut graph, &[logo]);
    // The frames have a region of their own, which the video stage reads.
    let frames = region(&graph["layout"], CLIP_FRAMES).unwrap();
    assert_eq!(frames["accepts"], json!(["image/*"]));
    assert_eq!(frames["kind"], "pinned");
    let now = hidden(&graph, "generate");
    assert!(!now.contains(&CLIP_FRAMES.to_owned()));
    // Every other region that holds pictures is hidden from it, whatever
    // the design said; what it hid already stays hidden, and its brief and
    // what it makes stay in sight.
    assert_eq!(
        now,
        [
            before,
            vec!["brand_asset".to_owned(), "social_post".to_owned()]
        ]
        .concat()
    );
    // The stage that writes the brief still reads the brand assets.
    assert_eq!(stage(&graph, "brief").get("hide"), None);
    // The layout still adds up, and doing it again changes nothing.
    let shares = graph["layout"]["regions"].as_array().unwrap().iter();
    let total: f64 = shares
        .filter_map(|region| {
            let budget = &region["budget"];
            let text = budget.as_str().or_else(|| budget["percent"].as_str())?;
            text.trim_end_matches('%').parse::<f64>().ok()
        })
        .sum();
    assert!(total <= 100.0, "{total}");
    let once = graph.clone();
    hand_frames(&mut graph, &[]);
    assert_eq!(graph, once);
}

#[test]
fn a_design_s_own_frames_region_and_stage_layout_are_kept_and_used() {
    let mut graph = json!({
        "layout": layout(vec![
            pinned("task"),
            taking(CLIP_FRAMES, "image/*"),
            taking("character", "image/*"),
            pinned("frame"),
            pinned("sketches"),
            pinned("conversation"),
            taking("keyframes", "*/*"),
            taking("made", "video/*"),
        ]),
        "stages": [
            {"name": "sketch",
             "output_routing": {"image/*": "sketches", "*/*": "conversation", "image/png": "gone"}},
            {"name": "film", "hide": ["task", CLIP_FRAMES],
             "layout": layout(vec![taking("character", "image/*")]),
             "output_routing": {"video/*": "made"}},
            {"name": "report"},
        ],
    });
    // A picture goes in its kind's region, which names no types.
    let frame = attached(&picture("frame/one", "picture", 1), Some("frame"));
    let loose = attached(&picture("frame/two", "picture", 2), None);
    hand_frames(&mut graph, &[frame, loose]);
    let regions = graph["layout"]["regions"].as_array().unwrap();
    let named = |name: &str| {
        regions
            .iter()
            .filter(|region| region["name"] == name)
            .count()
    };
    assert_eq!(named(CLIP_FRAMES), 1);
    // The stage no longer hides the frames. With a layout of its own it
    // sees only what that declares, so only the picture region there is
    // hidden: Leviath refuses a `hide` naming a region the stage lacks.
    assert_eq!(hidden(&graph, "film"), ["task", "character"]);
    // Its own layout gets the frames' region too, or it would not see it.
    assert!(region(&graph["stages"][1]["layout"], CLIP_FRAMES).is_some());
    // The other stages are as they were.
    assert_eq!(graph["stages"][0].get("hide"), None);
    assert_eq!(graph["stages"][2].get("hide"), None);
    // On the graph's layout, a video stage is hidden every region that
    // takes pictures, holds one of the task's, or is where a stage keeps
    // the pictures it makes; never one Leviath won't hide, or one the
    // layout lacks.
    graph["stages"][1].as_object_mut().unwrap().remove("layout");
    hand_frames(
        &mut graph,
        &[attached(&picture("frame/one", "picture", 1), Some("frame"))],
    );
    assert_eq!(
        hidden(&graph, "film"),
        ["task", "character", "keyframes", "frame", "sketches"]
    );
    // A graph with no layout to add to gets no region.
    let mut bare = json!({"stages": [{"name": "film", "output_routing": {"video/*": "made"}}]});
    hand_frames(&mut bare, &[]);
    assert_eq!(
        bare.get("layout").and_then(|layout| layout.get("regions")),
        None
    );
    assert_eq!(bare["stages"][0]["hide"], json!([]));
}

fn filming(parts: &[&str]) -> Filming {
    Filming {
        target: Some(key("beat/01")),
        parts: parts.iter().map(|text| key(text)).collect(),
    }
}

#[test]
fn frames_go_first_to_last_whatever_order_they_were_named_in() {
    let (one, two, three) = (
        picture("frame/01-01", "picture", 1),
        picture("frame/01-02", "picture", 2),
        picture("frame/01-03", "picture", 3),
    );
    let nia = picture("character/nia", "reference", 4);
    let notes = (
        key("frame/01-01"),
        part("notes", "art/notes.md", "text/markdown", b"n"),
    );
    let still = picture("still/harbour", "picture", 5);
    let films = filming(&["frame/01-01", "frame/01-02", "frame/01-03"]);
    // Named last to first, with a reference and a still beside them.
    let files = vec![
        three.clone(),
        nia.clone(),
        two.clone(),
        one.clone(),
        notes.clone(),
        still.clone(),
    ];
    let named = [
        key("frame/01-03"),
        key("character/nia"),
        key("still/harbour"),
    ];
    let shown = [key("character/nia"), key("beat/01")];
    let (budgeted, frames) = films.arrange(files, &named, &shown);
    // The frames in order, then what the asker handed over to film.
    assert_eq!(
        frames,
        [one.clone(), two.clone(), three.clone(), still.clone()]
    );
    // The ends lead, so no limit cuts them; the rest keep their order.
    assert_eq!(
        budgeted,
        [
            one.clone(),
            still.clone(),
            two.clone(),
            three.clone(),
            nia.clone(),
            notes.clone()
        ]
    );
    // Attached, the frames are in their region, first to last, and the
    // reference stays in its kind's.
    let mut files: Vec<TaskAttachment> = budgeted
        .iter()
        .map(|file| attached(file, Some(file.0.kind.as_str())))
        .collect();
    place(&mut files, &frames);
    let frame = Some(CLIP_FRAMES.to_owned());
    assert_eq!(
        placed(&files),
        [
            (caption(&one.0, &one.1), frame.clone()),
            (caption(&two.0, &two.1), frame.clone()),
            (caption(&three.0, &three.1), frame.clone()),
            (caption(&still.0, &still.1), frame.clone()),
            (caption(&nia.0, &nia.1), Some("character".to_owned())),
            (caption(&notes.0, &notes.1), Some("frame".to_owned())),
        ]
    );
    // When a limit did cut the last frame, the ones attached stay as
    // they are.
    let mut cut: Vec<TaskAttachment> = [&one, &two, &three]
        .iter()
        .map(|file| attached(file, None))
        .collect();
    place(&mut cut, &frames);
    assert_eq!(
        placed(&cut)
            .iter()
            .map(|(caption, _)| caption.clone())
            .collect::<Vec<_>>(),
        [
            caption(&one.0, &one.1),
            caption(&two.0, &two.1),
            caption(&three.0, &three.1)
        ]
    );
    // One frame, two, or none: nothing to put back.
    let mut pair = vec![attached(&one, None), attached(&two, None)];
    place(&mut pair, &[one.clone(), two.clone()]);
    assert_eq!(pair[1].caption, Some(caption(&two.0, &two.1)));
    let mut none = vec![attached(&nia, Some("character"))];
    place(&mut none, &[]);
    assert_eq!(none[0].region.as_deref(), Some("character"));
}

#[test]
fn more_frames_than_a_clip_is_handed_are_cut_from_the_middle() {
    let all: Vec<(ItemKey, PartRef)> = (0..12)
        .map(|n| picture(&format!("frame/01-{n:02}"), "picture", n))
        .collect();
    let names: Vec<String> = all.iter().map(|(key, _)| key.to_string()).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let (budgeted, frames) = filming(&names).arrange(all.clone(), &[], &[]);
    assert_eq!(frames.len(), MAX_FRAMES);
    assert_eq!(frames[..MAX_FRAMES - 1], all[..MAX_FRAMES - 1]);
    assert_eq!(frames.last(), all.last());
    // The frames left out are still handed, as any file of their items.
    assert_eq!(budgeted.len(), all.len());
    assert_eq!(budgeted[1], all[11]);
}

// ── In the service ─────────────────────────────────────────────────────────

/// The movie's kinds: a character and a location with a reference, a beat
/// with a clip, and a frame of a beat with a picture and its place in it.
fn movie_kinds() -> Vec<KindDef> {
    [
        "id = \"character\"\nname = \"Character\"\n[[parts]]\nname = \"reference\"\naccepts = [\"image/*\"]\n",
        "id = \"location\"\nname = \"Location\"\n[[parts]]\nname = \"reference\"\naccepts = [\"image/*\"]\n",
        "id = \"beat\"\nname = \"Beat\"\n[[parts]]\nname = \"clip\"\naccepts = [\"video/*\"]\n",
        r#"
id = "frame"
name = "Frame"
fields = { type = "object", properties = { order = { type = "integer" } } }
[[parts]]
name = "picture"
accepts = ["image/*"]
[[refs]]
name = "beat"
kind = "beat"
[[refs]]
name = "characters"
kind = "character"
many = true
[[refs]]
name = "location"
kind = "location"
"#,
    ]
    .iter()
    .map(|text| toml::from_str(text).unwrap())
    .collect()
}

/// The clip maker's graph: it writes a brief, then films, its film stage
/// reading every picture region as it was designed.
fn clip_graph() -> Value {
    json!({
        "title": "Beat video generator",
        "entry": "brief",
        "inputs": [task_input()],
        "layout": layout(vec![
            pinned("task"),
            pinned("brief"),
            taking("frame", "image/*"),
            taking("character", "image/*"),
            taking("location", "image/*"),
            taking("made", "video/*"),
        ]),
        "stages": [
            {"name": "brief", "model": {"models": [{"model": "muse-spark-1.3"}]}, "tools": ["context_write"]},
            {"name": "film", "mode": "output", "allow_complete": true, "require_output": true,
             "tools": ["submit_output"], "hide": ["task"],
             "model": {"models": [{"model": "reel-1"}]},
             "output_routing": {"video/*": "made"},
             "output": {"artifacts": [{"name": "clip", "mime_type": "video/*", "required": true}]}}
        ],
        "edges": [{"name": "film", "from": "brief", "to": "film"}]
    })
}

fn named(text: &str) -> KindRef {
    let (of, slot) = text.split_once('.').unwrap();
    KindRef {
        kind: kind(of),
        slot: Some(slot.to_owned()),
    }
}

/// The clip maker: it films a beat's clip from its frames.
fn clip_maker() -> ProjectSpecialist {
    ProjectSpecialist {
        id: "beat-video-generator".to_owned(),
        name: "Beat video generator".to_owned(),
        consumes: ["frame.picture", "character.reference", "location.reference"]
            .iter()
            .map(|text| named(text))
            .collect(),
        produces: vec![named("beat.clip")],
        graph: clip_graph(),
        stages: serde_json::from_value(json!([
            {"name": "brief", "role": "plan", "purpose": "prose", "outputs": []},
            {"name": "film", "role": "make", "purpose": "video", "outputs": ["video/*"]}
        ]))
        .unwrap(),
        model_reason: "Its film stage makes video.".to_owned(),
        ..artist()
    }
}

/// A model that makes video.
fn reel() -> ModelInfo {
    ModelInfo {
        model: "reel-1".to_owned(),
        output_types: vec!["video/mp4".to_owned()],
        ..brush()
    }
}

/// Save `text`'s item with a picture in `slot` (told apart by `byte`),
/// its `order` when it has one, and its links.
fn save_drawn(
    rig: &Rig,
    text: &str,
    slot: &str,
    byte: u8,
    order: Option<i64>,
    links: &[(&str, &str)],
) {
    let (item_key, made) = picture(text, slot, byte);
    let root = &rig.project.root;
    std::fs::create_dir_all(root.join("art")).unwrap();
    std::fs::write(root.join(made.path.as_str()), drawn(byte)).unwrap();
    let mut record = item(&item_key.to_string());
    record.parts.push(made);
    if let Some(order) = order {
        record.fields.insert("order".to_owned(), json!(order));
    }
    record.refs = links.iter().map(|(name, to)| link(name, to)).collect();
    rig.store.inner.save_item(&record).unwrap();
}

/// The movie: beat 01 with three frames (saved last to first), Nia and
/// the lighthouse drawn, and a frame of another beat.
fn movie(steps: Vec<Step>) -> Rig {
    let rig = Rig::new(steps).settings(UserSettings {
        autonomy: AutonomyLevel::Autonomous,
        ..UserSettings::default()
    });
    let store = &rig.store.inner;
    for kind in movie_kinds() {
        store.save_kind(&kind).unwrap();
    }
    store.save_item(&item("beat/01")).unwrap();
    save_drawn(&rig, "character/nia", "reference", 10, None, &[]);
    save_drawn(&rig, "location/lighthouse", "reference", 11, None, &[]);
    let links = [
        ("beat", "beat/01"),
        ("characters", "character/nia"),
        ("location", "location/lighthouse"),
    ];
    // Their ids sort against their order.
    save_drawn(&rig, "frame/c-opening", "picture", 1, Some(1), &links);
    save_drawn(&rig, "frame/b-middle", "picture", 2, Some(2), &links);
    save_drawn(&rig, "frame/a-closing", "picture", 3, Some(3), &links);
    save_drawn(
        &rig,
        "frame/other",
        "picture",
        4,
        Some(1),
        &[("beat", "beat/02")],
    );
    store.save_specialist(&clip_maker()).unwrap();
    rig.backend.inner.on_models(Ok(vec![muse(), reel()]));
    rig
}

fn clip_of(items: &[&str]) -> polywright_backend::tools::DispatchArgs {
    polywright_backend::tools::DispatchArgs {
        slot: Some("clip".to_owned()),
        ..handing("beat-video-generator", items, Some("beat/01"))
    }
}

fn frames_of(files: &[TaskAttachment]) -> Vec<String> {
    let frames = files
        .iter()
        .filter(|file| file.region.as_deref() == Some(CLIP_FRAMES));
    frames.map(|file| file.caption.clone().unwrap()).collect()
}

const IN_ORDER: [&str; 3] = [
    "frame/c-opening: its picture",
    "frame/b-middle: its picture",
    "frame/a-closing: its picture",
];

#[test]
fn a_beat_s_clip_is_handed_its_frames_in_order_and_its_references_apart() {
    let unit = movie(Vec::new()).unit();
    let root = unit.rig.project.root.clone();
    // Named last to first, with a reference, or not named at all: the
    // frames that link to the beat are handed in their order.
    for items in [
        vec!["frame/a-closing", "character/nia", "frame/c-opening"],
        Vec::new(),
    ] {
        let handed = unit
            .service
            .hand_items(&clip_of(&items), &clip_graph(), &root)
            .unwrap();
        assert!(handed.filming);
        assert_eq!(frames_of(&handed.attachments), IN_ORDER);
        let places = placed(&handed.attachments);
        // The references the frames link to stay in their kinds' regions.
        assert!(places.contains(&(
            "character/nia: its reference".to_owned(),
            Some("character".to_owned())
        )));
        assert!(places.contains(&(
            "location/lighthouse: its reference".to_owned(),
            Some("location".to_owned())
        )));
        // Another beat's frame is none of this clip's.
        assert!(
            !places
                .iter()
                .any(|(caption, _)| caption.starts_with("frame/other"))
        );
        let said = handed.context.unwrap().1;
        assert!(said.contains("- frame/b-middle;"), "{said}");
    }
}

/// The request the clip maker's task starts with, dispatched on beat 01
/// naming only its last frame, its film stage with a layout of its own
/// when `own_layout`. The fake backend resolves the launch as Leviath
/// would, so the graph as arranged is one Leviath takes.
fn film_request(own_layout: bool) -> polywright_backend::TaskRequest {
    let args = json!({
        "specialist": "beat-video-generator",
        "title": "Film beat 01",
        "task": "Film the beat",
        "target": "beat/01",
        "slot": "clip",
        "items": ["frame/a-closing"],
    });
    let rig = movie(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
        reply("Started."),
    ]);
    if own_layout {
        let mut maker = clip_maker();
        maker.graph["stages"][1]["hide"] = json!([]);
        maker.graph["stages"][1]["layout"] = layout(vec![
            pinned("brief"),
            taking("frame", "image/*"),
            taking("made", "video/*"),
        ]);
        rig.store.inner.save_specialist(&maker).unwrap();
    }
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Film beat 01");
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    h.stop();
    request
}

#[test]
fn a_filming_task_runs_on_a_graph_whose_video_stage_sees_only_the_frames() {
    let request = film_request(false);
    assert_eq!(frames_of(&request.attachments), IN_ORDER);
    let graph = &request.graph;
    assert!(region(&graph["layout"], CLIP_FRAMES).is_some());
    let film = hidden(graph, "film");
    for name in ["frame", "character", "location"] {
        assert!(film.contains(&name.to_owned()), "{film:?}");
    }
    assert!(!film.contains(&CLIP_FRAMES.to_owned()));
    // The brief's stage reads the references, to put them into words.
    let brief = hidden(graph, "brief");
    assert!(!brief.contains(&"character".to_owned()), "{brief:?}");
    // A film stage with a layout of its own reads the frames there too.
    let request = film_request(true);
    assert_eq!(frames_of(&request.attachments), IN_ORDER);
    let film = stage(&request.graph, "film");
    assert!(region(&film["layout"], CLIP_FRAMES).is_some());
    assert_eq!(hidden(&request.graph, "film"), ["frame"]);
}

#[test]
fn only_a_task_that_films_is_arranged() {
    let unit = movie(Vec::new()).unit();
    let service = &unit.service;
    let maker = clip_maker();
    let graph = clip_graph();
    let root = unit.rig.project.root.clone();
    let plan = |args: &polywright_backend::tools::DispatchArgs| {
        service.hand_items(args, &graph, &root).unwrap().plan
    };
    let clip = plan(&clip_of(&[]));
    let films = service
        .filming(Some(&maker), clip.as_ref(), &graph)
        .unwrap();
    assert_eq!(films.target, Some(key("beat/01")));
    assert_eq!(films.parts.len(), 3);
    // A built-in agent's task films nothing.
    assert_eq!(service.filming(None, clip.as_ref(), &graph), None);
    // Nor does a graph with no stage that makes video, or no regions.
    assert_eq!(
        service.filming(Some(&maker), clip.as_ref(), &artist_graph()),
        None
    );
    let mut bare = graph.clone();
    bare.as_object_mut().unwrap().remove("layout");
    assert_eq!(service.filming(Some(&maker), clip.as_ref(), &bare), None);
    // A task that fills a part taking pictures on such a graph does not
    // film, whatever else the graph makes.
    let mut painter = maker.clone();
    painter.produces = vec![named("frame.picture")];
    unit.rig.store.inner.save_specialist(&painter).unwrap();
    let picture_args = handing("beat-video-generator", &[], Some("frame/other"));
    let drawn = service.hand_items(&picture_args, &graph, &root).unwrap();
    assert!(!drawn.filming);
    assert!(frames_of(&drawn.attachments).is_empty());
    // With no item to fill, a graph that makes video and nothing else
    // films what it is handed; one that also draws does not.
    let films = service.filming(Some(&maker), None, &graph).unwrap();
    assert_eq!(
        films,
        Filming {
            target: None,
            parts: Vec::new()
        }
    );
    let mut both = graph.clone();
    both["stages"][0]["output_routing"] = json!({"image/*": "frame"});
    both["stages"][0]["mode"] = json!("output");
    both["stages"][0]["output"] =
        json!({"artifacts": [{"name": "sketch", "mime_type": "image/*", "required": true}]});
    assert_eq!(service.filming(Some(&maker), None, &both), None);
    // Kinds that can't be read: nothing is arranged.
    unit.rig.store.fail.set("load_kinds");
    assert_eq!(service.filming(Some(&maker), clip.as_ref(), &graph), None);
}

// ── The saved Campaign Video Maker ─────────────────────────────────────────

/// The campaign's kinds, a post with its own picture (or none) that links
/// to two brand assets, and the Campaign Video Maker as it was saved: its
/// graph exactly, naming no kinds.
fn campaign(post_picture: bool, steps: Vec<Step>) -> Rig {
    let rig = Rig::new(steps).settings(UserSettings {
        autonomy: AutonomyLevel::Autonomous,
        ..UserSettings::default()
    });
    let store = &rig.store.inner;
    for text in [
        "id = \"brand_asset\"\nname = \"Brand asset\"\n[[parts]]\nname = \"file\"\naccepts = [\"image/*\"]\n",
        "id = \"social_post\"\nname = \"Social post\"\n[[parts]]\nname = \"picture\"\naccepts = [\"image/*\"]\n[[parts]]\nname = \"video\"\naccepts = [\"video/*\"]\n[[refs]]\nname = \"assets\"\nkind = \"brand_asset\"\nmany = true\n",
    ] {
        let kind: KindDef = toml::from_str(text).unwrap();
        store.save_kind(&kind).unwrap();
    }
    save_drawn(&rig, "brand_asset/logo", "file", 20, None, &[]);
    save_drawn(&rig, "brand_asset/product", "file", 21, None, &[]);
    let links = [
        ("assets", "brand_asset/logo"),
        ("assets", "brand_asset/product"),
    ];
    match post_picture {
        true => save_drawn(&rig, "social_post/launch", "picture", 22, None, &links),
        false => {
            let mut post = item("social_post/launch");
            post.refs = links.iter().map(|(name, to)| link(name, to)).collect();
            store.save_item(&post).unwrap();
        }
    }
    let maker = ProjectSpecialist {
        id: "campaign-video-maker".to_owned(),
        name: "Campaign Video Maker".to_owned(),
        consumes: Vec::new(),
        produces: Vec::new(),
        graph: campaign_graph(),
        stages: serde_json::from_value(json!([
            {"name": "brief", "role": "plan", "purpose": "prose", "outputs": []},
            {"name": "generate", "role": "make", "purpose": "video", "outputs": ["video/*"]}
        ]))
        .unwrap(),
        ..artist()
    };
    store.save_specialist(&maker).unwrap();
    let sora = ModelInfo {
        provider: "openai".to_owned(),
        model: "sora-2".to_owned(),
        output_types: vec!["video/mp4".to_owned()],
        ..brush()
    };
    rig.backend.inner.on_models(Ok(vec![muse(), sora]));
    rig
}

/// The request the Campaign Video Maker's task starts with, dispatched on
/// the launch post.
fn campaign_request(post_picture: bool) -> polywright_backend::TaskRequest {
    let args = json!({
        "specialist": "campaign-video-maker",
        "title": "Video for the launch post",
        "task": "Make the post's video",
        "items": ["social_post/launch"],
    });
    let mut h = campaign(
        post_picture,
        vec![
            calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
            reply("Started."),
        ],
    )
    .start();
    let conversation = h.open();
    h.say(&conversation, "Make the launch post's video");
    let task = h.task_started();
    let request = h.rig.backend.started_task(&task);
    h.stop();
    request
}

#[test]
fn the_saved_campaign_video_maker_opens_on_the_post_s_picture_never_on_a_brand_asset() {
    // What it should be handed: the post's own picture is the clip's one
    // frame; the brand assets the post links to are references, which its
    // brief stage reads and puts into words, and its generate stage is
    // not sent. Before, generate was sent all three, and the clip opened
    // on one and closed on another, whichever came first and last.
    let request = campaign_request(true);
    assert_eq!(
        frames_of(&request.attachments),
        ["social_post/launch: its picture"]
    );
    let places = placed(&request.attachments);
    for asset in [
        "brand_asset/logo: its file",
        "brand_asset/product: its file",
    ] {
        assert!(
            places.contains(&(asset.to_owned(), Some("brand_asset".to_owned()))),
            "{places:?}"
        );
    }
    let graph = &request.graph;
    let generate = hidden(graph, "generate");
    assert!(generate.contains(&"brand_asset".to_owned()), "{generate:?}");
    assert!(generate.contains(&"social_post".to_owned()), "{generate:?}");
    assert!(!generate.contains(&CLIP_FRAMES.to_owned()));
    assert!(!generate.contains(&"brief".to_owned()));
    let brief = hidden(graph, "brief");
    assert!(!brief.contains(&"brand_asset".to_owned()), "{brief:?}");
    // The design is still the one that was saved, apart from that: its
    // stages, their models and where the video goes.
    let saved = campaign_graph();
    assert_eq!(
        stage(graph, "generate")["output_routing"],
        stage(&saved, "generate")["output_routing"]
    );
    assert_eq!(
        graph["stages"].as_array().unwrap().len(),
        saved["stages"].as_array().unwrap().len()
    );
}

#[test]
fn a_post_with_no_picture_of_its_own_is_filmed_from_the_brief_alone() {
    let request = campaign_request(false);
    assert!(frames_of(&request.attachments).is_empty());
    // The brand assets still reach the brief's stage, and still never the
    // video stage: a clip never opens or closes on a reference.
    assert_eq!(request.attachments.len(), 2);
    let generate = hidden(&request.graph, "generate");
    assert!(generate.contains(&"brand_asset".to_owned()), "{generate:?}");
}
