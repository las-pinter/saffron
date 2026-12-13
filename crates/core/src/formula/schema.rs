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
    HoldingFallFromPeakPercent,
    HoldingReasonBroken,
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
    (
        "holding.fall_from_peak_percent",
        Field::HoldingFallFromPeakPercent,
    ),
    ("holding.reason_broken", Field::HoldingReasonBroken),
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
            Self::HoldingReasonBroken => Type::Boolean,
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
            | Self::HoldingLatestPrice
            | Self::HoldingFallFromPeakPercent => Type::Number,
        }
    }
}

/// Defines the function enum, its matches, and its signature table from one
/// list, so a new function cannot be added to one and forgotten in another.
macro_rules! functions {
    ($(
        $(#[$doc:meta])*
        $variant:ident => $name:literal, $signature:literal, $arity:expr, $scope:expr
    ),* $(,)?) => {
        /// A built-in function a formula may call.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Function {
            $( $(#[$doc])* $variant, )*
        }

        impl Function {
            /// The function's source name.
            #[must_use]
            pub(crate) fn name(self) -> &'static str {
                match self { $( Self::$variant => $name, )* }
            }

            /// The function named `name`, if there is one.
            pub(crate) fn parse(name: &str) -> Option<Self> {
                match name {
                    $( $name => Some(Self::$variant), )*
                    _ => None,
                }
            }

            /// How many arguments the function takes.
            pub(crate) fn arity(self) -> Arity {
                match self { $( Self::$variant => $arity, )* }
            }

            /// The scope a function needs, when it is not available in both.
            pub(crate) fn scope(self) -> Option<Scope> {
                match self { $( Self::$variant => $scope, )* }
            }
        }

        /// Every function with its signature, in a stable order. The signatures
        /// are the reference an AI prompt or a help panel shows.
        const FUNCTIONS: &[(Function, &str)] = &[
            $( (Function::$variant, $signature), )*
        ];
    };
}

functions! {
    /// `abs(number)`
    Abs => "abs", "abs(number)", Arity::Exact(1), None,
    /// `min(number, number, ...)`
    Min => "min", "min(number, number, ...)", Arity::AtLeast(2), None,
    /// `max(number, number, ...)`
    Max => "max", "max(number, number, ...)", Arity::AtLeast(2), None,
    /// `round(number, places)`
    Round => "round", "round(number, places)", Arity::Exact(2), None,
    /// `portfolio.asset_class_weight("equity")`
    AssetClassWeight => "portfolio.asset_class_weight",
        "portfolio.asset_class_weight(\"equity\")",
        Arity::Exact(1), Some(Scope::Portfolio),
    /// `portfolio.region_weight("europe")`
    RegionWeight => "portfolio.region_weight",
        "portfolio.region_weight(\"europe\")",
        Arity::Exact(1), Some(Scope::Portfolio),
    /// `portfolio.asset_class_drift("equity")`
    AssetClassDrift => "portfolio.asset_class_drift",
        "portfolio.asset_class_drift(\"equity\")",
        Arity::Exact(1), Some(Scope::Portfolio),
    /// `portfolio.region_drift("europe")`
    RegionDrift => "portfolio.region_drift",
        "portfolio.region_drift(\"europe\")",
        Arity::Exact(1), Some(Scope::Portfolio),
    /// `portfolio.max_weight()`
    MaxWeight => "portfolio.max_weight", "portfolio.max_weight()",
        Arity::Exact(0), Some(Scope::Portfolio),
    /// `portfolio.top_weight(n)`
    TopWeight => "portfolio.top_weight", "portfolio.top_weight(n)",
        Arity::Exact(1), Some(Scope::Portfolio),
}

/// The names of the fields `scope` may read, in table order.
pub(crate) fn field_names(scope: Scope) -> Vec<&'static str> {
    let table = match scope {
        Scope::Portfolio => PORTFOLIO_FIELDS,
        Scope::Holding => HOLDING_FIELDS,
    };
    table.iter().map(|(name, _)| *name).collect()
}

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

    #[test]
    fn the_sell_rule_fields_carry_their_types() {
        assert_eq!(
            Field::lookup(Scope::Holding, "holding.fall_from_peak_percent"),
            FieldLookup::Found(Field::HoldingFallFromPeakPercent)
        );
        assert_eq!(Field::HoldingFallFromPeakPercent.ty(), Type::Number);
        assert_eq!(
            Field::lookup(Scope::Holding, "holding.reason_broken"),
            FieldLookup::Found(Field::HoldingReasonBroken)
        );
        assert_eq!(Field::HoldingReasonBroken.ty(), Type::Boolean);
    }
}
