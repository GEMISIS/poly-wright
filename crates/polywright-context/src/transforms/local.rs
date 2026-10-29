//! The built-in transforms: the four that run in process, and the three
//! that only name a background job.

use std::collections::BTreeSet;
use std::io::Cursor;
use std::sync::Arc;

use image::{DynamicImage, ImageFormat};
use serde_json::{Map, Value, json};

use super::{Context, Output, OutputFile, OutputItem, Transform, TransformError};
use crate::item::ItemRecord;
use crate::kind::PartSlot;

impl From<image::ImageError> for TransformError {
    fn from(error: image::ImageError) -> Self {
        TransformError::Failed(format!("the picture can't be read or written: {error}"))
    }
}

/// Every built-in transform.
pub(super) fn builtin() -> Vec<Arc<dyn Transform>> {
    vec![
        Arc::new(Tabulate),
        Arc::new(SeriesExtract),
        Arc::new(Thumbnail),
        Arc::new(SpriteFramesSplit),
        Arc::new(HeavyTransform("tf.image_regions")),
        Arc::new(HeavyTransform("tf.ocr")),
        Arc::new(HeavyTransform("tf.transcribe")),
    ]
}

/// The slot an image output goes in.
fn image_slot() -> Vec<PartSlot> {
    vec![PartSlot {
        name: "image".to_owned(),
        accepts: vec!["image/*".to_owned()],
        many: false,
        description: "The computed picture.".to_owned(),
        purpose: None,
        contract: None,
        spec: serde_json::Map::new(),
    }]
}

/// One output item of `fields`.
fn item(fields: Value) -> OutputItem {
    OutputItem {
        fields: fields.as_object().cloned().unwrap_or_default(),
        files: Vec::new(),
    }
}

/// A param that is a whole number of at least 1.
fn count(config: &Map<String, Value>, name: &str) -> Option<u32> {
    config
        .get(name)
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| *n >= 1)
}

/// `image` as PNG bytes.
pub(super) fn png(image: &DynamicImage) -> Result<Vec<u8>, TransformError> {
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, ImageFormat::Png)?;
    Ok(out.into_inner())
}

/// One output item per `(fields, file name, picture)`, each picture a PNG
/// in the `image` slot.
pub(super) fn pictures(
    members: Vec<(Value, String, DynamicImage)>,
) -> Result<Output, TransformError> {
    let mut items = Vec::new();
    for (fields, name, image) in members {
        let mut out = item(fields);
        out.files.push(OutputFile {
            slot: "image".to_owned(),
            name,
            bytes: png(&image)?,
        });
        items.push(out);
    }
    Ok(Output { items })
}

/// The picture of the one input item.
pub(super) fn picture<'a>(
    cx: &'a Context<'a>,
    what: &str,
) -> Result<(&'a ItemRecord, DynamicImage), TransformError> {
    let item = cx.one(what)?;
    let part = cx.part(item, "image/*")?;
    Ok((item, image::load_from_memory(&cx.bytes(part)?)?))
}

/// `tf.tabulate`: items as a table, a column per field.
struct Tabulate;

impl Transform for Tabulate {
    fn id(&self) -> &str {
        "tf.tabulate"
    }

    fn run(&self, cx: &Context<'_>) -> Result<Output, TransformError> {
        let columns: Vec<String> = match cx.config.get("columns") {
            Some(given) => serde_json::from_value(given.clone())
                .map_err(|e| TransformError::Config(format!("columns must be names: {e}")))?,
            None => self.infer(cx),
        };
        let rows: Vec<Value> = cx
            .items
            .iter()
            .map(|item| {
                let cells = columns.iter().map(|c| item.fields.get(c).cloned());
                Value::Array(cells.map(Option::unwrap_or_default).collect())
            })
            .collect();
        let keys: Vec<String> = cx.items.iter().map(|i| i.key().to_string()).collect();
        Ok(Output {
            items: vec![item(
                json!({"columns": columns, "rows": rows, "keys": keys}),
            )],
        })
    }
}

impl Tabulate {
    /// The columns when none are given: the first item's kind's fields in
    /// its schema, else every field the items have.
    fn infer(&self, cx: &Context<'_>) -> Vec<String> {
        let declared: Vec<String> = cx
            .items
            .first()
            .and_then(|first| cx.catalog.get(first.kind.as_str()))
            .and_then(|kind| kind.fields.as_ref())
            .and_then(|schema| schema.get("properties"))
            .and_then(Value::as_object)
            .map(|props| props.keys().cloned().collect())
            .unwrap_or_default();
        if !declared.is_empty() {
            return declared;
        }
        let all: BTreeSet<&String> = cx.items.iter().flat_map(|i| i.fields.keys()).collect();
        all.into_iter().cloned().collect()
    }
}

/// `tf.series_extract`: two numeric fields of many items as points.
struct SeriesExtract;

impl Transform for SeriesExtract {
    fn id(&self) -> &str {
        "tf.series_extract"
    }

