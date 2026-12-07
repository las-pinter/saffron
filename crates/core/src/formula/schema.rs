//! The closed field and function tables a formula may name.

use super::{Scope, ast::Type};

/// A field a formula may read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Field {
    // Portfolio scope.
    PortfolioTotalValue,
    PortfolioCashValue,
    PortfolioInvestedValue,
    PortfolioDayChangeValue,
    PortfolioDayChangePercent,
    PortfolioHoldingsCount,
    PortfolioTwrPercent,
    PortfolioXirrPercent,
    PortfolioBenchmarkPercent,
    PortfolioBenchmarkGapPp,
    PortfolioBaseCurrency,
    // Holding scope.
    HoldingValueBase,
    HoldingWeightPercent,
    HoldingDayChangeValueBase,
    HoldingDayChangePercent,
    HoldingQuantity,
    HoldingUnrealisedPercent,
    HoldingCostBasisAccount,
    HoldingAverageCostAccount,
    HoldingUnrealisedAccount,
    HoldingAverageCostInstrument,
    HoldingLatestPrice,
    HoldingAccountCurrency,
    HoldingInstrumentCurrency,
    HoldingInstrumentKind,
    HoldingAssetClass,
    HoldingRegion,
}

const PORTFOLIO_FIELDS: &[(&str, Field)] = &[
    ("portfolio.total_value", Field::PortfolioTotalValue),
    ("portfolio.cash_value", Field::PortfolioCashValue),
    ("portfolio.invested_value", Field::PortfolioInvestedValue),
    ("portfolio.day_change_value", Field::PortfolioDayChangeValue),
    (
        "portfolio.day_change_percent",
        Field::PortfolioDayChangePercent,
    ),
    ("portfolio.holdings_count", Field::PortfolioHoldingsCount),
    ("portfolio.twr_percent", Field::PortfolioTwrPercent),
    ("portfolio.xirr_percent", Field::PortfolioXirrPercent),
    (
        "portfolio.benchmark_percent",
        Field::PortfolioBenchmarkPercent,
    ),
    ("portfolio.benchmark_gap_pp", Field::PortfolioBenchmarkGapPp),
    ("portfolio.base_currency", Field::PortfolioBaseCurrency),
];

const HOLDING_FIELDS: &[(&str, Field)] = &[
    ("holding.value_base", Field::HoldingValueBase),
    ("holding.weight_percent", Field::HoldingWeightPercent),
    (
        "holding.day_change_value_base",
        Field::HoldingDayChangeValueBase,
    ),
    ("holding.day_change_percent", Field::HoldingDayChangePercent),
    ("holding.quantity", Field::HoldingQuantity),
    (
        "holding.unrealised_percent",
        Field::HoldingUnrealisedPercent,
    ),
    ("holding.cost_basis_account", Field::HoldingCostBasisAccount),
    (
        "holding.average_cost_account",
        Field::HoldingAverageCostAccount,
    ),
    (
        "holding.unrealised_account",
        Field::HoldingUnrealisedAccount,
    ),
    (
        "holding.average_cost_instrument",
        Field::HoldingAverageCostInstrument,
    ),
    ("holding.latest_price", Field::HoldingLatestPrice),
    ("holding.account_currency", Field::HoldingAccountCurrency),
    (
        "holding.instrument_currency",
        Field::HoldingInstrumentCurrency,
    ),
    ("holding.instrument_kind", Field::HoldingInstrumentKind),
    ("holding.asset_class", Field::HoldingAssetClass),
    ("holding.region", Field::HoldingRegion),
];

/// What a field name resolved to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FieldLookup {
    /// A field of the formula's scope.
    Found(Field),
    /// A field of the other scope.
    WrongScope(Scope),
    /// No field has the name.
    Unknown,
}

