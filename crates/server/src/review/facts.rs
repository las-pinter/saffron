//! The figures one weekly review stores: the risk figures and the exposure,
//! each beside last week's, and the week's alerts by kind and grade.
//!
//! Every figure is a percent or a count, never an amount, so the note's prompt
//! carries nothing a privacy setting would hide.

use std::collections::BTreeMap;

use rust_decimal::Decimal;
use saffron_db::{alerts, portfolios::Portfolio};
use serde::{Deserialize, Serialize};

use crate::{error::ApiResult, exposure, risk, state::AppState};

/// How far an exposure share must move, in percentage points, to be named.
const MOVE_PP: Decimal = Decimal::ONE;

/// The figures of one review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Facts {
    /// The day the figures are as of.
    pub as_of: String,
    /// The week of the earlier review the figures are compared with, if any.
    pub since: Option<String>,
    /// Every risk figure, in display order.
    pub figures: Vec<FigureChange>,
    /// Every exposure share, with any that went to nothing since last week.
    pub exposure: Vec<ShareChange>,
    /// The week's alerts, by kind and grade.
    pub alerts: Vec<AlertCount>,
}

/// One risk figure now and a week ago.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FigureChange {
    /// The figure's key.
    pub key: String,
    /// `percent` or `percentage_points`.
    pub unit: String,
    /// Its value now; `null` when there was nothing to measure.
    pub value: Option<String>,
    /// `green`, `amber`, or `red`.
    pub level: String,
    /// Its value in the earlier review.
    pub before_value: Option<String>,
    /// Its level in the earlier review; `null` when there was none.
    pub before_level: Option<String>,
}

/// One exposure share now and a week ago.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareChange {
    /// `asset_class`, `region`, `sector`, or `currency`.
    pub dimension: String,
    /// The bucket's key.
    pub key: String,
    /// Its share now, in percent.
    pub percent: String,
    /// Its share in the earlier review; `null` when it was not there.
    pub before_percent: Option<String>,
}

impl ShareChange {
    /// How far the share moved since the earlier review, in percentage points;
    /// a share that is new moved by all of it.
    fn moved(&self) -> Decimal {
        let now = self.percent.parse::<Decimal>().unwrap_or_default();
        let before = self
            .before_percent
            .as_deref()
            .and_then(|text| text.parse::<Decimal>().ok())
            .unwrap_or_default();
        (now - before).abs()
    }
}

/// How many alerts of one kind and grade fired in the week.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlertCount {
    /// The rule kind.
    pub kind: String,
    /// The grade.
    pub grade: String,
    /// How many fired.
    pub count: i64,
}

