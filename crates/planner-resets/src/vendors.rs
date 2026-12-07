//! Rotating vendors and their 9-week forecast.
//!
//! - Teshin: the live feed carries his whole rotation, so this week is live and the rest is the
//!   feed's own order continued (derived).
//! - The Circuit: the live feed has only this week's choices. The cycles (11 weeks normal,
//!   9 weeks Steel Path) and their anchor dates come from the wiki at runtime; this week's live
//!   choices pin the cycle when the two disagree.
//! - Ergo Glast: nothing in the live feed. His Tenet stock comes from the export and the 4-day
//!   reroll from the wiki's countdown; the progenitor bonuses are unknown. All derived.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::Provenance;
use warframe_domain::Tier;

use crate::input::{Needs, Offer, World};
use crate::time::{WEEK, next_on_cycle, weekly_reset_start};

pub const FORECAST_WEEKS: usize = 9;

/// One rotating table: row `k` is active `k` weeks after `anchor` (mod the row count).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CycleTable {
    pub anchor: i64,
    pub weeks: Vec<Vec<String>>,
}

impl CycleTable {
    fn row_at(&self, t: i64) -> Option<usize> {
        let n = i64::try_from(self.weeks.len()).ok().filter(|&n| n > 0)?;
        usize::try_from((t - self.anchor).div_euclid(WEEK).rem_euclid(n)).ok()
    }

