//! The picture review: a model that reads pictures looks at a sprite's
//! frames, or a set's tiles, side by side, and says which are wrong.
//!
//! Measuring pixels finds a frame too large, a frame drawn twice, a tile
//! that is empty ([`crate::outputs::pixels`]). It cannot find a hero whose
//! red cloak came out a blue tunic, a hand with no arm, or a second
//! creature fused to the first: the live run of 2026-11-19 had each. A
//! model that reads pictures can, shown every frame at once.
//!
//! The review costs a model call, so it is not made for every sheet: it
//! is made when measuring already found something wrong with the part,
//! whose pictures are then going back to their agent anyway, and once
//! more when the repair it asked for lands, to see whether that put it
//! right. PolyWright draws the contact sheet ([`contact_sheet`]): each
//! picture as it is kept, enlarged so each of its pixels is a square, a
//! number over it. The model answers by a tool whose schema closes its
//! fields ([`SUBMIT_REVIEW`]): each problem, the number of the picture it
//! is in and what is wrong, against a fixed rubric ([`RUBRIC`]).
//!
//! Each problem is a finding on that picture, like one measured, so the
//! part's repair draws those pictures again and no others. It gets one
//! round: when the review of the repair still finds problems, repairing
//! stops ([`spent`]) and whoever asked is told in full what was asked,
//! what each attempt came back lacking and what can be done
//! ([`crate::mend`]), never another try.

use std::sync::Arc;
use std::time::Duration;

use image::{Rgba, RgbaImage};
use leviath_core::mime::{Blob, MimeRegistry, MimeType, Part};
use panel_spec::contract::ContractError;
use polywright_backend::{BlobSource, CancelToken, ToolSpec, TurnItem, TurnRequest, Usage};
use polywright_core::TaskId;
use polywright_core::capability::roles::Role;
use polywright_core::kind::animation::files::encode;
use polywright_core::kind::enlarge::enlarged;
use polywright_core::spend::CallSpend;
use serde::Deserialize;
use serde_json::json;

use crate::mend::Repair;
use crate::service::Service;

/// The tool the review is answered by.
pub(crate) const SUBMIT_REVIEW: &str = "submit_review";

/// What a picture the review found wrong was expected to be: how a
/// finding of the review is told from one that was measured.
pub(crate) const REVIEWED: &str = "a picture that passes its review: the subject the same in \
    every picture, whole, and as it was asked for";

/// Why repairing stops when the review of a repair still finds problems.
pub(crate) const REVIEW_SPENT: &str = "its pictures were reviewed, those found wrong were drawn \
    again once, and the review of that still finds problems";

/// What the reviewing model is told to look for.
pub(crate) const RUBRIC: &str = "You review game art that an image model drew one picture at a \
    time: the frames of an animated sprite, or the tiles of a tile set. You are shown them side \
    by side, each as it is kept, enlarged so each pixel is a square, with a number over it. \
    Report only what is plainly wrong in a picture, by its number: it shows a different \
    subject, or the subject in different colors or proportions, from the others; a limb or part \
    is missing, doubled or mangled; a second figure or a stray shape is in it; it does not show \
    what its line below says it is; it does not match what was asked for; a tile is an \
    unreadable smear, or does not belong to the set the others make. Never report a matter of \
    taste, the small size, visible pixels, or the plain background behind the pictures. For \
    each problem say in one sentence what is wrong and what to draw instead. Answer by calling \
    submit_review once; with nothing wrong, call it with no problems.";

/// The most tokens the review's answer takes: room to reason over a sheet
/// and still answer.
const REVIEW_TOKENS: u32 = 8_000;

/// How long one review may wait for the vision model, in milliseconds
/// ([`Service::look_budget_ms`]).
pub(crate) const LOOK_BUDGET_MS: u64 = 80_000;

/// About how many pixels a side a picture is enlarged towards on the
/// contact sheet.
const SHOWN: u32 = 128;

/// The gap between pictures on the contact sheet, in pixels.
const GAP: u32 = 8;

/// The height of the strip over a picture its number is in.
const STRIP: u32 = 22;

/// How many times a digit's 3 by 5 squares are enlarged.
const DIGIT: u32 = 3;

/// The digits 0 to 9, each 3 squares by 5, a bit a square from the top
/// left.
const DIGITS: [u16; 10] = [
    0b111_101_101_101_111,
    0b010_110_010_010_111,
    0b111_001_111_100_111,
    0b111_001_111_001_111,
    0b101_101_111_001_001,
    0b111_100_111_001_111,
    0b111_100_111_101_111,
    0b111_001_001_001_001,
    0b111_101_111_101_111,
    0b111_101_111_001_111,
];

