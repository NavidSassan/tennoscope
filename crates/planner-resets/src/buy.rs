//! "Buy now with what you hold": items the planner wants that a vendor sells right now, priced
//! in a currency the account holds. Syndicate offerings are in `standing`; this covers the
//! currency vendors: Baro (ducats), Varzia (Aya for relics, Regal Aya otherwise), Teshin's
//! permanent stock (Steel Essence), Arbitration Honors (Vitus Essence) and Ergo Glast (Corrupted
//! Holokeys).

use serde::Serialize;

use crate::Provenance;
use crate::input::{
    AYA, Account, DUCATS, HOLOKEYS, Needs, STEEL_ESSENCE, Trader, VITUS, World, item_key,
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Currency {
    Ducats,
    Aya,
    RegalAya,
    SteelEssence,
    Holokeys,
    Vitus,
}

impl Currency {
    pub fn held(self, account: &Account) -> Option<u64> {
        match self {
            Self::Ducats => Some(account.held(DUCATS)),
            Self::Aya => Some(account.held(AYA)),
            Self::RegalAya => account.regal_aya,
            Self::SteelEssence => Some(account.held(STEEL_ESSENCE)),
            Self::Holokeys => Some(account.held(HOLOKEYS)),
            Self::Vitus => Some(account.held(VITUS)),
        }
    }
}

impl Currency {
    /// The currency's internal path. Regal Aya is an account counter, not an item.
    pub fn path(self) -> Option<&'static str> {
        match self {
            Self::Ducats => Some(DUCATS),
            Self::Aya => Some(AYA),
            Self::RegalAya => None,
            Self::SteelEssence => Some(STEEL_ESSENCE),
            Self::Holokeys => Some(HOLOKEYS),
            Self::Vitus => Some(VITUS),
        }
    }
}

/// Display names for the vendor currencies F14 tracks, by internal path. F6 shows its vendor
/// routes with these.
pub fn currency_display(path: &str) -> Option<&'static str> {
    Some(match path {
        DUCATS => "Orokin Ducats",
        AYA => "Aya",
        STEEL_ESSENCE => "Steel Essence",
        HOLOKEYS => "Corrupted Holokeys",
        VITUS => "Vitus Essence",
        _ => return None,
    })
}

/// One vendor offer, in the shape of F1's `item_graph::Source::Vendor { vendor, currency, cost,
/// availability }` plus the item it sells, for `graph.add_offer(item, source)`. Teshin's weekly
/// rotating item is not here: the live feed names it without a path.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct VendorOffer {
    /// Internal path, `/StoreItems/` removed.
    pub item: String,
    pub vendor: String,
    /// The currency's internal path; None when it has none F14 knows.
    pub currency: Option<String>,
    /// None when the price can't be known, never 0.
    pub cost: Option<u32>,
    pub availability: Availability,
}

/// F1's `item_graph::Availability`, the two values F14's vendors use.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum Availability {
    /// Teshin's and Arbitration Honors' permanent stock.
    Always,
    /// Ergo Glast: the five Tenet weapons stay, but the progenitor bonus each one comes with
    /// rerolls every four days, so what a purchase gives depends on when it's made.
    Rotating,
}

pub fn vendor_offers(
    teshin: &[StockItem],
    arbitration: &[StockItem],
    glast: &[StockItem],
) -> Vec<VendorOffer> {
    [
        ("Teshin", teshin, Availability::Always),
        ("Arbitration Honors", arbitration, Availability::Always),
        ("Ergo Glast", glast, Availability::Rotating),
    ]
    .into_iter()
    .flat_map(|(vendor, stock, availability)| {
        stock.iter().map(move |s| VendorOffer {
            item: item_key(&s.path),
            vendor: vendor.to_owned(),
            currency: s.currency.path().map(str::to_owned),
            // A cost past u32 or of 0 is not a real price; unknown rather than truncated.
            cost: u32::try_from(s.cost).ok().filter(|&c| c > 0),
            availability,
        })
    })
    .collect()
}

/// A vendor's stock line from the export, already path-keyed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StockItem {
    pub path: String,
    pub cost: u64,
    pub currency: Currency,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct BuyNow {
    pub vendor: &'static str,
    pub path: String,
    pub name: String,
    pub cost: u64,
    pub currency: Currency,
    /// `None` when the currency count is unknown.
    pub held: Option<u64>,
    pub affordable: Option<bool>,
    pub credits: Option<u64>,
    /// When the offer ends; `None` for permanent stock.
    pub until: Option<i64>,
    pub provenance: Provenance,
}

pub struct Stock<'a> {
    pub teshin: &'a [StockItem],
    pub glast: &'a [StockItem],
    pub arbitration: &'a [StockItem],
}

