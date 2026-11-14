//! Guide me's question before a dispatch ([`dispatch_question`]).

use polywright_backend::tools::DispatchArgs;
use polywright_core::QuestionId;
use polywright_core::conversation::{Question, QuestionOption};
use polywright_core::decision::{DecisionCategory, Door, Impact};

/// Guide me's question before a dispatch. It takes only its options: an
/// answer in other words is a message to the Project Agent, not a "no".
pub(crate) fn dispatch_question(args: &DispatchArgs) -> Question {
    Question {
        id: QuestionId::generate(),
        prompt: format!(
            "Run the {} specialist on \"{}\"?\n\n{}",
            args.specialist, args.title, args.task
        ),
        options: vec![
            QuestionOption {
                label: "Run it".to_string(),
                description: "Start it now in its own copy of the project; its changes land \
                              when it finishes, and you can undo them in History."
                    .to_string(),
            },
            QuestionOption {
                label: "Not now".to_string(),
                description: "Don't run it; tell the Project Agent what to do instead.".to_string(),
            },
        ],
        recommended: Some(0),
        allow_free_text: false,
        long_answer: false,
        door: Door::TwoWay,
        category: DecisionCategory::Code,
        impact: Impact::High,
    }
}
