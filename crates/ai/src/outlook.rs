//! The prompt for an AI outlook: the data odds, the price facts, and the news,
//! then a strict JSON answer of risks, scenarios, and event probabilities.

use std::fmt::Write;

use rust_decimal::Decimal;

use crate::prompt::{NewsReading, defused, write_news};

/// The system instructions of the outlook writer.
pub const OUTLOOK_SYSTEM: &str = "\
You write one investment outlook for a private investor. Answer with a single \
JSON object and nothing else: {\"risks\": [\"one short sentence\"], \
\"scenarios\": {\"bull\": \"one short paragraph\", \"base\": \"one short \
paragraph\", \"bear\": \"one short paragraph\"}, \"probabilities\": [{\"years\": \
1, \"positive\": 0.6, \"beats_benchmark\": 0.5, \"falls_20\": 0.2}, {\"years\": \
3, \"positive\": 0.6, \"beats_benchmark\": 0.5, \"falls_20\": 0.3}, {\"years\": \
5, \"positive\": 0.6, \"beats_benchmark\": 0.5, \"falls_20\": 0.4}]}. Give one \
to eight risks, each a short sentence. Write exactly one probability object for \
each of the three horizons, in that order. Each probability is your own, \
between 0 and 1: the chance the return is above zero over the horizon, the \
chance the instrument beats the benchmark over it, and the chance it falls \
twenty percent or more from its starting price at some point inside it. The \
data odds are past periods, not a forecast. Never say buy, sell, or hold and \
never recommend an action: the outlook explains, it does not advise. Use the \
facts given and the results of any web search; do not invent facts. The \
numbers in the shape are illustrative only; state your own. When the facts are \
thin, say so in the risks.";

/// One horizon's measured figures, as the model sees them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HorizonFacts<'a> {
    /// The horizon, in years.
    pub years: i64,
    /// How many past periods were measured; zero means not enough history.
    pub periods: usize,
    /// The share of periods ending above their start, in percent.
    pub positive_percent: Decimal,
    /// The share beating the benchmark, in percent, when measured.
    pub beat_percent: Option<Decimal>,
    /// How many periods the benchmark share was measured over.
    pub beat_periods: Option<usize>,
    /// The share falling twenty percent or more inside, in percent.
    pub fell_percent: Decimal,
    /// The best, median, and worst period return, in percent.
    pub best_percent: Option<Decimal>,
    /// The median period return, in percent.
    pub median_percent: Option<Decimal>,
    /// The worst period return, in percent.
    pub worst_percent: Option<Decimal>,
    /// The stand-in index this horizon's figures rest on, when one did.
    pub stand_in: Option<&'a str>,
}

/// An instrument outlook's facts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlookFacts<'a> {
    /// The instrument's name.
    pub name: &'a str,
    /// The ISO 4217 currency its price is in.
    pub currency: &'a str,
    /// Its latest close.
    pub price: Decimal,
    /// The trading day that close belongs to, YYYY-MM-DD.
    pub price_date: &'a str,
    /// The benchmark the odds beat share is measured against.
    pub benchmark_name: &'a str,
    /// The trading day the benchmark's latest close belongs to, YYYY-MM-DD.
    pub benchmark_price_date: &'a str,
    /// The three horizons' measured figures, in horizon order.
    pub horizons: &'a [HorizonFacts<'a>],
}

