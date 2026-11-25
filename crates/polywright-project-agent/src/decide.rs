//! Choosing which component shows a piece of a kind, in process.
//!
//! A piece is shown by a component: a long text as a few plain lines, a
//! document, code or a diagram. Where more than one can show a piece's
//! data and nobody chose ([`decision::undecided`]), a small model on the
//! `decide` role is asked one narrow question about that piece alone
//! ([`decision_text`]: the project in a line, the kind, the piece, a few
//! of the values items hold for it, the kind's other pieces and every
//! candidate with what it is for), and what it answers is kept on the
//! piece. A piece only one component can show is never asked about.
//!
//! [`Service::decide_kind`] is the one way in ([`Service::decide_kinds`]
//! for kinds saved together): it chooses for every undecided piece of a
//! kind, many at once, and writes what was chosen as one change to the
//! kind. It is called for a kind someone asked to be decided
//! ([`polywright_core::Command::DecideKind`]) and for kinds saved with
//! nobody choosing ([`Service::kinds_saved`]: the plan a project is set up
//! from, a model that was designed, a kind a proposal adds). A kind
//! editor, when there is one, calls [`Service::kinds_saved`] after it
//! saves a kind. A kind the Project Agent makes is the Project Agent's to
//! choose for, in `set_kind`. Nothing calls it when a project is opened,
//! loaded or refreshed: then the kinds with pieces still to choose for
//! are only listed ([`Service::say_undecided`]), so a panel's menu and the
//! chat can offer it.
//!
//! What can go wrong never keeps a kind from being saved, and is never an
//! error to the caller:
//!
//! - An answer that can't be used (no JSON, a component that can't show
//!   the data, an option it doesn't take) is paid for, so the piece keeps
//!   the general component ([`decision::general`]) and is not asked about
//!   again.
//! - A model that can't be asked, or doesn't answer in time, leaves the
//!   piece as it was: it is drawn by the general component, which is what
//!   a piece with nothing chosen gets, and can be chosen for later.
//!
//! Every call that reached a provider is counted on the project's ledger
//! of calls ([`polywright_core::spend::CallFor::Decide`]).

use std::time::Duration;

use futures_util::StreamExt as _;
use panel_spec::arrange::ArrangeKind;
use panel_spec::arrange::context::{Question, decision_text};
use panel_spec::arrange::decision::{self, Decision};
use panel_spec::piece::{Note, Piece, PieceSource, Shown};
use panel_spec::slice::{Actor, Origin};
use polywright_backend::{BlobSource, CancelToken, TurnItem, TurnRequest, Usage};
use polywright_core::capability::roles::Role;
use polywright_core::item::ItemRecord;
use polywright_core::kind::{KindCatalog, KindDef, KindId};
use polywright_core::spend::CallSpend;
use polywright_core::worker::{Event, NoticeLevel, UndecidedKind};
use serde_json::Value;

use crate::service::Service;

/// How long the questions asked together are waited for.
const BUDGET: Duration = Duration::from_secs(20);

/// How long a question stopped for taking too long is waited for after
/// that, so what it was billed is still counted.
const GRACE: Duration = Duration::from_secs(2);

/// Why a piece was not chosen for when its answer didn't come in time.
const TOO_LONG: &str = "the model took too long";

/// How many questions are out at once.
const AT_ONCE: usize = 8;

/// How one piece's choice went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// The model chose this, and it is kept on the piece.
    Chosen(Decision),
    /// The model's answer couldn't be used, for this reason: the general
    /// component is kept on the piece.
    General(String),
    /// The model couldn't be asked or didn't answer, for this reason:
    /// nothing is kept, and the piece can be chosen for later.
    Unanswered(String),
}

/// What choosing for a kind's pieces came to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Decided {
    /// The kind's name.
    pub(crate) kind: String,
    /// Each piece that was asked about, in the kind's order, and how it
    /// went.
    pub(crate) pieces: Vec<(String, Outcome)>,
    /// Why nothing could be chosen, when the kind or its items couldn't
    /// be read or what was chosen couldn't be kept.
    pub(crate) problem: Option<String>,
    /// The panels that could not follow the change, each in a line.
    pub(crate) panels: Vec<String>,
}

