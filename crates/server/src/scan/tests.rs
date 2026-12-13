//! The scan's matching and its tag rules.

use super::holdings::{Held, matched_by};
use super::model::{Search, search_choice};
use super::reading;

fn held(name: &str, percent: &str, regions: &[&str], sectors: &[&str]) -> Held {
    Held {
        instrument_id: 1,
        name: name.to_owned(),
        value: "55".to_owned(),
        percent: percent.to_owned(),
        regions: regions.iter().map(|key| (*key).to_owned()).collect(),
        sectors: sectors.iter().map(|key| (*key).to_owned()).collect(),
        currencies: vec!["eur".to_owned()],
    }
}

fn event(regions: &[&str], sectors: &[&str], currencies: &[&str]) -> reading::Event {
    reading::Event {
        headline: "A headline".to_owned(),
        detail: "A detail".to_owned(),
        regions: regions.iter().map(|key| (*key).to_owned()).collect(),
        sectors: sectors.iter().map(|key| (*key).to_owned()).collect(),
        currencies: currencies.iter().map(|key| (*key).to_owned()).collect(),
        severity: "medium".to_owned(),
    }
}

#[test]
fn an_event_matches_a_holding_by_its_own_keys() {
    let holdings = vec![held("Nokia", "12.5", &["europe"], &["technology"])];

    let hits = matched_by(&holdings, &event(&["europe"], &[], &[]));
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].percent, "12.5");

    assert_eq!(
        matched_by(&holdings, &event(&["asia"], &[], &[])),
        Vec::new()
    );
    assert_eq!(
        matched_by(&holdings, &event(&[], &["technology"], &[])).len(),
        1
    );
    assert_eq!(matched_by(&holdings, &event(&[], &[], &["eur"])).len(), 1);
}

#[test]
fn the_search_choice_prefers_the_provider_then_exa() {
    assert_eq!(search_choice(true, true), Search::Native);
    assert_eq!(search_choice(true, false), Search::Native);
    assert_eq!(search_choice(false, true), Search::Exa);
    assert_eq!(search_choice(false, false), Search::None);
}