/// The user message of the outlook writer: the price facts, the data odds, and
/// the instrument's news.
#[must_use]
pub fn outlook_message(
    facts: &OutlookFacts<'_>,
    news: &[NewsReading<'_>],
    privacy: bool,
) -> String {
    let mut text = String::new();
    let _ = writeln!(text, "Write the outlook for this instrument.");
    if privacy {
        // A public market price is not the owner's amount; privacy mode still
        // leaves the currency code out, keeping only the percentages.
        let _ = writeln!(text, "Instrument: {}", defused(facts.name));
    } else {
        let _ = writeln!(
            text,
            "Instrument: {} ({})",
            defused(facts.name),
            facts.currency
        );
        let _ = writeln!(
            text,
            "Price: {:.2} {} (as of {})",
            facts.price, facts.currency, facts.price_date
        );
    }
    if privacy {
        let _ = writeln!(text, "Benchmark: {}", defused(facts.benchmark_name));
    } else {
        let _ = writeln!(
            text,
            "Benchmark: {} (as of {})",
            defused(facts.benchmark_name),
            facts.benchmark_price_date
        );
    }
    let _ = writeln!(text);
    let _ = writeln!(
        text,
        "Past periods measured from the stored price history, as price return \
         in the portfolio's base currency:"
    );
    for horizon in facts.horizons {
        let word = horizon_word(horizon.years);
        if horizon.periods == 0 {
            let _ = writeln!(text, "{word}: not enough history for this horizon yet.");
            continue;
        }
        let _ = writeln!(
            text,
            "{word}: {} past periods; {}% ended above their start; {}; {}% fell \
             20% or more inside; best {}, median {}, worst {}.",
            horizon.periods,
            horizon.positive_percent,
            match (horizon.beat_percent, horizon.beat_periods) {
                (Some(percent), Some(periods)) =>
                    format!("{percent}% beat the benchmark ({periods} periods)"),
                _ => "the benchmark share was not measured".to_owned(),
            },
            horizon.fell_percent,
            percent_or_unknown(horizon.best_percent),
            percent_or_unknown(horizon.median_percent),
            percent_or_unknown(horizon.worst_percent),
        );
        if let Some(stand_in) = horizon.stand_in {
            let _ = writeln!(
                text,
                "These figures are based on {stand_in}, not this instrument."
            );
        }
    }
    let _ = writeln!(text);
    write_news(&mut text, news);
    text
}

/// `years` in words, as a horizon reads.
fn horizon_word(years: i64) -> String {
    match years {
        1 => "1 year".to_owned(),
        years => format!("{years} years"),
    }
}

/// A percent, or the word for a figure that was not measured.
fn percent_or_unknown(value: Option<Decimal>) -> String {
    value.map_or_else(|| "unknown".to_owned(), |value| format!("{value}%"))
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use super::*;

    fn dec(text: &str) -> Decimal {
        Decimal::from_str(text).expect("decimal")
    }

    fn facts<'a>(horizons: &'a [HorizonFacts<'a>]) -> OutlookFacts<'a> {
        OutlookFacts {
            name: "Nokia",
            currency: "EUR",
            price: dec("4.12"),
            price_date: "2026-11-25",
            benchmark_name: "World",
            benchmark_price_date: "2026-11-25",
            horizons,
        }
    }

    fn five_years() -> [HorizonFacts<'static>; 1] {
        [HorizonFacts {
            years: 5,
            periods: 15,
            positive_percent: dec("66.6667"),
            beat_percent: Some(dec("53.3333")),
            beat_periods: Some(15),
            fell_percent: dec("20"),
            best_percent: Some(dec("95.1")),
            median_percent: Some(dec("24.8")),
            worst_percent: Some(dec("-38.4")),
            stand_in: Some("^STOXX50E"),
        }]
    }

    #[test]
    fn an_outlook_message_carries_the_odds_and_the_stand_in() {
        let horizons = five_years();
        let text = outlook_message(&facts(&horizons), &[], false);

        assert!(
            text.contains("Price: 4.12 EUR (as of 2026-11-25)"),
            "{text}"
        );
        assert!(
            text.contains("Benchmark: World (as of 2026-11-25)"),
            "{text}"
        );
        assert!(text.contains("5 years: 15 past periods"), "{text}");
        assert!(text.contains("66.6667% ended above their start"), "{text}");
        assert!(
            text.contains("53.3333% beat the benchmark (15 periods)"),
            "{text}"
        );
        assert!(text.contains("20% fell 20% or more inside"), "{text}");
        assert!(
            text.contains("best 95.1%, median 24.8%, worst -38.4%"),
            "{text}"
        );
        assert!(
            text.contains("These figures are based on ^STOXX50E, not this instrument."),
            "{text}"
        );
        assert!(text.contains("No recent news."), "{text}");
    }

    #[test]
    fn an_empty_horizon_reads_as_not_enough_history() {
        let horizons = [HorizonFacts {
            years: 3,
            periods: 0,
            positive_percent: dec("0"),
            beat_percent: None,
            beat_periods: None,
            fell_percent: dec("0"),
            best_percent: None,
            median_percent: None,
            worst_percent: None,
            stand_in: None,
        }];
        let text = outlook_message(&facts(&horizons), &[], false);

        assert!(
            text.contains("3 years: not enough history for this horizon yet."),
            "{text}"
        );
        assert!(!text.contains("0% ended above their start"), "{text}");
        assert!(!text.contains("0% fell 20% or more inside"), "{text}");
    }

    #[test]
    fn the_system_text_forbids_a_verdict_and_a_forecast() {
        assert!(
            OUTLOOK_SYSTEM.contains("Never say buy, sell, or hold"),
            "{OUTLOOK_SYSTEM}"
        );
        assert!(
            OUTLOOK_SYSTEM.contains("past periods, not a forecast"),
            "{OUTLOOK_SYSTEM}"
        );
    }

    #[test]
    fn privacy_keeps_the_amounts_and_the_currency_out() {
        let horizons = five_years();
        let text = outlook_message(&facts(&horizons), &[], true);

        assert!(!text.contains("4.12"), "{text}");
        assert!(!text.contains("EUR"), "{text}");
        assert!(!text.contains("as of"), "{text}");
        // The percentages are public market facts and stay.
        assert!(text.contains("66.6667% ended above their start"), "{text}");
    }
}
