//! Why the backend cannot run specialists.

use polywright_core::setup::BackendStatus;

/// Why the backend cannot run specialists, or `None` when it is ready.
pub(crate) fn backend_problem(status: &BackendStatus) -> Option<String> {
    match status {
        BackendStatus::Ready { .. } => None,
        BackendStatus::NotInstalled { hint } => Some(format!(
            "Leviath, which runs specialists, is not installed: {hint}. Ask the user to install \
             it, then try again."
        )),
        BackendStatus::NeedsAttention { problem, remedy } => Some(format!(
            "Leviath needs attention before it can run specialists: {problem}. {remedy}"
        )),
        BackendStatus::Unknown => Some(
            "Leviath has not been checked yet. Ask the user to open Settings so PolyWright can \
             check it, then try again."
                .to_string(),
        ),
    }
}
