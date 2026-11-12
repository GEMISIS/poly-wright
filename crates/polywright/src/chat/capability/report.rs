//! A bug report the Project Agent drafted, in `polywright chat`.
//!
//! The window opens its Report dialog with the draft
//! ([`Event::BugReportDraft`]); the user checks it and either closes the
//! dialog or makes the report. When the task runner can reach GitHub
//! ([`Event::Integrations`]), making it shows exactly what would be filed,
//! and only a second click files it ([`Command::FileBugReport`]); without
//! GitHub, the report is saved, and the issue opens in the browser for the
//! user to file. Before this, the chat printed nothing for a draft (the
//! audit in PR #237 found it).
//!
//! The chat prints the draft (its title and description, as the dialog
//! fills them in), numbered from the same count as the model requests, and
//! takes the same two ways: `/report send [N]` makes the report, and
//! `/report drop [N]` drops the draft. Making it prints the exact title and
//! body that would be filed and, with GitHub, asks for a `yes` on the next
//! line before anything is sent: filing is a public issue on PolyWright's
//! repository, a one-way door. Without GitHub, it prints the issue's address
//! and where the report was saved. Nothing is sent but by the user's
//! `/report send` and `yes`.
//!
//! The report holds what the dialog starts with chosen
//! ([`BundleItem::starts_chosen`]), the draft's runs narrowed to those it
//! holds and its crash reports dismissed after, as the dialog does; before
//! the `yes`, the chat lists what the report's files hold (each item as the
//! dialog's checklist names it), since the issue links them. The chat
//! never includes a conversation: the dialog asks for a confirmation for
//! one, which the chat has no checklist for, so a draft that proposes one
//! says it is left out.
//!
//! [`BundleItem::starts_chosen`]: polywright_core::diagnostics::BundleItem::starts_chosen
//!
//! A refused filing prints the refusal in the window's words, then the
//! issue's address to file it in the browser instead, as the dialog falls
//! back to. A new draft replaces one still waiting, as the dialog does; the
//! same draft again prints nothing while it is in hand, and is offered
//! anew once it was dealt with.
//!
//! [`Event::BugReportDraft`]: polywright_core::Event::BugReportDraft
//! [`Event::Integrations`]: polywright_core::Event::Integrations

use polywright_core::Command;
use polywright_core::diagnostics::{
    BugDraft, BundleFile, BundleResult, LOCAL_LINE, REPO_NAME, REPO_OWNER, issue_body, issue_url,
};

use super::{Act, Requests};

/// Where a draft stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Stage {
    /// Waiting for `/report send` or `/report drop`.
    Waiting,
    /// Sent: the report is being made.
    Building,
    /// Made: the user is asked whether to file it, exactly as shown
    /// ([`Confirm`]).
    Confirming,
    /// Being filed on GitHub.
    Filing(String),
    /// Over: filed, dropped, replaced, or left for the browser.
    Over,
}

/// A draft the Project Agent made.
#[derive(Debug, Clone)]
pub(super) struct Draft {
    draft: BugDraft,
    pub(super) stage: Stage,
}

/// What `/report send` asks of the session: make the report for draft
/// `number`, and hand the result to [`Requests::built`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Build {
    /// The draft's number.
    pub number: usize,
    /// What to make the report from: the draft, without a conversation.
    pub draft: BugDraft,
}

/// A made report the next line says whether to file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirm {
    number: usize,
    draft: BugDraft,
    bundle: BundleResult,
}

/// A report made from a draft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// The draft as filed with it: its runs only those the report holds,
    /// as the Report dialog narrows them.
    pub draft: BugDraft,
    /// The report.
    pub bundle: BundleResult,
    /// The text files of its zip, as the bug filer reads them.
    pub files: Vec<BundleFile>,
}

/// A made report, or why it couldn't be made.
pub type Made = Result<Report, String>;

/// Where a filed report goes, in words.
fn where_filed() -> String {
    format!("a public issue on GitHub, in {REPO_OWNER}/{REPO_NAME}")
}

