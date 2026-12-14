//! How far an alert travels: `info` stays in the inbox, `watch` also reaches the
//! daily digest, and `act` also pushes to the phone.

use serde::{Deserialize, Serialize};

use super::RuleKind;
use crate::error::{ApiError, ApiResult};

/// An alert's grade, weakest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Grade {
    /// The inbox only.
    Info,
    /// The inbox and the daily digest.
    Watch,
    /// The inbox, the digest, and a push.
    Act,
}

impl Grade {
    /// The name stored in the database.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Watch => "watch",
            Self::Act => "act",
        }
    }

    /// The grade a stored name means.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "info" => Some(Self::Info),
            "watch" => Some(Self::Watch),
            "act" => Some(Self::Act),
            _ => None,
        }
    }

    /// A stored grade, or an internal error naming what was stored.
    pub(crate) fn stored(text: &str) -> ApiResult<Self> {
        Self::parse(text).ok_or_else(|| ApiError::internal(format!("stored grade `{text}`")))
    }
}

/// A rule's grade, and the grade of its weaker readings when its kind has one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuleGrades {
    /// The grade of the rule's alerts.
    pub grade: Grade,
    /// The grade of its weaker readings: a news impact below 5, or a risk
    /// figure at amber rather than red.
    pub lower: Option<Grade>,
}

impl RuleGrades {
    /// The grades a new rule of `kind` starts with: a market signal and a news
    /// impact of 5 act, a lesser news impact is watched, and every other kind
    /// informs. A rule made from a sell template asks for `act` itself.
    #[must_use]
    pub const fn default_for(kind: RuleKind) -> Self {
        match kind {
            RuleKind::MarketFall | RuleKind::MarketVix => Self {
                grade: Grade::Act,
                lower: None,
            },
            RuleKind::NewsImpact => Self {
                grade: Grade::Act,
                lower: Some(Grade::Watch),
            },
            // A red figure is watched and an amber one informs.
            RuleKind::RiskLevel => Self {
                grade: Grade::Watch,
                lower: Some(Grade::Info),
            },
            RuleKind::OutlookFall => Self {
                grade: Grade::Watch,
                lower: None,
            },
            _ => Self {
                grade: Grade::Info,
                lower: None,
            },
        }
    }

    /// The stored form.
    #[must_use]
    pub const fn stored(self) -> saffron_db::alerts::Grades<'static> {
        saffron_db::alerts::Grades {
            grade: self.grade.as_str(),
            lower: match self.lower {
                Some(lower) => Some(lower.as_str()),
                None => None,
            },
        }
    }
}

/// Whether a rule of `kind` grades its weaker readings apart.
#[must_use]
pub const fn has_lower(kind: RuleKind) -> bool {
    matches!(kind, RuleKind::NewsImpact | RuleKind::RiskLevel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_grade_reads_back_from_its_stored_name() {
        for grade in [Grade::Info, Grade::Watch, Grade::Act] {
            assert_eq!(Grade::parse(grade.as_str()), Some(grade));
        }
        assert_eq!(Grade::parse("urgent"), None);
    }

    #[test]
    fn the_defaults_follow_the_source() {
        let act = RuleGrades::default_for(RuleKind::MarketFall);
        assert_eq!((act.grade, act.lower), (Grade::Act, None));
        let news = RuleGrades::default_for(RuleKind::NewsImpact);
        assert_eq!((news.grade, news.lower), (Grade::Act, Some(Grade::Watch)));
        let price = RuleGrades::default_for(RuleKind::PriceAbove);
        assert_eq!((price.grade, price.lower), (Grade::Info, None));
        let formula = RuleGrades::default_for(RuleKind::Formula);
        assert_eq!((formula.grade, formula.lower), (Grade::Info, None));
        let risk = RuleGrades::default_for(RuleKind::RiskLevel);
        assert_eq!((risk.grade, risk.lower), (Grade::Watch, Some(Grade::Info)));
        let outlook = RuleGrades::default_for(RuleKind::OutlookFall);
        assert_eq!((outlook.grade, outlook.lower), (Grade::Watch, None));
    }
}