/// How a component reads in a line: `text.doc (format: screenplay)`.
fn shown_words(shown: &Shown) -> String {
    let options: Vec<String> = shown
        .options
        .iter()
        .map(|(name, value)| match value {
            Value::String(text) => format!("{name}: {text}"),
            other => format!("{name}: {other}"),
        })
        .collect();
    match options.is_empty() {
        true => shown.component.clone(),
        false => format!("{} ({})", shown.component, options.join(", ")),
    }
}

/// "1 piece" or "3 pieces".
fn pieces_word(count: usize) -> String {
    match count {
        1 => "1 piece".to_owned(),
        count => format!("{count} pieces"),
    }
}

impl Decided {
    /// How many pieces now have a component kept on them.
    pub(crate) fn kept(&self) -> usize {
        self.pieces
            .iter()
            .filter(|(_, outcome)| !matches!(outcome, Outcome::Unanswered(_)))
            .count()
    }

    /// What happened, for the person who asked.
    pub(crate) fn said(&self) -> String {
        if let Some(problem) = &self.problem {
            return format!(
                "Nothing was chosen for {}: {problem}. Its pieces are shown as they were.",
                self.kind
            );
        }
        if self.pieces.is_empty() {
            return format!(
                "There is nothing to choose for {}: each of its pieces already has the \
                 component that shows it.",
                self.kind
            );
        }
        let mut lines = Vec::new();
        let chosen: Vec<String> = self
            .pieces
            .iter()
            .filter_map(|(piece, outcome)| match outcome {
                Outcome::Chosen(decision) => {
                    Some(format!("{piece} as {}", shown_words(&decision.shown)))
                }
                _ => None,
            })
            .collect();
        if !chosen.is_empty() {
            lines.push(format!(
                "Chose how {} of {} {} shown: {}.",
                pieces_word(chosen.len()),
                self.kind,
                match chosen.len() {
                    1 => "is",
                    _ => "are",
                },
                chosen.join(", ")
            ));
        }
        let general: Vec<&str> = self
            .pieces
            .iter()
            .filter(|(_, outcome)| matches!(outcome, Outcome::General(_)))
            .map(|(piece, _)| piece.as_str())
            .collect();
        if !general.is_empty() {
            lines.push(format!(
                "The model's answer for {} of {} couldn't be used, so the general component \
                 shows {}. Ask the Project Agent to change it.",
                general.join(", "),
                self.kind,
                match general.len() {
                    1 => "it",
                    _ => "them",
                },
            ));
        }
        let unanswered: Vec<&(String, Outcome)> = self
            .pieces
            .iter()
            .filter(|(_, outcome)| matches!(outcome, Outcome::Unanswered(_)))
            .collect();
        if let Some((_, Outcome::Unanswered(why))) = unanswered.first() {
            let names: Vec<&str> = unanswered.iter().map(|(piece, _)| piece.as_str()).collect();
            lines.push(format!(
                "Nothing was chosen for {} of {} ({why}). The general component shows {} until \
                 you choose again.",
                names.join(", "),
                self.kind,
                match names.len() {
                    1 => "it",
                    _ => "them",
                },
            ));
        }
        lines.extend(self.panels.iter().cloned());
        lines.join(" ")
    }
}

/// One question to put to the model: the piece, and what is asked.
struct Ask {
    /// The piece.
    piece: Piece,
    /// The question's text.
    question: String,
}

/// Up to [`decision::SAMPLES`] values `items` hold for `piece`, each cut
/// to its bound: a field's value as text, a file's name and type.
fn samples(piece: &Piece, items: &[ItemRecord]) -> Vec<String> {
    let of = |item: &ItemRecord| -> Vec<String> {
        match piece.source {
            PieceSource::Part => item
                .parts
                .iter()
                .filter(|part| part.slot == piece.name)
                .map(|part| {
                    let path = part.path.to_string();
                    let name = path.rsplit('/').next().unwrap_or_default();
                    format!("{name} ({})", part.blob.mime_type)
                })
                .collect(),
            _ => match item.fields.get(&piece.name) {
                None | Some(Value::Null) => Vec::new(),
                Some(Value::String(text)) => vec![text.clone()],
                Some(other) => vec![other.to_string()],
            },
        }
    };
    items
        .iter()
        .flat_map(of)
        .map(|text| decision::sample(&text))
        .filter(|text| !text.is_empty())
        .take(decision::SAMPLES)
        .collect()
}

