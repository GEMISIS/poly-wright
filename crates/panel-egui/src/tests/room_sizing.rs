//! Every view that sizes itself by its room says the least it needs, the
//! same whatever the room: a pane counts a view that says nothing as
//! content of a natural height, at whatever height it first drew. Each
//! built-in view is drawn filling a tall and a short room; one that draws
//! a different height in each must say a least, and the least it says
//! must not move with the room. A view with no sample here fails, so the
//! next one added is checked too.

use egui::{Id, Rect, UiBuilder, vec2};
use panel_spec::slice::{LogEntry, SlicePart};

use super::*;
use crate::view::{ComponentState, Props, ViewCx, ViewNeeds};

/// What a view is drawn from in the sweep.
struct Sample {
    slice: ModelSlice,
    host: FakeHost,
    props: Value,
    linked: Option<ModelSlice>,
}

impl Sample {
    /// `slice` over the brand host, with no props.
    fn of(slice: ModelSlice) -> Self {
        Self {
            slice,
            host: FakeHost::brand(),
            props: json!({}),
            linked: None,
        }
    }

    /// With `props`.
    fn props(mut self, props: Value) -> Self {
        self.props = props;
        self
    }

    /// Over `host`.
    fn host(mut self, host: FakeHost) -> Self {
        self.host = host;
        self
    }
}

/// An item `kind/id` with one made part in `slot` at `path` of `mime`.
fn with_part(kind: &str, id: &str, (slot, path, mime): (&str, &str, &str)) -> SliceItem {
    let mut one = item(kind, id, json!({"title": "A"}));
    one.parts.push(SlicePart::made(slot, path, mime));
    one
}

/// `one`'s part in `slot`, as a slice.
fn asset(one: SliceItem, slot: &str) -> ModelSlice {
    ModelSlice::Asset {
        item: one,
        slot: slot.into(),
    }
}

/// A view drawn a second way in the sweep, named by its id and that way:
/// an animation told to show its sheet over its frames.
const FRAMES_WHOLE: &str = "view.animation both";

/// What `id` is drawn from in the sweep, or `None` when it has no sample.
fn sample(id: &str) -> Option<Sample> {
    let long: String = (0..80).map(|n| format!("Paragraph {n}.\n\n")).collect();
    let sprite = || {
        let host = super::media_panels::sprite_host();
        let hero = host.items["sprite/hero"].clone();
        Sample::of(asset(hero, "sprite")).host(host)
    };
    Some(match id {
        "view.table" | "view.tree" | "view.gallery" => Sample::of(brand_collection()),
        "view.field_grid" | "view.item_card" => Sample::of(brand_item("logo")),
        "view.chart" | "view.diagram" | "view.graph" => Sample::of(brand_collection()),
        "view.agent_status" | "view.command" => Sample::of(brand_item("logo")),
        "view.board" => Sample::of(brand_collection()).props(json!({"by": "type"})),
        "view.log" => Sample::of(ModelSlice::Log {
            entries: (1..=8)
                .map(|seq| {
                    entry(
                        seq,
                        Mutation::SetField {
                            item: "brand_asset/logo".into(),
                            path: "/title".into(),
                            value: json!("Logo"),
                        },
                    )
                })
                .collect::<Vec<LogEntry>>(),
        }),
        "view.text_doc" => Sample::of(ModelSlice::Item {
            item: item("note", "a", json!({"title": "A", "text": long})),
        })
        .props(json!({"field": "text"})),
        "view.image_canvas" => {
            let host = super::media_panels::media_host();
            let shore = host.items["brand_asset/honolulu"].clone();
            Sample::of(asset(shore, "content")).host(host)
        }
        "view.sprite_sheet" | "view.animation" => sprite(),
        // A picture cut into frames, as its component is compiled: the
        // sheet over the frames played.
        FRAMES_WHOLE => sprite().props(json!({"show": "both"})),
        "view.tile_set" => {
            let set = super::contracts::tile_set();
            let mut host = FakeHost::default();
            host.images
                .insert(set.key.clone(), egui::TextureId::Managed(0));
            host.sizes.insert(set.key.clone(), [128, 16]);
            Sample::of(asset(set, super::contracts::SHEET)).host(host)
        }
        "view.tile_grid" => {
            let mut level = item(
                "level",
                "one",
                json!({"grid": [["grass-top", "dirt"], ["dirt", "grass-top"]]}),
            );
            let set = super::contracts::tile_set();
            level.refs.insert("tiles".into(), vec![set.key.clone()]);
            let mut host = FakeHost::default();
            host.images
                .insert(format!("{}@sheet", set.key), egui::TextureId::Managed(0));
            host.sizes.insert(format!("{}@sheet", set.key), [128, 16]);
            Sample {
                linked: Some(ModelSlice::Collection { items: vec![set] }),
                ..Sample::of(ModelSlice::Item { item: level })
                    .props(json!({"cells_from": "grid", "tiles_via_link": "tiles"}))
                    .host(host)
            }
        }
        "view.audio" => {
            let song = with_part("sfx", "song", ("audio", "music/song.mp3", "audio/mpeg"));
            let mut host = FakeHost::default();
            host.durations.insert("sfx/song".into(), 30_600);
            host.waves.insert("sfx/song".into(), vec![0.5; 64]);
            Sample::of(asset(song, "audio")).host(host)
        }
        "view.lanes" => Sample::of(ModelSlice::Collection {
            items: vec![item(
                "cue",
                "a",
                json!({"title": "A", "lane": "Music", "start_ms": 0, "duration_ms": 1000}),
            )],
        }),
        "view.video" => {
            let clip = with_part("clip", "a", ("content", "film/a.mp4", "video/mp4"));
            let mut host = FakeHost::default();
            host.frames
                .insert("clip/a".into(), egui::TextureId::Managed(0));
            Sample::of(asset(clip, "content")).host(host)
        }
        "view.model3d" => Sample::of(asset(
            with_part(
                "mesh",
                "a",
                ("content", "models/a.glb", "model/gltf-binary"),
            ),
            "content",
        )),
        "view.file" => Sample::of(asset(
            with_part("paper", "a", ("source", "papers/a.pdf", "application/pdf")),
            "source",
        )),
        "view.document" => {
            let paper = with_part("paper", "a", ("source", "papers/a.pdf", "application/pdf"));
            let mut host = FakeHost::default();
            host.durations.insert("paper/a".into(), 3_000);
            host.frames
                .insert("paper/a".into(), egui::TextureId::Managed(0));
            Sample::of(asset(paper, "source")).host(host)
        }
        "view.table_file" => {
            let mut rows = with_part("study", "a", ("data", "data/a.csv", "text/csv"));
            let text: String = (0..200).map(|n| format!("{n},row {n}\n")).collect();
            rows.parts[0].size = Some(text.len() as u64);
            rows.parts[0].head = Some(text);
            Sample::of(asset(rows, "data"))
        }
        "view.preview_frame" => {
            let mut host = FakeHost::default();
            host.frames
                .insert("game".into(), egui::TextureId::Managed(0));
            Sample::of(ModelSlice::Empty {
                hint: String::new(),
            })
            .props(json!({"command": "game"}))
            .host(host)
        }
        "view.web" => Sample::of(ModelSlice::Empty {
            hint: String::new(),
        })
        .props(json!({"entry": "site/index.html"})),
        _ => return None,
    })
}

