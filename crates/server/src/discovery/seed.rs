//! The seed universe: OMX Helsinki's large names, the major UCITS funds a
//! Finnish buyer can hold, and the one OP fund resolved by ISIN. The list is a
//! starting point; the owner grows it through the ordinary instrument lookup.

use jiff::Timestamp;
use saffron_core::instrument::InstrumentKind;
use saffron_db::{
    discovery, instruments,
    instruments::{NewInstrument, NewListing},
    settings, time,
};

use crate::{
    error::{ApiError, ApiResult},
    state::AppState,
};

/// The setting that records the seed was written, so a name the owner removes
/// from the universe is not put back at the next start.
const SEEDED: &str = "discovery.seeded";
/// Where Yahoo lists the seeded symbols.
const YAHOO: &str = "yahoo";

/// One seeded instrument.
struct Seed {
    kind: InstrumentKind,
    name: &'static str,
    /// The ISIN, when a published figure was verified; matched on when present.
    isin: Option<&'static str>,
    symbol: &'static str,
    exchange: Option<&'static str>,
    timezone: Option<&'static str>,
    /// Held prices are quoted in this currency.
    currency: &'static str,
    /// Set only when the default classification would be wrong.
    asset_class: Option<&'static str>,
    region: Option<&'static str>,
    /// The total expense ratio in percent, when a published figure is known.
    fee_percent: Option<&'static str>,
}

/// The seed list. Every ISIN and fee is a published figure; an instrument that
/// moves or closes is the owner's to correct or remove.
const SEED: &[Seed] = &[
    // OMX Helsinki's large names. Their ISINs are not seeded: the symbol names
    // them, and a stock without an ISIN still resolves through its listing.
    stock("NOKIA.HE", "Nokia Oyj"),
    stock("NDA-FI.HE", "Nordea Bank Abp"),
    stock("SAMPO.HE", "Sampo Oyj"),
    stock("KNEBV.HE", "Kone Oyj"),
    stock("NESTE.HE", "Neste Oyj"),
    stock("FORTUM.HE", "Fortum Oyj"),
    stock("UPM.HE", "UPM-Kymmene Oyj"),
    stock("STERV.HE", "Stora Enso Oyj"),
    stock("METSO.HE", "Metso Oyj"),
    stock("WRT1V.HE", "Wartsila Oyj Abp"),
    stock("KESKOB.HE", "Kesko Oyj"),
    stock("ELISA.HE", "Elisa Oyj"),
    stock("TELIA1.HE", "Telia Company Ab"),
    stock("CGCBV.HE", "Cargotec Oyj"),
    stock("KCR.HE", "Konecranes Oyj"),
    stock("ORNBV.HE", "Orion Oyj"),
    stock("VALMT.HE", "Valmet Oyj"),
    stock("HUH1V.HE", "Huhtamaki Oyj"),
    stock("TYRES.HE", "Nokian Renkaat Oyj"),
    stock("MANTA.HE", "Mandatum Oyj"),
    stock("KALMAR.HE", "Kalmar Oyj"),
    // Major UCITS funds, listed on Xetra and quoted in EUR.
    fund(
        "EUNL.DE",
        "iShares Core MSCI World UCITS ETF USD (Acc)",
        "IE00B4L5Y983",
        "global",
        "0.2",
    ),
    fund(
        "SXR8.DE",
        "iShares Core S&P 500 UCITS ETF USD (Acc)",
        "IE00B5BMR087",
        "north_america",
        "0.07",
    ),
    fund(
        "IS3N.DE",
        "iShares Core MSCI Emerging Markets IMI UCITS ETF (Acc)",
        "IE00BKM4GZ66",
        "emerging",
        "0.18",
    ),
    fund(
        "EUNK.DE",
        "iShares Core MSCI Europe UCITS ETF EUR (Acc)",
        "IE00B4K48X80",
        "europe",
        "0.12",
    ),
    fund(
        "EXS1.DE",
        "iShares Core DAX UCITS ETF (DE)",
        "DE0005933931",
        "europe",
        "0.16",
    ),
    fund(
        "XDWD.DE",
        "Xtrackers MSCI World UCITS ETF 1C",
        "IE00BJ0KDQ92",
        "global",
        "0.19",
    ),
    fund(
        "VWCE.DE",
        "Vanguard FTSE All-World UCITS ETF (Acc)",
        "IE00BK5BQT80",
        "global",
        "0.22",
    ),
    fund(
        "SXRV.DE",
        "iShares NASDAQ 100 UCITS ETF USD (Acc)",
        "IE00B53SZB19",
        "north_america",
        "0.33",
    ),
    fund(
        "VGEU.DE",
        "Vanguard FTSE Developed Europe UCITS ETF (Dist)",
        "IE00B945VV12",
        "europe",
        "0.1",
    ),
    Seed {
        kind: InstrumentKind::Etf,
        name: "iShares Core Global Aggregate Bond UCITS ETF EUR Hedged (Acc)",
        isin: Some("IE00BDBRDM35"),
        symbol: "EUNA.DE",
        exchange: Some("Xetra"),
        timezone: Some("Europe/Berlin"),
        currency: "EUR",
        asset_class: Some("bond"),
        region: Some("global"),
        fee_percent: Some("0.1"),
    },
    // The only OP fund resolved by ISIN: OP funds appear on Yahoo as `0P...F`
    // symbols, so a lookup starts from the ISIN.
    Seed {
        kind: InstrumentKind::Fund,
        name: "OP-Suomi Indeksi B",
        isin: Some("FI4000315700"),
        symbol: "0P0001DHRJ.F",
        exchange: None,
        timezone: None,
        currency: "EUR",
        asset_class: Some("equity"),
        region: Some("europe"),
        fee_percent: None,
    },
];

