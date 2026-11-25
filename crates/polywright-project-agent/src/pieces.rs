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
//!   plan["plan (open role)"] -->|brief, and each piece_n the spec leaves open| draw_1["draw_1 (image model)"]
//!   draw_1 -->|drawn| keep_1["keep_1: export .pw-pieces/1.png"]
//!   draw_1 -.->|not drawn| load_2
//!   keep_1 --> load_2["load_2: attach the pieces drawn so far"]
//!   load_2 -->|look| draw_2["draw_2"]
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
//! plan gives it, which the set keeps once it lands. A piece whose spec
//! already gives its look ([`Piece::described`]: a tile set's tiles,
//! planned first by [`crate::spec_first`]) is left as PolyWright seeded
//! it, and a plan with no other piece writes the brief alone
//! ([`plan_stage`]). A piece's image step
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
use panel_spec::contract::image;
use polywright_backend::tools::DispatchArgs;
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::pieces::{Piece, PieceShape, PiecesJob, STAGING};
use polywright_core::kind::{
    Contract, DEFAULT_LAYOUT_FILE, KindCatalog, Layout, PartSlot, PartSpec,
};
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::task::MADE_REGION;
use serde_json::{Value, json};

use crate::context_mcp::OWN_TOOLS;
use crate::job_graph::{
    Kept, hidden, image_model, kept, permissions, plan_model, routing, step_model, text_model,
};
use crate::spec_first::Unplanned;

/// The input the job is described in.
pub(crate) const PIECES: &str = "pieces";

/// The regions the graph adds, beside the design's inputs, its references
/// and each piece's own; and the design's region for what its media
/// stages make, which no stage of the graph writes.
const OWN_REGIONS: [&str; 6] = [PIECES, "brief", "drawn", LOOK, "conversation", MADE_REGION];

/// The region a piece drawn after others is shown them in, for the set's
/// look ([`load_stage`]).
const LOOK: &str = "look";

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
/// project at `root`. A spec the item hasn't completed is an
/// [`Unplanned::Gap`], which [`crate::spec_first`] may plan.
pub(crate) fn prepare(
    (specialist, design): (&ProjectSpecialist, &Value),
    args: &DispatchArgs,
    aimed: (&KindCatalog, Option<&ItemKey>, Option<&ItemRecord>),
    root: &Path,
) -> Result<Option<PiecesJob>, Unplanned> {
    if !draws_pieces(design) {
        return Ok(None);
    }
    planned(specialist, args, aimed, root)
}

/// [`prepare`]'s job, whatever runs it: the pieces block's run, which
/// draws each piece by a worker of its own ([`crate::run::sets`]), has no
/// stage of its own to build a graph from.
pub(crate) fn planned(
    specialist: &ProjectSpecialist,
    args: &DispatchArgs,
    (catalog, aim, target): (&KindCatalog, Option<&ItemKey>, Option<&ItemRecord>),
    root: &Path,
) -> Result<Option<PiecesJob>, Unplanned> {
    let Some(aim) = aim else {
        return Ok(None);
    };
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
    // The background a subject is drawn on is not the model's to pick.
    let backdrop = crate::key_color::for_item(root, target, &args.task);
    if slot.holds(Contract::TileSheet) {
        let mut job = packed((aim, slot), (catalog, target), &layout)?;
        job.backdrop = backdrop;
        // The repair of tiles found wrong draws those again, into the
        // sheet the item has ([`crate::outputs::pixels`]).
        let again = args.animation.iter().flat_map(|ask| &ask.redo);
        job.only(&again.map(|(_, n)| *n).collect::<Vec<u32>>());
        return Ok(Some(job));
    }
    if !many_stills(slot) {
        return Ok(None);
    }
    let fields = target
        .map(|record| record.fields.clone())
        .unwrap_or_default();
    let spec = match catalog.part_spec(kind, &slot.name, &fields) {
        Some(Err(errors)) => return Err(Unplanned::gap(aim, &slot.name, errors)),
        found => found.and_then(Result::ok),
    };
    let rules = spec.as_ref().and_then(PartSpec::picture_rules);
    let named = spec
        .map(|spec| image::pieces_of(&spec.spec))
        .unwrap_or_default();
    let on_disk = |path: &str| {
        let held =
            target.is_some_and(|record| record.parts.iter().any(|part| part.path.as_str() == path));
        held && root.join(path).is_file()
    };
    let have = args.missing.then_some(&on_disk as &dyn Fn(&str) -> bool);
    let part = (&aim.kind, slot.name.as_str());
    let mut job = PiecesJob::named(part, (&aim.id.0, &layout, ext), &named, have)?;
    job.rules = rules.map(|rules| rules.describe()).unwrap_or_default();
    job.backdrop = backdrop;
    Ok(Some(job))
}

