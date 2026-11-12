//! Model requests in `polywright chat`: content no model the user has set
//! up can handle, which the service raises as a capability request, and the
//! commands that answer one.
//!
//! Each request gets a number in the order it first appears (`model request
//! 1`), and each command takes that number, or else answers the latest
//! request it applies to:
//!
//! - `/research [N] [key]` lets the provider scout search the web (a
//!   one-way door: it installs web search tools for every agent); with
//!   `key`, a Brave Search key is read from the next line.
//! - `/connect [N]` (or `/signin [N]`) connects the provider the request
//!   offers, with its key from the next line when it takes one; a browser
//!   sign-in prints the page to open.
//! - `/script approve [N]` runs the provider script the scout found (a
//!   one-way door: it is code that runs on this machine), with its key from
//!   the next line when it takes one; `/script decline [N]` refuses it.
//! - `/decline [N]` says no to what the request asks; `/dismiss [N]` drops
//!   it. Either way, a dispatch it held does not run.
//!
//! An agent the agent creator proposes for the user's OK is numbered from
//! the same count and answered the same way ([`Requests::proposed`]): `/accept [N]`
//! adds it, `/decline [N]` or `/dismiss [N]` does not.
//!
//! Every command that sends an answer says so on one line, before what
//! the service makes of it ([`Act::Send`]): a decline or a dismissal is
//! otherwise silent.
//!
//! A key is only ever read from piped input, never the terminal, where it
//! would be echoed; it is wrapped in a [`Secret`] at once, so it is never
//! printed or logged.
//!
//! While a request asks something of the user, the session's wait is over;
//! while its answer, the web search or a sign-in is under way, the wait
//! goes on.

mod conflict;
mod inbox;
mod panel;
mod proposals;
mod report;
mod retry;

use std::collections::BTreeMap;

pub use report::{Build, Confirm, Made, Report};

use polywright_core::capability::{
    CapabilityStatus, ConnectHow, ContentNeed, Direction, ModelRoute, ProviderOffer, ScoutFinding,
};
use polywright_core::{CapabilityRequestId, Command, CreationStep, Secret, SpecialistProposalId};

/// What a command about a request that is no longer open says.
pub const NOT_OPEN: &str = "That model request is no longer open; /requests lists them.\n";

/// Why a key is not read from the terminal.
pub const KEY_FROM_TERMINAL: &str = "A key typed here would be echoed, so it is not read from \
     the terminal. Pipe this session's input instead, with the key on the line after the \
     command, or connect the provider in the window.\n";

/// What `/requests` says when there are none.
pub const NO_REQUESTS: &str = "Nothing is open: no model requests, agent proposals, inbox \
     entries, bug report drafts or setup retries.\n";

/// Where a request stands.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    /// No model fits, and the scout may search the web; `searched` once a
    /// search found nothing.
    Research { searched: bool },
    /// A provider the user could connect.
    Connect(ProviderOffer),
    /// The scout is searching the web.
    Scouting,
    /// The scout found a provider; the offer to connect it follows.
    Found,
    /// A provider script the scout found, waiting for review.
    Script(ConnectHow),
    /// The user is signing in in their browser.
    SignIn,
}

impl Step {
    /// Whether it waits for the user's answer.
    fn asks(&self) -> bool {
        matches!(
            self,
            Self::Research { .. } | Self::Connect(_) | Self::Script(_)
        )
    }
}

/// An open request.
#[derive(Debug, Clone)]
struct Open {
    id: CapabilityRequestId,
    number: usize,
    for_what: String,
    needs: Vec<ContentNeed>,
    step: Step,
    /// What the scout said its models serve.
    serves: Vec<String>,
    /// Where it stood when the user's answer was sent, until the service
    /// answers; a refusal goes back to it.
    before: Option<Step>,
    /// The step of setting up it holds, if any.
    holds: Option<CreationStep>,
}

/// A request as the service last showed it: what it is for, its needs,
/// where it stood, and the step it holds.
type Shown = (
    String,
    Vec<ContentNeed>,
    CapabilityStatus,
    Option<CreationStep>,
);

/// What a key read from the next line is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyFor {
    number: usize,
    use_for: KeyUse,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum KeyUse {
    /// A Brave Search key for the web search.
    Brave,
    /// The key for connecting this.
    Connect(ConnectHow),
    /// The key for the provider script being approved.
    Script(ConnectHow),
}

