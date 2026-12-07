//! The sell list: spare Prime parts no goal needs, and whether each is worth more as plat or ducats.
//!
//! Ported from plan.py's sell and ducat list (`plan.py:753-783`, verdict at `plan.py:1303`). Two
//! differences, both from the spec rather than taste:
//! - Copies are matched by path only. plan.py falls back to a display-name count for parts outside
//!   every part group; on the eyes database those 123 parts are fully spare either way.
//! - The verdict follows the selected [`EconomyMode`] (G4). `Both` is plan.py's rule unchanged.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::{DUCATS_PER_PLAT, EconomyMode};

/// One Prime part row of the inventory, keyed by its base path (no `#rank`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Holding {
    pub path: String,
    pub name: String,
    pub quantity: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    /// List it on warframe.market.
    Sell,
    /// Trade it in at the Ducat Kiosk for Baro.
    Ducats,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SellRow {
    pub path: String,
    pub name: String,
    pub spare: u32,
    /// Plat for one copy.
    pub platinum: Option<u32>,
    /// Ducats for one copy.
    pub ducats: Option<u32>,
    pub ducats_per_plat: Option<f64>,
    pub verdict: Verdict,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SellList {
    pub mode: EconomyMode,
    pub rows: Vec<SellRow>,
    /// Every spare copy at its plat price, which is plan.py's headline figure.
    pub total_platinum: u64,
    /// Every spare copy at its ducat value.
    pub total_ducats: u64,
    /// What following the verdicts yields: plat from the `Sell` rows only.
    pub yield_platinum: u64,
    /// And ducats from the `Ducats` rows only.
    pub yield_ducats: u64,
}

/// The spare copies of every held Prime part, with a verdict each.
///
/// `reserved` is F4's allocation (`SetsReport::reserved`): held copies some pending item needs,
/// keyed by path. `ducats` answers for a catalog path and `price` for a holding, so the caller
/// decides how a holding meets the daily price table.
pub fn sell_list(
    holdings: &[Holding],
    reserved: &BTreeMap<String, u32>,
    ducats: &dyn Fn(&str) -> Option<u32>,
    price: &dyn Fn(&Holding) -> Option<u32>,
    mode: EconomyMode,
) -> SellList {
    // One row per path, as plan.py's `seen_sell` keeps one per base id.
    let mut merged: BTreeMap<&str, Holding> = BTreeMap::new();
    for holding in holdings {
        merged
            .entry(holding.path.as_str())
            .and_modify(|seen| seen.quantity += holding.quantity)
            .or_insert_with(|| holding.clone());
    }

    let mut rows: Vec<SellRow> = merged
        .into_values()
        .filter_map(|holding| {
            let kept = reserved.get(&holding.path).copied().unwrap_or(0);
            let spare = holding
                .quantity
                .checked_sub(kept)
                .filter(|spare| *spare > 0)?;
            let platinum = price(&holding);
            let ducats = part_ducats(&holding.path, ducats);
            let ducats_per_plat = match (ducats, platinum) {
                (Some(ducats), Some(platinum)) if platinum > 0 => {
                    Some(f64::from(ducats) / f64::from(platinum))
                }
                _ => None,
            };
            Some(SellRow {
                verdict: verdict(mode, platinum, ducats, ducats_per_plat),
                path: holding.path,
                name: holding.name,
                spare,
                platinum,
                ducats,
                ducats_per_plat,
            })
        })
        .collect();

    let value = |unit: Option<u32>, spare: u32| u64::from(unit.unwrap_or(0)) * u64::from(spare);
    rows.sort_by(|a, b| {
        let key = |row: &SellRow| match mode {
            EconomyMode::Ducats => value(row.ducats, row.spare),
            EconomyMode::Both | EconomyMode::Platinum => value(row.platinum, row.spare),
        };
        key(b)
            .cmp(&key(a))
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.path.cmp(&b.path))
    });

    let sum = |pick: &dyn Fn(&SellRow) -> u64| rows.iter().map(pick).sum::<u64>();
    SellList {
        mode,
        total_platinum: sum(&|row| value(row.platinum, row.spare)),
        total_ducats: sum(&|row| value(row.ducats, row.spare)),
        yield_platinum: sum(&|row| match row.verdict {
            Verdict::Sell => value(row.platinum, row.spare),
            Verdict::Ducats => 0,
        }),
        yield_ducats: sum(&|row| match row.verdict {
            Verdict::Ducats => value(row.ducats, row.spare),
            Verdict::Sell => 0,
        }),
        rows,
    }
}

/// A part's ducats, read off the built component when the held row is its blueprint.
///
/// WFCD publishes ducats on a recipe's component entries, and a held Prime blueprint is keyed by
/// the `…Blueprint` path while its component is the `…Component` one (`plan.py:774`).
fn part_ducats(path: &str, ducats: &dyn Fn(&str) -> Option<u32>) -> Option<u32> {
    let own = ducats(path).filter(|ducats| *ducats > 0);
    if own.is_some() {
        return own;
    }
    let component = format!("{}Component", path.strip_suffix("Blueprint")?);
    ducats(&component).filter(|ducats| *ducats > 0)
}

fn verdict(
    mode: EconomyMode,
    platinum: Option<u32>,
    ducats: Option<u32>,
    ducats_per_plat: Option<f64>,
) -> Verdict {
    let priced = platinum.is_some_and(|platinum| platinum > 0);
    match mode {
        // plan.py:1303: the kiosk when ducats beat plat ten to one, or when there is no plat price.
        EconomyMode::Both => {
            if ducats_per_plat.is_some_and(|ratio| ratio >= DUCATS_PER_PLAT)
                || (ducats.is_some() && !priced)
            {
                Verdict::Ducats
            } else {
                Verdict::Sell
            }
        }
        EconomyMode::Platinum if ducats.is_some() && !priced => Verdict::Ducats,
        EconomyMode::Platinum => Verdict::Sell,
        EconomyMode::Ducats if ducats.is_some() => Verdict::Ducats,
        EconomyMode::Ducats => Verdict::Sell,
    }
}
