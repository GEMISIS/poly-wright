//! What goes wrong in a page, as its bridge reports it: a script error, a
//! promise nobody caught, a file that didn't load, or code the content
//! security policy blocked. The host keeps each view's distinct problems
//! since its page last loaded ([`PageProblems`]), for the UI to show on the
//! element as one [`Diagnostic`] ([`PageProblems::diagnostic`]), from where
//! "Ask the agent to fix" hands it to the agent.

use pipeui_core::diag::{Code, Diagnostic};

/// The most problems kept per view, per load; later ones are counted.
pub const MAX_KEPT: usize = 8;

/// The most bytes of a problem's text kept.
pub const MAX_TEXT: usize = 600;

/// What kind of problem a page reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProblemKind {
    /// Inline code the policy blocked: an `on*=` handler or a
    /// `javascript:` URL.
    CspInline,
    /// `eval`, `new Function` or a string timer the policy blocked.
    CspEval,
    /// A load the policy blocked.
    CspUrl,
    /// An uncaught error.
    Error,
    /// A promise rejection nobody handled.
    Rejection,
    /// An element's file that didn't load.
    Load,
}

impl ProblemKind {
    /// Its name in a message.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CspInline => "csp-inline",
            Self::CspEval => "csp-eval",
            Self::CspUrl => "csp-url",
            Self::Error => "error",
            Self::Rejection => "rejection",
            Self::Load => "load",
        }
    }

    /// The kind named `name`.
    pub fn parse(name: &str) -> Option<Self> {
        [
            Self::CspInline,
            Self::CspEval,
            Self::CspUrl,
            Self::Error,
            Self::Rejection,
            Self::Load,
        ]
        .into_iter()
        .find(|kind| kind.as_str() == name)
    }

    /// What a problem of this kind is, before its text.
    fn what(self) -> &'static str {
        match self {
            Self::CspInline => "the security policy blocked inline code",
            Self::CspEval => "the security policy blocked eval",
            Self::CspUrl => "the security policy blocked a load",
            Self::Error => "an uncaught error",
            Self::Rejection => "an unhandled promise rejection",
            Self::Load => "a file didn't load",
        }
    }

    /// How to fix a problem of this kind, when there is more to say.
    fn fix(self) -> Option<&'static str> {
        match self {
            Self::CspInline => Some(
                "Inline on*= handlers and javascript: URLs never run: attach listeners with \
                 addEventListener in a <script> (inline <script> blocks run).",
            ),
            Self::CspEval => {
                Some("eval, new Function and string timers never run: call functions directly.")
            }
            Self::CspUrl => Some(
                "Scripts load only from the panel folder and bundled libraries (import \
                 \"three\"); project files need capabilities.files, and the network needs \
                 capabilities.network and the user's yes.",
            ),
            Self::Load => Some("Pages load files relative to the panel folder."),
            Self::Error | Self::Rejection => None,
        }
    }
}

/// One problem a page reported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageProblem {
    /// What kind.
    pub kind: ProblemKind,
    /// What it said, at most [`MAX_TEXT`] bytes.
    pub text: String,
}

impl PageProblem {
    /// A problem of `kind` saying `text`, cut to [`MAX_TEXT`] bytes.
    pub fn new(kind: ProblemKind, text: &str) -> Self {
        let mut kept = String::new();
        for c in text.chars() {
            if kept.len() + c.len_utf8() > MAX_TEXT {
                break;
            }
            kept.push(c);
        }
        Self {
            kind,
            text: kept.trim().to_owned(),
        }
    }

    /// The problem as one sentence.
    fn sentence(&self) -> String {
        format!("{}: {}", self.kind.what(), self.text)
    }
}

/// A view's problems since its page last loaded: empty when it reloaded
/// and the ones before are gone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageProblems {
    /// The view.
    pub key: String,
    /// Its distinct problems, oldest first, at most [`MAX_KEPT`].
    pub problems: Vec<PageProblem>,
    /// How many more there were.
    pub more: usize,
}

impl PageProblems {
    /// Keep `problem` unless it is already kept; count it once
    /// [`MAX_KEPT`] are. Returns whether anything changed.
    pub fn add(&mut self, problem: PageProblem) -> bool {
        if self.problems.contains(&problem) {
            return false;
        }
        match self.problems.len() < MAX_KEPT {
            true => self.problems.push(problem),
            false => self.more += 1,
        }
        true
    }