/// What a command comes to.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// Print this, and send nothing.
    Say(String),
    /// Print the line, a confirmation of the answer, and send these, in
    /// order.
    Send(Vec<Command>, String),
    /// Print this, and read a key from the next line.
    Key(KeyFor, String),
    /// Make the bug report a draft describes, and hand the result to
    /// [`Requests::built`].
    Build(Build),
}

/// The open requests and agent proposals, by number.
#[derive(Debug, Default)]
pub struct Requests {
    open: BTreeMap<usize, Open>,
    numbers: BTreeMap<CapabilityRequestId, usize>,
    /// The proposed agents, by the same count of numbers.
    proposals: BTreeMap<usize, proposals::Proposal>,
    proposal_numbers: BTreeMap<SpecialistProposalId, usize>,
    /// The last number given, to a request or a proposal.
    given: usize,
    /// Each request as the service last showed it, so a repeat is told
    /// from news.
    shown: BTreeMap<CapabilityRequestId, Shown>,
    /// The inbox's entries, by the same count of numbers.
    entries: BTreeMap<usize, inbox::Entry>,
    entry_numbers: BTreeMap<String, usize>,
    /// The Project Agent's bug report drafts, by the same count.
    drafts: BTreeMap<usize, report::Draft>,
    /// The agents setting up offers to design again, by the same count.
    retries: BTreeMap<usize, retry::Retry>,
    retry_numbers: BTreeMap<String, usize>,
    /// Whether the task runner can reach GitHub, so a report is filed from
    /// PolyWright rather than in the browser.
    pub github: bool,
    /// A made report waiting for the next line to say whether to file it.
    pub confirming: Option<Confirm>,
    /// The files of tasks' landings left to the user, by the same count.
    conflicts: BTreeMap<usize, conflict::Conflict>,
    conflict_numbers: BTreeMap<(polywright_core::TaskId, String), usize>,
    /// The panels proposed, by the same count.
    panels: BTreeMap<usize, panel::Proposed>,
    panel_numbers: BTreeMap<String, usize>,
}

impl Requests {
    /// Whether something that holds setting up waits for the user's answer:
    /// a proposed agent or a model request. An inbox entry, a bug report
    /// draft or an agent to try again holds nothing up, so it never ends a
    /// wait for setting up: in run 8 a wait that ended on something the
    /// user needn't answer let piped lines in while setting up still ran.
    pub fn holds_setup(&self) -> bool {
        self.proposals_wait() || self.open.values().any(asks_now)
    }

    /// What waits for the user's answer that does not hold setting up, a
    /// phrase each, in number order: "inbox entry 3", "bug report draft
    /// 4", "setup retry 5 (for Writer)".
    pub fn also_waiting(&self) -> Vec<String> {
        let mut waiting: BTreeMap<usize, String> = self.entries_waiting().collect();
        let drafts = self.drafts_waiting();
        waiting.extend(drafts.map(|(number, said, _)| (number, said)));
        let retries = self.retries_offered();
        waiting.extend(retries.map(|(number, said, _)| (number, said)));
        let conflicts = self.conflicts_waiting();
        waiting.extend(conflicts.map(|(number, said, _)| (number, said)));
        waiting.extend(
            self.panels_waiting()
                .map(|(number, said, _)| (number, said)),
        );
        waiting.into_values().collect()
    }

    /// The steps of setting up that requests waiting for the user's
    /// answer hold.
    pub fn held_steps(&self) -> Vec<CreationStep> {
        let asking = self.open.values().filter(|open| asks_now(open));
        asking.filter_map(|open| open.holds).collect()
    }

    /// What holds setting up on the user's answer, a phrase each, in
    /// number order: "Game Coder (agent proposal 1)", "model request 2
    /// (for Composer)".
    pub fn waiting(&self) -> Vec<String> {
        let mut waiting: BTreeMap<usize, String> = self.proposals_waiting().collect();
        for open in self.open.values().filter(|open| asks_now(open)) {
            let for_what = match open.for_what.as_str() {
                "" => String::new(),
                name => format!(" (for {name})"),
            };
            waiting.insert(
                open.number,
                format!("model request {}{for_what}", open.number),
            );
        }
        waiting.into_values().collect()
    }

    /// Whether an answer, a web search, a sign-in or saving an accepted
    /// agent is under way.
    pub fn busy(&self) -> bool {
        self.proposals_busy()
            || self.entries_busy()
            || self.drafts_busy()
            || self.retries_busy()
            || self.conflicts_busy()
            || self.panels_busy()
            || self.open.values().any(|open| {
                open.before.is_some()
                    || matches!(open.step, Step::Scouting | Step::Found | Step::SignIn)
            })
    }