/// A Helsinki stock seed.
const fn stock(symbol: &'static str, name: &'static str) -> Seed {
    Seed {
        kind: InstrumentKind::Stock,
        name,
        isin: None,
        symbol,
        exchange: Some("Helsinki"),
        timezone: Some("Europe/Helsinki"),
        currency: "EUR",
        asset_class: None,
        region: None,
        fee_percent: None,
    }
}

/// A Xetra fund seed.
const fn fund(
    symbol: &'static str,
    name: &'static str,
    isin: &'static str,
    region: &'static str,
    fee_percent: &'static str,
) -> Seed {
    Seed {
        kind: InstrumentKind::Etf,
        name,
        isin: Some(isin),
        symbol,
        exchange: Some("Xetra"),
        timezone: Some("Europe/Berlin"),
        currency: "EUR",
        asset_class: None,
        region: Some(region),
        fee_percent: Some(fee_percent),
    }
}

/// Writes the seed universe once per installation, so an existing database gains
/// it too. Returns how many instruments joined the universe.
pub async fn ensure(state: &AppState) -> ApiResult<usize> {
    if settings::get(&state.pool, SEEDED).await?.is_some() {
        return Ok(0);
    }
    let now = state.clock.now();
    let mut added = 0;
    for seed in SEED {
        let id = match known(state, seed).await? {
            Some(id) => id,
            None => create(state, seed, now).await?,
        };
        // A stored classification always wins; the seed fills a field an
        // earlier lookup left empty.
        classify(state, id, seed).await?;
        let stamp = time::to_text(now);
        if discovery::universe_add(&state.pool, id, seed.fee_percent, &stamp).await? {
            added += 1;
        }
    }
    settings::set(&state.pool, SEEDED, &time::to_text(now)).await?;
    Ok(added)
}

/// The instrument an installation already holds for `seed`: matched on its ISIN
/// when the seed knows one, and on its listing either way, because an instrument
/// added from a ticker lookup has the listing but no ISIN.
async fn known(state: &AppState, seed: &Seed) -> ApiResult<Option<i64>> {
    if let Some(isin) = seed.isin
        && let Some(id) = instruments::id_by_isin(&state.pool, isin).await?
    {
        return Ok(Some(id));
    }
    instruments::id_by_listing(&state.pool, YAHOO, seed.symbol)
        .await
        .map_err(ApiError::from)
}

/// Creates the seed's instrument and its listing.
async fn create(state: &AppState, seed: &Seed, now: Timestamp) -> ApiResult<i64> {
    let created = instruments::create(
        &state.pool,
        NewInstrument {
            kind: seed.kind,
            name: seed.name,
            isin: seed.isin,
            currency: seed.currency,
        },
        NewListing {
            provider: YAHOO,
            symbol: seed.symbol,
            exchange: seed.exchange,
            currency: seed.currency,
            timezone: seed.timezone,
        },
        now,
    )
    .await;
    let id = match created {
        Ok(id) => id,
        // A parallel start may have stored the listing first; that is not a
        // reason to refuse to boot the installation.
        Err(error) if saffron_db::is_unique_violation(&error) => {
            instruments::id_by_listing(&state.pool, YAHOO, seed.symbol)
                .await?
                .ok_or_else(|| {
                    ApiError::internal(format!("cannot seed {}: {error}", seed.symbol))
                })?
        }
        Err(error) => {
            return Err(ApiError::internal(format!(
                "cannot seed {}: {error}",
                seed.symbol
            )));
        }
    };
    Ok(id)
}

/// Fills the classification the seed knows, leaving a value the owner set.
async fn classify(state: &AppState, id: i64, seed: &Seed) -> ApiResult<()> {
    let Some(stored) = instruments::get(&state.pool, id).await? else {
        return Ok(());
    };
    let Some(region) = stored.region.as_deref().or(seed.region) else {
        return Ok(());
    };
    let class = stored
        .asset_class
        .clone()
        .or_else(|| seed.asset_class.map(str::to_owned))
        .unwrap_or_else(|| crate::performance::default_asset_class(seed.kind).to_owned());
    if stored.asset_class.as_deref() != Some(class.as_str())
        || stored.region.as_deref() != Some(region)
    {
        instruments::set_classification(&state.pool, id, &class, region).await?;
    }
    Ok(())
}