impl Field {
    /// The field's source name.
    #[must_use]
    pub(crate) fn name(self) -> &'static str {
        PORTFOLIO_FIELDS
            .iter()
            .chain(HOLDING_FIELDS)
            .find(|(_, field)| *field == self)
            .map_or("a field", |(name, _)| *name)
    }

    /// Resolves `name` for `scope`.
    pub(crate) fn lookup(scope: Scope, name: &str) -> FieldLookup {
        let (own, other, belongs) = match scope {
            Scope::Portfolio => (PORTFOLIO_FIELDS, HOLDING_FIELDS, Scope::Holding),
            Scope::Holding => (HOLDING_FIELDS, PORTFOLIO_FIELDS, Scope::Portfolio),
        };
        if let Some((_, field)) = own.iter().find(|(known, _)| *known == name) {
            return FieldLookup::Found(*field);
        }
        if other.iter().any(|(known, _)| *known == name) {
            return FieldLookup::WrongScope(belongs);
        }
        FieldLookup::Unknown
    }

    /// The field's type.
    pub(crate) fn ty(self) -> Type {
        match self {
            Self::PortfolioBaseCurrency
            | Self::HoldingAccountCurrency
            | Self::HoldingInstrumentCurrency
            | Self::HoldingInstrumentKind
            | Self::HoldingAssetClass
            | Self::HoldingRegion => Type::Text,
            Self::PortfolioTotalValue
            | Self::PortfolioCashValue
            | Self::PortfolioInvestedValue
            | Self::PortfolioDayChangeValue
            | Self::PortfolioDayChangePercent
            | Self::PortfolioHoldingsCount
            | Self::PortfolioTwrPercent
            | Self::PortfolioXirrPercent
            | Self::PortfolioBenchmarkPercent
            | Self::PortfolioBenchmarkGapPp
            | Self::HoldingValueBase
            | Self::HoldingWeightPercent
            | Self::HoldingDayChangeValueBase
            | Self::HoldingDayChangePercent
            | Self::HoldingQuantity
            | Self::HoldingUnrealisedPercent
            | Self::HoldingCostBasisAccount
            | Self::HoldingAverageCostAccount
            | Self::HoldingUnrealisedAccount
            | Self::HoldingAverageCostInstrument
            | Self::HoldingLatestPrice => Type::Number,
        }
    }
}

/// A built-in function a formula may call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Function {
    /// `abs(number)`
    Abs,
    /// `min(number, number, ...)`
    Min,
    /// `max(number, number, ...)`
    Max,
    /// `round(number, places)`
    Round,
    /// `portfolio.asset_class_weight("Stock")`
    AssetClassWeight,
    /// `portfolio.region_weight("Europe")`
    RegionWeight,
    /// `portfolio.asset_class_drift("Stock")`
    AssetClassDrift,
    /// `portfolio.region_drift("Europe")`
    RegionDrift,
    /// `portfolio.max_weight()`
    MaxWeight,
    /// `portfolio.top_weight(n)`
    TopWeight,
}

impl Function {
    /// The function's source name.
    #[must_use]
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Abs => "abs",
            Self::Min => "min",
            Self::Max => "max",
            Self::Round => "round",
            Self::AssetClassWeight => "portfolio.asset_class_weight",
            Self::RegionWeight => "portfolio.region_weight",
            Self::AssetClassDrift => "portfolio.asset_class_drift",
            Self::RegionDrift => "portfolio.region_drift",
            Self::MaxWeight => "portfolio.max_weight",
            Self::TopWeight => "portfolio.top_weight",
        }
    }

    /// The function named `name`, if there is one.
    pub(crate) fn parse(name: &str) -> Option<Self> {
        FUNCTIONS
            .iter()
            .find(|(function, _)| function.name() == name)
            .map(|(function, _)| *function)
    }

    /// How many arguments the function takes.
    pub(crate) fn arity(self) -> Arity {
        match self {
            Self::Abs
            | Self::AssetClassWeight
            | Self::RegionWeight
            | Self::AssetClassDrift
            | Self::RegionDrift
            | Self::TopWeight => Arity::Exact(1),
            Self::Min | Self::Max => Arity::AtLeast(2),
            Self::Round => Arity::Exact(2),
            Self::MaxWeight => Arity::Exact(0),
        }
    }

    /// The scope a function needs, when it is not available in both.
    pub(crate) fn scope(self) -> Option<Scope> {
        match self {
            Self::Abs | Self::Min | Self::Max | Self::Round => None,
            Self::AssetClassWeight
            | Self::RegionWeight
            | Self::AssetClassDrift
            | Self::RegionDrift
            | Self::MaxWeight
            | Self::TopWeight => Some(Scope::Portfolio),
        }
    }
}

