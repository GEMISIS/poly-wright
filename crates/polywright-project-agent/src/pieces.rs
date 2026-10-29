//! Parts that keep several still pictures: how an agent that fills one
//! draws its pieces.
//!
//! A tile set's tiles are six files, each one tile. Left to its own
//! design, an agent drew them as its design said, and a design that makes
//! two kinds in one line ran both kinds' picture stages: live run 6's
//! Sprite Artist drew a character sheet for a tile set's task, then one
//! picture of all six tiles, and failed its own check. So when a dispatch
//! aims at an item and fills a part of it that keeps many still pictures,
//! the task gets a [`PiecesJob`] on its plan, worked out in code
//! ([`prepare`]): how many pieces, which to draw, what each is called and
//! the file it lands as. Its run follows a graph built here from the
//! agent's design ([`graph`]), which keeps the design's inputs, references
//! and models and none of its picture stages, so a task for one kind never
//! runs another kind's:
//!
//! ```mermaid
//! flowchart LR
//!   plan["plan (design's text model)"] -->|brief, piece_1..n| draw_1["draw_1 (image model)"]
//!   draw_1 -->|drawn| keep_1["keep_1: export .pw-pieces/1.png"]
//!   draw_1 -.->|not drawn| draw_2
//!   keep_1 --> draw_2["draw_2"]
//!   draw_2 --> more["... each piece in turn"]
//!   more --> report["report: say what was saved"]
//! ```
//!
//! Each piece has its own two steps, one after another, so the run draws
//! every planned piece in order and no model chooses whether to go round
//! again (as [`crate::animate`]'s frames do). The plan, the one open step,
//! writes the look every piece shares to `brief` (never the pieces
//! themselves: live run 7's brief listed every tile's colours, and two of
//! its six tiles came back as sheets of all six) and what each piece
//! alone shows to its own region (`piece_3`), which PolyWright seeds with
//! the piece's name ([`inputs`]), beginning with that name, or one the
//! plan gives it, which the set keeps once it lands. A piece's image step
//! is prompted with PolyWright's word that it draws that one piece alone
//! (`alone_3`, [`PiecesJob::alone`]), the brief and its own region, and
//! nothing else, shown the design's references (the
//! set's tiles already made, a character it must match), into a `drawn`
//! region emptied as it starts; its keep step, on Spark with none of the
//! store's tools ([`OWN_TOOLS`]), exports that picture as the piece's
//! staging file. A piece the image step doesn't draw skips its keep step,
//! so an earlier picture is never saved as a later piece. What lands is
//! put in place in code ([`crate::outputs`]): each piece cut to the part's
//! picture rules, at its file, the part's files in their order.

use std::path::Path;

use leviath_core::mime::MimeType;
use panel_spec::contract;
use polywright_backend::tools::DispatchArgs;
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::pieces::{PieceShape, PiecesJob, Planning, STAGING, Sheet};
use polywright_core::kind::{
    Contract, ContractError, DEFAULT_LAYOUT_FILE, KindCatalog, Layout, PartSlot,
};
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::task::MADE_REGION;
use serde_json::{Value, json};

use crate::context_mcp::OWN_TOOLS;
use crate::job_graph::{
    Kept, hidden, image_model, kept, permissions, routing, step_model, text_model,
};

/// The input the job is described in.
pub(crate) const PIECES: &str = "pieces";

/// The regions the graph adds, beside the design's inputs, its references
/// and each piece's own; and the design's region for what its media
/// stages make, which no stage of the graph writes.
const OWN_REGIONS: [&str; 5] = [PIECES, "brief", "drawn", "conversation", MADE_REGION];

/// The region, and the input, of what piece `n` alone shows.
fn region(n: u32) -> String {
    format!("piece_{n}")
}

/// The region, and the input, of PolyWright's word that piece `n` is
/// drawn alone ([`PiecesJob::alone`]), which its picture model reads
/// first.
fn alone(n: u32) -> String {
    format!("alone_{n}")
}

