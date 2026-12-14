//! Reply budgets: one output limit per AI job, stored with the other AI
//! settings and defaulted when unset.

use crate::{error::ApiResult, state::AppState};

use super::text_or;

/// The reply budget of the daily brief, in tokens.
pub const REPLY_BUDGET_DIGEST: &str = "ai.reply_budget.digest";
/// The reply budget of an instrument call, in tokens.
pub const REPLY_BUDGET_CALL: &str = "ai.reply_budget.call";
/// The reply budget of one news reading, in tokens.
pub const REPLY_BUDGET_NEWS: &str = "ai.reply_budget.news";
/// The reply budget of the ask box, in tokens.
pub const REPLY_BUDGET_ASK: &str = "ai.reply_budget.ask";
/// The reply budget of the discovery review, in tokens.
pub const REPLY_BUDGET_DISCOVERY: &str = "ai.reply_budget.discovery";
/// The reply budget of one formula suggestion, in tokens.
pub const REPLY_BUDGET_FORMULA: &str = "ai.reply_budget.formula";
/// The reply budget of one instrument outlook, in tokens.
pub const REPLY_BUDGET_OUTLOOK: &str = "ai.reply_budget.outlook";

/// The reply budget of one world-event scan, in tokens.
pub const REPLY_BUDGET_SCAN: &str = "ai.reply_budget.scan";
/// The reply budget of one weekly review note, in tokens.
pub const REPLY_BUDGET_REVIEW: &str = "ai.reply_budget.review";

/// The largest reply budget one job may be given, in tokens.
pub const MAX_REPLY_TOKENS: u32 = 8_000;

/// One AI job whose reply length has its own budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Job {
    /// The scheduled daily brief.
    Digest,
    /// One instrument's investment call.
    Call,
    /// One news item's impact reading.
    News,
    /// A question in the ask box.
    Ask,
    /// The discovery review.
    Discovery,
    /// One formula suggestion.
    Formula,
    /// One instrument outlook.
    Outlook,
    /// One world-event scan.
    Scan,
    /// One weekly review note.
    Review,
}

impl Job {
    /// The settings key that overrides the job's default.
    const fn key(self) -> &'static str {
        match self {
            Self::Digest => REPLY_BUDGET_DIGEST,
            Self::Call => REPLY_BUDGET_CALL,
            Self::News => REPLY_BUDGET_NEWS,
            Self::Ask => REPLY_BUDGET_ASK,
            Self::Discovery => REPLY_BUDGET_DISCOVERY,
            Self::Formula => REPLY_BUDGET_FORMULA,
            Self::Outlook => REPLY_BUDGET_OUTLOOK,
            Self::Scan => REPLY_BUDGET_SCAN,
            Self::Review => REPLY_BUDGET_REVIEW,
        }
    }

    /// The budget used until an administrator chooses another.
    #[must_use]
    pub const fn default_tokens(self) -> u32 {
        match self {
            Self::Call => 1_200,
            Self::News => 1_000,
            Self::Formula | Self::Review => 800,
            Self::Outlook => 1_500,
            Self::Digest | Self::Ask | Self::Discovery | Self::Scan => 2_000,
        }
    }
}

/// The budget one call of `job` may take: the stored value, or the built-in
/// default when none is stored or the stored one is unreadable.
pub async fn reply_budget(state: &AppState, job: Job) -> ApiResult<u32> {
    let stored = text_or(state, job.key(), "").await?;
    if stored.trim().is_empty() {
        return Ok(job.default_tokens());
    }
    if let Some(tokens) = parse_reply_budget(&stored) {
        return Ok(tokens);
    }
    tracing::warn!(
        key = job.key(),
        %stored,
        "the stored reply budget is unreadable; the default is used"
    );
    Ok(job.default_tokens())
}

/// A reply budget from stored or submitted text: a whole number of tokens in
/// the accepted range.
pub(crate) fn parse_reply_budget(text: &str) -> Option<u32> {
    text.trim()
        .parse::<u32>()
        .ok()
        .filter(|tokens| (1..=MAX_REPLY_TOKENS).contains(tokens))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_budget_is_a_whole_number_in_range() {
        assert_eq!(parse_reply_budget("1"), Some(1));
        assert_eq!(parse_reply_budget(" 2000 "), Some(2_000));
        assert_eq!(parse_reply_budget("8000"), Some(MAX_REPLY_TOKENS));
        assert_eq!(parse_reply_budget("0"), None);
        assert_eq!(parse_reply_budget("8001"), None);
        assert_eq!(parse_reply_budget("many"), None);
        assert_eq!(parse_reply_budget(""), None);
    }
}