    /// The problems as the element's issue, at `pointer` (the element's
    /// place in the document): the first in the message, all of them and
    /// how to fix each kind in the hint. `None` when there are none.
    pub fn diagnostic(&self, pointer: &str) -> Option<Diagnostic> {
        let first = self.problems.first()?;
        let others = self.problems.len() - 1 + self.more;
        let message = match others {
            0 => format!("The page reported {}", first.sentence()),
            others => format!("The page reported {} (and {others} more)", first.sentence()),
        };
        let mut hint: Vec<String> = self
            .problems
            .iter()
            .map(|problem| format!("- {}", problem.sentence()))
            .collect();
        if self.more > 0 {
            hint.push(format!("- and {} more", self.more));
        }
        let mut fixes: Vec<&str> = Vec::new();
        for fix in self
            .problems
            .iter()
            .filter_map(|problem| problem.kind.fix())
        {
            if !fixes.contains(&fix) {
                fixes.push(fix);
            }
        }
        hint.extend(fixes.into_iter().map(str::to_owned));
        Some(Diagnostic::new(Code::Runtime, pointer, message).with_hint(hint.join("\n")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_have_names() {
        for kind in [
            ProblemKind::CspInline,
            ProblemKind::CspEval,
            ProblemKind::CspUrl,
            ProblemKind::Error,
            ProblemKind::Rejection,
            ProblemKind::Load,
        ] {
            assert_eq!(ProblemKind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(ProblemKind::parse("other"), None);
    }

    #[test]
    fn a_problems_text_is_cut_on_a_character() {
        let long = format!("{}é", "x".repeat(MAX_TEXT - 1));
        let problem = PageProblem::new(ProblemKind::Error, &long);
        assert_eq!(problem.text, "x".repeat(MAX_TEXT - 1));
        assert_eq!(PageProblem::new(ProblemKind::Load, " a ").text, "a");
    }

    #[test]
    fn problems_are_kept_once_and_counted_past_the_cap() {
        let mut problems = PageProblems::default();
        assert_eq!(problems.diagnostic("/ui"), None);
        let error = PageProblem::new(ProblemKind::Error, "x is not defined (index.html:3)");
        assert!(problems.add(error.clone()));
        assert!(!problems.add(error));
        let one = problems.diagnostic("/ui/children/0").expect("an issue");
        assert_eq!(one.code, Code::Runtime);
        assert_eq!(one.pointer, "/ui/children/0");
        assert_eq!(
            one.message,
            "The page reported an uncaught error: x is not defined (index.html:3)"
        );
        assert_eq!(
            one.hint.as_deref(),
            Some("- an uncaught error: x is not defined (index.html:3)")
        );
        for n in 0..MAX_KEPT + 1 {
            let kind = match n % 2 {
                0 => ProblemKind::CspInline,
                _ => ProblemKind::CspUrl,
            };
            assert!(problems.add(PageProblem::new(kind, &format!("p{n}"))));
        }
        assert_eq!((problems.problems.len(), problems.more), (MAX_KEPT, 2));
        let many = problems.diagnostic("/ui").expect("an issue");
        assert!(many.message.ends_with("(and 9 more)"), "{}", many.message);
        let hint = many.hint.unwrap_or_default();
        assert!(hint.contains("- the security policy blocked inline code: p0\n"));
        assert!(hint.contains("- and 2 more\n"));
        assert_eq!(hint.matches("addEventListener").count(), 1, "{hint}");
        assert!(hint.ends_with("the user's yes."), "{hint}");
        for kind in [ProblemKind::CspEval, ProblemKind::Load] {
            let mut one = PageProblems::default();
            one.add(PageProblem::new(kind, "x"));
            assert!(
                one.diagnostic("")
                    .and_then(|d| d.hint)
                    .is_some_and(|h| h.lines().count() == 2)
            );
        }
        let mut rejected = PageProblems::default();
        rejected.add(PageProblem::new(ProblemKind::Rejection, "no"));
        let issue = rejected.diagnostic("").expect("an issue");
        assert_eq!(
            issue.message,
            "The page reported an unhandled promise rejection: no"
        );
    }
}