    /// The next number.
    fn give_number(&mut self) -> usize {
        self.given += 1;
        self.given
    }

    /// The number of request `id`, given it now if it has none.
    fn number(&mut self, id: &CapabilityRequestId) -> usize {
        numbered(&mut self.numbers, &mut self.given, id)
    }

    fn open_mut(&mut self, id: &CapabilityRequestId) -> Option<&mut Open> {
        let number = self.numbers.get(id)?;
        self.open.get_mut(number)
    }

    /// Where a request that holds no step of setting up stands now: what
    /// to print ([`Requests::needed_holding`]).
    pub fn needed(
        &mut self,
        id: CapabilityRequestId,
        for_what: String,
        needs: Vec<ContentNeed>,
        status: CapabilityStatus,
    ) -> String {
        self.needed_holding(id, (for_what, needs, status, None))
    }

    /// Where request `id` stands now, as the service shows it (`shown`):
    /// what to print. The service shows every request still open again
    /// each time a conversation opens: one shown just as it was prints
    /// nothing and keeps its number and any answer under way.
    pub fn needed_holding(&mut self, id: CapabilityRequestId, shown: Shown) -> String {
        if self.shown.get(&id) == Some(&shown) {
            return String::new();
        }
        self.shown.insert(id.clone(), shown.clone());
        let (for_what, needs, status, holds) = shown;
        let number = self.number(&id);
        let serves = self
            .open
            .remove(&number)
            .map(|open| open.serves)
            .unwrap_or_default();
        let mut open = Open {
            id,
            number,
            for_what,
            needs,
            step: Step::Research { searched: false },
            serves,
            before: None,
            holds,
        };
        let mut text = header(&open);
        match status {
            CapabilityStatus::Available { route } => {
                text.push_str(&format!("  {} can.\n", route_words(&route)));
                return text;
            }
            CapabilityStatus::NeedsProvider { offer } => open.step = Step::Connect(offer),
            CapabilityStatus::Unknown => {}
        }
        text.push_str(&choices(&open));
        self.open.insert(number, open);
        text
    }

    /// The scout started searching for request `id`.
    pub fn scout_started(&mut self, id: &CapabilityRequestId) -> String {
        match self.open_mut(id) {
            Some(open) => {
                open.step = Step::Scouting;
                open.before = None;
                format!(
                    "model request {}: searching the web for a model...\n",
                    open.number
                )
            }
            None => String::new(),
        }
    }

    /// The scout finished for request `id`, finding `finding`; with none,
    /// `unconnected` is what it said it found and why it couldn't connect it.
    pub fn scout_finished(
        &mut self,
        id: &CapabilityRequestId,
        finding: Option<ScoutFinding>,
        unconnected: Option<String>,
    ) -> String {
        let Some(open) = self.open_mut(id) else {
            return String::new();
        };
        open.before = None;
        let Some(finding) = finding else {
            open.step = Step::Research { searched: true };
            let needs = needs_words(&open.needs);
            let found = match unconnected {
                Some(said) => {
                    format!(
                        "the web search found nothing it could connect that can {needs}:\n  {said}"
                    )
                }
                None => format!("the web search found no model that can {needs}."),
            };
            return format!("model request {}: {found}\n{}", open.number, choices(open));
        };
        open.serves = finding.serves.clone();
        let script = matches!(finding.how, ConnectHow::Script { .. });
        let mut text = format!(
            "model request {}: the web search found: {}\n  {}\n",
            open.number,
            finding.summary,
            facts(&finding.how, how_models(&finding.how), &open.serves, script)
        );
        if !finding.sources.is_empty() {
            text.push_str(&format!("  Sources: {}\n", finding.sources.join(", ")));
        }
        open.step = match finding.how {
            how @ ConnectHow::Script { .. } => Step::Script(how),
            _ => Step::Found,
        };
        text.push_str(&choices(open));
        text
    }

    /// Connecting request `id`'s provider needs a browser sign-in at `url`.
    pub fn sign_in(&mut self, id: &CapabilityRequestId, url: &str, code: Option<&str>) -> String {
        let Some(open) = self.open_mut(id) else {
            return String::new();
        };
        open.step = Step::SignIn;
        open.before = None;
        let code = code.map_or_else(String::new, |code| format!(", and enter the code {code}"));
        format!(
            "model request {}: finish signing in at {url}{code}. PolyWright checks every few \
             seconds; /dismiss {} drops the request.\n",
            open.number, open.number
        )
    }

