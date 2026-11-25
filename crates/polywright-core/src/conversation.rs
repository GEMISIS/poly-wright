//! Conversations with the Project Agent.

use crate::clock::Timestamp;
use leviath_core::mime::{BlobRef, Part};
use panel_spec::path::ProjectPath;
use serde::{Deserialize, Serialize};

use crate::decision::{DecisionCategory, Door, Impact};
use crate::{DecisionId, ItemId, MessageId, QuestionId, TaskId, TaskStatus};

/// Who wrote a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// A person.
    User,
    /// The Project Agent.
    Agent,
    /// PolyWright itself: notices, task results, setup problems.
    System,
}

/// What the Project Creator is setting up.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CreatorMode {
    /// A new product, in an empty or new folder: the interview ends in a
    /// scaffolded project.
    #[default]
    NewProject,
    /// A codebase that already exists: the creator reads it first, and
    /// nothing in it changes apart from PolyWright's own configuration.
    ExistingProject,
}

/// Which agent a conversation is with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConversationKind {
    /// The Project Agent, the project's everyday conversation.
    #[default]
    ProjectAgent,
    /// The Project Creator's interview, in this mode.
    Creator(CreatorMode),
    /// The Panel Proposer's, about one panel proposal
    /// ([`crate::panel_proposal`]): a conversation of its own, beside the
    /// project's, shown in the proposal's window and kept with it.
    PanelProposal,
}

impl ConversationKind {
    /// Whether this is the Project Creator's interview, in either mode.
    pub fn is_creator(self) -> bool {
        match self {
            Self::ProjectAgent | Self::PanelProposal => false,
            Self::Creator(_) => true,
        }
    }

    /// Whether this is the Panel Proposer's conversation about a proposal.
    pub fn is_proposal(self) -> bool {
        self == Self::PanelProposal
    }
}

/// One message in a conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    /// The message's id.
    pub id: MessageId,
    /// Who wrote it.
    pub role: Role,
    /// Which person, for user messages. `None` means the local user; the field
    /// exists so several people can share a project later.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// The id of the panel a user message was written from, so the Project
    /// Agent knows what the person was looking at. `None` for everything
    /// else, and for transcripts saved before panels could be asked about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<String>,
    /// The part of a project file a user message is about, when the user
    /// asked from the editor, so the Project Agent knows what they were
    /// looking at. `None` for everything else. Boxed, as few messages have
    /// one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<Box<FileContext>>,
    /// What the user attached to it, such as pictures dropped into the
    /// composer, each kept as an `attachment` item. Empty for everything
    /// else.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<Attachment>,
    /// When it was written.
    pub at: Timestamp,
    /// What it says.
    pub content: MessageContent,
}

/// Something the user attached to a message: an `attachment` item
/// ([`crate::kind::ATTACHMENT`]), with what a transcript shows of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    /// The attachment item's id.
    pub item: ItemId,
    /// The name to show, such as the dropped file's.
    pub name: String,
    /// Where its bytes are, relative to the project root: the blob cache's
    /// file until it is kept as part of the project.
    pub path: ProjectPath,
    /// Leviath's reference to its bytes: their SHA-256, type, size, and what
    /// probes read of them.
    #[serde(flatten)]
    pub blob: BlobRef,
}

impl Attachment {
    /// It as a part a model is sent: its bytes by reference, under its name.
    pub fn part(&self) -> Part {
        Part::stored(self.blob.clone()).named(self.name.clone())
    }
}

/// The part of a project file a message is about: the file, and the lines
/// the user selected in the editor, if they selected any.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FileContext {
    /// The file, relative to the project root, with `/` separators.
    pub path: String,
    /// The first and last lines selected, counting from 1, or `None` when
    /// the message is about the whole file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<(usize, usize)>,
    /// The text selected, at most [`MAX_SELECTION`] bytes of it; empty for
    /// the whole file.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub selection: String,
    /// For a picture, sound or video, its media type, such as
    /// `image/png`: the Project Agent can't read it as text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<String>,
    /// The item part the file is, when one is: its maker makes it again,
    /// and the media editor changes it as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<FilePart>,
}

/// The item part a project file is: the item's key and the part's slot,
/// such as `sprite/hero` and `sheet`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FilePart {
    /// The item, as `kind/id`.
    pub item: String,
    /// The part's slot.
    pub slot: String,
}