    fn find(&self, live: &[String]) -> Option<usize> {
        let want: Vec<String> = live.iter().map(|s| norm(s)).collect();
        self.weeks.iter().position(|row| {
            let mut got: Vec<String> = row.iter().map(|s| norm(s)).collect();
            let mut want = want.clone();
            got.sort();
            want.sort();
            got == want
        })
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CircuitTables {
    pub normal: CycleTable,
    pub steel_path: CycleTable,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GlastTimer {
    pub anchor: i64,
    pub period: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct VendorItem {
    pub path: String,
    pub name: String,
    pub cost: u64,
    pub currency: String,
    pub wanted: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct TeshinWeek {
    pub starts: i64,
    pub offer: Offer,
    pub provenance: Provenance,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Choice {
    pub name: String,
    pub wanted: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CircuitWeek {
    pub starts: i64,
    pub normal: Vec<Choice>,
    pub normal_provenance: Provenance,
    pub steel_path: Vec<Choice>,
    pub steel_path_provenance: Provenance,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct GlastStock {
    pub items: Vec<VendorItem>,
    pub next_reroll: Option<i64>,
    /// Forecast times through nine weeks from now; the resulting bonuses are unknown.
    pub rerolls: Option<Vec<i64>>,
    /// Always derived: the live feed doesn't carry Glast.
    pub provenance: Provenance,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct VendorForecast {
    pub teshin: Vec<TeshinWeek>,
    pub circuit: Vec<CircuitWeek>,
    pub glast: Option<GlastStock>,
}

/// Whole weeks from the reset week of `observed` to the reset week of `now`; `None` if `observed`
/// lies in the future.
fn weeks_since(observed: i64, now: i64) -> Option<usize> {
    let d = (weekly_reset_start(now) - weekly_reset_start(observed)) / WEEK;
    usize::try_from(d).ok()
}

/// Teshin's rotation continued from the feed. The feed's entry is live only inside its own
/// window; a cached one from an earlier week still pins the cycle, shifted by the weeks since.
pub fn teshin_forecast(world: &World, now: i64) -> Vec<TeshinWeek> {
    let Some(sp) = &world.steel_path else {
        return Vec::new();
    };
    let Some(current) = &sp.current else {
        return Vec::new();
    };
    let Some(elapsed) = weeks_since(sp.activation, now) else {
        return Vec::new();
    };
    let live_now = elapsed == 0 && now < sp.expiry;
    let week = weekly_reset_start(now);
    let Some(i) = sp.rotation.iter().position(|o| o == current) else {
        return if live_now {
            vec![TeshinWeek {
                starts: week,
                offer: current.clone(),
                provenance: Provenance::Live,
            }]
        } else {
            Vec::new()
        };
    };
    (0..FORECAST_WEEKS)
        .map(|k| TeshinWeek {
            starts: week + k as i64 * WEEK,
            offer: sp.rotation[(i + elapsed + k) % sp.rotation.len()].clone(),
            provenance: if k == 0 && live_now {
                Provenance::Live
            } else {
                Provenance::Derived
            },
        })
        .collect()
}

/// `wanted` answers for one choice of one tier.
pub fn circuit_forecast(
    world: &World,
    tables: Option<&CircuitTables>,
    wanted: &dyn Fn(Tier, &str) -> bool,
    now: i64,
) -> Vec<CircuitWeek> {
    let week = weekly_reset_start(now);
    // The choices carry no window of their own: they belong to the week the feed was read in.
    let observed = world
        .circuit
        .as_ref()
        .zip(world.observed_at.and_then(|t| weeks_since(t, now)));
    let column = |tier: Tier, k: usize| -> (Vec<Choice>, Provenance) {
        let choices = |names: &[String]| -> Vec<Choice> {
            names
                .iter()
                .map(|n| Choice {
                    name: n.clone(),
                    wanted: wanted(tier, n),
                })
                .collect()
        };
        let live = observed.and_then(|(c, elapsed)| {
            let l = match tier {
                Tier::Normal => &c.normal,
                Tier::SteelPath => &c.steel_path,
            };
            (!l.is_empty()).then_some((l, elapsed))
        });
        if k == 0
            && let Some((l, 0)) = live
        {
            return (choices(l), Provenance::Live);
        }
        let table = tables.map(|t| match tier {
            Tier::Normal => &t.normal,
            Tier::SteelPath => &t.steel_path,
        });
        let Some(table) = table.filter(|t| !t.weeks.is_empty()) else {
            return (Vec::new(), Provenance::Unknown);
        };
        // An observed week pins the cycle; the wiki's anchor is only the fallback.
        let base = live
            .and_then(|(l, elapsed)| table.find(l).map(|row| row + elapsed))
            .or_else(|| table.row_at(week));
        match base {
            Some(b) => (
                choices(&table.weeks[(b + k) % table.weeks.len()]),
                Provenance::Derived,
            ),
            None => (Vec::new(), Provenance::Unknown),
        }
    };
    (0..FORECAST_WEEKS)
        .map(|k| {
            let (normal, normal_provenance) = column(Tier::Normal, k);
            let (steel_path, steel_path_provenance) = column(Tier::SteelPath, k);
            CircuitWeek {
                starts: week + k as i64 * WEEK,
                normal,
                normal_provenance,
                steel_path,
                steel_path_provenance,
            }
        })
        .collect()
}

pub fn glast_stock(
    items: Vec<VendorItem>,
    timer: Option<&GlastTimer>,
    now: i64,
) -> Option<GlastStock> {
    if items.is_empty() {
        return None;
    }
    let timer = timer.filter(|t| t.period > 0);
    let next_reroll = timer.map(|t| next_on_cycle(t.anchor, t.period, now + 1));
    let rerolls = next_reroll.zip(timer).map(|(first, timer)| {
        std::iter::successors(Some(first), |last| last.checked_add(timer.period))
            .take_while(|&at| at <= now + FORECAST_WEEKS as i64 * WEEK)
            .collect()
    });
    Some(GlastStock {
        items,
        next_reroll,
        rerolls,
        provenance: Provenance::Derived,
    })
}

/// Circuit choices are bare names ("DualHex"); the wiki's are "Dual
/// Toxocyst Incarnon Genesis". Both reduce to the same key.
pub fn norm(name: &str) -> String {
    let lower = name.to_lowercase().replace('&', "and");
    let lower = lower.strip_suffix(" incarnon genesis").unwrap_or(&lower);
    lower.chars().filter(char::is_ascii_alphanumeric).collect()
}

fn key(name: &str) -> String {
    name.to_lowercase()
        .replace('&', "and")
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect()
}

/// Is a Circuit choice something the planner wants? Each choice is resolved to one catalog path
/// and matched by path, never by name:
/// - Steel Path: the one item named "<choice> Incarnon Genesis" (the adapter, not the weapon).
/// - Normal: the one Warframe (`/Lotus/Powersuits/`) whose name is exactly the choice. Its part
///   blueprints join once F1's recipe graph reaches this crate.
///
/// A choice that resolves to no path, or to more than one, matches nothing.
pub fn circuit_matcher(
    needs: &Needs,
    names: &BTreeMap<String, String>,
) -> impl Fn(Tier, &str) -> bool + use<> {
    let mut by_key: BTreeMap<(Tier, String), Vec<String>> = BTreeMap::new();
    for (path, name) in names {
        let k = key(name);
        if let Some(base) = k.strip_suffix("incarnongenesis").filter(|b| !b.is_empty()) {
            by_key
                .entry((Tier::SteelPath, base.to_owned()))
                .or_default()
                .push(path.clone());
        } else if path.starts_with("/Lotus/Powersuits/") {
            by_key
                .entry((Tier::Normal, k))
                .or_default()
                .push(path.clone());
        }
    }
    let wanted: BTreeMap<(Tier, String), bool> = by_key
        .into_iter()
        .filter_map(|(k, paths)| match paths.as_slice() {
            [one] => Some((k, needs.wants(one))),
            _ => None,
        })
        .collect();
    move |tier: Tier, choice: &str| wanted.get(&(tier, key(choice))).copied().unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{CircuitChoices, SteelPath};

    const NOW: i64 = 1_796_596_149; // Sunday 2026-12-06 22:29:09 UTC
    const THIS_MONDAY: i64 = 1_795_996_800;

    fn offer(name: &str, cost: u64) -> Offer {
        Offer {
            name: name.into(),
            cost,
        }
    }

    fn strings(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    /// Invented tables: three normal rows and two Steel Path rows. Row k is active k weeks after
    /// the anchor, so with this anchor row 1 is this week's.
    fn tables() -> CircuitTables {
        let anchor = THIS_MONDAY - 10 * WEEK; // 10 mod 3 = 1, 10 mod 2 = 0
        CircuitTables {
            normal: CycleTable {
                anchor,
                weeks: vec![
                    strings(&["Ana", "Bo"]),
                    strings(&["Cid", "Dee"]),
                    strings(&["Eve", "Fay"]),
                ],
            },
            steel_path: CycleTable {
                anchor,
                weeks: vec![strings(&["Gun", "Hex"]), strings(&["Ion", "Jab"])],
            },
        }
    }

    fn steel_path(activation: i64) -> World {
        let rotation = vec![
            offer("One", 10),
            offer("Two", 20),
            offer("Three", 30),
            offer("Four", 40),
        ];
        World {
            steel_path: Some(SteelPath {
                activation,
                expiry: activation + WEEK - 1,
                current: Some(offer("Three", 30)),
                rotation,
            }),
            ..World::default()
        }
    }

    #[test]
    fn teshin_continues_the_feeds_rotation_and_marks_only_this_week_live() {
        let f = teshin_forecast(&steel_path(THIS_MONDAY), NOW);
        assert_eq!(f.len(), FORECAST_WEEKS);
        assert_eq!(
            (f[0].offer.name.as_str(), f[0].provenance, f[0].starts),
            ("Three", Provenance::Live, THIS_MONDAY)
        );
        assert_eq!(f[1].offer.name, "Four");
        assert_eq!(f[2].offer.name, "One", "wraps around");
        assert!(f[1..].iter().all(|w| w.provenance == Provenance::Derived));
    }

    #[test]
    fn a_cached_teshin_week_is_shifted_and_never_live() {
        // The cache is from last week: "Three" was last week's, so this week is "Four".
        let f = teshin_forecast(&steel_path(THIS_MONDAY - WEEK), NOW);
        assert_eq!(
            (f[0].offer.name.as_str(), f[0].provenance),
            ("Four", Provenance::Derived)
        );
        // On Monday 00:30 the entry that expired at Sunday 23:59:59 is not live either.
        let f = teshin_forecast(&steel_path(THIS_MONDAY), THIS_MONDAY + WEEK + 1800);
        assert_eq!(
            (f[0].offer.name.as_str(), f[0].provenance),
            ("Four", Provenance::Derived)
        );
    }

    #[test]
    fn the_table_anchor_alone_gives_this_weeks_row() {
        let f = circuit_forecast(&World::default(), Some(&tables()), &|_, _| false, NOW);
        let names = |c: &[Choice]| c.iter().map(|c| c.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&f[0].normal), ["Cid", "Dee"]);
        assert_eq!(names(&f[0].steel_path), ["Gun", "Hex"]);
        assert_eq!(f[0].normal_provenance, Provenance::Derived);
        assert_eq!(names(&f[2].normal), ["Ana", "Bo"], "3-week cycle wraps");
        assert_eq!(names(&f[1].steel_path), ["Ion", "Jab"]);
    }

    fn observed(at: i64) -> World {
        World {
            observed_at: Some(at),
            circuit: Some(CircuitChoices {
                normal: strings(&["Fay", "Eve"]),
                steel_path: strings(&["Ion", "Jab"]),
            }),
            ..World::default()
        }
    }

    #[test]
    fn this_weeks_observed_choices_are_live_and_pin_a_wrong_anchor() {
        let wants = |tier: Tier, n: &str| tier == Tier::Normal && n == "Ana";
        let f = circuit_forecast(&observed(NOW - 60), Some(&tables()), &wants, NOW);
        assert_eq!(f[0].normal_provenance, Provenance::Live);
        assert_eq!(
            f[1].normal[0],
            Choice {
                name: "Ana".into(),
                wanted: true
            }
        );
        assert_eq!(f[1].normal_provenance, Provenance::Derived);
        assert_eq!(f[1].steel_path[0].name, "Gun");
    }

    #[test]
    fn choices_observed_last_week_are_shifted_and_not_live() {
        let f = circuit_forecast(
            &observed(THIS_MONDAY - 3600),
            Some(&tables()),
            &|_, _| false,
            NOW,
        );
        assert_eq!(f[0].normal_provenance, Provenance::Derived);
        assert_eq!(
            f[0].normal[0].name, "Ana",
            "the row after last week's Eve/Fay"
        );
        // Without tables, last week's choices say nothing about this week.
        let f = circuit_forecast(&observed(THIS_MONDAY - 3600), None, &|_, _| false, NOW);
        assert_eq!(
            (f[0].normal.len(), f[0].normal_provenance),
            (0, Provenance::Unknown)
        );
        // Choices without an observation time are never live.
        let mut w = observed(NOW);
        w.observed_at = None;
        let f = circuit_forecast(&w, None, &|_, _| false, NOW);
        assert_eq!(f[0].normal_provenance, Provenance::Unknown);
    }

    #[test]
    fn glast_forecasts_reroll_dates_but_not_bonuses() {
        let item = VendorItem {
            path: "/Lotus/Weapons/Test/Blade".into(),
            name: "Blade".into(),
            cost: 7,
            currency: "Keys".into(),
            wanted: false,
        };
        let timer = GlastTimer {
            anchor: 1_000_000_000,
            period: 3 * 86_400,
        };
        let g = glast_stock(vec![item], Some(&timer), 1_000_000_000 + 86_400).unwrap();
        assert_eq!(
            (g.provenance, g.next_reroll),
            (Provenance::Derived, Some(1_000_000_000 + 3 * 86_400))
        );
        let rerolls = g.rerolls.as_ref().unwrap();
        assert_eq!(rerolls.len(), 21);
        assert_eq!(rerolls[1], 1_000_000_000 + 6 * 86_400);
        assert_eq!(rerolls[20], 1_000_000_000 + 63 * 86_400);
        assert!(
            glast_stock(g.items.clone(), None, NOW)
                .unwrap()
                .rerolls
                .is_none()
        );
        // Exactly on a reroll, the next one is a whole period later.
        let g = glast_stock(g.items, Some(&timer), 1_000_000_000 + 3 * 86_400).unwrap();
        assert_eq!(g.next_reroll, Some(1_000_000_000 + 6 * 86_400));
        assert!(glast_stock(Vec::new(), Some(&timer), NOW).is_none());
    }

    #[test]
    fn circuit_choices_match_by_resolved_path_only() {
        let mut names = BTreeMap::new();
        for (p, n) in [
            ("/Lotus/Powersuits/Test/Ana", "Ana"),
            ("/Lotus/Powersuits/Test/AnaPrime", "Ana Prime"),
            ("/Lotus/Upgrades/Mods/Test/AnaStomp", "Ana Stomp"),
            ("/Lotus/Weapons/Test/Gun", "Gun"),
            (
                "/Lotus/Upgrades/Evolution/GunIncarnon",
                "Gun Incarnon Genesis",
            ),
            (
                "/Lotus/Upgrades/Evolution/DualHexIncarnon",
                "Dual Hex Incarnon Genesis",
            ),
            ("/Lotus/Powersuits/Test/Bo", "Bo"),
            ("/Lotus/Powersuits/Other/Bo", "Bo"),
        ] {
            names.insert(p.to_owned(), n.to_owned());
        }
        let wants = |paths: &[&str]| {
            let mut needs = Needs::default();
            needs.items.extend(paths.iter().map(|p| p.to_string()));
            circuit_matcher(&needs, &names)
        };
        let m = wants(&[
            "/Lotus/Weapons/Test/Gun",
            "/Lotus/Upgrades/Mods/Test/AnaStomp",
            "/Lotus/Powersuits/Test/AnaPrime",
        ]);
        assert!(
            !m(Tier::SteelPath, "Gun"),
            "needing the weapon is not needing its adapter"
        );
        assert!(
            !m(Tier::Normal, "Ana"),
            "a mod or the Prime is not the frame"
        );
        let m = wants(&[
            "/Lotus/Upgrades/Evolution/GunIncarnon",
            "/Lotus/Upgrades/Evolution/DualHexIncarnon",
            "/Lotus/Powersuits/Test/Ana",
            "/Lotus/Powersuits/Test/Bo",
        ]);
        assert!(m(Tier::SteelPath, "Gun"));
        assert!(
            m(Tier::SteelPath, "DualHex"),
            "the feed's spacing-free name"
        );
        assert!(m(Tier::Normal, "Ana"));
        assert!(
            !m(Tier::Normal, "Bo"),
            "two frames named Bo: ambiguous, unmatched"
        );
        assert!(!m(Tier::Normal, "Gun"), "tiers don't mix");
    }
}