    /// Request `id` is met.
    pub fn resolved(&mut self, id: &CapabilityRequestId, route: &ModelRoute) -> String {
        let number = self.number(id);
        self.open.remove(&number);
        format!("model request {number} met: {}.\n", route_words(route))
    }

    /// The service refused the answer to request `id`: it stands where it
    /// did before.
    pub fn refused(&mut self, id: &CapabilityRequestId) {
        if let Some(open) = self.open_mut(id)
            && let Some(before) = open.before.take()
        {
            open.step = before;
        }
    }

    /// `/requests`: the open requests and the proposals, in number order.
    pub fn list(&self) -> String {
        let mut listed: BTreeMap<usize, String> = self
            .open
            .values()
            .map(|open| (open.number, format!("{}{}", header(open), choices(open))))
            .collect();
        listed.extend(self.proposals_listed());
        listed.extend(self.entries_listed());
        listed.extend(
            self.drafts_waiting()
                .map(|(number, _, shown)| (number, shown)),
        );
        listed.extend(
            self.retries_offered()
                .map(|(number, _, shown)| (number, shown)),
        );
        let conflicts = self.conflicts_waiting();
        listed.extend(conflicts.map(|(number, _, shown)| (number, shown)));
        listed.extend(
            self.panels_waiting()
                .map(|(number, _, shown)| (number, shown)),
        );
        if listed.is_empty() {
            return NO_REQUESTS.to_string();
        }
        listed.into_values().collect()
    }

    /// `/accept [N]`: add the agent proposal N offers, apply inbox entry N
    /// where it suggests, or keep proposed panel N; without N, the latest of
    /// those still waiting. Another kind of number says what it is.
    pub fn accept(&mut self, number: Option<usize>) -> Act {
        let latest = [
            self.latest_waiting(),
            self.latest_entry(),
            self.latest_panel(),
        ];
        let number = number.or_else(|| latest.into_iter().flatten().max());
        match number {
            Some(n) if self.is_entry(n) => self.accept_entry(number),
            Some(n) if self.is_panel(n) => self.answer_panel(n, true, "/accept"),
            Some(n) if !self.proposals.contains_key(&n) && self.what_is(n).is_some() => {
                Act::Say(self.not_a("agent proposal", n, "/accept"))
            }
            _ => self.accept_proposal(number),
        }
    }

    /// What kind of thing `n` names, if any: the one place that knows.
    fn kind(&self, n: usize) -> Option<Kind> {
        let kinds = [
            (self.open.contains_key(&n), Kind::Request),
            (self.proposals.contains_key(&n), Kind::Proposal),
            (self.is_entry(n), Kind::Entry),
            (self.is_draft(n), Kind::Draft),
            (self.is_retry(n), Kind::Retry),
            (self.is_conflict(n), Kind::Conflict),
            (self.is_panel(n), Kind::Panel),
        ];
        kinds.into_iter().find_map(|(is, kind)| is.then_some(kind))
    }

    /// What `n` names, with the commands that answer it; `None` when it
    /// names nothing the chat knows.
    fn what_is(&self, n: usize) -> Option<String> {
        let said = match self.kind(n)? {
            Kind::Request => format!("model request {n}: /requests shows how to answer it"),
            Kind::Proposal => format!("agent proposal {n}: /accept {n} or /decline {n} answers it"),
            Kind::Entry => {
                format!(
                    "inbox entry {n}: /accept {n}, /retarget {n} KIND/ID or /reject {n} answers it"
                )
            }
            Kind::Draft => {
                format!("bug report draft {n}: /report send {n} or /report drop {n} answers it")
            }
            Kind::Retry => format!("setup retry {n}: /retry {n} answers it, and nothing drops it"),
            Kind::Conflict => {
                format!("conflict {n}: /resolve {n} mine or /resolve {n} theirs answers it")
            }
            Kind::Panel => format!("proposed panel {n}: /accept {n} or /decline {n} answers it"),
        };
        Some(said)
    }

    /// What `command`, for a `kind`, says of `number`: what it names and
    /// which commands answer it, or that there is no such `kind`.
    fn not_a(&self, kind: &str, number: usize, command: &str) -> String {
        match self.what_is(number) {
            Some(what) => format!("{command} doesn't answer {what}.\n"),
            None => format!("There is no {kind} {number}; /requests lists what is open.\n"),
        }
    }