/// The most of a selection a message carries, in bytes.
pub const MAX_SELECTION: usize = 16 * 1024;

impl FileContext {
    /// A message about the lines `first` to `last` of `path`, which hold
    /// `selection`, cut to [`MAX_SELECTION`] bytes at a character boundary.
    pub fn selected(path: &str, (first, last): (usize, usize), selection: &str) -> Self {
        let end = selection.floor_char_boundary(MAX_SELECTION);
        Self {
            path: path.to_owned(),
            lines: Some((first, last)),
            selection: selection.get(..end).unwrap_or_default().to_owned(),
            media: None,
            part: None,
        }
    }

    /// A message about the whole of `path`.
    pub fn whole(path: &str) -> Self {
        Self {
            path: path.to_owned(),
            lines: None,
            selection: String::new(),
            media: None,
            part: None,
        }
    }

    /// A message about the whole of the picture, sound or video `path`, of
    /// the media type `media`, which is the item part `part` when one.
    pub fn media(path: &str, media: &str, part: Option<FilePart>) -> Self {
        Self {
            media: Some(media.to_owned()),
            part,
            ..Self::whole(path)
        }
    }

    /// The file's name, the last part of its path.
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    /// What a message about it is labelled, such as `App.tsx · lines 12–18`,
    /// `App.tsx · line 3`, or `App.tsx`.
    pub fn label(&self) -> String {
        match self.lines {
            Some((first, last)) if first == last => format!("{} · line {first}", self.name()),
            Some((first, last)) => format!("{} · lines {first}–{last}", self.name()),
            None => self.name().to_owned(),
        }
    }
}

/// What a message carries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum MessageContent {
    /// Plain text, as Markdown.
    Text {
        /// The text.
        text: String,
    },
    /// A question the Project Agent needs answered before it can do its best work.
    Question(Question),
    /// The user's answer to a question.
    Answer {
        /// The question answered.
        question: QuestionId,
        /// The answer.
        answer: Answer,
    },
    /// An assumption the Project Agent made on a two-way door, shown so the
    /// user can change it.
    Assumption {
        /// The ledger entry.
        decision: DecisionId,
        /// The assumption, in one sentence.
        text: String,
    },
    /// A specialist task was started.
    TaskStarted {
        /// The task.
        task: TaskId,
        /// The specialist doing it, such as `coder`.
        specialist: String,
        /// The task's title.
        title: String,
    },
    /// A specialist task ended.
    TaskFinished {
        /// The task.
        task: TaskId,
        /// How it ended.
        status: TaskStatus,
        /// What it did, in the specialist's words: one line for an agent
        /// that answers in JSON.
        summary: String,
        /// That agent's whole answer, as pretty JSON, behind Details.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        details: Option<String>,
    },
    /// A notice from PolyWright, such as a setup problem, or a project that
    /// was set up.
    Notice {
        /// The notice.
        text: String,
        /// How it reads. Left out of a saved notice when it is a warning,
        /// as every notice was before notices had a tone.
        #[serde(default, skip_serializing_if = "NoticeTone::is_warning")]
        tone: NoticeTone,
    },
    /// A panel was made or changed in this conversation: by the Project
    /// Agent, or by the panel builder for whoever asked. The panel is
    /// saved already; the chat shows it as a card, drawn to be looked at,
    /// with a way to open it. Boxed, as few messages are one.
    PanelMade(Box<PanelMade>),
}

/// A panel made or changed in a conversation
/// ([`MessageContent::PanelMade`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelMade {
    /// The panel's id.
    pub panel: String,
    /// Its title, as it was made.
    pub title: String,
    /// Whether it changed a panel that was there, rather than making one.
    #[serde(default)]
    pub changed: bool,
    /// What it shows, a line for each area, in words: what a chat that
    /// draws nothing says of it.
    #[serde(default)]
    pub shows: Vec<String>,
    /// The version it was left at, when it could be read: the hash of the
    /// panel's state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// How a notice reads, which picks its icon.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeTone {
    /// Something the user should know about or act on, such as a setup
    /// problem or a step that did not finish.
    #[default]
    Warning,
    /// Something that worked, such as a project that is set up.
    Success,
}

impl NoticeTone {
    /// Whether it is [`NoticeTone::Warning`], the default.
    pub fn is_warning(&self) -> bool {
        *self == Self::Warning
    }
}

