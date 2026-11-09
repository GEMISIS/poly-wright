//! What the UI says about providers, in one place, so Settings, first-run
//! setup and the setup checklist say the same thing. Every word here comes
//! from the shown providers a report lists; a hidden provider is never
//! named, even when it is the one that is connected.

use polywright_core::providers;
use polywright_core::setup::{KeyOrigin, ProviderCredential, ProviderReport};

/// Where a connected key was found, as the end of "Connected …".
pub(crate) fn origin_text(origin: &KeyOrigin) -> String {
    match origin {
        KeyOrigin::LeviathFile | KeyOrigin::LeviathKeychain => {
            "from Leviath’s settings".to_string()
        }
        KeyOrigin::PolyWrightKeychain => "in this computer’s password storage".to_string(),
        KeyOrigin::Environment(name) => format!("from {name}"),
    }
}

/// Whether `state` is a connection the Project Agent can use.
pub(crate) fn is_connected(state: &ProviderCredential) -> bool {
    matches!(
        state,
        ProviderCredential::Key { .. } | ProviderCredential::Grant { .. }
    )
}

/// What the provider's account is called, such as `ChatGPT`: the catalog's
/// word for a shown provider, its name otherwise.
pub(crate) fn account_name(row: &ProviderReport) -> &str {
    providers::entry(&row.id).map_or(row.name.as_str(), |entry| entry.account_name)
}

/// "Signed in to ChatGPT", with the account and plan when Leviath knows
/// them: "Signed in to ChatGPT as me@example.com (Plus)".
pub(crate) fn signed_in_text(
    row: &ProviderReport,
    account: Option<&str>,
    plan: Option<&str>,
) -> String {
    let mut text = format!("Signed in to {}", account_name(row));
    if let Some(account) = account {
        text.push_str(&format!(" as {account}"));
    }
    if let Some(plan) = plan {
        text.push_str(&format!(" ({plan})"));
    }
    text
}

/// One provider's status in a short sentence: `Not connected`,
/// `Connected from OPENROUTER_API_KEY`, `Signed in to ChatGPT as …`, or
/// what the password storage said when it refused.
pub(crate) fn status_text(row: &ProviderReport) -> String {
    match &row.state {
        ProviderCredential::Missing { .. } => "Not connected".to_string(),
        ProviderCredential::Key { origin } => format!("Connected {}", origin_text(origin)),
        ProviderCredential::Grant { account, plan } => {
            signed_in_text(row, account.as_deref(), plan.as_deref())
        }
        ProviderCredential::StoreUnavailable { detail } => detail.clone(),
    }
}

/// `text` as a sentence: with a full stop, unless it already ends with
/// one (or another mark that ends a sentence).
pub(crate) fn sentence(text: &str) -> String {
    match text.trim_end().ends_with(['.', '!', '?', '…']) {
        true => text.trim_end().to_string(),
        false => format!("{}.", text.trim_end()),
    }
}

/// One provider's status as a line of Details: "OpenRouter: Connected
/// from Leviath’s settings.", never with a doubled full stop.
pub(crate) fn status_line(row: &ProviderReport) -> String {
    sentence(&format!("{}: {}", row.name, status_text(row)))
}

/// What Details say about the connection: each shown provider's line,
/// or, when the only connection is one the UI does not name, "Connected."
/// and how to add a shown provider.
pub(crate) fn connection_lines(connected: bool, rows: &[ProviderReport]) -> Vec<String> {
    if !connected || rows.iter().any(|row| is_connected(&row.state)) {
        return rows.iter().map(status_line).collect();
    }
    let names: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();
    vec![
        "Connected.".to_string(),
        format!("You can add {} in Settings.", names.join(" or ")),
    ]
}

/// The names of the connected providers in `rows`, best first.
pub(crate) fn connected_names(rows: &[ProviderReport]) -> Vec<&str> {
    rows.iter()
        .filter(|row| is_connected(&row.state))
        .map(|row| row.name.as_str())
        .collect()
}

/// What first-run setup calls a connection it found: "We found your
/// OpenRouter key", "You’re signed in to ChatGPT", or, when only a
/// provider the UI does not name is connected, "You’re connected".
pub(crate) fn found_title(rows: &[ProviderReport]) -> String {
    let first = rows.iter().find(|row| is_connected(&row.state));
    match first.map(|row| (row, &row.state)) {
        Some((row, ProviderCredential::Key { .. })) => format!("We found your {} key", row.name),
        Some((row, ProviderCredential::Grant { .. })) => {
            format!("You’re signed in to {}", account_name(row))
        }
        _ => "You’re connected".to_string(),
    }
}

/// A provider in Leviath's preference, by its name when PolyWright offers
/// it, by its service's name for one outside the catalog (`Anthropic`),
/// and not at all for one the UI never names.
fn preferred_name(id: &str) -> Option<String> {
    super::agents::words::service_name(id)
}

/// Leviath's provider preference in words, for a specialists' Details:
/// the providers it names, best first, or a sentence naming none when every
/// one it prefers is one PolyWright does not show. `name` is the provider
/// that would be added.
pub(crate) fn preference_details(preference: &[String], name: &str) -> String {
    let end = format!("{name} goes at the end, so your own order still comes first.");
    let names: Vec<String> = preference
        .iter()
        .filter_map(|id| preferred_name(id))
        .collect();
    match names.as_slice() {
        [] => format!("Specialists use providers PolyWright doesn’t offer. {end}"),
        names => {
            format!(
                "Leviath runs a specialist’s model on the first of these providers that serves \
                 it: {}. {end}",
                names.join(", ")
            )
        }
    }
}

#[cfg(test)]
mod tests;
