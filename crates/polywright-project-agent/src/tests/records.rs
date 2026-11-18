//! Records the context tests build conversations and project state from.

use std::path::PathBuf;

use polywright_core::clock::Timestamp;
use polywright_core::conversation::{Attachment, FileContext, Message, MessageContent, Role};
use polywright_core::decision::{
    DecidedBy, DecisionCategory, DecisionRecord, DecisionStatus, Door, Impact,
};
use polywright_core::store::TranscriptRecord;
use polywright_core::task::{
    ChangedFile, FileChange, TaskDisposition, TaskRecord, TaskResult, TaskStatus,
};
use polywright_core::{DecisionId, MessageId, TaskId};

/// Task `n` by the coder, at `status`, having changed `files`.
pub(crate) fn task(n: usize, status: TaskStatus, files: &[&str]) -> TaskRecord {
    TaskRecord {
        id: TaskId(format!("task_{n}")),
        conversation: None,
        specialist: "coder".to_string(),
        title: format!("Task {n}"),
        instructions: String::new(),
        constraints: Vec::new(),
        workdir: PathBuf::from("w"),
        branch: None,
        base: None,
        created_at: Timestamp::now(),
        status,
        run_id: None,
        result: (!files.is_empty()).then(|| TaskResult {
            changed_files: files
                .iter()
                .map(|path| ChangedFile {
                    path: path.to_string(),
                    change: FileChange::Modified,
                })
                .collect(),
            ..TaskResult::default()
        }),
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
        runs_as: None,
        inputs: Default::default(),
        refused: Default::default(),
        never_launched: false,
    }
}

/// Decision `n`, at `status`.
pub(crate) fn decision(n: usize, status: DecisionStatus) -> DecisionRecord {
    DecisionRecord {
        id: DecisionId(format!("dec_{n}")),
        at: Timestamp::now(),
        conversation: None,
        task: None,
        summary: format!("Decision {n}"),
        choice: format!("choice {n}"),
        rationale: String::new(),
        door: Door::TwoWay,
        category: DecisionCategory::Code,
        impact: Impact::Low,
        decided_by: DecidedBy::Agent,
        status,
        revert: None,
    }
}

/// A message from `role` saying `content`.
pub(crate) fn message(role: Role, content: MessageContent) -> TranscriptRecord {
    TranscriptRecord::Message {
        message: Message {
            id: MessageId::generate(),
            role,
            author: None,
            panel: None,
            attachments: Vec::new(),
            file: None,
            at: Timestamp::now(),
            content,
        },
    }
}

/// `role` saying `text`.
pub(crate) fn text(role: Role, text: &str) -> TranscriptRecord {
    message(
        role,
        MessageContent::Text {
            text: text.to_string(),
        },
    )
}

/// The user's message `text`, with `change` made to it.
pub(crate) fn asked(text: &str, change: impl FnOnce(&mut Message)) -> TranscriptRecord {
    let mut record = message(Role::User, MessageContent::Text { text: text.into() });
    if let TranscriptRecord::Message { message } = &mut record {
        change(message);
    }
    record
}

/// The user's message `text`, with `attachments`.
pub(crate) fn with_attachments(text: &str, attachments: Vec<Attachment>) -> TranscriptRecord {
    asked(text, |message| message.attachments = attachments)
}

/// The user's message `text`, asked from the editor about `file`.
pub(crate) fn about_file(text: &str, file: FileContext) -> TranscriptRecord {
    asked(text, |message| message.file = Some(Box::new(file)))
}

/// Picture `n`, attached as the attachment item `pic<n>`.
pub(crate) fn attachment(n: usize) -> Attachment {
    let blob = leviath_core::mime::Blob::new("image/png".parse().unwrap(), vec![n as u8])
        .named(format!("pic{n}.png"))
        .describe(&leviath_core::mime::MimeRegistry::builtin());
    Attachment {
        item: polywright_core::ItemId(format!("pic{n}")),
        name: format!("pic{n}.png"),
        path: panel_spec::path::ProjectPath::new(&format!(
            ".polywright/local/blobs/{}",
            blob.sha256
        ))
        .unwrap(),
        blob,
    }
}