/// Whether `slot` keeps several still pictures: many files, each an
/// `image@1` (a deck's cards).
pub(crate) fn many_stills(slot: &PartSlot) -> bool {
    slot.many && slot.holds(Contract::Image) && pictures(slot)
}

fn pictures(slot: &PartSlot) -> bool {
    slot.accepts.iter().any(|mime| mime.starts_with("image/"))
}

/// The extension a piece of `slot` is kept with: PNG, which keeps a cut-out
/// background, when it takes it, else JPEG; `None` when it takes neither.
fn extension(slot: &PartSlot) -> Option<&'static str> {
    [("image/png", "png"), ("image/jpeg", "jpg")]
        .into_iter()
        .find(|(mime, _)| MimeType::parse(mime).is_ok_and(|mime| mime.matches_any(&slot.accepts)))
        .map(|(_, ext)| ext)
}

/// Whether the pieces' graph can be built from `design`: it has a text
/// stage to plan on and a stage that draws pictures.
pub(crate) fn draws_pieces(design: &Value) -> bool {
    text_model(design).is_some() && image_model(design).is_some()
}

/// The job for `args` on `specialist`, whose design is `design`, when the
/// task fills a part keeping several still pictures of the item it is
/// aimed at (`aim`, whose record is `target`), a kind of `catalog` the
/// agent makes: the part the dispatch names (`args.slot`), else the one
/// part of the kind's the agent makes that takes pictures. `None` when it
/// fills no such part, when it is aimed at no item (a piece's file is
/// named after its item), and when the design has no text stage and no
/// picture stage to build the graph from. Files are looked for in the
/// project at `root`.
pub(crate) fn prepare(
    (specialist, design): (&ProjectSpecialist, &Value),
    args: &DispatchArgs,
    (catalog, aim, target): (&KindCatalog, Option<&ItemKey>, Option<&ItemRecord>),
    root: &Path,
) -> Result<Option<PiecesJob>, String> {
    let Some(aim) = aim else {
        return Ok(None);
    };
    if !draws_pieces(design) {
        return Ok(None);
    }
    let own = specialist
        .produces
        .iter()
        .filter(|kind| kind.kind == aim.kind);
    let slots: Vec<&PartSlot> = own.flat_map(|kind| kind.slots(catalog)).collect();
    let found = match &args.slot {
        Some(named) => slots.into_iter().find(|slot| slot.name == *named),
        None => match slots
            .into_iter()
            .filter(|slot| pictures(slot))
            .collect::<Vec<_>>()[..]
        {
            [only] => Some(only),
            _ => None,
        },
    };
    let Some((slot, ext)) = found.and_then(|slot| extension(slot).map(|ext| (slot, ext))) else {
        return Ok(None);
    };
    let kind = aim.kind.as_str();
    let layout = catalog.get(kind).and_then(|def| def.layout.clone());
    let layout = layout.unwrap_or_else(|| Layout::new(kind, DEFAULT_LAYOUT_FILE));
    let target = target.filter(|record| record.key() == *aim);
    if slot.holds(Contract::TileSheet) {
        return packed((aim, slot), (catalog, target), &layout).map(Some);
    }
    if !many_stills(slot) {
        return Ok(None);
    }
    let fields = target
        .map(|record| record.fields.clone())
        .unwrap_or_default();
    let rules = match catalog.part_spec(kind, &slot.name, &fields) {
        Some(Ok(spec)) => spec.picture_rules(),
        Some(Err(errors)) => return Err(spec_problem(&slot.name, &errors)),
        None => None,
    };
    let held: Vec<String> = target
        .map(|record| {
            let parts = record.parts.iter().filter(|part| part.slot == slot.name);
            parts.map(|part| part.path.as_str().to_owned()).collect()
        })
        .unwrap_or_default();
    let planning = Planning {
        part: (&aim.kind, &slot.name),
        id: &aim.id.0,
        layout: (&layout, ext),
        count: args.count,
        names: &[],
        held: &held,
        missing: args.missing,
    };
    let mut job = PiecesJob::plan(planning, &|path| root.join(path).is_file())?;
    job.rules = rules.map(|rules| rules.describe()).unwrap_or_default();
    Ok(Some(job))
}

