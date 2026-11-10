//! Looking up how long a media model's sound or clip can run, in its own
//! documentation, in the background.
//!
//! No provider catalog carries a length. Once a project's model is
//! designed (and when kinds are added for a panel request), the models
//! its sounds and clips are routed to ([`documented::routed_makers`]),
//! and later a model chosen to make one (a capability request met), get
//! one run of the limit scout
//! ([`polywright_backend::AgentCatalog::limit_scout`]) each, unless the
//! machine already knows its limit or is waiting to look again:
//!
//! ```mermaid
//! flowchart LR
//!   design["Model designed / model chosen"] -->|"web tools installed"| stamp["Decide and stamp 'looking' in one settings write"]
//!   stamp --> scout["Limit scout per routed model, in the background"]
//!   scout -->|"seconds + source"| record["Documented limit kept on this machine"]
//!   scout -->|unknown| month["Looked up again after 30 days"]
//!   scout -->|failed| day["Tried again after a day"]
//!   record --> page["Models & media: limit, source, correct it"]
//! ```
//!
//! Nothing waits on it: setting up goes on, and the design check and the
//! agent creator read whatever ceiling is known when they run
//! ([`crate::limits`]). It starts from the gesture the rest of the chain
//! does (the accepted proposal, the kinds accepted, the provider
//! connected), and only when the web tools the user's consent installed
//! are in the task runner ([`polywright_backend::Backend::web_tools_ready`]);
//! until then nothing runs, and Models & media says the limit is unknown.
//! The user's correction ([`Service::correct_media_limit`]) wins over
//! everything.

use std::sync::Arc;

use chrono::Utc;
use polywright_backend::tools::{LimitReport, ProposedKind};
use polywright_core::ConversationId;
use polywright_core::capability::limits::{self, LookupState, documented};
use polywright_core::capability::resolve::{Catalog, bare_id};
use polywright_core::capability::{ContentNeed, Direction, overlaps};
use polywright_core::task::TaskRecord;
use polywright_core::worker::{Event, Subject};

use crate::service::Service;
use crate::setup_flow::{answer, setup_args};
use crate::tasks::{After, Caller, Launch};

/// A limit scout's part, before its model's bare name.
pub(crate) const LIMIT_PART: &str = "limit:";

/// Why a correction was refused.
pub(crate) const NOT_A_LENGTH: &str = "Give the length in seconds, as a number above zero.";

/// The media families a length applies to.
const TIMED: [&str; 2] = ["audio/*", "video/*"];

/// Which models to look up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Scouting {
    /// The models a design's sounds and clips are routed to: each timed
    /// family it makes, with what it is for.
    Design(Vec<(String, Option<String>)>),
    /// A model just chosen to make a sound or clip, by name.
    Chosen(String),
}

impl Scouting {
    /// What the sounds and clips of `kinds` are, each timed family a part
    /// takes with what that part is for, each once.
    pub(crate) fn design(kinds: &[ProposedKind]) -> Self {
        let defs = crate::starting::kind_defs(kinds).0;
        let mut wants: Vec<(String, Option<String>)> = Vec::new();
        for def in &defs {
            for slot in &def.parts {
                for mime in &slot.accepts {
                    for family in TIMED.iter().filter(|family| overlaps(family, mime)) {
                        let want = (family.to_string(), limits::slot_purpose(def, slot, mime));
                        if !wants.contains(&want) {
                            wants.push(want);
                        }
                    }
                }
            }
        }
        Self::Design(wants)
    }

    /// The model `model`, chosen for `needs`, when it makes a sound or
    /// clip for them; nothing to look up otherwise.
    pub(crate) fn chosen(model: &str, needs: &[ContentNeed]) -> Self {
        let timed = needs.iter().any(|need| {
            need.direction == Direction::Write && TIMED.iter().any(|f| overlaps(f, &need.mime))
        });
        match timed {
            true => Self::Chosen(bare_id(model).to_string()),
            false => Self::Design(Vec::new()),
        }
    }

    /// Whether there is nothing to look up.
    fn is_empty(&self) -> bool {
        matches!(self, Self::Design(wants) if wants.is_empty())
    }
}

/// What the limit scout is asked about `model`.
fn scout_task(model: &str) -> String {
    format!(
        "Find the maximum length of audio or video the model `{model}` makes per request, in \
         seconds, from the provider's own documentation first. Answer \"unknown\" rather than \
         guess."
    )
}

impl Service {
    /// Look up, in the background, from `home`, the documented limit of
    /// the models `scouting` names. Nothing runs unless the web tools are
    /// installed, and nothing waits for it.
    pub(crate) fn scout_limits(self: &Arc<Self>, home: &ConversationId, scouting: Scouting) {
        if scouting.is_empty() {
            return;
        }
        let home = home.clone();
        self.spawn(Box::new(move |service| {
            service.launch_scouts(&home, &scouting);
        }));
    }

    /// Whether the web tools are in the task runner, so a limit can be
    /// looked up; `false` when that can't be read.
    fn may_research(&self) -> bool {
        let ready = self.runtime.block_on(self.backend.web_tools_ready());
        ready.unwrap_or(false)
    }

