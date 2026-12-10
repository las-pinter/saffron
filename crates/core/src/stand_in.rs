//! The default stand-in index for an instrument, by asset class and region.
//!
//! A stand-in fills an instrument's odds when its own history is shorter than
//! the horizon. The defaults are broad indexes where Yahoo carries one and
//! broad funds otherwise; the owner can change any instrument's stand-in.

/// The default stand-in per asset class and region, as Yahoo symbols.
const DEFAULTS: &[(&str, &str, &str)] = &[
    ("equity", "north_america", "^GSPC"),
    ("equity", "europe", "^STOXX50E"),
    ("equity", "asia", "^N225"),
    ("equity", "emerging", "EEM"),
    ("equity", "global", "ACWI"),
    ("bond", "north_america", "IEF"),
    ("bond", "global", "BNDX"),
    ("real_estate", "global", "VNQ"),
    ("commodity", "global", "DBC"),
    ("crypto", "global", "BTC-USD"),
];

/// The default stand-in symbol for `asset_class` in `region`.
///
/// The region's own row wins; otherwise the class's `global` row fills in.
/// `None` for a class with no default, such as cash or `other`.
#[must_use]
pub fn default_for(asset_class: &str, region: &str) -> Option<&'static str> {
    let find = |region: &str| {
        DEFAULTS
            .iter()
            .find(|(class, area, _)| *class == asset_class && *area == region)
            .map(|(_, _, symbol)| *symbol)
    };
    find(region).or_else(|| find("global"))
}

#[cfg(test)]
mod tests {
    use super::default_for;

    #[test]
    fn each_equity_region_has_its_own_index() {
        assert_eq!(default_for("equity", "north_america"), Some("^GSPC"));
        assert_eq!(default_for("equity", "europe"), Some("^STOXX50E"));
        assert_eq!(default_for("equity", "asia"), Some("^N225"));
        assert_eq!(default_for("equity", "emerging"), Some("EEM"));
        assert_eq!(default_for("equity", "global"), Some("ACWI"));
    }

    #[test]
    fn a_missing_region_falls_back_to_global() {
        assert_eq!(default_for("bond", "europe"), Some("BNDX"));
        assert_eq!(default_for("real_estate", "asia"), Some("VNQ"));
        assert_eq!(default_for("commodity", "other"), Some("DBC"));
        assert_eq!(default_for("crypto", "emerging"), Some("BTC-USD"));
        assert_eq!(default_for("equity", "other"), Some("ACWI"));
    }

    #[test]
    fn a_class_without_a_market_has_no_stand_in() {
        assert_eq!(default_for("cash", "global"), None);
        assert_eq!(default_for("other", "europe"), None);
        assert_eq!(default_for("gold", "global"), None);
    }
}
