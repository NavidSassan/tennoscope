//! The Orders page's Economy section (F13): the sell list, liquidity, the trade ledger and rivens.
//!
//! Everything here is assembled from what the caller hands in plus what the core already holds
//! (the saved collection, the daily prices, catalog ducats). Two inputs belong to other features
//! and are explicit so this view never guesses them:
//! - `reserved`, F4's allocation of held copies to pending items. Without it nothing can honestly
//!   be called spare, so the sell section says it waits for the completion engine.
//! - The planner file's settings, ledger and rivens (F3). `None` means the file is not open here;
//!   the view then shows the defaults and says they are not saved.
//!
//! It never reaches the network: market answers come from the on-disk quote cache, with their age.

use std::collections::BTreeMap;

use economy::{
    CacheAge, EconomyMode, Holding, MarketQuoteCache, OwnedRiven, RivenPrice, SellList, Trade,
    TradeLine, price_riven, sell_list,
};
use serde::Serialize;
use warframe_domain::Category;

use crate::{AppCore, AppError};

/// What the Economy section needs from outside the core.
pub struct EconomyInputs<'a> {
    /// F4's `SetsReport::reserved()`: held copies per path that some pending item needs.
    pub reserved: Option<&'a BTreeMap<String, u32>>,
    /// The stored G4 setting; `None` when the planner file is not open.
    pub mode: Option<EconomyMode>,
    pub plat_per_run: Option<f64>,
    /// Trades already in the planner file's ledger; `None` when it is not open.
    pub stored_trades: Option<&'a [Trade]>,
    /// Trades read from this session's EE.log and not yet stored.
    pub session_trades: &'a [Trade],
    /// The account's rivens from the latest sync; `None` when unknown.
    pub rivens: Option<&'a [OwnedRiven]>,
    pub quotes: &'a MarketQuoteCache,
    pub now_unix: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SellState {
    Ready,
    /// F4's allocation was not provided.
    WaitingForCompletion,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct RowLiquidity {
    pub monthly_trades: Option<u32>,
    pub months_to_sell: Option<f64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SellSection {
    pub state: SellState,
    pub list: Option<SellList>,
    /// Keyed by the row's path.
    pub liquidity: BTreeMap<String, RowLiquidity>,
}

#[derive(Clone, Debug, Serialize)]
pub struct NamedLine {
    pub path: String,
    /// The catalog's name, or `None` when the catalog is not loaded.
    pub name: Option<String>,
    pub quantity: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct LedgerRow {
    pub key: String,
    pub observed_unix: i64,
    pub offered: Vec<NamedLine>,
    pub received: Vec<NamedLine>,
    pub platinum_delta: i64,
    /// Read this session and not yet in the planner file.
    pub unsaved: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct LedgerSection {
    /// Whether the planner file's ledger was read.
    pub stored: bool,
    /// Newest first.
    pub trades: Vec<LedgerRow>,
}

#[derive(Clone, Debug, Serialize)]
pub struct RivenSection {
    /// Whether the account's rivens are known at all.
    pub known: bool,
    pub rows: Vec<RivenPrice>,
}

#[derive(Clone, Debug, Serialize)]
pub struct EconomyFreshness {
    /// The daily dump the prices come from.
    pub prices_dump: Option<String>,
    /// The oldest market answer the section shows.
    pub quotes: Option<CacheAge>,
}

#[derive(Clone, Debug, Serialize)]
pub struct EconomyView {
    pub mode: EconomyMode,
    pub settings_stored: bool,
    pub plat_per_run: Option<f64>,
    pub sell: SellSection,
    pub ledger: LedgerSection,
    pub rivens: RivenSection,
    pub freshness: EconomyFreshness,
}

impl AppCore {
    pub fn economy_view(&self, inputs: &EconomyInputs<'_>) -> Result<EconomyView, AppError> {
        let mode = inputs.mode.unwrap_or_default();
        let collection = self.store.load_collection()?;
        let price = |name: &str| {
            self.prices
                .as_ref()
                .and_then(|prices| prices.price_for(name))
        };
        let monthly = |name: &str| {
            self.prices
                .as_ref()
                .and_then(|prices| prices.monthly_trades(name))
        };

        let sell = match inputs.reserved {
            None => SellSection {
                state: SellState::WaitingForCompletion,
                list: None,
                liquidity: BTreeMap::new(),
            },
            Some(reserved) => {
                let holdings: Vec<Holding> = collection
                    .entries()
                    .filter(|entry| {
                        entry.item.category == Category::PrimePart && entry.quantity > 0
                    })
                    .map(|entry| Holding {
                        path: entry.item.id.catalog_path().to_owned(),
                        name: entry.item.name.clone(),
                        quantity: entry.quantity,
                    })
                    .collect();
                let ducats = |path: &str| self.ducats.as_ref().and_then(|table| table.get(path));
                let list = sell_list(
                    &holdings,
                    reserved,
                    &ducats,
                    &|holding| price(&holding.name),
                    mode,
                );
                let liquidity = list
                    .rows
                    .iter()
                    .map(|row| {
                        let trades = monthly(&row.name);
                        let liquidity = economy::Liquidity::new(&row.path, row.spare, None, trades);
                        (
                            row.path.clone(),
                            RowLiquidity {
                                monthly_trades: trades,
                                months_to_sell: liquidity.months_to_sell,
                            },
                        )
                    })
                    .collect();
                SellSection {
                    state: SellState::Ready,
                    list: Some(list),
                    liquidity,
                }
            }
        };

        // The saved collection's own name first (it is what the player holds), then the catalog's.
        let held_names: BTreeMap<&str, &str> = collection
            .entries()
            .map(|entry| (entry.item.id.catalog_path(), entry.item.name.as_str()))
            .collect();
        let name_of = |path: &str| {
            if let Some(name) = held_names.get(path) {
                return Some((*name).to_owned());
            }
            self.mastery_catalog
                .as_ref()
                .and_then(|catalog| catalog.resolve(path))
                .map(|metadata| metadata.name().to_owned())
        };
        let lines = |lines: &[TradeLine]| {
            lines
                .iter()
                .map(|line| NamedLine {
                    path: line.path.clone(),
                    name: name_of(&line.path),
                    quantity: line.quantity,
                })
                .collect()
        };
        let stored = inputs.stored_trades.unwrap_or_default();
        let mut trades: Vec<LedgerRow> = stored
            .iter()
            .map(|trade| (trade, false))
            .chain(
                inputs
                    .session_trades
                    .iter()
                    .filter(|trade| !stored.iter().any(|kept| kept.key == trade.key))
                    .map(|trade| (trade, true)),
            )
            .map(|(trade, unsaved)| LedgerRow {
                key: trade.key.clone(),
                observed_unix: trade.observed_unix,
                offered: lines(&trade.offered),
                received: lines(&trade.received),
                platinum_delta: trade.platinum_delta,
                unsaved,
            })
            .collect();
        trades.sort_by(|a, b| {
            b.observed_unix
                .cmp(&a.observed_unix)
                .then(b.key.cmp(&a.key))
        });

        let riven_catalog = inputs.quotes.riven_catalog(inputs.now_unix);
        let no_catalog = economy::RivenCatalog::default();
        let rivens = RivenSection {
            known: inputs.rivens.is_some(),
            rows: inputs
                .rivens
                .unwrap_or_default()
                .iter()
                .map(|riven| {
                    let catalog = riven_catalog.map(|(catalog, _)| catalog);
                    let slug = riven
                        .compat
                        .as_deref()
                        .and_then(|path| catalog?.weapon(path))
                        .map(|weapon| weapon.slug.clone());
                    let auctions = slug
                        .as_deref()
                        .and_then(|slug| inputs.quotes.auctions(slug, inputs.now_unix))
                        .map(|(auctions, _)| auctions);
                    // A veiled riven trades under its own `(Veiled)` listing in the daily dump.
                    let daily = name_of(&riven.path).and_then(|name| {
                        if riven.veiled() {
                            price(&format!("{name} (Veiled)"))
                        } else {
                            price(&name)
                        }
                    });
                    price_riven(riven, catalog.unwrap_or(&no_catalog), auctions, daily)
                })
                .collect(),
        };

        Ok(EconomyView {
            mode,
            settings_stored: inputs.mode.is_some(),
            plat_per_run: inputs.plat_per_run,
            sell,
            ledger: LedgerSection {
                stored: inputs.stored_trades.is_some(),
                trades,
            },
            rivens,
            freshness: EconomyFreshness {
                prices_dump: self
                    .prices
                    .as_ref()
                    .map(|prices| prices.dump_date().to_owned()),
                quotes: inputs.quotes.oldest(inputs.now_unix),
            },
        })
    }
}