/// One picture of a contact sheet.
#[derive(Debug, Clone)]
pub(crate) struct Cell {
    /// The pointer a finding about it has ([`crate::outputs::pixels`]).
    pub(crate) pointer: String,
    /// What it is, in words: `run frame 4`, `tile 7 (ground-top)`.
    pub(crate) label: String,
    /// The picture, as it is kept.
    pub(crate) picture: RgbaImage,
}

/// Draw `n` on `sheet`, its top left at `(left, top)`.
fn number(sheet: &mut RgbaImage, n: usize, (left, top): (u32, u32)) {
    for (digit, at) in n.to_string().bytes().zip(0..) {
        let squares = DIGITS[usize::from(digit - b'0')];
        for square in (0..15_u32).filter(|square| squares >> (14 - square) & 1 == 1) {
            let x = left + at * 4 * DIGIT + (square % 3) * DIGIT;
            let y = top + (square / 3) * DIGIT;
            for (dx, dy) in (0..DIGIT).flat_map(|dy| (0..DIGIT).map(move |dx| (dx, dy))) {
                sheet.put_pixel(x + dx, y + dy, Rgba([255, 255, 255, 255]));
            }
        }
    }
}

/// The contact sheet of `rows` (a state's frames, or a row of tiles):
/// each picture enlarged by a whole factor to about [`SHOWN`] pixels, on
/// mid grey so a pale fringe and a dark one both show, its number over
/// it, counting from 1 across the rows in order.
pub(crate) fn contact_sheet(rows: &[Vec<Cell>]) -> RgbaImage {
    let cells = rows.iter().flatten();
    let largest = cells.map(|cell| cell.picture.width().max(cell.picture.height()));
    let largest = largest.max().unwrap_or(1).max(1);
    let by = (SHOWN / largest).max(1);
    let side = largest * by;
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0).max(1) as u32;
    let width = GAP + columns * (side + GAP);
    let height = GAP + rows.len().max(1) as u32 * (STRIP + side + GAP);
    let mut sheet = RgbaImage::from_pixel(width, height, Rgba([64, 64, 64, 255]));
    let mut n = 0;
    for (row, y) in rows.iter().zip(0..) {
        for (cell, x) in row.iter().zip(0..) {
            n += 1;
            let (left, top) = (GAP + x * (side + GAP), GAP + y * (STRIP + side + GAP));
            number(&mut sheet, n, (left, top));
            let mut shown = RgbaImage::from_pixel(side, side, Rgba([128, 128, 128, 255]));
            image::imageops::overlay(&mut shown, &enlarged(&cell.picture, by), 0, 0);
            image::imageops::replace(&mut sheet, &shown, left.into(), (top + STRIP).into());
        }
    }
    sheet
}

/// The review's answer, as its tool takes it.
#[derive(Debug, Deserialize)]
struct Review {
    #[serde(default)]
    problems: Vec<Problem>,
}

/// One problem of a review.
#[derive(Debug, Deserialize)]
struct Problem {
    /// The number of the picture it is in.
    picture: usize,
    /// What is wrong, and what to draw instead.
    problem: String,
}

