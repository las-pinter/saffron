//! The risk figures and their default thresholds: the amber and red lines a
//! portfolio's figures are judged against, and the judgement itself.

use rust_decimal::Decimal;

/// One risk figure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Figure {
    /// The largest single holding's share of the portfolio.
    LargestHolding,
    /// The largest region's share.
    LargestRegion,
    /// The largest sector's share.
    LargestSector,
    /// The share outside the portfolio's base currency.
    OutsideBaseCurrency,
    /// How far the equity share sits above its target, in percentage points.
    EquityAboveTarget,
    /// The annualised one-year volatility of the portfolio's value.
    Volatility,
    /// The largest fall from a peak in five years.
    Drawdown,
}

impl Figure {
    /// The key the API and the database use.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LargestHolding => "largest_holding",
            Self::LargestRegion => "largest_region",
            Self::LargestSector => "largest_sector",
            Self::OutsideBaseCurrency => "outside_base_currency",
            Self::EquityAboveTarget => "equity_above_target",
            Self::Volatility => "volatility",
            Self::Drawdown => "drawdown",
        }
    }

    /// The figure a stored key names.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "largest_holding" => Self::LargestHolding,
            "largest_region" => Self::LargestRegion,
            "largest_sector" => Self::LargestSector,
            "outside_base_currency" => Self::OutsideBaseCurrency,
            "equity_above_target" => Self::EquityAboveTarget,
            "volatility" => Self::Volatility,
            "drawdown" => Self::Drawdown,
            _ => return None,
        })
    }

    /// Every figure, in display order.
    pub const ALL: [Self; 7] = [
        Self::LargestHolding,
        Self::LargestRegion,
        Self::LargestSector,
        Self::OutsideBaseCurrency,
        Self::EquityAboveTarget,
        Self::Volatility,
        Self::Drawdown,
    ];

    /// The figure's amber and red defaults.
    #[must_use]
    pub fn defaults(self) -> Thresholds {
        let pair = |amber: i64, red: i64| Thresholds {
            amber: Decimal::new(amber, 0),
            red: Decimal::new(red, 0),
        };
        match self {
            Self::LargestHolding => pair(20, 30),
            Self::LargestRegion => pair(70, 85),
            Self::LargestSector => pair(30, 45),
            Self::OutsideBaseCurrency => pair(60, 80),
            Self::EquityAboveTarget => pair(5, 10),
            Self::Volatility => pair(18, 25),
            Self::Drawdown => pair(25, 40),
        }
    }
}

/// A figure's amber and red lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Thresholds {
    /// At or above this the figure reads amber.
    pub amber: Decimal,
    /// At or above this it reads red.
    pub red: Decimal,
}

/// How a figure reads against its thresholds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Below the amber line.
    Green,
    /// At or above the amber line, below the red.
    Amber,
    /// At or above the red line.
    Red,
}

impl Level {
    /// The word the API uses.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Green => "green",
            Self::Amber => "amber",
            Self::Red => "red",
        }
    }
}

/// The level `value` reads at against `thresholds`; a missing value reads green,
/// since there is nothing to worry about yet.
#[must_use]
pub fn level_of(value: Option<Decimal>, thresholds: Thresholds) -> Level {
    match value {
        Some(value) if value >= thresholds.red => Level::Red,
        Some(value) if value >= thresholds.amber => Level::Amber,
        _ => Level::Green,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_reads_against_its_lines() {
        let thresholds = Figure::LargestHolding.defaults();

        assert_eq!(
            level_of(Some("19.9".parse().expect("number")), thresholds),
            Level::Green
        );
        assert_eq!(
            level_of(Some("20".parse().expect("number")), thresholds),
            Level::Amber
        );
        assert_eq!(
            level_of(Some("30".parse().expect("number")), thresholds),
            Level::Red
        );
        assert_eq!(level_of(None, thresholds), Level::Green);
    }

    #[test]
    fn every_figure_has_a_key_that_parses_back() {
        for figure in Figure::ALL {
            assert_eq!(Figure::parse(figure.as_str()), Some(figure));
        }
        assert_eq!(Figure::parse("nonsense"), None);
    }

    #[test]
    fn the_defaults_rise_from_amber_to_red() {
        for figure in Figure::ALL {
            let thresholds = figure.defaults();
            assert!(thresholds.amber < thresholds.red, "{}", figure.as_str());
        }
    }

    #[test]
    fn every_figure_carries_its_documented_defaults() {
        let lines = |amber: i64, red: i64| Thresholds {
            amber: Decimal::new(amber, 0),
            red: Decimal::new(red, 0),
        };

        assert_eq!(Figure::LargestHolding.defaults(), lines(20, 30));
        assert_eq!(Figure::LargestRegion.defaults(), lines(70, 85));
        assert_eq!(Figure::LargestSector.defaults(), lines(30, 45));
        assert_eq!(Figure::OutsideBaseCurrency.defaults(), lines(60, 80));
        assert_eq!(Figure::EquityAboveTarget.defaults(), lines(5, 10));
        assert_eq!(Figure::Volatility.defaults(), lines(18, 25));
        assert_eq!(Figure::Drawdown.defaults(), lines(25, 40));
    }
}
