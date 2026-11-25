//! The pieces block ([`polywright_agents::blocks::MAKE_PIECES_ID`]): a
//! part of several still pictures, a worker a piece.
//!
//! The job is planned as it is for any agent ([`crate::pieces::planned`]):
//! a tile sheet's tiles as its spec names them, or a part's still pieces,
//! only the missing ones when asked, only the tiles a repair redraws. Each
//! piece is sent as one record under the id `piece-<n>`, with what its
//! picture model is told first ([`PiecesJob::alone`]), the shape and look
//! its spec gives it, and the file the run saves it as under
//! [`SETS_FOLDER`], so a later piece is shown it.
//!
//! When the run ends each piece is read from the run of the worker that
//! drew it into the folder the landing of any agent's pieces reads
//! ([`STAGING`]): from there each is cut to the part's rules and put in
//! place, or packed into the sheet's grid with one palette across its
//! tiles and measured tile by tile, exactly as for any agent.

use std::path::Path;

use polywright_agents::blocks::SETS_FOLDER;
use polywright_backend::tools::DispatchArgs;
use polywright_backend::{InputValue as Sent, TaskInput};
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::KindCatalog;
use polywright_core::kind::pieces::{PiecesJob, STAGING};
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::task::ItemPlan;

use super::{Asked, Handed, Item, Job, Ran, drawn_from, put, record};
use crate::service::Service;

/// The job `specialist`'s dispatch `args` asks for, aimed `at` an item, on
/// the project at `root`; `asked` says why it can't be planned.
pub(super) fn plan(
    (specialist, args): (&ProjectSpecialist, &DispatchArgs),
    at: (&KindCatalog, Option<&ItemKey>, Option<&ItemRecord>),
    root: &Path,
    asked: &Asked<'_>,
) -> Result<Job, String> {
    match crate::pieces::planned(specialist, args, at, root) {
        Ok(Some(job)) => Ok(Job::Pieces(Box::new(job))),
        Ok(None) => Err(asked.not("a part of several still pictures")),
        Err(why) => Err(asked.cant(&why.to_string())),
    }
}

/// The id piece `n` is handed out under.
fn id(n: u32) -> String {
    format!("piece-{n}")
}

/// What a run of `job` is sent; `plan` takes the job.
pub(super) fn hand(job: PiecesJob, plan: &mut ItemPlan) -> Handed {
    let mut pieces = Vec::new();
    let mut items = Vec::new();
    for piece in &job.pieces {
        let saved = drawn_from(&PiecesJob::staged(piece.n), STAGING);
        let mut fields = vec![
            ("id", Sent::text(&id(piece.n))),
            ("called", Sent::text(&PiecesJob::called(piece))),
            ("alone", Sent::text(&job.alone(piece))),
            ("save_as", Sent::text(&saved)),
        ];
        if let Some(shape) = piece.shape {
            fields.push(("shape", Sent::text(shape.word())));
        }
        if let Some(look) = piece.given_look() {
            fields.push(("look", Sent::text(look)));
        }
        pieces.push(record(fields));
        items.push(id(piece.n));
    }
    let set = job.brief().replace(STAGING, SETS_FOLDER);
    let inputs = vec![
        TaskInput::new("set", Sent::text(&set)),
        TaskInput::new("pieces", Sent::List(pieces)),
    ];
    plan.pieces = Some(job);
    Handed { inputs, items }
}

impl Service {
    /// Put each piece of `job` the worker that drew it made (`ran`) where
    /// the landing of a part's pieces reads it, in the task's copy at
    /// `dir`; each piece that came to nothing is said on `notes`. The
    /// pieces handed out.
    pub(super) fn stage_pieces(
        &self,
        dir: &Path,
        job: &PiecesJob,
        ran: &Ran<'_>,
        notes: &mut Vec<String>,
    ) -> Vec<Item> {
        let mut handed = Vec::new();
        for piece in &job.pieces {
            let item = (id(piece.n), PiecesJob::called(piece));
            match self.fetched((&item.0, &item.1), ran) {
                Ok(bytes) => put(dir, &PiecesJob::staged(piece.n), &bytes, notes),
                Err(why) => notes.push(why),
            }
            handed.push(item);
        }
        handed
    }
}