    /// What `/help` adds while something it has no fixed line for waits:
    /// the commands for inbox entries, bug report drafts and setup retries,
    /// each only while one waits.
    pub fn help_now(&self) -> String {
        let offered = [
            (self.entries_wait(), super::help::INBOX_HELP),
            (self.drafts_wait(), super::help::REPORT_HELP),
            (self.retries_wait(), super::help::RETRY_HELP),
            (self.conflicts_wait(), super::help::CONFLICT_HELP),
            (self.panels_wait(), super::help::PANEL_HELP),
        ];
        let lines: String = offered
            .into_iter()
            .filter_map(|(waits, help)| waits.then_some(help))
            .collect();
        match lines.is_empty() {
            true => lines,
            false => format!("{}{lines}", super::help::NOW_HEADING),
        }
    }

    /// The latest request that `fits`, by number.
    fn latest(&self, fits: fn(&Open) -> bool) -> Option<usize> {
        let mut fitting = self.open.values().filter(|open| fits(open));
        fitting.next_back().map(|open| open.number)
    }

    /// The request numbered `number`, or else the latest that `fits`.
    fn target(
        &mut self,
        number: Option<usize>,
        fits: fn(&Open) -> bool,
        command: &str,
    ) -> Result<&mut Open, String> {
        match number {
            Some(number) => self.open.get_mut(&number).ok_or_else(|| {
                format!("There is no open model request {number}; /requests lists them.\n")
            }),
            None => self
                .open
                .values_mut()
                .rev()
                .find(|open| fits(open))
                .ok_or_else(|| format!("No model request is waiting for {command}.\n")),
        }
    }

    /// `/research [N] [key]`.
    pub fn research(&mut self, number: Option<usize>, brave_key: bool, terminal: bool) -> Act {
        let fits = |open: &Open| idle(open) && matches!(open.step, Step::Research { .. });
        let open = match self.target(number, fits, "/research") {
            Ok(open) => open,
            Err(why) => return Act::Say(why),
        };
        match (&open.step, &open.before) {
            (Step::Research { .. }, None) if brave_key => {
                key(open, KeyUse::Brave, "Brave Search", terminal)
            }
            (Step::Research { .. }, None) => {
                open.before = Some(open.step.clone());
                let said = said(open.number, "web search allowed");
                let command = Command::AllowWebResearch {
                    request: open.id.clone(),
                    allow: true,
                    brave_key: None,
                };
                Act::Send(vec![command], said)
            }
            _ => not_waiting(open, "/research"),
        }
    }

    /// `/connect [N]`.
    pub fn connect(&mut self, number: Option<usize>, terminal: bool) -> Act {
        let fits = |open: &Open| idle(open) && matches!(open.step, Step::Connect(_));
        let open = match self.target(number, fits, "/connect") {
            Ok(open) => open,
            Err(why) => return Act::Say(why),
        };
        match (open.step.clone(), &open.before) {
            (Step::Connect(offer), None) if takes_key(&offer.how) => {
                let name = offer.provider.name.clone();
                key(open, KeyUse::Connect(offer.how), &name, terminal)
            }
            (Step::Connect(offer), None) => {
                open.before = Some(open.step.clone());
                let said = said(open.number, &format!("connecting {}", offer.provider.name));
                let command = Command::ConnectProvider {
                    request: open.id.clone(),
                    how: offer.how,
                    key: None,
                };
                Act::Send(vec![command], said)
            }
            _ => not_waiting(open, "/connect"),
        }
    }

    /// `/script approve [N]` or `/script decline [N]`.
    pub fn script(&mut self, number: Option<usize>, approve: bool, terminal: bool) -> Act {
        let fits = |open: &Open| idle(open) && matches!(open.step, Step::Script(_));
        let open = match self.target(number, fits, "/script") {
            Ok(open) => open,
            Err(why) => return Act::Say(why),
        };
        let request = open.id.clone();
        match (open.step.clone(), &open.before) {
            (Step::Script(how), None) if !approve => {
                let number = open.number;
                self.open.remove(&number);
                let said = closed(number, &format!("script {} declined", how_name(&how)));
                let command = Command::ApproveScript {
                    request,
                    approve: false,
                };
                Act::Send(vec![command], said)
            }
            (Step::Script(how), None) if takes_key(&how) => {
                let name = how_name(&how).to_string();
                key(open, KeyUse::Script(how), &name, terminal)
            }
            (Step::Script(how), None) => {
                open.before = Some(open.step.clone());
                let said = said(open.number, &format!("script {} approved", how_name(&how)));
                let command = Command::ApproveScript {
                    request,
                    approve: true,
                };
                Act::Send(vec![command], said)
            }
            _ => not_waiting(open, "/script"),
        }
    }

