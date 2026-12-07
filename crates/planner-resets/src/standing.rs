//! Standing per syndicate: the room left below the rank's cap, the daily standing left, the
//! standing a full day would waste, and what to spend on.
//!
//! The rank caps and daily-limit bins come from warframe-public-export-plus `ExportSyndicates`
//! (titles' `maxStanding`, rank 0 capped at rank 1's `minStanding`, Simaris at 125,000: OpenWF
//! `syndicateStandingHelper.ts`). The daily cap itself is 16,000 + 500 × MR
//! (OpenWF `inventoryController.ts:95`), but the inventory already carries what is *left* per bin.

use std::collections::BTreeMap;

use serde::Serialize;
use warframe_domain::AccountProgress;

use crate::input::{Account, Needs, item_key};
use crate::time::daily_reset_start;

/// Cephalon Simaris has no titles; OpenWF caps his standing here.
pub const LIBRARY_MAX_STANDING: i64 = 125_000;
pub const RELIC_PACK: &str = "/Lotus/StoreItems/Types/BoosterPacks/RandomSyndicateProjectionPack";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SyndicateMeta {
    pub tag: String,
    /// The `DailyAffiliation*` inventory key for its bin; `None` for uncapped syndicates.
    pub daily_key: Option<String>,
    /// Kahl and the Nightcap journal count weekly missions, not standing.
    pub counts_missions: bool,
    pub titles: Vec<Title>,
    pub favours: Vec<Favour>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Title {
    pub level: i32,
    pub min_standing: i64,
    pub max_standing: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Favour {
    pub path: String,
    pub standing_cost: i64,
    pub credits_cost: u64,
    pub required_level: i32,
}

impl SyndicateMeta {
    /// The most standing a rank can hold; `None` for a rank the export doesn't list.
    pub fn rank_max(&self, rank: i32) -> Option<i64> {
        if self.titles.is_empty() {
            return Some(LIBRARY_MAX_STANDING);
        }
        if rank == 0 {
            return self
                .titles
                .iter()
                .find(|t| t.level == 1)
                .map(|t| t.min_standing);
        }
        self.titles
            .iter()
            .find(|t| t.level == rank)
            .map(|t| t.max_standing)
    }

    /// The least standing a rank holds: spending can't take the balance below it. Standing is
    /// cumulative, so at rank 5 (from 240,000) a balance of 245,000 has 5,000 to spend.
    pub fn rank_floor(&self, rank: i32) -> Option<i64> {
        if self.titles.is_empty() || rank == 0 {
            return Some(0);
        }
        self.titles
            .iter()
            .find(|t| t.level == rank)
            .map(|t| t.min_standing)
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SpendReason {
    /// The planner wants this item.
    Needed,
    /// A mod not held.
    MissingMod,
    /// Relic packs turn any standing into relics.
    RelicPack,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Spend {
    pub path: String,
    pub name: String,
    pub standing: i64,
    pub credits: u64,
    /// `None` when it also costs credits and the credit balance is unknown.
    pub affordable: Option<bool>,
    pub reason: SpendReason,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SyndicateReport {
    pub tag: String,
    pub name: String,
    /// `None` when the inventory's title was unreadable. Daily cap progress is independent.
    pub rank: Option<i32>,
    pub standing: i64,
    pub rank_max: Option<i64>,
    /// Standing that still fits below the rank's cap.
    pub room: Option<i64>,
    /// Standing above the rank's floor, the part that can be spent.
    pub spendable: Option<i64>,
    /// The `DailyAffiliation*` key: syndicates on one key share one daily cap.
    pub daily_key: Option<String>,
    /// Standing left today on that key; `None` when unknown, uncapped, or synced before today's
    /// reset (the bin has refilled since).
    pub daily_left: Option<i64>,
    pub daily_earned: Option<i64>,
    pub daily_cap: Option<i64>,
    /// Standing a full day's earning would lose to the rank cap.
    pub waste: Option<i64>,
    pub spend: Vec<Spend>,
}

const MAX_SPEND: usize = 5;

/// One report per standing syndicate, wasting ones first. Opposed factions are shown for
/// recovery and daily progress, but cannot spend standing.
pub fn standing_report(
    account: &Account,
    metas: &BTreeMap<String, SyndicateMeta>,
    needs: &Needs,
    names: &BTreeMap<String, String>,
    now: i64,
) -> Vec<SyndicateReport> {
    let Some(syndicates) = &account.syndicates else {
        return Vec::new();
    };
    let synced_today = account
        .synced_at
        .is_some_and(|t| t >= daily_reset_start(now));
    let progress = AccountProgress {
        mastery_rank: account.mastery_rank,
        daily_standing_left: account.daily_standing_left.clone(),
        ..AccountProgress::default()
    };
    let mut out = Vec::new();
    for s in syndicates {
        let meta = metas.get(&s.tag);
        let daily_key = warframe_domain::daily_limit_bin(&s.tag)
            .or_else(|| meta.and_then(|m| m.daily_key.as_deref()));
        if daily_key == Some("DailyAffiliationKahl") || meta.is_some_and(|m| m.counts_missions) {
            continue;
        }
        let rank = s.title;
        let opposed = rank.is_some_and(|r| r < 0) || s.standing < 0;
        let rank_max = rank.and_then(|r| meta?.rank_max(r));
        let room = rank_max.map(|max| (max - s.standing).max(0));
        let spendable = if opposed {
            Some(0)
        } else {
            rank.and_then(|r| meta?.rank_floor(r))
                .map(|floor| (s.standing - floor).max(0))
        };
        let daily_left = daily_key
            .filter(|_| synced_today)
            .and_then(|key| account.daily_standing_left.as_ref()?.get(key).copied());
        let daily_cap = daily_key.and_then(|_| progress.daily_standing_cap());
        let daily_earned = if synced_today {
            progress.standing_earned_today(&s.tag)
        } else {
            None
        };
        let waste = match (room, daily_left) {
            (Some(room), Some(left)) if !opposed && left > room => Some(left - room),
            _ => None,
        };
        let spend = match (meta, rank, spendable) {
            (Some(meta), Some(r), Some(budget))
                if !opposed && (waste.is_some() || room == Some(0)) =>
            {
                spend_options(account, meta, r, budget, needs, names)
            }
            _ => Vec::new(),
        };
        out.push(SyndicateReport {
            tag: s.tag.clone(),
            name: syndicate_name(&s.tag),
            rank,
            standing: s.standing,
            rank_max,
            room,
            spendable,
            daily_key: daily_key.map(str::to_owned),
            daily_left,
            daily_earned,
            daily_cap,
            waste,
            spend,
        });
    }
    out.sort_by(|a, b| {
        b.waste
            .unwrap_or(-1)
            .cmp(&a.waste.unwrap_or(-1))
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

fn spend_options(
    account: &Account,
    meta: &SyndicateMeta,
    rank: i32,
    budget: i64,
    needs: &Needs,
    names: &BTreeMap<String, String>,
) -> Vec<Spend> {
    let mut out: Vec<Spend> = meta
        .favours
        .iter()
        .filter(|f| f.required_level <= rank && f.standing_cost <= budget && f.standing_cost > 0)
        .filter_map(|f| {
            let affordable = match (f.credits_cost, account.credits) {
                (0, _) => Some(true),
                (cost, Some(held)) => Some(cost <= held),
                (_, None) => None,
            };
            if affordable == Some(false) {
                return None;
            }
            let key = item_key(&f.path);
            let reason = if needs.wants(&f.path) {
                SpendReason::Needed
            } else if is_mod(&key) && account.held(&key) == 0 {
                SpendReason::MissingMod
            } else if f.path == RELIC_PACK {
                SpendReason::RelicPack
            } else {
                return None;
            };
            Some(Spend {
                path: key,
                name: crate::display_name(names, &f.path),
                standing: f.standing_cost,
                credits: f.credits_cost,
                affordable,
                reason,
            })
        })
        .collect();
    out.sort_by(|a, b| a.reason.cmp(&b.reason).then_with(|| a.name.cmp(&b.name)));
    out.truncate(MAX_SPEND);
    out
}

fn is_mod(path: &str) -> bool {
    path.starts_with("/Lotus/Upgrades/Mods/") || path.ends_with("AugmentCard")
}

/// "SteelMeridianSyndicate" -> "Steel Meridian". The few tags whose game name differs are
/// spelled out.
pub fn syndicate_name(tag: &str) -> String {
    let known = match tag {
        "ArbitersSyndicate" => "Arbiters of Hexis",
        "LibrarySyndicate" => "Cephalon Simaris",
        "CetusSyndicate" => "Ostrons",
        "SolarisSyndicate" => "Solaris United",
        "VentKidsSyndicate" => "Ventkids",
        "VoxSyndicate" => "Vox Solaris",
        "EntratiLabSyndicate" => "Cavia",
        "HexSyndicate" => "The Hex",
        "ZarimanSyndicate" => "The Holdfasts",
        "QuillsSyndicate" => "The Quills",
        "ConclaveSyndicate" => "Conclave",
        "PerrinSyndicate" => "The Perrin Sequence",
        _ => "",
    };
    if !known.is_empty() {
        return known.to_owned();
    }
    let base = tag.strip_suffix("Syndicate").unwrap_or(tag);
    crate::display_name(&BTreeMap::new(), base)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Standing;

    const NOW: i64 = 1_796_596_149; // 2026-12-06 22:29:09 UTC

    fn normal(tag: &str) -> SyndicateMeta {
        let ladder = [
            (5, 240_000, 372_000),
            (4, 141_000, 240_000),
            (3, 71_000, 141_000),
            (2, 27_000, 71_000),
            (1, 5_000, 27_000),
            (-1, -27_000, -5_000),
        ];
        SyndicateMeta {
            tag: tag.to_owned(),
            daily_key: Some("DailyAffiliation".to_owned()),
            counts_missions: false,
            titles: ladder
                .iter()
                .map(|&(level, min_standing, max_standing)| Title {
                    level,
                    min_standing,
                    max_standing,
                })
                .collect(),
            favours: vec![
                favour(RELIC_PACK, 20_000, 0, 2),
                favour(
                    "/Lotus/StoreItems/Upgrades/Mods/Syndicate/HekMod",
                    25_000,
                    0,
                    4,
                ),
                favour(
                    "/Lotus/StoreItems/Powersuits/Ember/FireBallAugmentCard",
                    25_000,
                    0,
                    5,
                ),
                favour(
                    "/Lotus/StoreItems/Types/Recipes/Weapons/WeaponParts/ArchCannonStock",
                    20_000,
                    50_000,
                    2,
                ),
                favour(
                    "/Lotus/StoreItems/Upgrades/Skins/Sigils/SyndicateSigilSteelMeridianA",
                    1_000,
                    0,
                    1,
                ),
            ],
        }
    }

    fn favour(path: &str, cost: i64, credits: u64, level: i32) -> Favour {
        Favour {
            path: path.to_owned(),
            standing_cost: cost,
            credits_cost: credits,
            required_level: level,
        }
    }

    fn standing(tag: &str, standing: i64, title: Option<i32>) -> Standing {
        Standing {
            tag: tag.to_owned(),
            standing,
            title,
        }
    }

    fn account(standing: Vec<Standing>, left: i64) -> Account {
        let mut a = Account {
            synced_at: Some(NOW - 600),
            mastery_rank: Some(20),
            credits: Some(1_000_000),
            syndicates: Some(standing),
            daily_standing_left: Some(BTreeMap::from([("DailyAffiliation".to_owned(), left)])),
            ..Account::default()
        };
        a.items
            .insert("/Lotus/Upgrades/Mods/Syndicate/HekMod".to_owned(), 1);
        a
    }

    fn metas() -> BTreeMap<String, SyndicateMeta> {
        [
            "SteelMeridianSyndicate",
            "NewLokaSyndicate",
            "RedVeilSyndicate",
        ]
        .iter()
        .map(|t| (t.to_string(), normal(t)))
        .collect()
    }

    fn needs_stock() -> Needs {
        let mut needs = Needs::default();
        needs
            .items
            .insert("/Lotus/Types/Recipes/Weapons/WeaponParts/ArchCannonStock".to_owned());
        needs
    }

    #[test]
    fn rank_caps_and_floors_follow_the_title_ladder() {
        let m = normal("X");
        assert_eq!((m.rank_max(0), m.rank_floor(0)), (Some(5_000), Some(0)));
        assert_eq!(
            (m.rank_max(2), m.rank_floor(2)),
            (Some(71_000), Some(27_000))
        );
        assert_eq!(
            (m.rank_max(5), m.rank_floor(5)),
            (Some(372_000), Some(240_000))
        );
        assert_eq!((m.rank_max(6), m.rank_floor(6)), (None, None));
        let simaris = SyndicateMeta {
            titles: vec![],
            ..normal("LibrarySyndicate")
        };
        assert_eq!(
            (simaris.rank_max(0), simaris.rank_floor(0)),
            (Some(LIBRARY_MAX_STANDING), Some(0))
        );
    }

    #[test]
    fn a_capped_syndicate_reports_its_waste_and_what_to_spend_it_on() {
        let a = account(
            vec![
                standing("SteelMeridianSyndicate", 360_000, Some(5)),
                standing("NewLokaSyndicate", 30_000, Some(2)),
                standing("RedVeilSyndicate", -20_000, Some(-1)),
            ],
            20_000,
        );
        let r = standing_report(&a, &metas(), &needs_stock(), &BTreeMap::new(), NOW);
        assert_eq!(r.len(), 3);
        let sm = &r[0];
        assert_eq!(sm.tag, "SteelMeridianSyndicate");
        assert_eq!((sm.daily_earned, sm.daily_cap), (Some(6_000), Some(26_000)));
        assert_eq!(
            (sm.room, sm.spendable, sm.daily_left, sm.waste),
            (Some(12_000), Some(120_000), Some(20_000), Some(8_000))
        );
        let reasons: Vec<_> = sm
            .spend
            .iter()
            .map(|s| (s.reason, s.path.as_str(), s.affordable))
            .collect();
        assert_eq!(
            reasons,
            vec![
                (
                    SpendReason::Needed,
                    "/Lotus/Types/Recipes/Weapons/WeaponParts/ArchCannonStock",
                    Some(true)
                ),
                (
                    SpendReason::MissingMod,
                    "/Lotus/Powersuits/Ember/FireBallAugmentCard",
                    Some(true)
                ),
                (
                    SpendReason::RelicPack,
                    "/Lotus/Types/BoosterPacks/RandomSyndicateProjectionPack",
                    Some(true)
                ),
            ],
            "held mods and cosmetics are not offered"
        );
        let nl = &r[1];
        assert_eq!((nl.room, nl.waste), (Some(41_000), None));
        assert!(nl.spend.is_empty(), "nothing to spend while the day fits");
        let veil = &r[2];
        assert_eq!((veil.rank, veil.standing), (Some(-1), -20_000));
        assert_eq!((veil.spendable, veil.waste), (Some(0), None));
        assert!(veil.spend.is_empty());
        assert_eq!(
            (veil.daily_earned, veil.daily_cap),
            (Some(6_000), Some(26_000))
        );
    }

    #[test]
    fn only_standing_above_the_rank_floor_can_be_spent() {
        // Rank 5 starts at 240,000: at 245,000 only 5,000 is spendable, not a 20,000 pack.
        let a = account(
            vec![standing("SteelMeridianSyndicate", 245_000, Some(5))],
            200_000,
        );
        let r = standing_report(&a, &metas(), &needs_stock(), &BTreeMap::new(), NOW);
        assert_eq!(r[0].spendable, Some(5_000));
        assert_eq!(
            r[0].spend.iter().map(|s| s.standing).collect::<Vec<_>>(),
            Vec::<i64>::new(),
            "the sigil is a cosmetic"
        );
    }

    #[test]
    fn unknown_credits_leave_affordability_unknown() {
        let mut a = account(
            vec![standing("SteelMeridianSyndicate", 372_000, Some(5))],
            20_000,
        );
        a.credits = None;
        let r = standing_report(&a, &metas(), &needs_stock(), &BTreeMap::new(), NOW);
        let stock = r[0]
            .spend
            .iter()
            .find(|s| s.reason == SpendReason::Needed)
            .unwrap();
        assert_eq!(stock.affordable, None);
        a.credits = Some(10_000);
        let r = standing_report(&a, &metas(), &needs_stock(), &BTreeMap::new(), NOW);
        assert!(
            r[0].spend.iter().all(|s| s.reason != SpendReason::Needed),
            "50,000 credits are not held"
        );
    }

    #[test]
    fn an_unreadable_rank_stays_unknown() {
        let a = account(vec![standing("NewLokaSyndicate", 30_000, None)], 20_000);
        let r = standing_report(&a, &metas(), &needs_stock(), &BTreeMap::new(), NOW);
        assert_eq!(
            (r[0].rank, r[0].room, r[0].spendable, r[0].waste),
            (None, None, None, None)
        );
        assert!(r[0].spend.is_empty());
    }

    #[test]
    fn daily_standing_from_before_todays_reset_is_unknown() {
        let mut a = account(
            vec![standing("SteelMeridianSyndicate", 360_000, Some(5))],
            20_000,
        );
        a.synced_at = Some(daily_reset_start(NOW) - 1);
        let r = standing_report(&a, &metas(), &needs_stock(), &BTreeMap::new(), NOW);
        assert_eq!(
            (r[0].daily_left, r[0].waste, r[0].room),
            (None, None, Some(12_000))
        );
        assert_eq!((r[0].daily_earned, r[0].daily_cap), (None, Some(26_000)));
    }

    #[test]
    fn unknown_syndicates_give_an_empty_report() {
        assert!(
            standing_report(
                &Account::default(),
                &metas(),
                &Needs::default(),
                &BTreeMap::new(),
                NOW
            )
            .is_empty()
        );
    }

    #[test]
    fn the_account_can_show_standing_even_without_vendor_reference_data() {
        let a = account(
            vec![standing("RedVeilSyndicate", -20_000, Some(-1))],
            21_000,
        );
        let r = standing_report(
            &a,
            &BTreeMap::new(),
            &Needs::default(),
            &BTreeMap::new(),
            NOW,
        );
        assert_eq!(
            (r[0].daily_earned, r[0].daily_cap, r[0].rank_max),
            (Some(5_000), Some(26_000), None)
        );
    }

    #[test]
    fn syndicate_names_read_like_the_game() {
        assert_eq!(syndicate_name("SteelMeridianSyndicate"), "Steel Meridian");
        assert_eq!(syndicate_name("CephalonSudaSyndicate"), "Cephalon Suda");
        assert_eq!(syndicate_name("CetusSyndicate"), "Ostrons");
    }
}