/// Gathers `portfolio`'s figures, compared with `previous` (the earlier
/// review's figures and its week) and counting the alerts fired since `since`.
pub(super) async fn gather(
    state: &AppState,
    portfolio: &Portfolio,
    previous: Option<(&str, &Facts)>,
    since: &str,
) -> ApiResult<Facts> {
    let risk = risk::view(state, portfolio).await?;
    let map = exposure::view(state, portfolio).await?;
    let counts = alerts::counts_since(&state.pool, portfolio.id, since).await?;

    let before_figures: BTreeMap<&str, &FigureChange> = previous
        .map(|(_, facts)| {
            facts
                .figures
                .iter()
                .map(|figure| (figure.key.as_str(), figure))
                .collect()
        })
        .unwrap_or_default();
    let figures = risk
        .figures
        .into_iter()
        .map(|figure| {
            let before = before_figures.get(figure.key.as_str());
            FigureChange {
                before_value: before.and_then(|before| before.value.clone()),
                before_level: before.map(|before| before.level.clone()),
                key: figure.key,
                unit: figure.unit,
                value: figure.value,
                level: figure.level,
            }
        })
        .collect();

    let mut before_shares: BTreeMap<(&str, &str), &str> = previous
        .map(|(_, facts)| {
            facts
                .exposure
                .iter()
                .map(|share| {
                    (
                        (share.dimension.as_str(), share.key.as_str()),
                        share.percent.as_str(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let mut exposure = Vec::new();
    for (dimension, buckets) in [
        ("asset_class", &map.asset_classes),
        ("region", &map.regions),
        ("sector", &map.sectors),
        ("currency", &map.currencies),
    ] {
        for bucket in buckets {
            let before = before_shares.remove(&(dimension, bucket.key.as_str()));
            exposure.push(ShareChange {
                dimension: dimension.to_owned(),
                key: bucket.key.clone(),
                percent: bucket.percent.clone(),
                before_percent: before.map(str::to_owned),
            });
        }
    }
    // A share held last week and gone now moved by all of it.
    for ((dimension, key), before) in before_shares {
        if before
            .parse::<Decimal>()
            .is_ok_and(|value| !value.is_zero())
        {
            exposure.push(ShareChange {
                dimension: dimension.to_owned(),
                key: key.to_owned(),
                percent: "0".to_owned(),
                before_percent: Some(before.to_owned()),
            });
        }
    }

    Ok(Facts {
        as_of: risk.as_of,
        since: previous.map(|(week, _)| week.to_owned()),
        figures,
        exposure,
        alerts: counts
            .into_iter()
            .map(|(kind, grade, count)| AlertCount { kind, grade, count })
            .collect(),
    })
}

impl Facts {
    /// One line per risk figure, as the note's prompt reads it.
    pub(super) fn figure_lines(&self) -> Vec<String> {
        self.figures.iter().map(figure_line).collect()
    }

    /// The exposure the note's prompt reads: the shares that moved by at least
    /// [`MOVE_PP`], or, in a first review, the largest share of each kind.
    pub(super) fn exposure_lines(&self) -> Vec<String> {
        if self.since.is_some() {
            return self
                .exposure
                .iter()
                .filter(|share| share.moved() >= MOVE_PP)
                .map(|share| {
                    format!(
                        "{} {}: {}%; last week {}%",
                        words(&share.dimension),
                        words(&share.key),
                        share.percent,
                        share.before_percent.as_deref().unwrap_or("0")
                    )
                })
                .collect();
        }
        let mut seen = Vec::new();
        let mut lines = Vec::new();
        // The buckets arrive largest first, so the first of a kind is its largest.
        for share in &self.exposure {
            if seen.contains(&share.dimension.as_str()) {
                continue;
            }
            seen.push(share.dimension.as_str());
            lines.push(format!(
                "largest {} {}: {}%",
                words(&share.dimension),
                words(&share.key),
                share.percent
            ));
        }
        lines
    }

    /// One line per kind and grade of the week's alerts.
    pub(super) fn alert_lines(&self) -> Vec<String> {
        self.alerts
            .iter()
            .map(|count| format!("{}, {}: {}", words(&count.kind), count.grade, count.count))
            .collect()
    }

    /// How many figures are red and how many amber.
    pub(super) fn levels(&self) -> (usize, usize) {
        let count = |level: &str| {
            self.figures
                .iter()
                .filter(|figure| figure.level == level)
                .count()
        };
        (count("red"), count("amber"))
    }

    /// The figures whose level changed since the earlier review.
    pub(super) fn turned(&self) -> Vec<&FigureChange> {
        self.figures
            .iter()
            .filter(|figure| {
                figure
                    .before_level
                    .as_deref()
                    .is_some_and(|before| before != figure.level)
            })
            .collect()
    }
}

/// One risk figure as a line: its value and level, and last week's.
pub(super) fn figure_line(figure: &FigureChange) -> String {
    let unit = if figure.unit == "percentage_points" {
        " pp"
    } else {
        "%"
    };
    let value = |value: Option<&str>| {
        value.map_or_else(
            || "not measured".to_owned(),
            |value| format!("{value}{unit}"),
        )
    };
    let now = format!(
        "{}: {} ({})",
        words(&figure.key),
        value(figure.value.as_deref()),
        figure.level
    );
    match &figure.before_level {
        Some(level) => format!(
            "{now}; last week {} ({level})",
            value(figure.before_value.as_deref())
        ),
        None => now,
    }
}

/// A key as words: `largest_holding` reads `largest holding`.
pub(super) fn words(key: &str) -> String {
    key.replace('_', " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn figure(value: Option<&str>, level: &str, before: Option<(&str, &str)>) -> FigureChange {
        FigureChange {
            key: "largest_holding".to_owned(),
            unit: "percent".to_owned(),
            value: value.map(str::to_owned),
            level: level.to_owned(),
            before_value: before.map(|(value, _)| value.to_owned()),
            before_level: before.map(|(_, level)| level.to_owned()),
        }
    }

    fn share(dimension: &str, key: &str, percent: &str, before: Option<&str>) -> ShareChange {
        ShareChange {
            dimension: dimension.to_owned(),
            key: key.to_owned(),
            percent: percent.to_owned(),
            before_percent: before.map(str::to_owned),
        }
    }

    fn facts(since: Option<&str>, exposure: Vec<ShareChange>) -> Facts {
        Facts {
            as_of: "2026-11-29".to_owned(),
            since: since.map(str::to_owned),
            figures: Vec::new(),
            exposure,
            alerts: Vec::new(),
        }
    }

    #[test]
    fn a_figure_line_names_its_value_level_and_last_week() {
        assert_eq!(
            figure_line(&figure(Some("42.5"), "red", Some(("25", "amber")))),
            "largest holding: 42.5% (red); last week 25% (amber)"
        );
        assert_eq!(
            figure_line(&figure(None, "green", None)),
            "largest holding: not measured (green)"
        );
    }

    #[test]
    fn only_a_share_that_moved_a_point_is_named() {
        let facts = facts(
            Some("2026-11-22"),
            vec![
                share("region", "europe", "80", Some("70")),
                share("region", "north_america", "20", Some("20.5")),
                share("sector", "energy", "12", None),
            ],
        );

        assert_eq!(
            facts.exposure_lines(),
            [
                "region europe: 80%; last week 70%",
                "sector energy: 12%; last week 0%"
            ]
        );
    }

    #[test]
    fn a_first_review_names_the_largest_share_of_each_kind() {
        let facts = facts(
            None,
            vec![
                share("region", "europe", "80", None),
                share("region", "north_america", "20", None),
                share("currency", "EUR", "100", None),
            ],
        );

        assert_eq!(
            facts.exposure_lines(),
            ["largest region europe: 80%", "largest currency EUR: 100%"]
        );
    }
}