    /// `/decline N` or `/dismiss N` (`typed`) on a number that isn't a
    /// model request's or a proposal's: a proposed panel is removed, as its
    /// Remove does (only by its number: a bare command never removes one),
    /// and any other kind says what it is. `None` for a request's or a
    /// proposal's number, or none.
    fn decline_other(&mut self, number: Option<usize>, typed: &str) -> Option<Act> {
        let n = number?;
        match self.kind(n)? {
            Kind::Request | Kind::Proposal => None,
            Kind::Panel => Some(self.answer_panel(n, false, typed)),
            Kind::Entry | Kind::Draft | Kind::Retry | Kind::Conflict => {
                Some(Act::Say(self.not_a("model request", n, typed)))
            }
        }
    }

    /// Why a bare `/decline` or `/dismiss` (`typed`) found nothing to
    /// answer, `why`, and, while a proposed panel waits, that removing one
    /// takes its number.
    fn none_for(&self, why: String, typed: &str) -> String {
        match self.latest_panel() {
            Some(n) => format!("{why}Proposed panel {n} takes {typed} {n}.\n"),
            None => why,
        }
    }

    /// `/decline [N]`: no to the web search, no to the script, no to the
    /// provider offered, or no to the agent proposed.
    pub fn decline(&mut self, number: Option<usize>) -> Act {
        if let Some(act) = self.decline_other(number, "/decline") {
            return act;
        }
        let fits = |open: &Open| idle(open) && open.step.asks();
        let latest = self.latest(fits);
        if let Some(act) = self.decline_proposal(number, latest, "/decline") {
            return act;
        }
        let open = match self.target(number, fits, "/decline") {
            Ok(open) => open,
            Err(why) => return Act::Say(self.none_for(why, "/decline")),
        };
        let request = open.id.clone();
        let (command, what) = match (&open.step, &open.before) {
            (Step::Research { .. }, None) => (
                Command::AllowWebResearch {
                    request,
                    allow: false,
                    brave_key: None,
                },
                "web search declined".to_string(),
            ),
            (Step::Script(how), None) => (
                Command::ApproveScript {
                    request,
                    approve: false,
                },
                format!("script {} declined", how_name(how)),
            ),
            (Step::Connect(offer), None) => (
                Command::DismissCapability(request),
                format!("{} declined", offer.provider.name),
            ),
            _ => return not_waiting(open, "/decline"),
        };
        let number = open.number;
        self.open.remove(&number);
        Act::Send(vec![command], closed(number, &what))
    }

    /// `/dismiss [N]`: drop the request, whatever it waits for; a proposed
    /// agent is declined.
    pub fn dismiss(&mut self, number: Option<usize>) -> Act {
        if let Some(act) = self.decline_other(number, "/dismiss") {
            return act;
        }
        let latest = self.latest(|_| true);
        if let Some(act) = self.decline_proposal(number, latest, "/dismiss") {
            return act;
        }
        let open = match self.target(number, |_| true, "/dismiss") {
            Ok(open) => open,
            Err(why) => return Act::Say(self.none_for(why, "/dismiss")),
        };
        let (number, request) = (open.number, open.id.clone());
        self.open.remove(&number);
        let said = format!("model request {number} dismissed.\n");
        Act::Send(vec![Command::DismissCapability(request)], said)
    }

    /// The key read for `key_for`: the commands that use it.
    pub fn keyed(&mut self, key_for: KeyFor, key: Secret) -> Act {
        let Some(open) = self.open.get_mut(&key_for.number) else {
            return Act::Say(NOT_OPEN.to_string());
        };
        open.before = Some(open.step.clone());
        let (number, request) = (open.number, open.id.clone());
        match key_for.use_for {
            KeyUse::Brave => Act::Send(
                vec![Command::AllowWebResearch {
                    request,
                    allow: true,
                    brave_key: Some(key),
                }],
                said(number, "web search allowed, with your Brave Search key"),
            ),
            KeyUse::Connect(how) => {
                let what = format!("connecting {}, with its key", how_name(&how));
                let command = Command::ConnectProvider {
                    request,
                    how,
                    key: Some(key),
                };
                Act::Send(vec![command], said(number, &what))
            }
            KeyUse::Script(how) => {
                let what = format!(
                    "script {} approved, connecting it with its key",
                    how_name(&how)
                );
                let commands = vec![
                    Command::ApproveScript {
                        request: request.clone(),
                        approve: true,
                    },
                    Command::ConnectProvider {
                        request,
                        how,
                        key: Some(key),
                    },
                ];
                Act::Send(commands, said(number, &what))
            }
        }
    }
}

