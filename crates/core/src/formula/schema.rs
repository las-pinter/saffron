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
        match name {
            "abs" => Some(Self::Abs),
            "min" => Some(Self::Min),
            "max" => Some(Self::Max),
            "round" => Some(Self::Round),
            "portfolio.asset_class_weight" => Some(Self::AssetClassWeight),
            "portfolio.region_weight" => Some(Self::RegionWeight),
            "portfolio.asset_class_drift" => Some(Self::AssetClassDrift),
            "portfolio.region_drift" => Some(Self::RegionDrift),
            "portfolio.max_weight" => Some(Self::MaxWeight),
            "portfolio.top_weight" => Some(Self::TopWeight),
            _ => None,
        }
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