impl Requests {
    /// The Project Agent drafted `draft`: what to print. The same draft
    /// again while it is still in hand prints nothing; once it was dealt
    /// with (dropped, filed, refused, left for the browser), the same
    /// draft is new again. A new one replaces one still waiting.
    pub fn drafted(&mut self, draft: BugDraft) -> String {
        let live = |known: &&Draft| known.stage != Stage::Over;
        if self
            .drafts
            .values()
            .filter(live)
            .any(|known| known.draft == draft)
        {
            return String::new();
        }
        let mut text = String::new();
        for (number, known) in &mut self.drafts {
            if known.stage == Stage::Waiting {
                known.stage = Stage::Over;
                text.push_str(&format!(
                    "bug report draft {number} is replaced by the one below.\n"
                ));
            }
        }
        let number = self.give_number();
        text.push_str(&shown(number, &draft));
        self.drafts.insert(
            number,
            Draft {
                draft,
                stage: Stage::Waiting,
            },
        );
        text
    }

    /// Whether a draft waits for the user's answer, or for a `yes`.
    pub(super) fn drafts_wait(&self) -> bool {
        self.drafts
            .values()
            .any(|known| matches!(known.stage, Stage::Waiting | Stage::Confirming))
    }

    /// Whether a report is being made or filed.
    pub(super) fn drafts_busy(&self) -> bool {
        self.drafts
            .values()
            .any(|known| matches!(known.stage, Stage::Building | Stage::Filing(_)))
    }

    /// Whether `number` is a bug report draft's.
    pub(super) fn is_draft(&self, number: usize) -> bool {
        self.drafts.contains_key(&number)
    }

    /// Each draft waiting, by number: its phrase, and what `/requests`
    /// lists for it.
    pub(super) fn drafts_waiting(&self) -> impl Iterator<Item = (usize, String, String)> + '_ {
        self.drafts
            .iter()
            .filter(|(_, known)| known.stage == Stage::Waiting)
            .map(|(&number, known)| {
                (
                    number,
                    format!("bug report draft {number}"),
                    shown(number, &known.draft),
                )
            })
    }

    /// The waiting draft `number` names, or else the latest.
    fn waiting_draft(&self, number: Option<usize>) -> Result<usize, String> {
        let latest = || self.drafts_waiting().map(|(number, ..)| number).last();
        let number = match number.or_else(latest) {
            Some(number) => number,
            None => return Err("No bug report draft is waiting.\n".to_string()),
        };
        match self.drafts.get(&number).map(|known| &known.stage) {
            Some(Stage::Waiting) => Ok(number),
            Some(_) => Err(format!("Bug report draft {number} isn't waiting now.\n")),
            None => Err(format!(
                "There is no bug report draft {number}; /requests lists what is open.\n"
            )),
        }
    }

    /// `/report send [N]` or `/report drop [N]`.
    pub fn report(&mut self, number: Option<usize>, send: bool) -> Act {
        let number = match self.waiting_draft(number) {
            Ok(number) => number,
            Err(why) => return Act::Say(why),
        };
        let known = self.drafts.get_mut(&number).expect("waiting");
        if !send {
            known.stage = Stage::Over;
            return Act::Say(format!(
                "bug report draft {number} dropped; nothing was sent.\n"
            ));
        }
        known.stage = Stage::Building;
        let draft = BugDraft {
            include_conversation: false,
            ..known.draft.clone()
        };
        Act::Build(Build { number, draft })
    }

    /// The report for draft `build` was `made`: what to print. With GitHub,
    /// the exact issue and the question whether to file it, which the next
    /// line answers ([`Requests::confirmed`]); without, the issue's address
    /// to file it in the browser.
    pub fn built(&mut self, build: Build, made: Made) -> String {
        let number = build.number;
        let known = self.drafts.get_mut(&number).expect("being built");
        let Report {
            draft,
            bundle,
            files,
        } = match made {
            Ok(made) => made,
            Err(why) => {
                known.stage = Stage::Waiting;
                return format!(
                    "bug report draft {number}: the report couldn't be made: {why}\n  /report \
                     send {number} tries again; /report drop {number} drops it.\n"
                );
            }
        };
        if !self.github {
            known.stage = Stage::Over;
            return in_browser(number, &draft.title, &bundle);
        }
        let body = issue_body(&draft, &bundle, &files);
        let text = format!(
            "bug report draft {number}: this is exactly what would be filed, as {}:\n  Title: \
             {}\n{}  Then one last line linking the report's files, or: {LOCAL_LINE}\n  The \
             report's files hold: {}.\nType yes to file it; once filed, it can't be taken back. \
             Anything else keeps the draft.\n",
            where_filed(),
            draft.title,
            indented(&body),
            bundle.included.join(", "),
        );
        known.stage = Stage::Confirming;
        self.confirming = Some(Confirm {
            number,
            draft,
            bundle,
        });
        text
    }

    /// The line after a made report asked whether to file it: `yes` files
    /// it, anything else keeps the draft waiting.
    pub fn confirmed(&mut self, confirm: Confirm, yes: bool) -> Act {
        let Confirm {
            number,
            draft,
            bundle,
        } = confirm;
        let known = self.drafts.get_mut(&number).expect("confirming");
        if !yes {
            known.stage = Stage::Waiting;
            return Act::Say(format!(
                "Not filed. /report send {number} makes it again; /report drop {number} drops \
                 it.\n"
            ));
        }
        known.stage = Stage::Filing(issue_url(&draft.title, &bundle.summary_markdown));
        let said = format!(
            "bug report draft {number}: filing it as {}.\n",
            where_filed()
        );
        Act::Send(vec![Command::FileBugReport { draft, bundle }], said)
    }

    /// The report being filed was filed at `url`.
    pub fn report_filed(&mut self, url: &str) -> String {
        let mut text = String::new();
        for (number, known) in &mut self.drafts {
            if matches!(known.stage, Stage::Filing(_)) {
                known.stage = Stage::Over;
                text.push_str(&format!("bug report draft {number} filed: {url}\n"));
            }
        }
        text
    }

    /// Filing was refused: the report being filed is left for the browser,
    /// as the dialog falls back to.
    pub fn report_refused(&mut self) -> String {
        let mut text = String::new();
        for (number, known) in &mut self.drafts {
            if let Stage::Filing(url) = &known.stage {
                text.push_str(&format!(
                    "bug report draft {number} wasn't filed. To file it yourself, open this \
                     address in your browser: {url}\n"
                ));
                known.stage = Stage::Over;
            }
        }
        text
    }
}

