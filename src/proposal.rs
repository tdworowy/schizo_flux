use crate::execution::MarketIntent;
use crate::risk::{Report, ReviewState};
use crate::runtime::View;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Proposal {
    pub id: String,
    pub source: String,
    pub created_at_ms: u64,
    pub intent: MarketIntent,
    pub report: Report,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<crate::strategy::Origin>,
}

#[derive(Serialize)]
pub struct ProposalView<'a> {
    #[serde(flatten)]
    pub proposal: &'a Proposal,
    pub current_state: ReviewState,
    pub current_state_reason: Option<&'static str>,
    pub submitted: bool,
}

impl Proposal {
    pub fn view(&self, now_ms: u64, live: Option<&View>, halted: bool) -> ProposalView<'_> {
        let same_current_session = live.is_some_and(|view| {
            view.state(now_ms) == "diagnostic_current"
                && self.report.snapshot.as_ref().is_some_and(|snapshot| {
                    snapshot.connected_at_ms.is_some()
                        && snapshot.connected_at_ms == view.connected_at_ms
                        && snapshot.server.as_deref()
                            == view.account.as_ref().map(|account| account.server.as_str())
                })
        });
        let (current_state, current_state_reason) = match self.report.result {
            ReviewState::ValidForReview if halted => (ReviewState::Rejected, Some("halted")),
            ReviewState::ValidForReview
                if !same_current_session
                    || self
                        .report
                        .valid_until_ms
                        .is_none_or(|until| now_ms > until) =>
            {
                (
                    ReviewState::Stale,
                    Some("snapshot expired or session changed"),
                )
            }
            state => (state, None),
        };
        ProposalView {
            proposal: self,
            current_state,
            current_state_reason,
            submitted: false,
        }
    }
}
