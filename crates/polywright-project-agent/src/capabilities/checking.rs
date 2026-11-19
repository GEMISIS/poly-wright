//! check_capability: where the content the Project Agent asks about
//! stands, each need held alone.

use polywright_backend::tools::CheckCapabilityArgs;
use polywright_core::ConversationId;
use polywright_core::capability::{CapabilityStatus, ContentNeed};

use super::{DECLINED_BEFORE, NO_NEEDS, Snapshot, status_words};
use crate::service::Service;

impl Service {
    /// check_capability: the status in words, led by whether the model the
    /// Project Agent runs on handles the needs
    /// ([`Service::own_words`]), and if not, which project specialists do. When no model the user set up
    /// handles them, the user is asked to connect one.
    pub(crate) fn check_capability(
        &self,
        id: &ConversationId,
        args: CheckCapabilityArgs,
    ) -> Result<String, String> {
        if args.needs.is_empty() {
            return Err(NO_NEEDS.to_string());
        }
        let snapshot = self.snapshot()?;
        if self.creating(id) {
            return Ok(self.setup_capability(id, args.needs, &snapshot));
        }
        // Each need alone: a picture and a clip are two agents' work, or
        // two stages of one, and no one model has to make both. Live, the
        // Project Agent asked for a storyboard's pictures and its clips in
        // one call, and was told no model could.
        let lines: Vec<String> = args
            .needs
            .into_iter()
            .map(|need| self.check_need(id, vec![need], &snapshot))
            .collect();
        Ok(lines.join("\n"))
    }

    /// Where `needs`, one stage's, stand, in words, asking the user for a
    /// model when none they set up handles them.
    fn check_need(
        &self,
        id: &ConversationId,
        needs: Vec<ContentNeed>,
        snapshot: &Snapshot,
    ) -> String {
        // The model an agent's stage would run on: the user's order
        // decides the provider, as for every agent's stages.
        let status = self.status_for(&needs, snapshot);
        let own = self.own_words(&needs, snapshot);
        let makers = self.maker_line(&needs);
        let words = format!("{own} {}", status_words(&needs, &status));
        let words = match makers.is_empty() {
            true => words,
            false => format!("{words} {makers}"),
        };
        if let CapabilityStatus::Available { .. } = status {
            return words;
        }
        let for_what = "The Project Agent".to_string();
        if !self.raise(id, for_what, needs, status, None) {
            return format!("{words} {DECLINED_BEFORE}");
        }
        words
    }
}