/// Draft `number` as the Report dialog fills it in, with how to answer.
fn shown(number: usize, draft: &BugDraft) -> String {
    let mut text = format!(
        "bug report draft {number}, from the Project Agent: {}\n{}",
        draft.title,
        indented(&draft.description)
    );
    if !draft.runs.is_empty() {
        let runs: Vec<&str> = draft.runs.iter().map(|task| task.0.as_str()).collect();
        text.push_str(&format!("  With the runs of tasks {}.\n", runs.join(", ")));
    }
    if draft.include_conversation {
        text.push_str(
            "  It proposes including this conversation; the chat leaves it out (the window's \
             Report dialog can include it).\n",
        );
    }
    text.push_str(&format!(
        "  /report send {number} makes the report and shows exactly what would be filed, as {}, \
         before anything is sent; /report drop {number} drops it.\n",
        where_filed()
    ));
    text
}

/// What making the report says without GitHub: where it was saved, and
/// the issue's address to file it in the browser.
fn in_browser(number: usize, title: &str, bundle: &BundleResult) -> String {
    format!(
        "bug report draft {number}: the report is saved at {}. PolyWright can't file it itself, \
         since the task runner has no GitHub server set up. To file it as {}, open this address \
         in your browser and attach that file:\n  {}\n",
        bundle.path.display(),
        where_filed(),
        issue_url(title, &bundle.summary_markdown)
    )
}

/// `text`, each line but a blank one indented two spaces.
fn indented(text: &str) -> String {
    text.lines()
        .map(|line| match line.is_empty() {
            true => "\n".to_string(),
            false => format!("  {line}\n"),
        })
        .collect()
}

#[cfg(test)]
#[path = "report_tests.rs"]
mod tests;