    /// The models `scouting` names, by bare name: a design's routed
    /// models, or the one chosen. None when the models can't be read.
    fn scouted_models(&self, scouting: &Scouting) -> Vec<String> {
        match scouting {
            Scouting::Chosen(model) => vec![model.clone()],
            Scouting::Design(wants) => {
                let Ok(snapshot) = self.snapshot() else {
                    return Vec::new();
                };
                let catalog = Catalog {
                    models: &snapshot.0,
                    providers: &snapshot.1,
                    order: &snapshot.2,
                };
                documented::routed_makers(&catalog, &self.unfit_marks(), wants)
            }
        }
    }

    /// Decide which of `scouting`'s models to look up and stamp them as
    /// being looked up, in one settings write, then start a limit scout
    /// for each. One that can't start is stamped as failed.
    fn launch_scouts(self: &Arc<Self>, home: &ConversationId, scouting: &Scouting) {
        if !self.may_research() {
            return;
        }
        let models = self.scouted_models(scouting);
        if models.is_empty() {
            return;
        }
        let now = Utc::now();
        let mut begun = Vec::new();
        self.record_in_settings("which media models' limits are being looked up", &mut |s| {
            begun = documented::begin_lookups(&mut s.limits, &models, now);
        });
        for model in begun {
            if let Err(why) = self.launch_scout(home, &model) {
                tracing::info!(%model, %why, "the limit scout didn't start");
                self.note_lookup(&model, LookupState::Failed);
            }
        }
    }

    /// Keep where looking `model` up stands, as of now.
    fn note_lookup(&self, model: &str, state: LookupState) {
        let at = Utc::now();
        self.record_in_settings("how a media model's look-up went", &mut |settings| {
            documented::note_lookup(&mut settings.limits, model, state, at);
        });
    }

    /// Start the limit scout for `model`, in `home`.
    fn launch_scout(self: &Arc<Self>, home: &ConversationId, model: &str) -> Result<(), String> {
        if let Some(problem) = self.run_problem() {
            return Err(problem);
        }
        let definition = self.catalog.limit_scout.clone();
        let title = format!("Look up how long {model} makes a clip");
        let args = setup_args(&definition.id, &title, scout_task(model));
        let part = format!("{LIMIT_PART}{model}");
        self.launch_task(Launch {
            args,
            definition,
            conversation: home.clone(),
            caller: Some(Caller {
                conversation: home.clone(),
                call: format!("setup-{part}"),
                after: After::Setup(part),
            }),
            scout: None,
            context: Vec::new(),
            allow: Vec::new(),
            filing: false,
            resolving: None,
        })
        .map(drop)
    }

    /// The limit scout `task`, playing `part`, ended: keep what it found,
    /// with its source; "unknown" (or a length no page backs) waits a
    /// month, and a run that failed a day.
    pub(crate) fn limit_scouted(&self, part: &str, task: &TaskRecord) {
        let Some(model) = part.strip_prefix(LIMIT_PART) else {
            return;
        };
        let report = answer::<LimitReport>(task);
        let found = report.as_ref().and_then(|report| {
            let source = report.source_url.trim().to_string();
            report
                .seconds
                .filter(|_| !source.is_empty())
                .map(|s| (s, source))
        });
        match (found, report.is_some()) {
            (Some((seconds, source)), _) => {
                let at = Utc::now();
                self.record_in_settings("a media model's documented limit", &mut |settings| {
                    let found = (seconds, source.as_str());
                    documented::note_documented(&mut settings.limits, model, found, at);
                });
            }
            (None, true) => self.note_lookup(model, LookupState::Unknown),
            (None, false) => self.note_lookup(model, LookupState::Failed),
        }
        self.report_media_limits();
    }

    /// CorrectMediaLimit: keep the user's correction of `model`'s limit,
    /// over whatever was found or seen, and show the limits again; a
    /// length that is none ([`documented::correct`]) is refused.
    pub(crate) fn correct_media_limit(&self, model: &str, seconds: f64) {
        let at = Utc::now();
        let mut kept = false;
        self.record_in_settings("your correction of a media limit", &mut |settings| {
            kept = documented::correct(&mut settings.limits, model, seconds, at);
        });
        if !kept {
            return self.refuse(Subject::Settings, NOT_A_LENGTH.to_string());
        }
        self.report_media_limits();
    }

    /// Say how long each media model's sound or clip can run, as Models &
    /// media shows it ([`documented::rows`]).
    pub(crate) fn report_media_limits(&self) {
        let settings = self.user_settings();
        let rows = match self.snapshot() {
            Ok(snapshot) => {
                let catalog = Catalog {
                    models: &snapshot.0,
                    providers: &snapshot.1,
                    order: &snapshot.2,
                };
                documented::rows(&catalog, &self.unfit_marks(), &settings.limits)
            }
            Err(_) => settings
                .limits
                .iter()
                .map(|(model, seen)| limits::MediaLimit::of(model, seen))
                .collect(),
        };
        self.emit(Event::MediaLimits {
            limits: rows,
            web_research: self.may_research(),
        });
    }
}

#[cfg(test)]
mod tests;