/// The number `numbers` holds for `key`, given the next of the one count
/// (`given`) when it has none: an id seen again keeps its number.
fn numbered<K: Ord + Clone>(numbers: &mut BTreeMap<K, usize>, given: &mut usize, key: &K) -> usize {
    if let Some(&number) = numbers.get(key) {
        return number;
    }
    *given += 1;
    numbers.insert(key.clone(), *given);
    *given
}

/// What kind of thing a number names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Request,
    Proposal,
    Entry,
    Draft,
    Retry,
    Conflict,
    Panel,
}

/// Where a numbered thing the user answers once stands: a conflict, or a
/// proposed panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Waiting for the user's answer.
    Waiting,
    /// Answered: waiting for the service to carry it out, or refuse it.
    Answering,
    /// No longer waiting.
    Gone,
}

/// Whether no answer to `open` is under way.
fn idle(open: &Open) -> bool {
    open.before.is_none()
}

/// Whether `open` asks something of the user now.
fn asks_now(open: &Open) -> bool {
    idle(open) && open.step.asks()
}

/// The line confirming an answer to request `number`: `what` it does.
fn said(number: usize, what: &str) -> String {
    format!("model request {number}: {what}.\n")
}

/// The line confirming an answer that closes request `number`.
fn closed(number: usize, what: &str) -> String {
    format!("model request {number}: {what}; the request is closed.\n")
}

/// What a command says about a request that is not waiting for it.
fn not_waiting(open: &Open, command: &str) -> Act {
    Act::Say(format!(
        "Model request {} isn't waiting for {command}.\n",
        open.number
    ))
}

/// Ask for `what`'s key on the next line, unless the input is the terminal.
fn key(open: &Open, use_for: KeyUse, what: &str, terminal: bool) -> Act {
    if terminal {
        return Act::Say(KEY_FROM_TERMINAL.to_string());
    }
    Act::Key(
        KeyFor {
            number: open.number,
            use_for,
        },
        format!(
            "Give the {what} key on the next line. It goes straight to Leviath, and is never \
             shown or kept.\n"
        ),
    )
}

/// The request's first line: its number, what it is for, and what it needs.
fn header(open: &Open) -> String {
    let for_what = match open.for_what.as_str() {
        "" => String::new(),
        name => format!(", for {name}"),
    };
    format!(
        "model request {}{for_what}: needs a model that can {}.\n",
        open.number,
        needs_words(&open.needs)
    )
}

/// What the request asks of the user now, and the commands that answer it.
fn choices(open: &Open) -> String {
    let n = open.number;
    let dismiss = format!("/dismiss {n} drops the request.");
    match &open.step {
        Step::Research { searched } => {
            let again = if *searched {
                "searches again"
            } else {
                "lets PolyWright search the web for one"
            };
            format!(
                "  No model you have can. /research {n} {again}, which installs web search tools \
                 for every agent (a one-way door); /research {n} key also takes a Brave Search \
                 key from the next line. /decline {n} says not now; {dismiss}\n"
            )
        }
        Step::Connect(offer) => {
            let models: Vec<String> = offer.models.iter().map(|m| m.model.clone()).collect();
            let serves = match open.serves.is_empty() {
                true => purposes(&open.needs),
                false => open.serves.clone(),
            };
            let script = matches!(offer.how, ConnectHow::Script { .. });
            let action = match (&offer.how, takes_key(&offer.how)) {
                (ConnectHow::SignIn { .. }, _) => "starts the sign-in in your browser",
                (_, true) => "connects it, with its key from the next line",
                (_, false) => "connects it",
            };
            format!(
                "  {}\n  Connect: {}\n{}  /connect {n} {action}; /decline {n} says no; {dismiss}\n",
                facts(&offer.how, &models, &serves, script),
                how_words(&offer.how),
                steps(&offer.how)
            )
        }
        Step::Script(how) => {
            let with_key = match takes_key(how) {
                true => ", with its key from the next line",
                false => "",
            };
            format!(
                "  The script runs on this machine (a one-way door), so read all of it first. \
                 It is {}:\n{}{}  /script approve {n} runs it{with_key}; /script decline {n} refuses \
                 it; {dismiss}\n",
                how_words(how),
                numbered_source(how),
                steps(how)
            )
        }
        Step::Scouting | Step::Found | Step::SignIn => String::new(),
    }
}

