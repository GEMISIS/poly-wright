//! What a task that failed for want of its model is told to check.

use polywright_core::task::TaskStatus;

use crate::tasks::failed;

/// What a task that failed for want of its model is told to check. Every
/// specialist runs on Muse models (Spark or Wonder) alone, with no other
/// model to fall back on, so a stage that cannot reach one errors, and this
/// says where to look.
pub(crate) const CHECK_MUSE: &str = "Specialists run on Muse models (Spark or Wonder) through \
    your Leviath providers, with no fallback to another model: check the key for the \
    provider your Leviath order uses for Muse and your connection, then try again.";

/// Words in a task's error that say its model or provider could not be
/// reached, in lowercase.
const MODEL_TROUBLE: [&str; 9] = [
    "muse-spark",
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

/// `status`, with [`CHECK_MUSE`] after a failure whose message says its
/// model or provider could not be reached.
pub(crate) fn with_model_hint(status: TaskStatus) -> TaskStatus {
    match status {
        TaskStatus::Failed { message } => {
            let lower = message.to_lowercase();
            let says = |words: &[&str]| words.iter().any(|word| lower.contains(word));
            let trouble = says(&MODEL_TROUBLE) && !says(&REFUSED);
            match trouble && !message.contains(CHECK_MUSE) {
                true => failed(format!("{} {CHECK_MUSE}", message.trim_end())),
                false => failed(message),
            }
        }
        other => other,
    }
}
