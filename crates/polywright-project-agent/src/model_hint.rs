//! What a task that failed for want of its model is told to check.

use polywright_core::task::TaskStatus;

use crate::tasks::failed;

/// What a task that failed for want of its model is told to check. Every
/// specialist's stage runs on a ranked model list, a role's or the one it
/// names, routed in the user's Leviath order: a stage none of whose models
/// a connected provider serves errors, and this says where to look.
pub(crate) const CHECK_MODELS: &str = "Specialists run on the role lists (defined, open, \
    review, design, vision, fast) or the models a stage names, through your Leviath providers \
    in your Leviath order; a stage named a model no connected provider serves: check the keys \
    for your providers and your connection, or connect a provider that serves it, then try \
    again.";

/// Words in a task's error that say its model or provider could not be
/// reached, in lowercase.
const MODEL_TROUBLE: [&str; 8] = [
    "provider",
    "api key",
    "unauthorized",
    "401",
    "403",
    "authentication",
    "connection",
    "timed out",
];

/// Words in a task's error that say the provider was reached and refused
/// the request itself, such as a setting it doesn't take: its key and the
/// connection work, so there is nothing about them to check.
const REFUSED: [&str; 2] = ["bad-request", "rejected the request"];

/// `status`, with [`CHECK_MODELS`] after a failure whose message says its
/// model or provider could not be reached.
pub(crate) fn with_model_hint(status: TaskStatus) -> TaskStatus {
    match status {
        TaskStatus::Failed { message } => {
            let lower = message.to_lowercase();
            let says = |words: &[&str]| words.iter().any(|word| lower.contains(word));
            let trouble = says(&MODEL_TROUBLE) && !says(&REFUSED);
            match trouble && !message.contains(CHECK_MODELS) {
                true => failed(format!("{} {CHECK_MODELS}", message.trim_end())),
                false => failed(message),
            }
        }
        other => other,
    }
}