/// The job for the tile sheet `slot` of the item `aim`, whose record is
/// `target`: each tile its spec names drawn alone as a piece, then packed
/// into the sheet's grid ([`SheetSpec`], always, whatever the kind's other
/// values) at its file (the item's own PNG, else the one `layout` names).
/// [`Unplanned::Gap`] when the item's spec is not complete (it names no
/// tiles, say).
fn packed(
    (aim, slot): (&ItemKey, &PartSlot),
    (catalog, target): (&KindCatalog, Option<&ItemRecord>),
    layout: &Layout,
) -> Result<PiecesJob, Unplanned> {
    let fields = target
        .map(|record| record.fields.clone())
        .unwrap_or_default();
    let (sheet, rules) = catalog
        .sheet_spec(aim.kind.as_str(), &slot.name, &fields)
        .map_err(|errors| Unplanned::gap(aim, &slot.name, errors))?;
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
    let mut job = PiecesJob::packed((&aim.kind, &slot.name), &path, &sheet);
    job.rules = rules.map(|rules| rules.describe()).unwrap_or_default();
    Ok(job)
}

/// What the run is sent for `job`: its brief as the [`PIECES`] input, and
/// each piece's own input, which PolyWright seeds with the piece's place,
/// name and the look its spec gives it; the plan says more of a piece
/// only when its spec gives no look ([`plan_stage`]).
pub(crate) fn inputs(job: &PiecesJob) -> Vec<(String, String)> {
    let mut sent = vec![(PIECES.to_owned(), job.brief())];
    for piece in &job.pieces {
        let said = match piece.given_look() {
            None => "draw it as the task describes it.".to_owned(),
            Some(look) => format!("it looks like this: {look}"),
        };
        let text = format!(
            "{} of the {} in the {} part: {said}",
            PiecesJob::called(piece),
            job.count,
            job.slot
        );
        sent.push((region(piece.n), text));
        sent.push((alone(piece.n), job.alone(piece)));
    }
    sent
}

/// The most turns a plan that writes only the brief takes: a couple of
/// reads for the project's style, the one context_write, and the turns
/// the `draw` gate holds it for. Leviath's gate hold gives no turn back,
/// so a first reply of words alone and the gate's two attempts would
/// already reach a cap of 3, and the plan would move on with no brief.
const BRIEF_ONLY_TURNS: usize = 6;

/// How the plan begins the region of `piece`, one its spec leaves
/// undescribed: with its name, a colon and its shape, the spec's when it
/// gives one (which [`PiecesJob::alone`] tells the picture model too, so
/// the two never disagree), else the one the plan picks.
fn opening(piece: &Piece) -> String {
    let name = piece
        .name
        .as_deref()
        .map_or_else(|| "its name".to_owned(), |name| format!("`{name}`"));
    let shape = piece.shape.map_or_else(
        || {
            format!(
                "`{}.` or `{}.`",
                PieceShape::Fill.word(),
                PieceShape::Subject.word()
            )
        },
        |shape| format!("`{}.`", shape.word()),
    );
    format!("{name}, a colon and {shape}")
}

/// The `plan` stage of `job`'s graph, on the design's text stage `text`,
/// whose pieces' regions are `own`, and the hint of its edge on to the
/// first piece. The plan writes the brief, and the region of each piece
/// its spec leaves undescribed ([`Piece::described`]): the live run of
/// 2026-11-10 named, shaped and described a tile set's 24 tiles in a
/// spec-first plan for $0.02, then its draw's plan wrote all 24 regions
/// again, for 321 s and $0.58. With every piece described, the plan
/// writes the brief alone, in a few turns.
fn plan_stage(text: Value, job: &PiecesJob, own: &[String]) -> (Value, &'static str) {
    let (done, open): (Vec<_>, Vec<_>) = job
        .pieces
        .iter()
        .zip(own)
        .partition(|(piece, _)| piece.described());
    let names = |pieces: &[(&Piece, &String)]| {
        let names: Vec<&str> = pieces.iter().map(|(_, name)| name.as_str()).collect();
        names.join(", ")
    };
    let mut prompt = format!(
        "You work for PolyWright, planning a part made of separate pictures, one a piece. \
         `{PIECES}` says the pieces to draw, what each is called and the file it is saved \
         as; `task` and `items` say what they are for, and the regions of pictures show \
         how they must look. Write to `brief` with context_write the look every piece \
         shares: the style, lighting, scale and a few shared colours, in the project's \
         style. Every piece is drawn from the brief, so never name, list or count the \
         pieces in it, nor give any one piece's colours or materials: what each piece is \
         goes in its own region. Never put a frame, border, margin or outline around a \
         whole picture in the brief, nor a background colour behind the pieces."
    );
    if !open.is_empty() {
        let begins: Vec<String> = open
            .iter()
            .map(|(piece, name)| format!("{name}: {}", opening(piece)))
            .collect();
        prompt.push_str(&format!(
            " Then write to the region of each piece the item's spec leaves undescribed what \
             that piece alone shows, in a sentence or two, beginning it as given here: {}. \
             `{FILL}` is a surface the set repeats side by side (ground, dirt, stone, water, \
             sky), drawn edge to edge so it tiles seamlessly; `{SUBJECT}` is a thing placed \
             on a surface (a leaf, a flower, a sign, a platform), drawn alone on a plain flat \
             background PolyWright removes (`dirt: {FILL}. Packed brown earth ...`, \
             `exit-sign: {SUBJECT}. A wooden post ...`). A shape given here is the spec's: \
             keep it. The name is the one it has, else a short one of your own in lowercase \
             words joined by dashes; the set keeps these names.",
            begins.join("; "),
            FILL = PieceShape::Fill.word(),
            SUBJECT = PieceShape::Subject.word(),
        ));
    }
    if !done.is_empty() {
        let which = match open.is_empty() {
            true => "every piece",
            false => "the other pieces",
        };
        prompt.push_str(&format!(
            " The item's spec already describes {which} ({}), each in its own region: never \
             write to or rewrite those regions.",
            names(&done)
        ));
    }
    let (done_when, turns, hint) = match open.is_empty() {
        true => (
            "`brief` is written",
            BRIEF_ONLY_TURNS,
            "The brief is written",
        ),
        false => (
            "`brief` and each undescribed piece's region are written",
            8 + open.len(),
            "The brief and the open pieces' regions are written",
        ),
    };
    prompt.push_str(&format!(
        " Never write to the alone_ regions. Never ask the user. You are done when \
         {done_when}."
    ));
    let stage = json!({
        "name": "plan",
        "description": "Plan the look the pieces share and what each one shows",
        "model": plan_model(text),
        "tools": ["read_file", "read_files", "list_dir", "context_write"],
        "max_iterations": turns,
        "max_revisits": 2,
        "tool_routing": routing(),
        "system_prompt": prompt,
    });
    (stage, hint)
}