/// A question the Project Agent asks, with options and its recommendation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Question {
    /// The question's id.
    pub id: QuestionId,
    /// The question.
    pub prompt: String,
    /// The options offered, if any.
    #[serde(default)]
    pub options: Vec<QuestionOption>,
    /// The index of the option the Project Agent recommends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommended: Option<usize>,
    /// Whether the user may answer in their own words.
    pub allow_free_text: bool,
    /// Whether the answer is open-ended prose, so it gets a tall field and a
    /// Submit button instead of sending on Enter.
    #[serde(default)]
    pub long_answer: bool,
    /// How reversible the decision behind the question is.
    pub door: Door,
    /// What the decision is about.
    pub category: DecisionCategory,
    /// How much it matters.
    pub impact: Impact,
}

/// One option offered with a question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionOption {
    /// The option, in a few words.
    pub label: String,
    /// What choosing it means.
    #[serde(default)]
    pub description: String,
}

/// An answer to a question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    /// The option at this index.
    Option(usize),
    /// An answer in the user's own words.
    Text(String),
}

/// The most characters [`shown_summary`]'s line keeps.
pub const SUMMARY_CHARS: usize = 200;

/// A task's summary as the chat shows it: a line a person reads, and, when
/// the summary is an agent's JSON answer, that answer as pretty JSON for a
/// Details disclosure. Where the JSON is, and what may follow it (a stray
/// `}`, a closing fence, a note), is decided as an agent's page decides it
/// ([`crate::report::answer::find`]). Broken JSON, such as an answer cut
/// short, puts its text behind Details. Anything else is shown as it is.
pub fn shown_summary(summary: &str) -> (String, Option<String>) {
    use crate::report::answer::{Found, find};
    match find(summary) {
        Found::Json { value, .. } => {
            let details = serde_json::to_string_pretty(&value).unwrap_or_default();
            (one_line(&value), Some(details))
        }
        Found::Broken => (FINISHED.to_string(), Some(summary.trim().to_string())),
        Found::Text => (summary.to_string(), None),
    }
}

/// The line an answer reads as when nothing in it says what it did.
const FINISHED: &str = "Finished. See Details.";

/// The line a model design (`{verdict, kinds}`, the model designer's
/// answer) reads as: the kinds it designed, by name, and what its review
/// said. `None` for any other answer. Live runs B1 and B3 printed the model
/// designer's task as "Finished. See Details."
fn kinds_line(value: &serde_json::Value) -> Option<String> {
    let verdict = value["verdict"].as_str()?;
    let kinds = value["kinds"].as_array()?;
    let names: Vec<&str> = kinds
        .iter()
        .filter_map(|kind| kind["name"].as_str().or(kind["id"].as_str()))
        .collect();
    let named = match names.as_slice() {
        [] => "no kind".to_string(),
        [one] => format!("the {one} kind"),
        [rest @ .., last] => format!("the {} and {last} kinds", rest.join(", ")),
    };
    let review = match verdict {
        "approve" => "its review approved",
        _ => "its review asked for changes",
    };
    Some(format!("Designed {named}; {review}."))
}

/// The line a project agent's checked report reads as: its verdict in
/// words; and a coder's, its outcome, unless that is blank. `None` for any
/// other answer.
fn verdict_line(value: &serde_json::Value) -> Option<String> {
    match crate::report::answer::report(value)? {
        crate::report::TaskReport::Checked(report) => Some(format!("{}.", report.verdict.said())),
        crate::report::TaskReport::Code(report) => {
            Some(report.outcome).filter(|outcome| !outcome.trim().is_empty())
        }
    }
}