/// What a dispatch is told when the part's spec can't make it: each
/// problem, and that the spec is the item's fields to fill.
pub(crate) fn spec_problem(slot: &str, errors: &[ContractError]) -> String {
    format!(
        "the {slot} part's spec isn't complete, so it can't be made: fill the item's spec \
         fields first.\n{}",
        contract::lines(errors)
    )
}

/// The job for the tile sheet `slot` of the item `aim`, whose record is
/// `target`: each tile its spec names drawn alone as a piece, then packed
/// into the sheet's grid ([`SheetSpec`], always, whatever the kind's other
/// values) at its file (the item's own PNG, else the one `layout` names).
/// `Err` when the item's spec is not complete (it names no tiles, say).
fn packed(
    (aim, slot): (&ItemKey, &PartSlot),
    (catalog, target): (&KindCatalog, Option<&ItemRecord>),
    layout: &Layout,
) -> Result<PiecesJob, String> {
    let fields = target
        .map(|record| record.fields.clone())
        .unwrap_or_default();
    let spec = match catalog.part_spec(aim.kind.as_str(), &slot.name, &fields) {
        Some(Ok(spec)) => spec,
        Some(Err(errors)) => return Err(spec_problem(&slot.name, &errors)),
        None => return Err(format!("the {} part names no contract", slot.name)),
    };
    let sheet = spec
        .sheet()
        .ok_or_else(|| format!("the {} part is no tile sheet", slot.name))?;
    let held = target.and_then(|record| {
        record
            .parts
            .iter()
            .find(|part| part.slot == slot.name && part.path.as_str().ends_with(".png"))
            .map(|part| part.path.as_str().to_owned())
    });
    let path = match held {
        Some(path) => path,
        None => layout
            .path_for(&aim.id.0, &slot.name, 1, "png")?
            .as_str()
            .to_owned(),
    };
    let side = sheet.tile_size;
    let grid = Sheet {
        size: sheet.size(),
        tile: (side, side),
    };
    let mut job = PiecesJob::packed((&aim.kind, &slot.name), &path, &sheet.tiles, grid)?;
    job.rules = spec
        .picture_rules()
        .map(|rules| rules.describe())
        .unwrap_or_default();
    Ok(job)
}

/// What the run is sent for `job`: its brief as the [`PIECES`] input, and
/// each piece's own input, which PolyWright seeds with the piece's place
/// and name for the plan to say more of.
pub(crate) fn inputs(job: &PiecesJob) -> Vec<(String, String)> {
    let mut sent = vec![(PIECES.to_owned(), job.brief())];
    for piece in &job.pieces {
        // A piece the set adds has no name yet: its plan gives it one apart
        // from the set's, and says what it is.
        let new = match (&piece.name, job.kept.is_empty()) {
            (None, false) => format!(
                ", new to the set: begin its words with a name of its own, none of {}, then \
                 `{}.` or `{}.`, and",
                job.kept.join(", "),
                PieceShape::Fill.word(),
                PieceShape::Subject.word(),
            ),
            _ => ":".to_owned(),
        };
        let text = format!(
            "{} of the {} in the {} part{new} draw it as the task describes it.",
            PiecesJob::called(piece),
            job.count,
            job.slot
        );
        sent.push((region(piece.n), text));
        sent.push((alone(piece.n), job.alone(piece)));
    }
    sent
}