/// A provider's facts on one line: its name, models, what they serve, and
/// whether a Rhai script is needed.
fn facts(how: &ConnectHow, models: &[String], serves: &[String], script: bool) -> String {
    let mut parts = vec![format!("Provider: {}", how_name(how))];
    if !models.is_empty() {
        parts.push(format!("models: {}", models.join(", ")));
    }
    if !serves.is_empty() {
        parts.push(format!("serves: {}", serves.join(", ")));
    }
    let script = if script { "needed" } else { "not needed" };
    parts.push(format!("Rhai script: {script}"));
    format!("{}.", parts.join("; "))
}

/// How `how` connects, in words.
fn how_words(how: &ConnectHow) -> String {
    match how {
        ConnectHow::ApiKey { get_key_url, .. } => match get_key_url {
            Some(url) => format!("an API key, from {url}"),
            None => "an API key".to_string(),
        },
        ConnectHow::SignIn { .. } => "a browser sign-in".to_string(),
        ConnectHow::Endpoint { name, base_url, .. } => {
            format!("the OpenAI-compatible endpoint {name} at {base_url}")
        }
        ConnectHow::Script { name, base_url, .. } => format!(
            "the Rhai provider script {name}, which connects to {}",
            base_url.as_deref().unwrap_or("nothing it states")
        ),
    }
}

/// The name `how` connects under.
fn how_name(how: &ConnectHow) -> &str {
    match how {
        ConnectHow::ApiKey { provider, .. } | ConnectHow::SignIn { provider } => provider,
        ConnectHow::Endpoint { name, .. } | ConnectHow::Script { name, .. } => name,
    }
}

/// The models `how` lists itself.
fn how_models(how: &ConnectHow) -> &[String] {
    match how {
        ConnectHow::Endpoint { models, .. } | ConnectHow::Script { models, .. } => models,
        ConnectHow::ApiKey { .. } | ConnectHow::SignIn { .. } => &[],
    }
}

/// Whether connecting `how` takes a key.
fn takes_key(how: &ConnectHow) -> bool {
    match how {
        ConnectHow::ApiKey { .. } => true,
        ConnectHow::SignIn { .. } => false,
        ConnectHow::Endpoint { needs_key, .. } | ConnectHow::Script { needs_key, .. } => *needs_key,
    }
}

/// How to get what `how` takes, one numbered line per step.
fn steps(how: &ConnectHow) -> String {
    let steps: &[String] = match how {
        ConnectHow::ApiKey { steps, .. } | ConnectHow::Script { steps, .. } => steps,
        ConnectHow::SignIn { .. } | ConnectHow::Endpoint { .. } => &[],
    };
    steps
        .iter()
        .enumerate()
        .map(|(index, step)| format!("    {}. {step}\n", index + 1))
        .collect()
}

/// A script's source with its line numbers.
fn numbered_source(how: &ConnectHow) -> String {
    let source = match how {
        ConnectHow::Script { source, .. } => source.as_str(),
        _ => "",
    };
    source
        .lines()
        .enumerate()
        .map(|(index, line)| format!("  {:>4} | {line}\n", index + 1))
        .collect()
}

/// What `needs` asks a model to do: "write audio/* for music; read
/// model/obj".
fn needs_words(needs: &[ContentNeed]) -> String {
    let words: Vec<String> = needs
        .iter()
        .map(|need| {
            let verb = match need.direction {
                Direction::Read => "read",
                Direction::Write => "write",
            };
            let purpose = need
                .purpose
                .as_deref()
                .map_or_else(String::new, |purpose| format!(" for {purpose}"));
            format!("{verb} {}{purpose}", need.mime)
        })
        .collect();
    words.join("; ")
}

/// The purposes `needs` make media for.
fn purposes(needs: &[ContentNeed]) -> Vec<String> {
    needs
        .iter()
        .filter_map(|need| need.purpose.clone())
        .collect()
}

/// A model, by its bare name: Leviath picks the provider.
fn route_words(route: &ModelRoute) -> String {
    polywright_core::capability::resolve::bare_id(&route.model).to_string()
}

#[cfg(test)]
#[path = "capability_tests.rs"]
mod tests;
