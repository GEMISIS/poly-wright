//! Conversations with the Project Agent.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::decision::{DecisionCategory, Door, Impact};
use crate::{DecisionId, MessageId, QuestionId, TaskId, TaskStatus};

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
}

impl ConversationKind {
    /// Whether this is the Project Creator's interview, in either mode.
    pub fn is_creator(self) -> bool {
        match self {
            Self::ProjectAgent => false,
            Self::Creator(_) => true,
        }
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
    /// When it was written.
    pub at: DateTime<Utc>,
    /// What it says.
    pub content: MessageContent,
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
        /// What it did, in the specialist's words.
        summary: String,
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
            },
            MessageContent::Notice {
                text: "No API key".to_string(),
                tone: NoticeTone::Warning,
            },
            MessageContent::Notice {
                text: "Todo is set up.".to_string(),
                tone: NoticeTone::Success,
            },
        ]
    }

    #[test]
    fn every_kind_of_message_round_trips() {
        let at = DateTime::from_timestamp(1_700_000_000, 5).unwrap();
        for (index, content) in every_content().into_iter().enumerate() {
            let message = Message {
                id: MessageId(format!("msg_{index}")),
                role: [Role::User, Role::Agent, Role::System][index % 3],
                author: (index == 0).then(|| "ada".to_string()),
                panel: (index % 2 == 1).then(|| "open-todos".to_string()),
                at,
                content,
            };
            let json = serde_json::to_string(&message).unwrap();
            let back: Message = serde_json::from_str(&json).unwrap();
            assert_eq!(back, message);
        }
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
            ]
        );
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
    }

    #[test]
    fn a_local_message_has_no_author() {
        let message = Message {
            id: MessageId("msg_1".to_string()),
            role: Role::User,
            author: None,
            panel: None,
            at: DateTime::from_timestamp(0, 0).unwrap(),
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
            at: DateTime::from_timestamp(0, 0).unwrap(),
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
}