pub fn buy_now(
    account: &Account,
    world: &World,
    stock: &Stock<'_>,
    needs: &Needs,
    names: &std::collections::BTreeMap<String, String>,
    now: i64,
) -> Vec<BuyNow> {
    let mut out = Vec::new();
    let mut add = |vendor, path: &str, cost, currency: Currency, credits, until, provenance| {
        if !needs.wants(path) {
            return;
        }
        let held = currency.held(account);
        // Both balances must cover it; either one unknown leaves the answer unknown.
        let enough_currency = held.map(|h| h >= cost);
        let enough_credits = match credits {
            None | Some(0) => Some(true),
            Some(c) => account.credits.map(|held| held >= c),
        };
        let affordable = match (enough_currency, enough_credits) {
            (Some(false), _) | (_, Some(false)) => Some(false),
            (Some(true), Some(true)) => Some(true),
            _ => None,
        };
        out.push(BuyNow {
            vendor,
            path: item_key(path),
            name: crate::display_name(names, path),
            cost,
            currency,
            held,
            affordable,
            credits,
            until,
            provenance,
        });
    };
    let open = |t: &Option<Trader>| {
        t.as_ref()
            .filter(|t| t.activation <= now && now < t.expiry)
            .cloned()
    };
    if let Some(baro) = open(&world.baro) {
        for i in &baro.items {
            if let Some(price) = i.price {
                add(
                    "Baro Ki'Teer",
                    &i.path,
                    price,
                    Currency::Ducats,
                    i.credits,
                    Some(baro.expiry),
                    Provenance::Live,
                );
            }
        }
    }
    if let Some(varzia) = open(&world.varzia) {
        for i in &varzia.items {
            let Some(price) = i.price else { continue };
            let currency = if i.path.contains("/Projections/") {
                Currency::Aya
            } else {
                Currency::RegalAya
            };
            add(
                "Varzia",
                &i.path,
                price,
                currency,
                None,
                Some(varzia.expiry),
                Provenance::Live,
            );
        }
    }
    for i in stock.teshin {
        add(
            "Teshin",
            &i.path,
            i.cost,
            i.currency,
            None,
            None,
            Provenance::Derived,
        );
    }
    for i in stock.arbitration {
        add(
            "Arbitration Honors",
            &i.path,
            i.cost,
            i.currency,
            None,
            None,
            Provenance::Derived,
        );
    }
    for i in stock.glast {
        add(
            "Ergo Glast",
            &i.path,
            i.cost,
            i.currency,
            None,
            None,
            Provenance::Derived,
        );
    }
    out.sort_by(|a, b| {
        b.affordable
            .unwrap_or(false)
            .cmp(&a.affordable.unwrap_or(false))
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::input::TraderItem;

    const NOW: i64 = 1_796_596_149;

    fn trader(items: Vec<TraderItem>, activation: i64) -> Option<Trader> {
        Some(Trader {
            activation,
            expiry: activation + 172_800,
            location: None,
            items,
        })
    }

    fn item(path: &str, price: u64) -> TraderItem {
        TraderItem {
            path: path.into(),
            name: String::new(),
            price: Some(price),
            credits: Some(100_000),
        }
    }

    #[test]
    fn only_wanted_items_from_open_vendors_affordable_first() {
        let mut account = Account::default();
        account.items.insert(DUCATS.into(), 210);
        account.items.insert(STEEL_ESSENCE.into(), 10);
        let primed = "/Lotus/StoreItems/Upgrades/Mods/Rifle/PrimedRifleDamageMod";
        let world = World {
            baro: trader(
                vec![
                    item(primed, 350),
                    item(
                        "/Lotus/StoreItems/Upgrades/Mods/Pistol/PrimedPistolMod",
                        100,
                    ),
                ],
                NOW - 3600,
            ),
            varzia: trader(
                vec![
                    item(
                        "/Lotus/StoreItems/Types/Game/Projections/T1VoidProjectionVaultA",
                        1,
                    ),
                    item(
                        "/Lotus/StoreItems/Types/StoreItems/Packages/MegaPrimeVault/MPVSevagothPrimeSinglePack",
                        6,
                    ),
                ],
                NOW + 3600, // not open yet
            ),
            ..World::default()
        };
        let teshin = [StockItem {
            path: "/Lotus/StoreItems/Types/Recipes/Components/FormaStanceBlueprint".into(),
            cost: 10,
            currency: Currency::SteelEssence,
        }];
        let mut needs = Needs::default();
        for p in [
            "/Lotus/Upgrades/Mods/Rifle/PrimedRifleDamageMod",
            "/Lotus/Types/Game/Projections/T1VoidProjectionVaultA",
            "/Lotus/Types/Recipes/Components/FormaStanceBlueprint",
        ] {
            needs.items.insert(p.into());
        }
        let b = buy_now(
            &account,
            &world,
            &Stock {
                teshin: &teshin,
                glast: &[],
                arbitration: &[],
            },
            &needs,
            &BTreeMap::new(),
            NOW,
        );
        let got: Vec<_> = b.iter().map(|b| (b.vendor, b.cost, b.affordable)).collect();
        assert_eq!(
            got,
            vec![
                ("Teshin", 10, Some(true)),
                ("Baro Ki'Teer", 350, Some(false))
            ]
        );
        assert_eq!(b[1].provenance, Provenance::Live);
        assert_eq!(b[1].path, "/Lotus/Upgrades/Mods/Rifle/PrimedRifleDamageMod");
    }

    #[test]
    fn vendor_offers_carry_paths_and_currency_paths() {
        let stock = |p: &str, cost, currency| StockItem {
            path: p.into(),
            cost,
            currency,
        };
        let teshin = [stock(
            "/Lotus/StoreItems/Types/Recipes/Components/FormaStanceBlueprint",
            10,
            Currency::SteelEssence,
        )];
        let arbi = [stock(
            "/Lotus/StoreItems/Upgrades/Mods/Aura/AuraEnergyMod",
            20,
            Currency::Vitus,
        )];
        let glast = [
            stock(
                "/Lotus/StoreItems/Weapons/Tenno/Melee/Swords/CrpBigSlash/CrpBigSlash",
                40,
                Currency::Holokeys,
            ),
            // Invented: a currency with no path and an impossible price stay as unknowns
            // rather than dropping the offer or claiming it's free.
            stock(
                "/Lotus/StoreItems/Weapons/Odd",
                u64::MAX,
                Currency::RegalAya,
            ),
        ];
        let o = vendor_offers(&teshin, &arbi, &glast);
        use Availability::*;
        assert_eq!(
            o.iter()
                .map(|o| (
                    o.vendor.as_str(),
                    o.item.as_str(),
                    o.currency.as_deref(),
                    o.cost,
                    o.availability
                ))
                .collect::<Vec<_>>(),
            vec![
                (
                    "Teshin",
                    "/Lotus/Types/Recipes/Components/FormaStanceBlueprint",
                    Some(STEEL_ESSENCE),
                    Some(10),
                    Always
                ),
                (
                    "Arbitration Honors",
                    "/Lotus/Upgrades/Mods/Aura/AuraEnergyMod",
                    Some(VITUS),
                    Some(20),
                    Always
                ),
                (
                    "Ergo Glast",
                    "/Lotus/Weapons/Tenno/Melee/Swords/CrpBigSlash/CrpBigSlash",
                    Some(HOLOKEYS),
                    Some(40),
                    Rotating
                ),
                ("Ergo Glast", "/Lotus/Weapons/Odd", None, None, Rotating),
            ]
        );
        assert_eq!(currency_display(VITUS), Some("Vitus Essence"));
        assert_eq!(currency_display("/Lotus/Types/Items/MiscItems/Other"), None);
    }

    #[test]
    fn baro_credits_count_and_unknown_credits_stay_unknown() {
        let mut account = Account::default();
        account.items.insert(DUCATS.into(), 500);
        account.credits = Some(0);
        let path = "/Lotus/StoreItems/Upgrades/Mods/Rifle/PrimedRifleDamageMod";
        let world = World {
            baro: Some(Trader {
                activation: NOW - 3600,
                expiry: NOW + 3600,
                location: None,
                items: vec![TraderItem {
                    path: path.into(),
                    name: String::new(),
                    price: Some(100),
                    credits: Some(50_000),
                }],
            }),
            ..World::default()
        };
        let mut needs = Needs::default();
        needs.items.insert(item_key(path));
        let none = Stock {
            teshin: &[],
            glast: &[],
            arbitration: &[],
        };
        let b = buy_now(&account, &world, &none, &needs, &BTreeMap::new(), NOW);
        assert_eq!(
            b[0].affordable,
            Some(false),
            "100 ducats held, 50,000 credits not"
        );
        account.credits = None;
        let b = buy_now(&account, &world, &none, &needs, &BTreeMap::new(), NOW);
        assert_eq!(b[0].affordable, None);
        account.credits = Some(60_000);
        let b = buy_now(&account, &world, &none, &needs, &BTreeMap::new(), NOW);
        assert_eq!(b[0].affordable, Some(true));
    }

    #[test]
    fn unknown_regal_aya_is_unknown_affordability() {
        let world = World {
            varzia: trader(
                vec![item(
                    "/Lotus/StoreItems/Powersuits/Excalibur/ExcaliburPrime",
                    2,
                )],
                NOW - 1,
            ),
            ..World::default()
        };
        let mut needs = Needs::default();
        needs
            .items
            .insert("/Lotus/Powersuits/Excalibur/ExcaliburPrime".into());
        let b = buy_now(
            &Account::default(),
            &world,
            &Stock {
                teshin: &[],
                glast: &[],
                arbitration: &[],
            },
            &needs,
            &BTreeMap::new(),
            NOW,
        );
        assert_eq!(
            (b[0].currency, b[0].held, b[0].affordable),
            (Currency::RegalAya, None, None)
        );
    }
}