/// What `id` drew filling a room `room` tall, and the least it said.
fn drawn_in(id: &'static str, room: f32) -> (f32, Option<f32>) {
    let sample = sample(id).expect("a sample");
    let registry = Registry::builtin();
    let state = (sample, Value::Null, 0.0_f32, None::<f32>);
    let mut harness = Harness::builder()
        .with_size(vec2(480.0, room + 40.0))
        .build_ui_state(
            move |ui, state: &mut (Sample, ComponentState, f32, Option<f32>)| {
                let theme = Theme::default();
                let needs = ViewNeeds {
                    navigate: true,
                    transport: true,
                    ..ViewNeeds::default()
                };
                let (sample, view_state, drawn, said) = state;
                let cx = ViewCx {
                    theme: &theme,
                    host: &sample.host,
                    id: Id::unique(("room sizing", id)),
                    needs: &needs,
                    selected: &[],
                    empty_hint: "Nothing here",
                    region: None,
                    playback: Default::default(),
                    linked: sample.linked.as_ref(),
                    fill: true,
                    alone: true,
                    screen: None,
                    kind: None,
                };
                let rect = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), room));
                let mut child = ui.new_child(
                    UiBuilder::new()
                        .max_rect(rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                let top = child.cursor().top();
                let props = sample.props.as_object().cloned().unwrap_or_default();
                let view = registry.view_or_none(id.split(' ').next().unwrap_or(id));
                let _ = view.render(
                    &mut child,
                    &cx,
                    &sample.slice,
                    &Props::new(&props),
                    view_state,
                );
                *drawn = child.min_rect().bottom() - top;
                *said = crate::view::least_height(&child, cx.id);
            },
            state,
        );
    harness.run_steps(6);
    let (_, _, drawn, said) = harness.state();
    (*drawn, *said)
}

#[test]
fn every_view_that_sizes_itself_by_its_room_says_the_same_least_in_any_room() {
    let registry = Registry::builtin();
    let ids: Vec<&'static str> = registry
        .view_ids()
        .into_iter()
        .map(|id| &*Box::leak(id.to_owned().into_boxed_str()))
        .collect();
    let missing: Vec<&str> = ids
        .iter()
        .copied()
        .filter(|id| sample(id).is_none())
        .collect();
    assert!(
        missing.is_empty(),
        "no sample for {missing:?}: add one here, and if it sizes itself by its room, \
         have it say its least (`keep_least_height`)"
    );
    let mut grows = Vec::new();
    for id in ids.into_iter().chain([FRAMES_WHOLE]) {
        let (tall, tall_said) = drawn_in(id, 700.0);
        let (short, short_said) = drawn_in(id, 300.0);
        if (tall - short).abs() > 1.0 {
            assert!(
                tall_said.is_some() && short_said.is_some(),
                "{id} drew {tall} in a tall room and {short} in a short one, saying no least"
            );
            grows.push(id);
        }
        assert_eq!(
            tall_said, short_said,
            "{id} says a different least in a different room"
        );
    }
    // The sweep reaches the views that grow.
    for id in [
        "view.table",
        "view.text_doc",
        "view.image_canvas",
        "view.animation",
        "view.tile_grid",
        "view.preview_frame",
        "view.web",
    ] {
        assert!(
            grows.contains(&id),
            "{id} did not grow to its room: {grows:?}"
        );
    }
}