/// The graph `job`'s run follows, from the agent's `design`, in the shape
/// the module docs draw. `None` when the design has no text stage or no
/// stage that draws pictures.
pub(crate) fn graph(design: &Value, job: &PiecesJob) -> Option<Value> {
    let image = image_model(design)?;
    let text = text_model(design)?;
    let says = "What to draw: the part's pieces, what each is called and the file it is \
                saved as.";
    let Kept {
        mut inputs,
        mut regions,
        references,
    } = kept(design, (PIECES, says), &OWN_REGIONS);
    let own: Vec<String> = job.pieces.iter().map(|piece| region(piece.n)).collect();
    let solo: Vec<String> = job.pieces.iter().map(|piece| alone(piece.n)).collect();
    let ours = |name: &Value| own.iter().chain(&solo).any(|own| name == own.as_str());
    regions.retain(|region| !ours(&region["name"]));
    inputs.retain(|input| !ours(&input["name"]));
    let images = json!(["image/*"]);
    regions.extend([
        json!({"name": PIECES, "kind": "pinned", "budget": "3%", "volatility": "stable"}),
        json!({"name": "brief", "kind": "pinned", "budget": "3%", "volatility": "stable"}),
    ]);
    for ((piece, name), solo) in job.pieces.iter().zip(&own).zip(&solo) {
        regions.push(json!({"name": name, "kind": "pinned", "budget": "1%"}));
        regions.push(json!({"name": solo, "kind": "pinned", "budget": "1%"}));
        let called = PiecesJob::called(piece);
        for (input, says) in [
            (name, format!("What {called} alone shows.")),
            (solo, format!("That {called} is drawn alone.")),
        ] {
            inputs.push(json!({
                "name": input,
                "type": {"kind": "text", "multiline": true},
                "description": says,
                "binds": [{"region": input}],
            }));
        }
    }
    regions.extend([
        json!({"name": "drawn", "kind": {"kind": "sliding_window", "max_items": 1},
               "budget": "15%", "accepts": images}),
        json!({"name": "conversation", "kind": {"kind": "sliding_window", "max_items": 20},
               "budget": "6%"}),
    ]);
    let first = format!("draw_{}", job.pieces.first()?.n);
    let mut stages = vec![json!({
        "name": "plan",
        "description": "Plan the look the pieces share and what each one shows",
        "model": text,
        "tools": ["read_file", "read_files", "list_dir", "context_write"],
        "max_iterations": 8 + job.pieces.len(),
        "max_revisits": 2,
        "tool_routing": routing(),
        "system_prompt": format!(
            "You work for PolyWright, planning a part made of separate pictures, one a piece. \
             `{PIECES}` says the pieces to draw, what each is called and the file it is saved \
             as; `task` and `items` say what they are for, and the regions of pictures show \
             how they must look. Write to `brief` with context_write the look every piece \
             shares: the style, lighting, scale and a few shared colours, in the project's \
             style. Every piece is drawn from the brief, so never name, list or count the \
             pieces in it, nor give any one piece's colours or materials: what each piece is \
             goes in its own region. Never put a frame, border, margin or outline around a \
             whole picture in the brief, nor a background colour behind the pieces. Then write \
             to each piece's own region ({}) what that piece alone shows, in a sentence or \
             two. Begin each piece's region with its name, a colon and `{FILL}.` or \
             `{SUBJECT}.`: `{FILL}` for a surface the set repeats side by side (ground, dirt, \
             stone, water, sky), drawn edge to edge so it tiles seamlessly; `{SUBJECT}` for a \
             thing placed on a surface (a leaf, a flower, a sign, a platform), drawn alone on a \
             plain flat background PolyWright removes (`dirt: {FILL}. Packed brown earth ...`, \
             `exit-sign: {SUBJECT}. A wooden post ...`). The name is the one it has, else a \
             short one of your own in lowercase words joined by dashes; the set keeps these \
             names. Never write to the alone_ regions. Never ask the user. You are done when \
             `brief` and each piece's region are written.",
            own.join(", "),
            FILL = PieceShape::Fill.word(),
            SUBJECT = PieceShape::Subject.word(),
        ),
    })];
    let mut edges = vec![
        json!({"name": "draw", "from": "plan", "to": first,
               "hint": "The brief and each piece are written",
               "gate": {"require_region_updated": "brief",
                        "message": "Write the brief (context_write to brief) first.",
                        "max_attempts": 2}}),
        // A plan cut off at its limit still draws, from the pieces
        // PolyWright seeded.
        json!({"name": "draw_anyway", "from": "plan", "to": first, "when": "max_iterations"}),
        json!({"name": "plan_error", "from": "plan", "to": "report", "when": "error"}),
    ];
    let mut sees: Vec<&str> = vec!["brief"];
    sees.extend(references.iter().map(String::as_str));
    let quiet = hidden(&regions, &["conversation"]);
    for (at, piece) in job.pieces.iter().enumerate() {
        let (draw, keep) = (format!("draw_{}", piece.n), format!("keep_{}", piece.n));
        let next = match job.pieces.get(at + 1) {
            Some(after) => format!("draw_{}", after.n),
            None => "report".to_owned(),
        };
        let called = PiecesJob::called(piece);
        let file = PiecesJob::staged(piece.n);
        let mut shown = sees.clone();
        shown.extend([own[at].as_str(), solo[at].as_str()]);
        stages.push(json!({
            "name": draw,
            "description": format!("Draw {called}"),
            "model": image,
            "max_iterations": 3,
            "prompt_regions": [solo[at], "brief", own[at]],
            "hide": hidden(&regions, &shown),
            // Emptied as it starts, so whatever is in `drawn` after was
            // drawn for this piece, never the last piece's picture.
            "reset": ["conversation", "drawn"],
            "output_routing": {"image/*": "drawn"},
        }));
        stages.push(json!({
            "name": keep,
            "description": format!("Save {called}"),
            "model": step_model(),
            "hide": quiet,
            "reset": ["conversation"],
            "tools": ["context_list", "context_export"],
            OWN_TOOLS: true,
            "max_iterations": 4,
            "tool_routing": routing(),
            "system_prompt": format!(
                "You work for PolyWright. Find the picture in the `drawn` region \
                 (context_list drawn gives its name) and save it with context_export as \
                 {file}, as it is. When `drawn` holds no picture, save nothing. You are done \
                 when it is saved, or there is none to save."
            ),
        }));
        edges.extend([
            // A retry for the piece before the gate gives up.
            json!({"name": format!("{draw}_keep"), "from": draw, "to": keep,
                   "gate": {"require_region_updated": "drawn",
                            "message": "Draw the piece the brief and its region describe.",
                            "max_attempts": 3}}),
            // A piece the model won't draw is skipped, never saved from an
            // earlier picture, and the next piece still gets its turn.
            json!({"name": format!("{draw}_skip"), "from": draw, "to": next,
                   "when": "max_iterations"}),
            json!({"name": format!("{keep}_next"), "from": keep, "to": next}),
        ]);
        for from in [&draw, &keep] {
            for when in ["error", "dead_end"] {
                edges.push(
                    json!({"name": format!("{from}_{when}"), "from": from, "to": next,
                                  "when": when}),
                );
            }
        }
    }
    let files: Vec<String> = job
        .pieces
        .iter()
        .map(|piece| PiecesJob::staged(piece.n))
        .collect();
    stages.push(json!({
        "name": "report",
        "description": "Say which pieces were saved",
        "model": step_model(),
        "hide": quiet,
        "reset": ["conversation"],
        "mode": "output",
        "tools": ["list_dir", "submit_output"],
        OWN_TOOLS: true,
        "max_iterations": 4,
        "allow_complete": true,
        "require_output": true,
        "tool_routing": routing(),
        "output": {"format": "markdown", "instructions": "One line: the files saved, and any missing."},
        "system_prompt": format!(
            "You work for PolyWright. Of the pieces' files ({}), say which are in {STAGING} \
             (list_dir {STAGING}) and which are missing, in one line, with submit_output.",
            files.join(", ")
        ),
    }));
    Some(json!({
        "title": design["title"],
        "description": design["description"],
        "entry": "plan",
        "tool_permissions": permissions(),
        "inputs": inputs,
        "layout": {"total_budget_tokens": 0, "regions": regions},
        "stages": stages,
        "edges": edges,
    }))
}

#[cfg(test)]
pub(crate) mod tests;