/// The names of the fields `scope` may read, in table order.
pub(crate) fn field_names(scope: Scope) -> Vec<&'static str> {
    let table = match scope {
        Scope::Portfolio => PORTFOLIO_FIELDS,
        Scope::Holding => HOLDING_FIELDS,
    };
    table.iter().map(|(name, _)| *name).collect()
}

/// Every function with its signature, in a stable order. The signatures are
/// the reference an AI prompt or a help panel shows.
const FUNCTIONS: &[(Function, &str)] = &[
    (Function::Abs, "abs(number)"),
    (Function::Min, "min(number, number, ...)"),
    (Function::Max, "max(number, number, ...)"),
    (Function::Round, "round(number, places)"),
    (
        Function::AssetClassWeight,
        "portfolio.asset_class_weight(\"equity\")",
    ),
    (
        Function::RegionWeight,
        "portfolio.region_weight(\"europe\")",
    ),
    (
        Function::AssetClassDrift,
        "portfolio.asset_class_drift(\"equity\")",
    ),
    (Function::RegionDrift, "portfolio.region_drift(\"europe\")"),
    (Function::MaxWeight, "portfolio.max_weight()"),
    (Function::TopWeight, "portfolio.top_weight(n)"),
];

/// The signatures of the functions `scope` may call.
pub(crate) fn function_signatures(scope: Scope) -> Vec<&'static str> {
    FUNCTIONS
        .iter()
        .filter(|(function, _)| function.scope().is_none_or(|needed| needed == scope))
        .map(|(_, signature)| *signature)
        .collect()
}

/// How many arguments a function accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Arity {
    /// Exactly this many.
    Exact(usize),
    /// At least this many.
    AtLeast(usize),
}

impl Arity {
    /// Whether `count` arguments are accepted.
    pub(crate) fn accepts(self, count: usize) -> bool {
        match self {
            Self::Exact(wanted) => count == wanted,
            Self::AtLeast(least) => count >= least,
        }
    }

    /// How an error describes the count.
    pub(crate) fn describe(self) -> &'static str {
        match self {
            Self::Exact(0) => "no arguments",
            Self::Exact(1) => "one argument",
            Self::Exact(2) => "two arguments",
            Self::AtLeast(2) => "at least two arguments",
            Self::Exact(_) | Self::AtLeast(_) => "a different number of arguments",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_lists_follow_the_scope() {
        let portfolio = field_names(Scope::Portfolio);
        assert!(portfolio.contains(&"portfolio.total_value"));
        assert!(!portfolio.contains(&"holding.quantity"));

        let holding = field_names(Scope::Holding);
        assert!(holding.contains(&"holding.quantity"));
        assert!(!holding.contains(&"portfolio.total_value"));

        let portfolio_functions = function_signatures(Scope::Portfolio);
        assert!(
            portfolio_functions
                .iter()
                .any(|signature| signature.starts_with("portfolio.max_weight"))
        );
        let holding_functions = function_signatures(Scope::Holding);
        assert!(
            !holding_functions
                .iter()
                .any(|signature| signature.starts_with("portfolio.max_weight"))
        );
        assert!(holding_functions.contains(&"abs(number)"));

        assert!(
            holding_functions.contains(&"round(number, places)"),
            "the signatures carry their arguments"
        );
    }

    #[test]
    fn every_function_round_trips_through_its_name() {
        for (function, signature) in FUNCTIONS {
            assert_eq!(Function::parse(function.name()), Some(*function));
            assert!(
                signature.starts_with(&format!("{}(", function.name())),
                "{signature} does not open with {}(",
                function.name()
            );
        }
    }
}