/// [`SUBMIT_REVIEW`] for a sheet of `pictures` pictures.
fn tool(pictures: usize) -> ToolSpec {
    ToolSpec {
        name: SUBMIT_REVIEW.to_owned(),
        description: "Hand back your review of the pictures: each problem, in the picture it \
            is in."
            .to_owned(),
        parameters: json!({
            "type": "object",
            "properties": {
                "problems": {
                    "type": "array",
                    "description": "Every problem; empty when nothing is wrong.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "picture": {"type": "integer", "minimum": 1, "maximum": pictures,
                                        "description": "The number over the picture."},
                            "problem": {"type": "string",
                                        "description": "What is wrong and what to draw instead, in a sentence."}
                        },
                        "required": ["picture", "problem"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["problems"],
            "additionalProperties": false
        }),
    }
}

/// The findings a review's `arguments` hold about `cells`: one a picture
/// it names, the first said of it; `Err` when they are no review. A
/// problem in a picture there is none of, or one that says nothing, is
/// passed over.
fn findings(arguments: &serde_json::Value, cells: &[&Cell]) -> Result<Vec<ContractError>, String> {
    let review: Review = serde_json::from_value(arguments.clone())
        .map_err(|error| format!("the review didn't hold to its fields: {error}"))?;
    let mut found: Vec<ContractError> = Vec::new();
    for problem in review.problems {
        let said = problem.problem.trim();
        let cell = problem.picture.checked_sub(1).and_then(|at| cells.get(at));
        let Some(cell) = cell.filter(|_| !said.is_empty()) else {
            continue;
        };
        if found.iter().any(|known| known.pointer == cell.pointer) {
            continue;
        }
        let error = ContractError::new(&cell.pointer, REVIEWED, format!("{}: {said}", cell.label));
        found.push(error.fix(format!(
            "draw {} again so this is put right: {said}",
            cell.label
        )));
    }
    Ok(found)
}

/// Whether `repair`'s part has had its round of review: its last attempt
/// was found wrong by the review, and so was one before it, which the
/// attempt between was sent to put right.
pub(crate) fn spent(repair: &Repair) -> bool {
    let mut reviewed = repair
        .failures
        .iter()
        .rev()
        .map(|failure| failure.diffs.iter().any(|diff| diff.expected == REVIEWED));
    reviewed.next() == Some(true) && reviewed.any(|found| found)
}

/// Whether `repair`'s last attempt was found wrong by the review, so the
/// repair that lands next is reviewed too.
pub(crate) fn owed(repair: &Repair) -> bool {
    let last = repair.failures.last();
    last.is_some_and(|failure| failure.diffs.iter().any(|diff| diff.expected == REVIEWED))
}

impl Service {
    /// Have the pictures in `rows` reviewed, `task` paying for the call:
    /// `what` says what they are and `asked` what was asked for. What the
    /// review found wrong, a finding a picture; `Err` says why there is no
    /// review (no model answered in time, or its answer was none).
    pub(crate) fn review_sheet(
        &self,
        task: &TaskId,
        rows: &[Vec<Cell>],
        (what, asked): (&str, &str),
    ) -> Result<Vec<ContractError>, String> {
        let cells: Vec<&Cell> = rows.iter().flatten().collect();
        let listed: Vec<String> = cells
            .iter()
            .zip(1..)
            .map(|(cell, n)| format!("{n}: {}", cell.label))
            .collect();
        let text = format!(
            "{what}\n\nWhat was asked for:\n{}\n\nThe pictures, by the number over each:\n{}",
            asked.trim(),
            listed.join("\n")
        );
        let registry = MimeRegistry::builtin();
        let png: MimeType = "image/png".parse().expect("a well-known type");
        let bytes: Arc<[u8]> = Arc::from(encode(&contact_sheet(rows)));
        let blob = Blob::new(png, bytes.to_vec()).named("pictures.png");
        let stored = blob.describe(&registry);
        let sha = stored.sha256.clone();
        let blobs = BlobSource::new(move |blob| (blob.sha256 == sha).then(|| Arc::clone(&bytes)));
        let cancel = CancelToken::new();
        let request = TurnRequest {
            instructions: RUBRIC.to_owned(),
            context: Vec::new(),
            history: vec![TurnItem::User {
                text,
                parts: vec![Part::stored(stored)],
            }],
            tools: vec![tool(cells.len())],
            models: self.turn_models(&self.user_settings(), Role::Vision),
            blobs,
            effort: Some("low".to_owned()),
            max_output_tokens: Some(REVIEW_TOKENS),
            cancel: cancel.clone(),
        };
        let budget = self
            .look_budget_ms
            .load(std::sync::atomic::Ordering::SeqCst);
        let ended = self.runtime.block_on(async {
            let turn = self.reasoner.turn(request, Arc::new(|_| {}));
            tokio::time::timeout(Duration::from_millis(budget), turn).await
        });
        let Ok(ended) = ended else {
            // Stopped, and counted all the same: the call was sent, at a
            // cost nobody said.
            cancel.cancel();
            let sent = Usage {
                spent: CallSpend {
                    priced_micros: 0,
                    unpriced: true,
                    calls: 1,
                },
                ..Usage::default()
            };
            self.task_call_spent(task, &sent);
            return Err("no model that reads pictures answered in time".to_owned());
        };
        let usage = ended.as_ref().map_or_else(|f| f.usage, |o| o.usage);
        self.task_call_spent(task, &usage);
        let outcome =
            ended.map_err(|failure| format!("the model that reads pictures failed: {failure}"))?;
        let call = outcome.items.iter().find_map(|item| match item {
            TurnItem::ToolCall {
                name, arguments, ..
            } if name == SUBMIT_REVIEW => Some(arguments),
            _ => None,
        });
        let arguments = call.ok_or("the model that reads pictures gave no review")?;
        findings(arguments, &cells)
    }
}

#[cfg(test)]
mod tests;