    fn run(&self, cx: &Context<'_>) -> Result<Output, TransformError> {
        let field = |name: &str| {
            cx.config
                .get(name)
                .and_then(Value::as_str)
                .ok_or_else(|| TransformError::Config(format!("tf.series_extract needs {name:?}")))
        };
        let (x, y) = (field("x")?, field("y")?);
        let mut points: Vec<(f64, f64)> = cx
            .items
            .iter()
            .filter_map(|i| {
                let at = |name: &str| i.fields.get(name).and_then(Value::as_f64);
                Some((at(x)?, at(y)?))
            })
            .collect();
        points.sort_by(|a, b| a.0.total_cmp(&b.0));
        let points: Vec<Value> = points.iter().map(|(x, y)| json!([x, y])).collect();
        Ok(Output {
            items: vec![item(json!({"x": x, "y": y, "points": points}))],
        })
    }
}

/// `tf.thumbnail`: a small copy of a picture.
struct Thumbnail;

impl Transform for Thumbnail {
    fn id(&self) -> &str {
        "tf.thumbnail"
    }

    fn slots(&self) -> Vec<PartSlot> {
        image_slot()
    }

    fn run(&self, cx: &Context<'_>) -> Result<Output, TransformError> {
        let size = count(cx.config, "size").unwrap_or(64);
        let (_, full) = picture(cx, "tf.thumbnail")?;
        // A picture already within the size is kept as it is, not enlarged.
        let small = match full.width() <= size && full.height() <= size {
            true => full,
            false => full.thumbnail(size, size),
        };
        let fields = json!({"width": small.width(), "height": small.height()});
        pictures(vec![(fields, "thumbnail.png".to_owned(), small)])
    }
}

/// `tf.sprite_frames_split`: a sprite sheet cut into frame pictures.
struct SpriteFramesSplit;

impl SpriteFramesSplit {
    /// The frames' rectangles (`[x, y, w, h]`) in a sheet `width` by
    /// `height`: a grid (`cols` and `rows`, or `frame_width` and
    /// `frame_height`), else the sheet item's own `frames` index.
    fn rects(
        cx: &Context<'_>,
        sheet: &ItemRecord,
        width: u32,
        height: u32,
    ) -> Result<Vec<[u32; 4]>, TransformError> {
        let cfg = cx.config;
        let grid = match (
            count(cfg, "cols"),
            count(cfg, "rows"),
            count(cfg, "frame_width"),
            count(cfg, "frame_height"),
        ) {
            (Some(cols), Some(rows), _, _) => Some((cols, rows, width / cols, height / rows)),
            (_, _, Some(w), Some(h)) => Some((width / w, height / h, w, h)),
            _ => None,
        };
        let rects: Vec<[u32; 4]> = match grid {
            Some((cols, rows, w, h)) => (0..rows)
                .flat_map(|row| (0..cols).map(move |col| [col * w, row * h, w, h]))
                .collect(),
            None => Self::indexed(sheet)?,
        };
        let outside = rects.iter().any(|[x, y, w, h]| {
            *w == 0 || *h == 0 || x.saturating_add(*w) > width || y.saturating_add(*h) > height
        });
        if outside || rects.is_empty() {
            return Err(TransformError::Config(format!(
                "the frames don't fit a {width}x{height} sheet"
            )));
        }
        Ok(rects)
    }

    /// The `frames` index (`[{x, y, w, h}]`) the sheet item carries.
    fn indexed(sheet: &ItemRecord) -> Result<Vec<[u32; 4]>, TransformError> {
        let index = sheet
            .fields
            .get("frames")
            .and_then(Value::as_array)
            .ok_or_else(|| {
                TransformError::Config(
                    "give cols and rows, or frame_width and frame_height, or a sheet with frames"
                        .to_owned(),
                )
            })?;
        let part = |frame: &Value, name: &str| {
            frame
                .get(name)
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
        };
        Ok(index
            .iter()
            .map(|f| {
                [
                    part(f, "x").unwrap_or(0),
                    part(f, "y").unwrap_or(0),
                    part(f, "w").unwrap_or(0),
                    part(f, "h").unwrap_or(0),
                ]
            })
            .collect())
    }
}

impl Transform for SpriteFramesSplit {
    fn id(&self) -> &str {
        "tf.sprite_frames_split"
    }

    fn slots(&self) -> Vec<PartSlot> {
        image_slot()
    }

    fn many(&self) -> bool {
        true
    }

    fn run(&self, cx: &Context<'_>) -> Result<Output, TransformError> {
        let (item, sheet) = picture(cx, "tf.sprite_frames_split")?;
        let rects = Self::rects(cx, item, sheet.width(), sheet.height())?;
        pictures(
            rects
                .into_iter()
                .enumerate()
                .map(|(index, [x, y, w, h])| {
                    let fields = json!({"index": index, "x": x, "y": y, "w": w, "h": h});
                    let name = format!("frame-{:04}.png", index + 1);
                    (fields, name, sheet.crop_imm(x, y, w, h))
                })
                .collect(),
        )
    }
}

/// A transform that runs as a background job, so only names itself here.
struct HeavyTransform(&'static str);

impl Transform for HeavyTransform {
    fn id(&self) -> &str {
        self.0
    }

    fn heavy(&self) -> bool {
        true
    }

    fn run(&self, _cx: &Context<'_>) -> Result<Output, TransformError> {
        Err(TransformError::Heavy(self.0.to_owned()))
    }
}