/// The line a JSON answer reads as: a design names its agent, a model
/// design its kinds ([`kinds_line`]), and a report its verdict or outcome
/// ([`verdict_line`]); otherwise its first summary, description, title or
/// link.
fn one_line(value: &serde_json::Value) -> String {
    let text = |key: &str| {
        value[key]
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty())
    };
    let line = match (text("name"), value.get("graph"), kinds_line(value)) {
        (Some(name), Some(_), _) => format!("Designed the {name} agent."),
        (_, _, Some(kinds)) => kinds,
        _ => match verdict_line(value) {
            Some(line) => line,
            None => ["summary", "description", "title", "issue_url", "url"]
                .into_iter()
                .find_map(text)
                .map_or_else(|| FINISHED.to_string(), str::to_string),
        },
    };
    let first = line.lines().next().unwrap_or_default();
    match first.chars().count() > SUMMARY_CHARS {
        true => {
            let kept: String = first.chars().take(SUMMARY_CHARS).collect();
            format!("{}...", kept.trim_end())
        }
        false => first.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question() -> Question {
        Question {
            id: QuestionId("q_1".to_string()),
            prompt: "Where should todos be stored?".to_string(),
            options: vec![
                QuestionOption {
                    label: "In the browser".to_string(),
                    description: "localStorage; nothing to run".to_string(),
                },
                QuestionOption {
                    label: "On a server".to_string(),
                    description: String::new(),
                },
            ],
            recommended: Some(0),
            allow_free_text: true,
            long_answer: false,
            door: Door::OneWay,
            category: DecisionCategory::Data,
            impact: Impact::High,
        }
    }

    fn every_content() -> Vec<MessageContent> {
        vec![
            MessageContent::Text {
                text: "Hello".to_string(),
            },
            MessageContent::Question(question()),
            MessageContent::Answer {
                question: QuestionId("q_1".to_string()),
                answer: Answer::Option(0),
            },
            MessageContent::Answer {
                question: QuestionId("q_1".to_string()),
                answer: Answer::Text("Somewhere else".to_string()),
            },
            MessageContent::Assumption {
                decision: DecisionId("dec_1".to_string()),
                text: "Assumed plain CSS".to_string(),
            },
            MessageContent::TaskStarted {
                task: TaskId("task_1".to_string()),
                specialist: "coder".to_string(),
                title: "Add a button".to_string(),
            },
            MessageContent::TaskFinished {
                task: TaskId("task_1".to_string()),
                status: TaskStatus::Succeeded,
                summary: "Added".to_string(),
                details: Some("{}".to_string()),
            },
            MessageContent::Notice {
                text: "No API key".to_string(),
                tone: NoticeTone::Warning,
            },
            MessageContent::Notice {
                text: "Todo is set up.".to_string(),
                tone: NoticeTone::Success,
            },
            MessageContent::PanelMade(Box::new(PanelMade {
                panel: "storyboard".to_string(),
                title: "Storyboard".to_string(),
                changed: true,
                shows: vec!["In columns:".to_string()],
                version: Some("abc".to_string()),
            })),
        ]
    }

    #[test]
    fn every_kind_of_message_round_trips() {
        let at = Timestamp::from_unix(1_700_000_000, 5).unwrap();
        for (index, content) in every_content().into_iter().enumerate() {
            let message = Message {
                id: MessageId(format!("msg_{index}")),
                role: [Role::User, Role::Agent, Role::System][index % 3],
                author: (index == 0).then(|| "ada".to_string()),
                panel: (index % 2 == 1).then(|| "open-todos".to_string()),
                attachments: Vec::new(),
                file: None,
                at,
                content,
            };
            let json = serde_json::to_string(&message).unwrap();
            let back: Message = serde_json::from_str(&json).unwrap();
            assert_eq!(back, message);
        }
    }

    #[test]
    fn an_attachment_is_kept_by_reference_and_sent_as_a_named_part() {
        let blob = leviath_core::mime::Blob::new("image/png".parse().unwrap(), b"png".to_vec())
            .describe(&leviath_core::mime::MimeRegistry::builtin());
        let attachment = Attachment {
            item: ItemId("cat".to_string()),
            name: "cat.png".to_string(),
            path: ProjectPath::new(&format!(".polywright/local/blobs/{}", blob.sha256)).unwrap(),
            blob: blob.clone(),
        };
        let message = Message {
            id: MessageId("msg".to_string()),
            role: Role::User,
            author: None,
            panel: None,
            attachments: vec![attachment.clone()],
            file: None,
            at: Timestamp::from_unix(1_700_000_000, 0).unwrap(),
            content: MessageContent::Text {
                text: "this".into(),
            },
        };
        let json = serde_json::to_value(&message).unwrap();
        assert_eq!(json["attachments"][0]["sha256"], blob.sha256);
        assert_eq!(serde_json::from_value::<Message>(json).unwrap(), message);
        let part = attachment.part();
        assert_eq!(part.name.as_deref(), Some("cat.png"));
        assert_eq!(part.blob(), Some(&blob));
    }

    #[test]
    fn contents_are_tagged_by_type() {
        let types: Vec<String> = every_content()
            .iter()
            .map(|content| serde_json::to_value(content).unwrap()["type"].to_string())
            .collect();
        assert_eq!(
            types,
            [
                r#""text""#,
                r#""question""#,
                r#""answer""#,
                r#""answer""#,
                r#""assumption""#,
                r#""task_started""#,
                r#""task_finished""#,
                r#""notice""#,
                r#""notice""#,
                r#""panel_made""#,
            ]
        );
    }

    #[test]
    fn a_panel_s_card_reads_with_only_its_panel_and_title() {
        let bare: MessageContent =
            serde_json::from_str(r#"{"type":"panel_made","panel":"shots","title":"Shots"}"#)
                .unwrap();
        assert_eq!(
            bare,
            MessageContent::PanelMade(Box::new(PanelMade {
                panel: "shots".to_string(),
                title: "Shots".to_string(),
                changed: false,
                shows: Vec::new(),
                version: None,
            }))
        );
        let written = serde_json::to_value(&bare).unwrap();
        assert_eq!(written.get("version"), None);
    }

    #[test]
    fn a_notice_is_a_warning_unless_it_says_otherwise() {
        // Saved before notices had a tone.
        let old: MessageContent =
            serde_json::from_str(r#"{"type":"notice","text":"No API key"}"#).unwrap();
        assert_eq!(
            old,
            MessageContent::Notice {
                text: "No API key".to_string(),
                tone: NoticeTone::Warning,
            }
        );
        assert_eq!(
            serde_json::to_string(&old).unwrap(),
            r#"{"type":"notice","text":"No API key"}"#
        );
        let set_up = MessageContent::Notice {
            text: "Todo is set up.".to_string(),
            tone: NoticeTone::Success,
        };
        assert_eq!(
            serde_json::to_string(&set_up).unwrap(),
            r#"{"type":"notice","text":"Todo is set up.","tone":"success"}"#
        );
        assert!(NoticeTone::default().is_warning());
        assert!(!NoticeTone::Success.is_warning());
    }

    #[test]
    fn answers_and_roles_serialize_in_snake_case() {
        assert_eq!(
            serde_json::to_string(&Answer::Option(2)).unwrap(),
            r#"{"option":2}"#
        );
        assert_eq!(
            serde_json::to_string(&Answer::Text("x".to_string())).unwrap(),
            r#"{"text":"x"}"#
        );
        assert_eq!(serde_json::to_string(&Role::System).unwrap(), r#""system""#);
    }

    #[test]
    fn a_minimal_question_takes_its_defaults() {
        let json = serde_json::json!({
            "id": "q_2",
            "prompt": "Ready?",
            "allow_free_text": false,
            "door": "two_way",
            "category": "product",
            "impact": "low",
        });
        let question: Question = serde_json::from_value(json).unwrap();
        assert_eq!(question.options, vec![]);
        assert_eq!(question.recommended, None);
        let option: QuestionOption = serde_json::from_str(r#"{"label":"Yes"}"#).unwrap();
        assert_eq!(option.description, "");
    }

    #[test]
    fn conversation_kinds_serialize_in_snake_case() {
        let kinds = [
            (ConversationKind::ProjectAgent, r#""project_agent""#),
            (
                ConversationKind::Creator(CreatorMode::NewProject),
                r#"{"creator":"new_project"}"#,
            ),
            (
                ConversationKind::Creator(CreatorMode::ExistingProject),
                r#"{"creator":"existing_project"}"#,
            ),
            (ConversationKind::PanelProposal, r#""panel_proposal""#),
        ];
        for (kind, json) in kinds {
            assert_eq!(serde_json::to_string(&kind).unwrap(), json);
            assert_eq!(
                serde_json::from_str::<ConversationKind>(json).unwrap(),
                kind
            );
        }
        assert_eq!(ConversationKind::default(), ConversationKind::ProjectAgent);
        assert_eq!(CreatorMode::default(), CreatorMode::NewProject);
    }

    #[test]
    fn only_the_creator_s_conversations_are_the_creator_s() {
        assert!(!ConversationKind::ProjectAgent.is_creator());
        assert!(ConversationKind::Creator(CreatorMode::NewProject).is_creator());
        assert!(ConversationKind::Creator(CreatorMode::ExistingProject).is_creator());
        // The Panel Proposer's is neither's, and only its own is a proposal's.
        assert!(!ConversationKind::PanelProposal.is_creator());
        assert!(ConversationKind::PanelProposal.is_proposal());
        assert!(!ConversationKind::ProjectAgent.is_proposal());
    }

    #[test]
    fn a_local_message_has_no_author() {
        let message = Message {
            id: MessageId("msg_1".to_string()),
            role: Role::User,
            author: None,
            panel: None,
            attachments: Vec::new(),
            file: None,
            at: Timestamp::from_unix(0, 0).unwrap(),
            content: MessageContent::Text {
                text: "hi".to_string(),
            },
        };
        let json = serde_json::to_value(&message).unwrap();
        assert_eq!(json.get("author"), None);
    }

    #[test]
    fn a_panel_scoped_message_keeps_its_panel() {
        let message = Message {
            id: MessageId("msg_1".to_string()),
            role: Role::User,
            author: None,
            panel: Some("roadmap".to_string()),
            attachments: Vec::new(),
            file: None,
            at: Timestamp::from_unix(0, 0).unwrap(),
            content: MessageContent::Text {
                text: "hi".to_string(),
            },
        };
        let json = serde_json::to_value(&message).unwrap();
        assert_eq!(json["panel"], "roadmap");
        let back: Message = serde_json::from_value(json).unwrap();
        assert_eq!(back, message);
    }

    #[test]
    fn a_message_saved_before_panels_still_loads() {
        let old = r#"{"id":"msg_1","role":"user","at":"1970-01-01T00:00:00Z",
            "content":{"type":"text","text":"hi"}}"#;
        let message: Message = serde_json::from_str(old).unwrap();
        assert_eq!(message.panel, None);
        let json = serde_json::to_value(&message).unwrap();
        assert_eq!(json.get("panel"), None);
    }

    #[test]
    fn a_message_about_a_file_keeps_the_file_and_lines() {
        let message = Message {
            id: MessageId("msg_1".to_string()),
            role: Role::User,
            author: None,
            panel: None,
            attachments: Vec::new(),
            file: Some(Box::new(FileContext::selected(
                "src/App.tsx",
                (12, 18),
                "const a = 1;",
            ))),
            at: Timestamp::from_unix(0, 0).unwrap(),
            content: MessageContent::Text {
                text: "why?".to_string(),
            },
        };
        let json = serde_json::to_value(&message).unwrap();
        assert_eq!(json["file"]["path"], "src/App.tsx");
        assert_eq!(json["file"]["lines"], serde_json::json!([12, 18]));
        let back: Message = serde_json::from_value(json).unwrap();
        assert_eq!(back, message);
        let whole = serde_json::to_value(FileContext::whole("README.md")).unwrap();
        assert_eq!(whole, serde_json::json!({"path": "README.md"}));
    }

    #[test]
    fn a_message_about_a_media_file_keeps_its_type_and_part() {
        let part = FilePart {
            item: "sprite/hero".to_owned(),
            slot: "sheet".to_owned(),
        };
        let owned = FileContext::media("art/hero.png", "image/png", Some(part));
        let json = serde_json::to_value(&owned).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "path": "art/hero.png",
                "media": "image/png",
                "part": {"item": "sprite/hero", "slot": "sheet"},
            })
        );
        let back: FileContext = serde_json::from_value(json).unwrap();
        assert_eq!(back, owned);
        assert_eq!(owned.label(), "hero.png");
        let loose = FileContext::media("sfx/jump.wav", "audio/wav", None);
        assert_eq!(loose.part, None);
        assert_eq!(loose.lines, None);
    }

    #[test]
    fn a_file_context_is_labelled_by_its_name_and_lines() {
        assert_eq!(
            FileContext::selected("src/App.tsx", (12, 18), "x").label(),
            "App.tsx · lines 12–18"
        );
        assert_eq!(
            FileContext::selected("src/App.tsx", (3, 3), "x").label(),
            "App.tsx · line 3"
        );
        assert_eq!(FileContext::whole("README.md").label(), "README.md");
        assert_eq!(FileContext::whole("a/b/c.rs").name(), "c.rs");
    }

    #[test]
    fn a_long_selection_is_cut_at_a_character_boundary() {
        let long = "é".repeat(MAX_SELECTION);
        let context = FileContext::selected("a.txt", (1, 1), &long);
        assert!(context.selection.len() <= MAX_SELECTION);
        assert!(context.selection.len() >= MAX_SELECTION - 1);
        assert!(context.selection.chars().all(|c| c == 'é'));
    }

    #[test]
    fn a_json_answer_shows_as_a_line_with_its_json_behind_details() {
        let (line, details) = shown_summary(r#"{"name": "Sprite artist", "graph": {}}"#);
        assert_eq!(line, "Designed the Sprite artist agent.");
        assert_eq!(
            details.as_deref(),
            Some("{\n  \"graph\": {},\n  \"name\": \"Sprite artist\"\n}")
        );
        let scout = r#" {"summary": "Google's Veo makes video.\nMore", "how": null} "#;
        assert_eq!(shown_summary(scout).0, "Google's Veo makes video.");
        let filed = r#"{"issue_url": "https://x/1", "description": " "}"#;
        assert_eq!(shown_summary(filed).0, "https://x/1");
        assert_eq!(shown_summary("[1, 2]").0, "Finished. See Details.");
        let long = format!(r#"{{"summary": "{} end"}}"#, "word ".repeat(60));
        let line = shown_summary(&long).0;
        assert!(line.ends_with("word..."), "{line}");
        let named = r#"{"name": "Only a name"}"#;
        assert_eq!(shown_summary(named).0, "Finished. See Details.");
        // Live run 6: the agent creator's design came with a stray `}`
        // after it, and the chat printed its 11 KB of JSON as the line.
        let stray = r#"{"name": "Sprite Artist", "graph": {"stages": []}}}"#;
        let (line, details) = shown_summary(stray);
        assert_eq!(line, "Designed the Sprite Artist agent.");
        assert!(details.unwrap().contains("\"stages\": []"));
        let fenced = "{\"summary\": \"Done.\"}\n```\nThat is all.";
        assert_eq!(shown_summary(fenced).0, "Done.");
        // Live runs B1 and B3: the model designer's answer says the kinds
        // it designed.
        let one = r#"{"verdict": "approve", "findings": [], "kinds": [{"id": "enemy", "name": "Enemy"}]}"#;
        assert_eq!(
            shown_summary(one).0,
            "Designed the Enemy kind; its review approved."
        );
        let many = r#"{"verdict": "approve", "kinds": [{"name": "Level"}, {"id": "tile_set"}, {"name": "Song"}]}"#;
        assert_eq!(
            shown_summary(many).0,
            "Designed the Level, tile_set and Song kinds; its review approved."
        );
        let revised = r#"{"verdict": "revise", "kinds": [{}]}"#;
        assert_eq!(
            shown_summary(revised).0,
            "Designed no kind; its review asked for changes."
        );
        let unlisted = r#"{"verdict": "approve", "summary": "No kinds."}"#;
        assert_eq!(shown_summary(unlisted).0, "No kinds.");
        // Issue #265: a project agent's checked report says its verdict,
        // and the coder's its outcome.
        let checked =
            r##"{"verdict": "fail", "findings": [], "report": "# Report", "beyond_focus": []}"##;
        assert_eq!(shown_summary(checked).0, "Its own check failed.");
        let code = crate::report::CodeReport::example();
        assert_eq!(
            shown_summary(&code).0,
            "<one sentence: what the change does now>"
        );
        // A coder's report with a blank outcome says nothing empty.
        let mut blank: serde_json::Value = serde_json::from_str(&code).unwrap();
        blank["outcome"] = " ".into();
        assert_eq!(shown_summary(&blank.to_string()).0, FINISHED);
        // A report cut short puts its text behind Details.
        let cut = "{\n  \"verdict\": \"fa";
        assert_eq!(
            shown_summary(cut),
            (FINISHED.to_string(), Some(cut.to_string()))
        );
    }

    #[test]
    fn prose_and_broken_json_show_as_they_are() {
        let added = shown_summary("Added a button.");
        assert_eq!(added, ("Added a button.".to_string(), None));
        assert_eq!(shown_summary("{not json"), ("{not json".to_string(), None));
        let old: MessageContent = serde_json::from_str(
            r#"{"type": "task_finished", "task": "t", "status": {"state": "succeeded"}, "summary": "s"}"#,
        )
        .unwrap();
        assert_eq!(
            old,
            MessageContent::TaskFinished {
                task: TaskId("t".to_string()),
                status: TaskStatus::Succeeded,
                summary: "s".to_string(),
                details: None,
            }
        );
    }
}