/// The text an agent's turn said.
fn said_text(items: &[TurnItem]) -> String {
    items
        .iter()
        .filter_map(|item| match item {
            TurnItem::Agent { text } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

/// One call that was sent and never answered: made, at a cost nobody said.
fn unanswered() -> Usage {
    Usage {
        spent: CallSpend {
            priced_micros: 0,
            unpriced: true,
            calls: 1,
        },
        ..Usage::default()
    }
}

/// `kind` with what was chosen kept on its pieces: each of `chosen` whose
/// piece is still undecided. A hint the piece has is never replaced.
fn noted(kind: &KindDef, chosen: &[(String, Outcome)]) -> KindDef {
    let mut next = kind.clone();
    for (name, outcome) in chosen {
        let Some(piece) = kind.piece(name).filter(decision::undecided) else {
            continue;
        };
        let (shown, hint) = match outcome {
            Outcome::Chosen(decision) => (decision.shown.clone(), decision.hint.clone()),
            Outcome::General(_) => (decision::general(&piece.data), None),
            Outcome::Unanswered(_) => continue,
        };
        let note = Note {
            hint: piece.hint.clone().or(hint),
            shown: Some(shown),
        };
        // The piece was just read from this kind, so the note is kept.
        next = next.with_note(name, &note).unwrap_or(next);
    }
    next
}

impl Service {
    /// Choose the component of every piece of the kind `kind` that has
    /// more than one to choose from and none chosen, asking the `decide`
    /// model about each, several at once; keep what was chosen on the
    /// kind, as one change by PolyWright; and compile its panels again.
    /// What comes back says how each piece went ([`Decided::said`]).
    ///
    /// This, with [`Service::decide_kinds`] for several kinds saved
    /// together, is the one entry point for deciding. It never fails: a
    /// kind that can't be read, a model that can't be asked and an answer
    /// that can't be used are each said in what comes back, and the kind
    /// is left as it was saved. It waits for the model (at most
    /// [`BUDGET`]), so call it from a job or a task's thread, never while
    /// holding the service's state. A kind with nothing to choose costs
    /// no call.
    ///
    /// Call it only for something the user did: a kind they had saved, or
    /// their own "Choose how N pieces are shown". Never on open, load or
    /// refresh.
    pub(crate) fn decide_kind(&self, kind: &KindId) -> Decided {
        let mut decided = self.decide_kinds(std::slice::from_ref(kind));
        decided.pop().unwrap_or_default()
    }

    /// [`Service::decide_kind`] for each of `kinds`, their questions asked
    /// together within one [`BUDGET`]; what each came to, in their order.
    pub(crate) fn decide_kinds(&self, kinds: &[KindId]) -> Vec<Decided> {
        self.decide_kinds_within(kinds, BUDGET, GRACE)
    }

    /// [`Service::decide_kinds`], waiting `budget` for the answers and
    /// `grace` more for one that was stopped.
    pub(crate) fn decide_kinds_within(
        &self,
        kinds: &[KindId],
        budget: Duration,
        grace: Duration,
    ) -> Vec<Decided> {
        let mut all = Vec::new();
        let mut asks = Vec::new();
        for (index, kind) in kinds.iter().enumerate() {
            let mut decided = Decided {
                kind: kind.to_string(),
                ..Decided::default()
            };
            match self.asks(kind) {
                Ok((name, of_kind)) => {
                    decided.kind = name;
                    asks.extend(of_kind.into_iter().map(|ask| (index, ask)));
                }
                Err(problem) => decided.problem = Some(problem),
            }
            all.push(decided);
        }
        if asks.is_empty() {
            return all;
        }
        let models = self.turn_models(&self.user_settings(), Role::Decide);
        let count = asks.len();
        let head = models.first().cloned().unwrap_or_default();
        tracing::info!(count, model = %head, "choosing how pieces are shown");
        let answers = self.runtime.block_on(async {
            let until = tokio::time::Instant::now() + budget;
            let answers = asks
                .iter()
                .map(|(_, ask)| self.decide_piece(ask, &models, until, grace));
            let mut stream = futures_util::stream::iter(answers).buffered(AT_ONCE);
            let mut answers = Vec::new();
            while let Some(answer) = stream.next().await {
                answers.push(answer);
            }
            answers
        });
        for ((index, _), answer) in asks.iter().zip(answers) {
            all[*index].pieces.push(answer);
        }
        for (kind, decided) in kinds.iter().zip(&mut all) {
            if decided.kept() == 0 {
                continue;
            }
            match self.keep_decided(kind, &decided.pieces) {
                Ok(()) => decided.panels = self.rearrange(kind.as_str()),
                Err(problem) => decided.problem = Some(problem),
            }
        }
        all
    }

    /// The name of the kind `kind` and a question for each of its
    /// undecided pieces, or why they can't be asked.
    fn asks(&self, kind: &KindId) -> Result<(String, Vec<Ask>), String> {
        let kinds = self
            .store
            .load_kinds()
            .map_err(|error| format!("this project's kinds couldn't be read ({error})"))?;
        let def = kinds
            .into_iter()
            .find(|def| def.id == *kind)
            .ok_or_else(|| format!("the project has no kind {kind}"))?;
        let pieces = def.pieces();
        let undecided: Vec<&Piece> = pieces
            .iter()
            .filter(|piece| decision::undecided(piece))
            .collect();
        if undecided.is_empty() {
            return Ok((def.name, Vec::new()));
        }
        // What items hold is only an example for the model: a kind whose
        // items can't be read is asked about with none.
        let items = self.store.load_items(kind).unwrap_or_default();
        let manifest = self.manifest();
        let (project, about) = match &manifest {
            Some(manifest) => (manifest.name.as_str(), manifest.description.as_str()),
            None => (self.project.name.as_str(), ""),
        };
        let arranged = ArrangeKind {
            id: def.id.to_string(),
            name: def.name.clone(),
            description: def.description.clone(),
            items: None,
            pieces: pieces.clone(),
        };
        let asks = undecided
            .into_iter()
            .map(|piece| Ask {
                piece: piece.clone(),
                question: decision_text(&Question {
                    project,
                    about,
                    kind: &arranged,
                    piece,
                    samples: &samples(piece, &items),
                }),
            })
            .collect();
        Ok((def.name, asks))
    }

    /// Ask `models` which component shows `ask`'s piece, and say how it
    /// went. A call still out at `until` is stopped and waited for `grace`
    /// more, and none is sent after it; what any call was billed is
    /// counted.
    async fn decide_piece(
        &self,
        ask: &Ask,
        models: &[String],
        until: tokio::time::Instant,
        grace: Duration,
    ) -> (String, Outcome) {
        let name = ask.piece.name.clone();
        if tokio::time::Instant::now() >= until {
            return (name, Outcome::Unanswered(TOO_LONG.to_owned()));
        }
        let cancel = CancelToken::new();
        let request = TurnRequest {
            instructions: decision::INSTRUCTIONS.to_owned(),
            context: Vec::new(),
            history: vec![TurnItem::user(ask.question.clone())],
            tools: Vec::new(),
            models: models.to_vec(),
            blobs: BlobSource::default(),
            effort: Some("low".to_owned()),
            max_output_tokens: Some(decision::MAX_TOKENS),
            cancel: cancel.clone(),
        };
        let mut turn = std::pin::pin!(self.reasoner.turn(request, std::sync::Arc::new(|_| {})));
        let ended = tokio::select! {
            ended = &mut turn => Some(ended),
            () = tokio::time::sleep_until(until) => {
                cancel.cancel();
                tokio::time::timeout(grace, turn).await.ok()
            }
        };
        let outcome = match ended {
            None => {
                self.decide_spent(&unanswered());
                Outcome::Unanswered(TOO_LONG.to_owned())
            }
            Some(Err(failure)) => {
                self.decide_spent(&failure.usage);
                Outcome::Unanswered(format!("the model couldn't be asked: {failure}"))
            }
            Some(Ok(turn)) => {
                self.decide_spent(&turn.usage);
                match decision::read(&ask.piece.data, &said_text(&turn.items)) {
                    Ok(decision) => Outcome::Chosen(decision),
                    Err(why) => Outcome::General(why),
                }
            }
        };
        if let Outcome::General(why) | Outcome::Unanswered(why) = &outcome {
            tracing::warn!(piece = %name, %why, "a piece's component was not chosen by the model");
        }
        (name, outcome)
    }

    /// Keep what was `chosen` on the kind `kind`, as it now stands: one
    /// change to the kind by PolyWright, so one entry in History and one
    /// undo. A piece someone chose for meanwhile is left as they chose.
    fn keep_decided(&self, kind: &KindId, chosen: &[(String, Outcome)]) -> Result<(), String> {
        let kinds = self
            .store
            .load_kinds()
            .map_err(|error| format!("this project's kinds couldn't be read ({error})"))?;
        let Some(now) = kinds.into_iter().find(|def| def.id == *kind) else {
            return Err(format!("the project no longer has the kind {kind}"));
        };
        let next = noted(&now, chosen);
        if next == now {
            return Ok(());
        }
        polywright_context::store::register_kinds(
            self.store.as_ref(),
            vec![next],
            Actor::System,
            Origin::System,
        )
        .map(|_| ())
        .map_err(|refusal| format!("what was chosen couldn't be kept ({refusal})"))
    }

    /// `kinds` were just saved with nobody choosing how their pieces are
    /// shown: choose for them ([`Service::decide_kinds`]), then give each
    /// a panel of its own unless a panel already shows it
    /// ([`Service::automatic_panel`]). Neither can fail the save: what
    /// went wrong is logged, and a piece left unchosen is offered to the
    /// user as any other is.
    ///
    /// This is what a kind editor calls after it saves a kind.
    pub(crate) fn kinds_saved(&self, kinds: &[KindId]) {
        for decided in self.decide_kinds(kinds) {
            let said = decided.said();
            tracing::info!(kind = %decided.kind, %said, "a saved kind's pieces were chosen for");
        }
        for kind in kinds {
            if let Err(why) = self.automatic_panel(kind.as_str()) {
                tracing::warn!(%kind, %why, "a saved kind got no panel of its own");
            }
        }
        self.say_undecided(false);
    }

    /// The project's kinds that have pieces nobody chose a component for,
    /// each with the panels kept as arrangements that show it. Read, never
    /// chosen for.
    pub(crate) fn undecided_kinds(&self) -> Vec<UndecidedKind> {
        let kinds = self.store.load_kinds().unwrap_or_default();
        let kept = self.arrangements();
        kinds
            .into_iter()
            .filter(|kind| !KindCatalog::is_core(kind.id.as_str()))
            .filter_map(|kind| {
                let pieces: Vec<String> = kind
                    .pieces()
                    .into_iter()
                    .filter(decision::undecided)
                    .map(|piece| piece.name)
                    .collect();
                (!pieces.is_empty()).then(|| UndecidedKind {
                    panels: kept
                        .iter()
                        .filter(|panel| crate::arrangements::shows(&panel.areas, kind.id.as_str()))
                        .map(|panel| panel.id.clone())
                        .collect(),
                    kind: kind.id.to_string(),
                    name: kind.name,
                    pieces,
                })
            })
            .collect()
    }

    /// Tell the UI which kinds have pieces nobody chose a component for
    /// ([`Event::Undecided`]): when that differs from what it was last
    /// told, or when `always`, which ends the wait of whoever asked for a
    /// choice.
    pub(crate) fn say_undecided(&self, always: bool) {
        let now = self.undecided_kinds();
        let changed = {
            let mut said = self
                .undecided
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let changed = *said != now;
            said.clone_from(&now);
            changed
        };
        if changed || always {
            self.emit(Event::Undecided(now));
        }
    }

    /// [`polywright_core::Command::DecideKind`]: choose for the kind
    /// `kind`, and tell the user how it went.
    pub(crate) fn decide_command(&self, kind: &str) {
        let decided = match KindId::new(kind) {
            Ok(kind) => self.decide_kind(&kind),
            Err(why) => Decided {
                kind: kind.to_owned(),
                problem: Some(why),
                ..Decided::default()
            },
        };
        let unanswered = decided.kept() < decided.pieces.len();
        let text = decided.said();
        match decided.problem.is_some() || unanswered {
            true => self.warn(text),
            false => self.emit(Event::Notice {
                level: NoticeLevel::Info,
                text,
            }),
        }
        self.say_undecided(true);
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "decide/saved_tests.rs"]
mod saved_tests;