/// The stage `name`, which shows the piece `called` the pieces of the set
/// drawn before it (`earlier`), so the set keeps one look: it attaches to
/// [`LOOK`] the first surface and the first subject among them that were
/// saved. Drawn alone from the brief's words, each tile had its own
/// palette and its own idea of a pixel; the live run's 21 tiles read as 21
/// pictures. The stage is shown what `quiet` leaves, has only the tools
/// that list and attach, and is cut off after a few turns: a piece it
/// attaches nothing for is still drawn, from its words.
fn load_stage(name: &str, earlier: &[Piece], (called, quiet): (&str, &[String])) -> Value {
    let staged = |subject: bool| -> Vec<String> {
        let of_shape = earlier
            .iter()
            .filter(|piece| (piece.shape == Some(PieceShape::Subject)) == subject);
        of_shape.map(|piece| PiecesJob::staged(piece.n)).collect()
    };
    let mut asked = Vec::new();
    for (key, files) in [("surface", staged(false)), ("subject", staged(true))] {
        if !files.is_empty() {
            asked.push(format!(
                "under the key \"{key}\", the first of {} that is there",
                files.join(", ")
            ));
        }
    }
    json!({
        "name": name,
        "description": format!("Show {called} the pieces drawn before it"),
        "model": step_model(),
        "hide": quiet,
        // Emptied as it starts, so a piece is shown what this stage
        // attached, never what the piece before was shown.
        "reset": ["conversation", LOOK],
        "tools": ["list_dir", "context_attach"],
        OWN_TOOLS: true,
        "max_iterations": 4,
        "tool_routing": routing(),
        "system_prompt": format!(
            "You work for PolyWright. Pieces of a set are drawn one at a time, and each new \
             one is shown pieces already drawn so the set keeps one look. With context_attach, \
             put in the `{LOOK}` region, of the files in {STAGING} (list_dir {STAGING}): {}. \
             Attach none that isn't there, and nothing else. You are done when they are \
             attached, or none is there.",
            asked.join("; and ")
        ),
    })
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
        // Filled by a later piece's load stage (context_attach, by key).
        json!({"name": LOOK, "kind": "pinned", "budget": "8%", "accepts": images}),
        json!({"name": "drawn", "kind": {"kind": "sliding_window", "max_items": 1},
               "budget": "15%", "accepts": images}),
        json!({"name": "conversation", "kind": {"kind": "sliding_window", "max_items": 20},
               "budget": "6%"}),
    ]);
    let first = format!("draw_{}", job.pieces.first()?.n);
    let (plan, hint) = plan_stage(text, job, &own);
    let mut stages = vec![plan];
    let mut edges = vec![
        json!({"name": "draw", "from": "plan", "to": first,
               "hint": hint,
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
        // A piece after the first is shown the pieces drawn before it.
        let next = match job.pieces.get(at + 1) {
            Some(after) => format!("load_{}", after.n),
            None => "report".to_owned(),
        };
        let called = PiecesJob::called(piece);
        let file = PiecesJob::staged(piece.n);
        let mut shown = sees.clone();
        shown.extend([own[at].as_str(), solo[at].as_str()]);
        if at > 0 {
            shown.push(LOOK);
            let load = format!("load_{}", piece.n);
            stages.push(load_stage(&load, &job.pieces[..at], (&called, &quiet)));
            edges.push(json!({"name": format!("{load}_draw"), "from": load, "to": draw}));
            for when in ["max_iterations", "error", "dead_end"] {
                edges.push(
                    json!({"name": format!("{load}_{when}"), "from": load, "to": draw,
                                  "when": when}),
                );
            }
        }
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
