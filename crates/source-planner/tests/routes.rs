//! Routes per missing item. Paths, chances, prices and held counts are cut from the real WFCD
//! catalog, relic table, relics.run prices and the scrubbed DB copy (2026-12-06); the wiki text is
//! synthetic, because wiki content is never committed.

use std::collections::BTreeMap;

use source_planner::{Availability, Chances};
use source_planner::{
    Build, Credit, FarmSource, Holdings, Ingredient, ItemFacts, Named, Need, PlanInput, Prices,
    Recipe, Refinement, ResourceUse, Route, RoutesView, Source, Sources, Standing, StockOffer,
    WikiText, plan,
};

const AKBOLTO: &str = "/Lotus/Weapons/Tenno/Pistols/PrimeAkbolto/PrimeAkboltoPistol";
const AKBOLTO_RECEIVER: &str = "/Lotus/Types/Recipes/Weapons/WeaponParts/AkboltoPrimeReceiver";
const AXI_A3: &str = "/Lotus/Types/Game/Projections/T4VoidProjectionMiragePrimeB";
const AXI_A12: &str = "/Lotus/Types/Game/Projections/T4VoidProjectionBansheeMirageVaultB";
const AKJAGARA_BARREL: &str = "/Lotus/Types/Recipes/Weapons/WeaponParts/AkjagaraPrimeBarrel";
const GAUSS_NEUROPTICS: &str = "/Lotus/Types/Recipes/WarframeRecipes/GaussHelmetComponent";
const STROPHA_STOCK: &str = "/Lotus/Types/Recipes/Weapons/WeaponParts/CrpGunbladeStock";
const ONORIX_BLADE: &str = "/Lotus/Types/Recipes/Weapons/WeaponParts/ArchAxeBlade";
const KROHKUR_BP: &str = "/Lotus/Weapons/ClanTech/Chemical/GrnEgyptSwdBlueprint";
const OROKIN_CELL: &str = "/Lotus/Types/Items/MiscItems/OrokinCell";
const NANO_SPORES: &str = "/Lotus/Types/Items/MiscItems/Nanospores";
const NEURODES: &str = "/Lotus/Types/Items/MiscItems/Neurode";
const DUCATS: &str = "/Lotus/Types/Items/MiscItems/PrimeBucks";
const PRIMED_CONTINUITY: &str =
    "/Lotus/Upgrades/Mods/Warframe/Expert/AvatarAbilityDurationModExpert";

/// Rare relic chances in percent at Intact, Exceptional, Flawless and Radiant.
const RARE: [f64; 4] = [2.0, 4.0, 6.0, 10.0];

fn need(path: &str, count: u32) -> Need {
    Need {
        path: path.to_owned(),
        count,
        ..Need::default()
    }
}

/// The Craft route for an item with one recipe: its prerequisites are the item's build.
fn craft(item: &source_planner::ItemRoutes, blueprint_held: bool, ready: bool) -> Route {
    Route::Craft {
        blueprint_held,
        ready,
        build: item.build.clone().expect("the item has a recipe"),
    }
}

fn facts(name: &str, sources: Vec<Source>) -> ItemFacts {
    ItemFacts {
        name: name.to_owned(),
        sources,
        ..ItemFacts::default()
    }
}

fn relic(path: &str, name: &str, vaulted: bool) -> Source {
    Source::Relic {
        relic: path.to_owned(),
        name: name.to_owned(),
        rarity: "Rare",
        chances: Chances::Refinements(RARE),
        vaulted,
    }
}

fn holdings(counts: &[(&str, u64)]) -> Holdings {
    Holdings {
        counts: Some(counts.iter().map(|(p, n)| ((*p).to_owned(), *n)).collect()),
        ..Holdings::default()
    }
}

fn daily(prices: &[(&str, f64)]) -> Prices {
    Prices {
        live_total: BTreeMap::new(),
        daily: prices.iter().map(|(p, n)| ((*p).to_owned(), *n)).collect(),
    }
}

struct Case {
    needs: Vec<Need>,
    facts: BTreeMap<String, ItemFacts>,
    holdings: Holdings,
    prices: Prices,
    stock: Vec<StockOffer>,
    sources: Sources,
}

impl Case {
    fn new(needs: Vec<Need>, facts: Vec<(&str, ItemFacts)>) -> Self {
        Self {
            needs,
            facts: facts.into_iter().map(|(p, f)| (p.to_owned(), f)).collect(),
            holdings: holdings(&[]),
            prices: Prices::default(),
            stock: Vec::new(),
            sources: Sources::Everything,
        }
    }

    fn run(&self) -> RoutesView {
        plan(&PlanInput {
            needs: &self.needs,
            facts: &self.facts,
            holdings: &self.holdings,
            prices: &self.prices,
            stock: &self.stock,
            sources: self.sources,
        })
    }
}

fn akbolto_case() -> Case {
    let receiver = facts(
        "Akbolto Prime Receiver",
        vec![
            relic(AXI_A12, "Axi A12", true),
            relic(AXI_A3, "Axi A3", true),
        ],
    );
    let mut case = Case::new(
        vec![Need {
            path: AKBOLTO_RECEIVER.to_owned(),
            count: 1,
            for_items: vec![AKBOLTO.to_owned()],
            last: true,
        }],
        vec![
            (AKBOLTO_RECEIVER, receiver),
            (AKBOLTO, facts("Akbolto Prime", vec![])),
        ],
    );
    case.holdings = holdings(&[(&format!("{AXI_A3}Bronze"), 6)]);
    case.prices = daily(&[(AKBOLTO_RECEIVER, 27.0)]);
    case
}

#[test]
fn a_held_vaulted_relic_is_a_route_and_an_unheld_one_is_not() {
    // Axi A12 is vaulted and not held: no route. Axi A3 is vaulted and held: a route.
    let view = akbolto_case().run();
    assert!(view.available);
    let item = &view.items[0];
    assert_eq!(
        item.routes,
        vec![
            Route::Relic {
                relic_path: AXI_A3.to_owned(),
                relic_name: "Axi A3".to_owned(),
                refinement: Refinement::Intact,
                chance: 0.02,
                runs: 50.0,
                held: Some(6),
                vaulted: true,
            },
            Route::Buy {
                total_live: None,
                unit_daily: Some(27.0),
                total_daily: Some(27.0),
            },
        ]
    );
    // (V) says the relic farm is closed, as the reference's vault_status does, whatever you hold.
    assert!(item.vaulted);
    assert_eq!(item.summary, "(V) ~50 runs of Axi A3 Intact or ~27p");
    assert_eq!(
        item.for_items,
        vec![Named {
            path: AKBOLTO.to_owned(),
            name: "Akbolto Prime".to_owned(),
        }]
    );
}

#[test]
fn the_best_held_refinement_sets_the_chance() {
    let mut case = akbolto_case();
    case.holdings = holdings(&[
        (&format!("{AXI_A3}Bronze"), 6),
        (&format!("{AXI_A3}Gold"), 1),
    ]);
    case.needs[0].count = 2;
    let view = case.run();
    let Route::Relic {
        refinement,
        chance,
        runs,
        held,
        ..
    } = &view.items[0].routes[0]
    else {
        panic!("expected a relic route first: {:?}", view.items[0].routes);
    };
    assert_eq!(*refinement, Refinement::Flawless);
    assert_eq!(*chance, 0.06);
    // Two missing copies at 6% each.
    assert!((runs - 2.0 / 0.06).abs() < 1e-9, "{runs}");
    // Stock at the refinement the route cracks, not across all of them.
    assert_eq!(*held, Some(1));
}

#[test]
fn a_part_only_vaulted_relics_drop_is_a_buy_candidate() {
    let barrel = facts(
        "Akjagara Prime Barrel",
        vec![
            relic(
                "/Lotus/Types/Game/Projections/T1VoidProjectionEquinoxPrimeB",
                "Lith A3",
                true,
            ),
            relic(
                "/Lotus/Types/Game/Projections/T2VoidProjectionMesaPrimeC",
                "Meso A1",
                true,
            ),
        ],
    );
    let mut case = Case::new(
        vec![need(AKJAGARA_BARREL, 1)],
        vec![(AKJAGARA_BARREL, barrel)],
    );
    case.prices = daily(&[(AKJAGARA_BARREL, 30.0)]);
    let item = &case.run().items[0];
    assert!(item.vaulted);
    assert_eq!(
        item.routes,
        vec![Route::Buy {
            total_live: None,
            unit_daily: Some(30.0),
            total_daily: Some(30.0),
        }]
    );
    assert_eq!(item.summary, "(V) ~30p");
}

#[test]
fn a_live_order_is_quoted_before_the_daily_price() {
    let mut case = akbolto_case();
    case.prices
        .live_total
        .insert(AKBOLTO_RECEIVER.to_owned(), 25);
    let item = &case.run().items[0];
    assert!(item.routes.contains(&Route::Buy {
        total_live: Some(25),
        unit_daily: Some(27.0),
        total_daily: Some(27.0),
    }));
    assert_eq!(item.summary, "(V) ~50 runs of Axi A3 Intact or 25p");
}

#[test]
fn a_mission_rotation_gives_expected_runs() {
    let neuroptics = facts(
        "Gauss Neuroptics",
        vec![Source::Mission {
            node: "Sedna/Kappa".to_owned(),
            mission_type: "Disruption".to_owned(),
            rotation: Some('C'),
            chance: 7.12,
            quantity: 1,
        }],
    );
    let case = Case::new(
        vec![need(GAUSS_NEUROPTICS, 1)],
        vec![(GAUSS_NEUROPTICS, neuroptics)],
    );
    let item = &case.run().items[0];
    let [
        Route::Farm {
            source,
            place,
            activity,
            stage,
            rotation,
            chance,
            quantity,
            runs,
        },
    ] = item.routes.as_slice()
    else {
        panic!("expected one farm route, no buy route: {:?}", item.routes);
    };
    assert_eq!(*source, FarmSource::Mission);
    assert_eq!(place, "Sedna/Kappa");
    assert_eq!(activity.as_deref(), Some("Disruption"));
    assert_eq!(*stage, None);
    assert_eq!(rotation.as_deref(), Some("C"));
    assert!((chance - 0.0712).abs() < 1e-12);
    assert_eq!(*quantity, 1);
    assert!((runs - 1.0 / 0.0712).abs() < 1e-9);
    assert_eq!(item.summary, "~14 runs of Sedna/Kappa rot C");
}

#[test]
fn a_resource_stack_divides_the_runs() {
    let spores = facts(
        "Nano Spores",
        vec![
            Source::Mission {
                node: "Deimos/Formido".to_owned(),
                mission_type: "Caches".to_owned(),
                rotation: Some('A'),
                chance: 14.29,
                quantity: 1000,
            },
            Source::Mission {
                node: "Saturn/Annihilation".to_owned(),
                mission_type: "Conclave".to_owned(),
                rotation: Some('B'),
                chance: 12.65,
                quantity: 500,
            },
        ],
    );
    let case = Case::new(vec![need(NANO_SPORES, 3000)], vec![(NANO_SPORES, spores)]);
    let item = &case.run().items[0];
    let runs: Vec<f64> = item
        .routes
        .iter()
        .map(|r| match r {
            Route::Farm { runs, .. } => *runs,
            other => panic!("unexpected route {other:?}"),
        })
        .collect();
    // 3000 / (1000 × 14.29%) ≈ 21 runs beats 3000 / (500 × 12.65%) ≈ 47 runs.
    assert!((runs[0] - 3000.0 / 142.9).abs() < 1e-9, "{runs:?}");
    assert!((runs[1] - 3000.0 / 63.25).abs() < 1e-9, "{runs:?}");
    assert_eq!(item.summary, "3000× ~21 runs of Deimos/Formido rot A");
}

#[test]
fn a_price_proves_an_item_tradeable_even_when_the_catalog_says_no() {
    // WFCD marks Stropha's Stock untradeable, yet relics.run has a daily price for it.
    let stock = facts(
        "Stropha Stock",
        vec![Source::Activity {
            name: "Nightmare Granum Void".to_owned(),
            rotation: Some('C'),
            chance: 29.63,
            quantity: 1,
        }],
    );
    let mut case = Case::new(vec![need(STROPHA_STOCK, 1)], vec![(STROPHA_STOCK, stock)]);
    case.prices = daily(&[(STROPHA_STOCK, 2.0)]);
    let item = &case.run().items[0];
    assert_eq!(item.routes.len(), 2);
    assert!(matches!(
        item.routes[0],
        Route::Farm {
            source: FarmSource::Activity,
            ..
        }
    ));
    assert_eq!(
        item.summary,
        "~3 runs of Nightmare Granum Void rot C or ~2p"
    );
}

#[test]
fn a_syndicate_offering_shows_the_standing_you_hold() {
    let blade = facts(
        "Onorix Blade",
        vec![Source::Syndicate {
            syndicate: "New Loka".to_owned(),
            vendor: None,
            rank: Some("Bountiful".to_owned()),
            standing: None,
        }],
    );
    let mut case = Case::new(vec![need(ONORIX_BLADE, 1)], vec![(ONORIX_BLADE, blade)]);
    case.holdings.syndicates = Some(vec![Standing {
        tag: "NewLokaSyndicate".to_owned(),
        standing: 12_000,
        title: Some(4),
    }]);
    let item = &case.run().items[0];
    assert_eq!(
        item.routes,
        vec![Route::Standing {
            syndicate: "New Loka".to_owned(),
            vendor: None,
            rank: Some("Bountiful".to_owned()),
            standing: None,
            held_standing: Some(12_000),
            rank_held: Some(4),
        }]
    );
    assert_eq!(item.summary, "New Loka standing (Bountiful)");
}

#[test]
fn unknown_standing_stays_unknown() {
    let blade = facts(
        "Onorix Blade",
        vec![Source::Syndicate {
            syndicate: "New Loka".to_owned(),
            vendor: None,
            rank: Some("Bountiful".to_owned()),
            standing: None,
        }],
    );
    let case = Case::new(vec![need(ONORIX_BLADE, 1)], vec![(ONORIX_BLADE, blade)]);
    let Route::Standing {
        held_standing,
        rank_held,
        ..
    } = &case.run().items[0].routes[0]
    else {
        panic!("expected a standing route");
    };
    assert_eq!((*held_standing, *rank_held), (None, None));
}

fn primed_continuity_case() -> Case {
    let mod_ = facts(
        "Primed Continuity",
        vec![Source::Baro {
            ducats: Some(350),
            credits: Some(110_000),
            availability: Availability::Unknown,
        }],
    );
    let mut case = Case::new(
        vec![need(PRIMED_CONTINUITY, 1)],
        vec![(PRIMED_CONTINUITY, mod_)],
    );
    case.holdings = holdings(&[(DUCATS, 210)]);
    case
}

#[test]
fn baro_is_a_route_only_while_in_stock() {
    let view = primed_continuity_case().run();
    // The catalog knows Baro sells it, but he isn't here: no route and no price, so no source.
    assert!(view.items.is_empty(), "{:?}", view.items);
    assert_eq!(
        view.no_source,
        vec![Named {
            path: PRIMED_CONTINUITY.to_owned(),
            name: "Primed Continuity".to_owned(),
        }]
    );

    let mut case = primed_continuity_case();
    case.stock = vec![StockOffer {
        item: PRIMED_CONTINUITY.to_owned(),
        vendor: "Baro Ki'Teer".to_owned(),
        currency: DUCATS.to_owned(),
        cost: 350,
        credits: Some(110_000),
        until: Some(1_796_800_000),
    }];
    let item = &case.run().items[0];
    assert_eq!(
        item.routes,
        vec![Route::Vendor {
            vendor: "Baro Ki'Teer".to_owned(),
            currency: DUCATS.to_owned(),
            currency_name: "Orokin Ducats".to_owned(),
            cost: 350,
            credits: Some(110_000),
            units: 1.0,
            held: Some(210),
            until: Some(1_796_800_000),
            relic: None,
        }]
    );
    assert_eq!(
        item.summary,
        "350 Orokin Ducats + 110,000cr at Baro Ki'Teer"
    );
}

#[test]
fn relics_only_hides_items_no_relic_drops() {
    let mut case = akbolto_case();
    case.needs.push(need(GAUSS_NEUROPTICS, 1));
    case.facts.insert(
        GAUSS_NEUROPTICS.to_owned(),
        facts(
            "Gauss Neuroptics",
            vec![Source::Mission {
                node: "Sedna/Kappa".to_owned(),
                mission_type: "Disruption".to_owned(),
                rotation: Some('C'),
                chance: 7.12,
                quantity: 1,
            }],
        ),
    );
    case.sources = Sources::RelicsOnly;
    let view = case.run();
    assert_eq!(view.items.len(), 1);
    assert_eq!(view.items[0].path, AKBOLTO_RECEIVER);
    assert!(
        view.items[0]
            .routes
            .iter()
            .all(|r| matches!(r, Route::Relic { .. }))
    );
    assert_eq!(view.hidden_by_sources, 1);
    assert!(view.no_source.is_empty());
}

#[test]
fn an_item_with_no_source_is_flagged() {
    let case = Case::new(
        vec![need(KROHKUR_BP, 1), need("/Lotus/Unknown/Path", 1)],
        vec![(KROHKUR_BP, facts("Krohkur Blueprint", vec![]))],
    );
    let view = case.run();
    assert!(view.items.is_empty());
    assert_eq!(
        view.no_source,
        vec![
            Named {
                path: KROHKUR_BP.to_owned(),
                name: "Krohkur Blueprint".to_owned(),
            },
            Named {
                path: "/Lotus/Unknown/Path".to_owned(),
                name: "/Lotus/Unknown/Path".to_owned(),
            },
        ]
    );
}

fn wiki() -> Option<WikiText> {
    Some(WikiText {
        text: "Synthetic acquisition text.".to_owned(),
        url: "https://wiki.warframe.com/w/Krohkur".to_owned(),
    })
}

#[test]
fn wiki_text_is_the_credited_fallback() {
    let mut bp = facts("Krohkur Blueprint", vec![]);
    bp.wiki = wiki();
    let case = Case::new(vec![need(KROHKUR_BP, 1)], vec![(KROHKUR_BP, bp)]);
    let item = &case.run().items[0];
    assert_eq!(
        item.routes,
        vec![Route::Text {
            text: "Synthetic acquisition text.".to_owned(),
            credit: Credit::Wiki,
            url: "https://wiki.warframe.com/w/Krohkur".to_owned(),
        }]
    );
    assert_eq!(item.summary, "see the wiki");
}

#[test]
fn wiki_text_is_not_shown_next_to_a_structured_source() {
    let mut bp = facts(
        "Krohkur Blueprint",
        vec![Source::DojoResearch {
            lab: Some("Chem Lab".to_owned()),
        }],
    );
    bp.wiki = wiki();
    let case = Case::new(vec![need(KROHKUR_BP, 1)], vec![(KROHKUR_BP, bp)]);
    let item = &case.run().items[0];
    assert_eq!(
        item.routes,
        vec![Route::Research {
            lab: Some("Chem Lab".to_owned()),
            hours: None,
        }]
    );
    assert_eq!(item.summary, "Dojo research (Chem Lab)");
}

/// An enemy's chance is per kill, and a mission holds many kills: 2 expected kills are not
/// fewer "runs" than 10 missions. The enemy is a hint behind every route measured in runs, and
/// its estimate is in kills.
#[test]
fn an_enemy_drop_is_a_per_kill_hint_behind_any_mission() {
    let enemy = Source::Enemy {
        enemy: "Lephantis".to_owned(),
        chance: 50.0,
        quantity: 1,
    };
    let mission = Source::Mission {
        node: "Earth/E Prime".to_owned(),
        mission_type: "Exterminate".to_owned(),
        rotation: None,
        chance: 10.0,
        quantity: 1,
    };
    let both = facts("Neurode", vec![enemy.clone(), mission]);
    let case = Case::new(vec![need(NEURODES, 1)], vec![(NEURODES, both)]);
    let item = &case.run().items[0];
    let order: Vec<(FarmSource, f64)> = item
        .routes
        .iter()
        .filter_map(|route| match route {
            Route::Farm { source, runs, .. } => Some((*source, *runs)),
            _ => None,
        })
        .collect();
    assert_eq!(
        order,
        [(FarmSource::Mission, 10.0), (FarmSource::Enemy, 2.0)]
    );
    assert_eq!(item.summary, "~10 runs of Earth/E Prime");

    let alone = facts("Neurode", vec![enemy]);
    let case = Case::new(vec![need(NEURODES, 1)], vec![(NEURODES, alone)]);
    assert_eq!(case.run().items[0].summary, "~2 kills of Lephantis");

    // A location the graph could not type is named, with no count guessed for it.
    let odd = Source::Other {
        location: "Somewhere odd".to_owned(),
        chance: 5.0,
        quantity: 1,
    };
    let untyped = facts("Neurode", vec![odd]);
    let case = Case::new(vec![need(NEURODES, 1)], vec![(NEURODES, untyped)]);
    assert_eq!(case.run().items[0].summary, "Somewhere odd");
}

#[test]
fn a_resource_location_line_is_a_route() {
    let mut cell = facts("Orokin Cell", vec![]);
    cell.location = Some("Ceres, Saturn, and Deimos".to_owned());
    let case = Case::new(vec![need(OROKIN_CELL, 37)], vec![(OROKIN_CELL, cell)]);
    let item = &case.run().items[0];
    assert_eq!(
        item.routes,
        vec![Route::Location {
            places: "Ceres, Saturn, and Deimos".to_owned(),
        }]
    );
    assert_eq!(item.count, 37);
    assert_eq!(item.summary, "37× Ceres, Saturn, and Deimos");
}

/// Seen in the running app: 38 Orokin Cells read "~114 runs of Venus/Orb Vallis rot A". A reward
/// table that also lists a resource is not where the resource is farmed; the catalog's
/// "Location:" line is, so it leads and the table route stays listed after it.
#[test]
fn a_resource_location_line_leads_a_reward_table_that_also_lists_it() {
    let mut cell = facts(
        "Orokin Cell",
        vec![Source::Mission {
            node: "Venus/Orb Vallis".to_owned(),
            mission_type: "Bounty".to_owned(),
            rotation: Some('A'),
            chance: 33.33,
            quantity: 1,
        }],
    );
    cell.location = Some("Ceres, Saturn, and Deimos".to_owned());
    let case = Case::new(vec![need(OROKIN_CELL, 38)], vec![(OROKIN_CELL, cell)]);
    let item = &case.run().items[0];
    assert_eq!(item.summary, "38× Ceres, Saturn, and Deimos");
    assert!(matches!(item.routes[0], Route::Location { .. }));
    assert!(matches!(item.routes[1], Route::Farm { .. }));
}

#[test]
fn build_cost_is_counted_for_every_missing_copy() {
    let mut neuroptics = facts(
        "Gauss Neuroptics",
        vec![Source::Mission {
            node: "Sedna/Kappa".to_owned(),
            mission_type: "Disruption".to_owned(),
            rotation: Some('C'),
            chance: 7.12,
            quantity: 1,
        }],
    );
    neuroptics.recipes = vec![Recipe {
        blueprint: None,
        credits: Some(15_000),
        build_secs: Some(43_200),
        ingredients: vec![Ingredient {
            path: NEURODES.to_owned(),
            name: "Neurodes".to_owned(),
            count: 3,
        }],
        ..Recipe::default()
    }];
    let mut case = Case::new(
        vec![need(GAUSS_NEUROPTICS, 2)],
        vec![(GAUSS_NEUROPTICS, neuroptics)],
    );
    case.holdings = holdings(&[(NEURODES, 4)]);
    let item = &case.run().items[0];
    assert_eq!(
        item.build,
        Some(Build {
            builds: 2,
            blueprint: None,
            credits: Some(30_000),
            build_secs: Some(43_200),
            resources: vec![ResourceUse {
                path: NEURODES.to_owned(),
                name: "Neurodes".to_owned(),
                held: Some(4),
                needed: 6,
            }],
        })
    );
    assert_eq!(
        item.summary,
        "2× ~28 runs of Sedna/Kappa rot C · build 30,000cr"
    );

    // An unsynced account: held resources are unknown, not zero.
    case.holdings = Holdings::default();
    let item = &case.run().items[0];
    assert_eq!(item.build.as_ref().unwrap().resources[0].held, None);
}

#[test]
fn the_wire_format_is_what_the_planner_tab_reads() {
    let view = akbolto_case().run();
    let json = serde_json::to_value(&view).unwrap();
    let relic = &json["items"][0]["routes"][0];
    assert_eq!(relic["kind"], "relic");
    assert_eq!(relic["refinement"], "intact");
    assert_eq!(relic["chance"], 0.02);
    assert_eq!(json["items"][0]["routes"][1]["kind"], "buy");
    assert_eq!(json["items"][0]["for_items"][0]["name"], "Akbolto Prime");
    assert_eq!(json["hidden_by_sources"], 0);

    let text = serde_json::to_value(Route::Text {
        text: "t".to_owned(),
        credit: Credit::Wiki,
        url: "u".to_owned(),
    })
    .unwrap();
    assert_eq!(text["kind"], "text");
    assert_eq!(text["credit"], "wiki");
}

#[test]
fn wiki_research_is_typed_and_its_text_stays_credited() {
    let mut bp = facts("Krohkur Blueprint", vec![]);
    bp.wiki = Some(WikiText {
        text: "The blueprint can be researched from the Chem Lab in the dojo.".to_owned(),
        url: "https://wiki.warframe.com/w/Krohkur".to_owned(),
    });
    let case = Case::new(vec![need(KROHKUR_BP, 1)], vec![(KROHKUR_BP, bp)]);
    let item = &case.run().items[0];
    assert_eq!(
        item.routes[0],
        Route::Research {
            lab: Some("Chem Lab".to_owned()),
            hours: None,
        }
    );
    assert!(matches!(
        item.routes[1],
        Route::Text {
            credit: Credit::Wiki,
            ..
        }
    ));
    assert_eq!(item.summary, "Dojo research (Chem Lab)");
}

#[test]
fn the_item_graph_wins_over_the_wiki_for_the_same_kind() {
    let mut bp = facts(
        "Krohkur Blueprint",
        vec![Source::DojoResearch {
            lab: Some("Bio Lab".to_owned()),
        }],
    );
    bp.wiki = Some(WikiText {
        text: "The blueprint can be researched from the Chem Lab in the dojo.".to_owned(),
        url: "https://wiki.warframe.com/w/Krohkur".to_owned(),
    });
    let case = Case::new(vec![need(KROHKUR_BP, 1)], vec![(KROHKUR_BP, bp)]);
    let item = &case.run().items[0];
    assert_eq!(
        item.routes,
        vec![Route::Research {
            lab: Some("Bio Lab".to_owned()),
            hours: None,
        }]
    );
}

fn farm_runs(item: &source_planner::ItemRoutes) -> f64 {
    match &item.routes[0] {
        Route::Farm { runs, .. } => *runs,
        other => panic!("expected a farm route first: {other:?}"),
    }
}

#[test]
fn drops_come_in_whole_stacks() {
    // One unit short of a 500-unit drop at 10% still takes one drop: 10 runs, not 0.02.
    let spores = facts(
        "Nano Spores",
        vec![Source::Mission {
            node: "Deimos/Formido".to_owned(),
            mission_type: "Caches".to_owned(),
            rotation: Some('A'),
            chance: 10.0,
            quantity: 500,
        }],
    );
    let case = Case::new(
        vec![need(NANO_SPORES, 1)],
        vec![(NANO_SPORES, spores.clone())],
    );
    assert!((farm_runs(&case.run().items[0]) - 10.0).abs() < 1e-9);
    // 501 units take two drops.
    let case = Case::new(vec![need(NANO_SPORES, 501)], vec![(NANO_SPORES, spores)]);
    assert!((farm_runs(&case.run().items[0]) - 20.0).abs() < 1e-9);
}

#[test]
fn a_bounty_keeps_its_stage() {
    let bp = facts(
        "Mandonel Blueprint",
        vec![Source::Bounty {
            place: "Deimos/Albrecht's Laboratories".to_owned(),
            bounty: "Level 95 - 100 Entrati Lab Bounty".to_owned(),
            rotation: Some('C'),
            stage: Some("Final Stage".to_owned()),
            chance: 4.39,
            quantity: 1,
        }],
    );
    let path = "/Lotus/Types/Recipes/Weapons/TnConcreteArchgunBlueprint";
    let case = Case::new(vec![need(path, 1)], vec![(path, bp)]);
    let Route::Farm {
        stage, activity, ..
    } = &case.run().items[0].routes[0]
    else {
        panic!("expected a farm route");
    };
    assert_eq!(stage.as_deref(), Some("Final Stage"));
    assert_eq!(
        activity.as_deref(),
        Some("Level 95 - 100 Entrati Lab Bounty")
    );
}

#[test]
fn a_common_reward_cracks_at_intact_when_radiant_lowers_its_odds() {
    // Common rewards fall from 25.33% at Intact to 16.67% at Radiant.
    let mut receiver = facts(
        "Akbolto Prime Receiver",
        vec![Source::Relic {
            relic: AXI_A3.to_owned(),
            name: "Axi A3".to_owned(),
            rarity: "Common",
            chances: Chances::Refinements([25.33, 23.33, 20.0, 16.67]),
            vaulted: false,
        }],
    );
    receiver.name = "Some Common Part".to_owned();
    let mut case = Case::new(
        vec![need(AKBOLTO_RECEIVER, 1)],
        vec![(AKBOLTO_RECEIVER, receiver)],
    );
    case.holdings = holdings(&[
        (&format!("{AXI_A3}Bronze"), 8),
        (&format!("{AXI_A3}Platinum"), 1),
    ]);
    let Route::Relic {
        refinement,
        chance,
        held,
        ..
    } = &case.run().items[0].routes[0]
    else {
        panic!("expected a relic route");
    };
    assert_eq!(*refinement, Refinement::Intact);
    assert!((chance - 0.2533).abs() < 1e-12);
    assert_eq!(*held, Some(8));
}

#[test]
fn unknown_relic_stock_is_unknown_not_held() {
    let mut case = akbolto_case();
    case.holdings = Holdings::default();
    let routes = &case.run().items[0].routes;
    // Both vaulted relics may be held: both stay, at Intact, with unknown stock.
    let relics: Vec<_> = routes
        .iter()
        .filter_map(|r| match r {
            Route::Relic {
                relic_name,
                refinement,
                held,
                ..
            } => Some((relic_name.as_str(), *refinement, *held)),
            _ => None,
        })
        .collect();
    assert_eq!(
        relics,
        vec![
            ("Axi A12", Refinement::Intact, None),
            ("Axi A3", Refinement::Intact, None)
        ]
    );
}

#[test]
fn prices_are_totals_for_the_missing_count() {
    let neuroptics = facts(
        "Gauss Neuroptics",
        vec![Source::Mission {
            node: "Sedna/Kappa".to_owned(),
            mission_type: "Disruption".to_owned(),
            rotation: Some('C'),
            chance: 7.12,
            quantity: 1,
        }],
    );
    let mut case = Case::new(
        vec![need(GAUSS_NEUROPTICS, 2)],
        vec![(GAUSS_NEUROPTICS, neuroptics)],
    );
    case.prices = daily(&[(GAUSS_NEUROPTICS, 12.0)]);
    let item = &case.run().items[0];
    assert!(item.routes.contains(&Route::Buy {
        total_live: None,
        unit_daily: Some(12.0),
        total_daily: Some(24.0),
    }));
    assert_eq!(item.summary, "2× ~28 runs of Sedna/Kappa rot C or ~24p");
}

#[test]
fn baro_charges_ducats_and_credits_for_every_copy() {
    let mut case = primed_continuity_case();
    case.needs[0].count = 2;
    case.stock = vec![StockOffer {
        item: PRIMED_CONTINUITY.to_owned(),
        vendor: "Baro Ki'Teer".to_owned(),
        currency: DUCATS.to_owned(),
        cost: 350,
        credits: Some(110_000),
        until: None,
    }];
    let item = &case.run().items[0];
    let Route::Vendor { units, credits, .. } = &item.routes[0] else {
        panic!("expected a vendor route");
    };
    assert_eq!((*units, *credits), (2.0, Some(110_000)));
    assert_eq!(
        item.summary,
        "2× 700 Orokin Ducats + 220,000cr at Baro Ki'Teer"
    );
}

#[test]
fn nightwave_cred_is_kept() {
    let path = "/Lotus/Some/NightwaveItem";
    let case = Case::new(
        vec![need(path, 2)],
        vec![(
            path,
            facts("Some Item", vec![Source::Nightwave { cred: Some(25) }]),
        )],
    );
    let item = &case.run().items[0];
    assert_eq!(
        item.routes,
        vec![Route::Event {
            event: source_planner::Event::Nightwave,
            name: None,
            cost: Some(25),
        }]
    );
    assert_eq!(item.summary, "2× Nightwave, 50 cred");
}

const LITH_A3: &str = "/Lotus/Types/Game/Projections/T1VoidProjectionEquinoxPrimeB";

fn varzia_case() -> Case {
    let barrel = facts(
        "Akjagara Prime Barrel",
        vec![relic(LITH_A3, "Lith A3", true)],
    );
    let mut case = Case::new(
        vec![need(AKJAGARA_BARREL, 1)],
        vec![(AKJAGARA_BARREL, barrel)],
    );
    case.prices = daily(&[(AKJAGARA_BARREL, 30.0)]);
    case.holdings = holdings(&[("/Lotus/Types/Items/MiscItems/SchismKey", 26)]);
    case.stock = vec![StockOffer {
        item: LITH_A3.to_owned(),
        vendor: "Varzia".to_owned(),
        currency: "/Lotus/Types/Items/MiscItems/SchismKey".to_owned(),
        cost: 1,
        credits: None,
        until: Some(1_797_000_000),
    }];
    case
}

#[test]
fn varzia_selling_a_vaulted_relic_is_a_route_to_its_rewards() {
    let item = &varzia_case().run().items[0];
    assert_eq!(
        item.routes[0],
        Route::Vendor {
            vendor: "Varzia".to_owned(),
            currency: "/Lotus/Types/Items/MiscItems/SchismKey".to_owned(),
            currency_name: "Aya".to_owned(),
            cost: 1,
            credits: None,
            units: 50.0,
            held: Some(26),
            until: Some(1_797_000_000),
            relic: Some(source_planner::RelicOffer {
                relic_path: LITH_A3.to_owned(),
                relic_name: "Lith A3".to_owned(),
                chance: 0.02,
            }),
        }
    );
    assert!(item.vaulted);
    assert_eq!(
        item.summary,
        "(V) ~50 Aya at Varzia (Lith A3, ~50 cracks) or ~30p"
    );
}

#[test]
fn relics_only_keeps_relics_bought_from_varzia() {
    let mut case = varzia_case();
    case.sources = Sources::RelicsOnly;
    let view = case.run();
    assert_eq!(view.items.len(), 1);
    assert!(matches!(
        view.items[0].routes.as_slice(),
        [Route::Vendor { relic: Some(_), .. }]
    ));
}

#[test]
fn a_permanent_vendor_offer_is_a_route() {
    let path = "/Lotus/Some/TeshinItem";
    let essence = "/Lotus/Types/Items/MiscItems/SteelEssence";
    let case = Case::new(
        vec![need(path, 1)],
        vec![(
            path,
            facts(
                "Some Item",
                vec![Source::Vendor {
                    vendor: "Teshin".to_owned(),
                    currency: Some(essence.to_owned()),
                    cost: Some(50),
                    availability: Availability::Always,
                }],
            ),
        )],
    );
    let item = &case.run().items[0];
    assert!(matches!(
        &item.routes[0],
        Route::Vendor { vendor, cost: 50, until: None, relic: None, .. } if vendor == "Teshin"
    ));
}

#[test]
fn a_platinum_only_market_offer_is_a_route() {
    let path = "/Lotus/Some/MarketItem";
    let case = Case::new(
        vec![need(path, 1)],
        vec![(
            path,
            facts(
                "Some Item",
                vec![Source::Market {
                    platinum: Some(75),
                    blueprint_credits: None,
                }],
            ),
        )],
    );
    let item = &case.run().items[0];
    assert_eq!(
        item.routes,
        vec![Route::Market {
            credits: None,
            platinum: Some(75),
            units: 1.0,
        }]
    );
    assert_eq!(item.summary, "75p at the in-game Market");
}

#[test]
fn a_price_is_a_route_even_for_a_path_the_graph_lacks() {
    let mut case = Case::new(vec![need("/Lotus/Unknown/Priced", 1)], vec![]);
    case.prices = daily(&[("/Lotus/Unknown/Priced", 12.0)]);
    let view = case.run();
    assert!(view.no_source.is_empty());
    assert_eq!(view.items[0].summary, "~12p");
}

#[test]
fn a_recipe_alone_is_a_craft_route_with_its_build() {
    let path = "/Lotus/Some/CraftedPart";
    let bp = "/Lotus/Some/CraftedPartBlueprint";
    let mut part = facts("Some Part", vec![]);
    part.recipes = vec![Recipe {
        blueprint: Some(bp.to_owned()),
        credits: Some(15_000),
        build_secs: Some(3_600),
        ingredients: vec![],
        ..Recipe::default()
    }];
    let mut case = Case::new(
        vec![need(path, 1)],
        vec![(path, part), (bp, facts("Some Part Blueprint", vec![]))],
    );
    case.holdings = holdings(&[(bp, 1)]);
    let item = &case.run().items[0];
    assert_eq!(item.routes, vec![craft(item, true, false)]);
    assert_eq!(
        item.build.as_ref().unwrap().blueprint,
        Some(ResourceUse {
            path: bp.to_owned(),
            name: "Some Part Blueprint".to_owned(),
            held: Some(1),
            needed: 1,
        })
    );
    assert_eq!(item.summary, "craft it · build 15,000cr");
}

#[test]
fn an_empty_wiki_answer_is_no_source() {
    let mut bp = facts("Krohkur Blueprint", vec![]);
    bp.wiki = Some(WikiText::default());
    let view = Case::new(vec![need(KROHKUR_BP, 1)], vec![(KROHKUR_BP, bp)]).run();
    assert!(view.items.is_empty());
    assert_eq!(view.no_source.len(), 1);
}

#[test]
fn a_wiki_typed_route_keeps_its_credit_next_to_a_drop() {
    let mut part = facts(
        "Gauss Neuroptics",
        vec![Source::Mission {
            node: "Sedna/Kappa".to_owned(),
            mission_type: "Disruption".to_owned(),
            rotation: Some('C'),
            chance: 7.12,
            quantity: 1,
        }],
    );
    part.wiki = Some(WikiText {
        text: "Also a reward for completing The Second Moon quest.".to_owned(),
        url: "https://wiki.warframe.com/w/Gauss".to_owned(),
    });
    let case = Case::new(
        vec![need(GAUSS_NEUROPTICS, 1)],
        vec![(GAUSS_NEUROPTICS, part)],
    );
    let routes = &case.run().items[0].routes;
    assert!(routes.iter().any(|r| matches!(r, Route::Event { .. })));
    assert!(routes.iter().any(|r| matches!(
        r,
        Route::Text {
            credit: Credit::Wiki,
            ..
        }
    )));
}

/// Two permanent vendors of one item in the same token, in the given order.
fn two_vendors(order: [(&str, u32); 2]) -> Case {
    let path = "/Lotus/Some/VendorItem";
    let token = "/Lotus/Types/Items/MiscItems/SomeToken";
    let sources = order
        .iter()
        .map(|(name, cost)| Source::Vendor {
            vendor: (*name).to_owned(),
            currency: Some(token.to_owned()),
            cost: Some(*cost),
            availability: Availability::Always,
        })
        .collect();
    Case::new(
        vec![need(path, 2)],
        vec![(path, facts("Some Item", sources))],
    )
}

#[test]
fn like_priced_vendors_rank_by_total_cost_whatever_the_input_order() {
    for case in [
        two_vendors([("Dear", 50), ("Cheap", 5)]),
        two_vendors([("Cheap", 5), ("Dear", 50)]),
    ] {
        let item = &case.run().items[0];
        assert_eq!(
            item.summary, "2× 10 SomeToken at Cheap",
            "{:?}",
            item.routes
        );
    }
    let token = "/Lotus/Types/Items/MiscItems/SomeToken";
    for stock in [[1u64, 2], [2, 1]] {
        let mut case = two_vendors([("Dear", 50), ("Cheap", 5)]);
        case.facts.values_mut().next().unwrap().sources.clear();
        case.stock = stock
            .iter()
            .map(|n| StockOffer {
                item: "/Lotus/Some/VendorItem".to_owned(),
                vendor: format!("V{n}"),
                currency: token.to_owned(),
                cost: 10,
                credits: Some(n * 1000),
                until: None,
            })
            .collect();
        // Same token price: the extra credits decide.
        assert_eq!(
            case.run().items[0].summary,
            "2× 20 SomeToken + 2,000cr at V1"
        );
    }
}

#[test]
fn buying_finished_gear_needs_no_build_and_crafting_stays_a_route() {
    let path = "/Lotus/Some/FinishedGear";
    let mut gear = facts(
        "Some Gear",
        vec![Source::Market {
            platinum: Some(10),
            blueprint_credits: Some(20_000),
        }],
    );
    gear.recipes = vec![Recipe {
        blueprint: Some("/Lotus/Some/FinishedGearBlueprint".to_owned()),
        credits: Some(30_000),
        build_secs: Some(86_400),
        ingredients: vec![],
        ..Recipe::default()
    }];
    let case = Case::new(vec![need(path, 2)], vec![(path, gear)]);
    let item = &case.run().items[0];
    assert_eq!(
        item.routes,
        vec![
            Route::Market {
                credits: Some(20_000),
                platinum: None,
                units: 2.0,
            },
            craft(item, false, false),
            Route::Market {
                credits: None,
                platinum: Some(10),
                units: 2.0,
            },
        ]
    );
    // The blueprint route names its build cost; buying the finished item would not.
    assert_eq!(
        item.summary,
        "2× Market blueprint 40,000cr · build 60,000cr"
    );

    let mut gear = facts(
        "Some Gear",
        vec![Source::Market {
            platinum: Some(10),
            blueprint_credits: None,
        }],
    );
    gear.recipes = case.facts[path].recipes.clone();
    let case = Case::new(vec![need(path, 2)], vec![(path, gear)]);
    let item = &case.run().items[0];
    assert_eq!(
        item.routes,
        vec![
            craft(item, false, false),
            Route::Market {
                credits: None,
                platinum: Some(10),
                units: 2.0,
            },
        ]
    );
    assert_eq!(item.summary, "2× craft it · build 60,000cr");
}

#[test]
fn a_direct_offer_beats_a_dearer_relic_offer_in_the_same_token() {
    let part = "/Lotus/Some/Part";
    let relic_path = "/Lotus/Some/RelicR";
    let token = "/Lotus/Types/Items/MiscItems/SomeToken";
    let mut case = Case::new(
        vec![need(part, 1)],
        vec![(part, facts("Some Part", vec![relic(relic_path, "R", true)]))],
    );
    let offer = |item: &str, cost| StockOffer {
        item: item.to_owned(),
        vendor: "Vendor".to_owned(),
        currency: token.to_owned(),
        cost,
        credits: None,
        until: None,
    };
    for stock in [
        vec![offer(relic_path, 1), offer(part, 5)],
        vec![offer(part, 5), offer(relic_path, 1)],
    ] {
        case.stock = stock;
        // ~50 relics at 1 token each lose to 5 tokens for the part itself.
        assert_eq!(case.run().items[0].summary, "(V) 5 SomeToken at Vendor");
    }
    // On equal totals the certain direct offer wins over expected cracks.
    case.stock = vec![offer(relic_path, 1), offer(part, 50)];
    assert_eq!(case.run().items[0].summary, "(V) 50 SomeToken at Vendor");
}

fn blueprint_case(count: u32, held: Option<u64>) -> Case {
    let path = "/Lotus/Some/FinishedGear";
    let bp = "/Lotus/Some/FinishedGearBlueprint";
    let mut gear = facts(
        "Some Gear",
        vec![Source::Market {
            platinum: None,
            blueprint_credits: Some(20_000),
        }],
    );
    gear.recipes = vec![Recipe {
        blueprint: Some(bp.to_owned()),
        credits: Some(30_000),
        build_secs: Some(86_400),
        ingredients: vec![],
        ..Recipe::default()
    }];
    let mut case = Case::new(
        vec![need(path, count)],
        vec![(path, gear), (bp, facts("Some Gear Blueprint", vec![]))],
    );
    case.holdings = match held {
        Some(n) => holdings(&[(bp, n)]),
        None => Holdings::default(),
    };
    case
}

#[test]
fn a_held_blueprint_is_built_not_bought_again() {
    let item = &blueprint_case(1, Some(1)).run().items[0];
    assert_eq!(item.routes, vec![craft(item, true, false)]);
    assert_eq!(item.summary, "craft it · build 30,000cr");
}

#[test]
fn only_the_missing_blueprints_are_bought() {
    let item = &blueprint_case(3, Some(1)).run().items[0];
    assert_eq!(
        item.routes[0],
        Route::Market {
            credits: Some(20_000),
            platinum: None,
            units: 2.0,
        }
    );
    assert_eq!(
        item.summary,
        "3× 2 Market blueprints 40,000cr · build 90,000cr"
    );
    // Unknown stock: every copy may need its blueprint, and crafting isn't known to be ready.
    let item = &blueprint_case(2, None).run().items[0];
    assert_eq!(
        item.routes,
        vec![
            Route::Market {
                credits: Some(20_000),
                platinum: None,
                units: 2.0,
            },
            craft(item, false, false),
        ]
    );
}

const ORE: &str = "/Lotus/Some/Ore";

/// One finished item: its blueprint held, a recipe of 10 ore and 30,000cr, and a vendor
/// selling it finished for 1 token, which you hold.
fn ready_case(ore: Option<u64>, credits: Option<u64>) -> Case {
    let path = "/Lotus/Some/FinishedGear";
    let bp = "/Lotus/Some/FinishedGearBlueprint";
    let token = "/Lotus/Types/Items/MiscItems/SomeToken";
    let mut gear = facts("Some Gear", vec![]);
    gear.recipes = vec![Recipe {
        blueprint: Some(bp.to_owned()),
        credits: Some(30_000),
        build_secs: Some(86_400),
        ingredients: vec![Ingredient {
            path: ORE.to_owned(),
            name: "Some Ore".to_owned(),
            count: 10,
        }],
        ..Recipe::default()
    }];
    let mut case = Case::new(vec![need(path, 1)], vec![(path, gear)]);
    let mut counts = vec![(bp, 1), (token, 1)];
    if let Some(ore) = ore {
        counts.push((ORE, ore));
    }
    case.holdings = holdings(&counts);
    case.holdings.credits = credits;
    case.stock = vec![StockOffer {
        item: path.to_owned(),
        vendor: "Vendor".to_owned(),
        currency: token.to_owned(),
        cost: 1,
        credits: None,
        until: None,
    }];
    case
}

#[test]
fn crafting_goes_first_only_when_everything_for_it_is_held() {
    let view = ready_case(Some(10), Some(30_000)).run();
    let item = &view.items[0];
    assert_eq!(item.routes[0], craft(item, true, true));
    // Short of ore, short of credits, or credits unknown: the affordable vendor goes first.
    for case in [
        ready_case(Some(0), Some(30_000)),
        ready_case(Some(10), Some(29_999)),
        ready_case(Some(10), None),
    ] {
        let view = case.run();
        let item = &view.items[0];
        let routes = &item.routes;
        assert!(matches!(routes[0], Route::Vendor { .. }), "{routes:?}");
        assert!(routes.contains(&craft(item, true, false)));
    }
    // An unknown inventory proves nothing either.
    let mut case = ready_case(Some(10), Some(30_000));
    case.holdings.counts = None;
    assert!(matches!(
        case.run().items[0].routes[0],
        Route::Market { .. } | Route::Vendor { .. }
    ));
}

const REQUIEM_ETERNA: &str = "/Lotus/Types/Game/Projections/T5VoidProjectionImmortalOmniA";
const LOHK: &str = "/Lotus/Upgrades/Mods/Immortal/ImmortalOneMod";

fn lohk_case() -> Case {
    let lohk = facts(
        "Lohk",
        vec![Source::Relic {
            relic: REQUIEM_ETERNA.to_owned(),
            name: "Requiem Eterna".to_owned(),
            rarity: "Rare",
            chances: Chances::Unrefinable(9.5),
            vaulted: false,
        }],
    );
    Case::new(vec![need(LOHK, 1)], vec![(LOHK, lohk)])
}

#[test]
fn a_relic_that_cannot_be_refined_cracks_at_its_one_chance() {
    let mut case = lohk_case();
    // Requiem Eterna is held under its bare path; a refinement suffix is some other item.
    case.holdings = holdings(&[(REQUIEM_ETERNA, 2), (&format!("{REQUIEM_ETERNA}Gold"), 5)]);
    let Route::Relic {
        refinement,
        chance,
        held,
        ..
    } = &case.run().items[0].routes[0]
    else {
        panic!("expected a relic route");
    };
    assert_eq!(*refinement, Refinement::Intact);
    assert!((chance - 0.095).abs() < 1e-12);
    assert_eq!(*held, Some(2));
}

#[test]
fn an_unheld_relic_that_cannot_be_refined_is_held_zero_times() {
    let mut case = lohk_case();
    case.holdings = holdings(&[]);
    let Route::Relic { held, runs, .. } = &case.run().items[0].routes[0] else {
        panic!("expected a relic route");
    };
    assert_eq!(*held, Some(0));
    assert!((runs - 1.0 / 0.095).abs() < 1e-9);
}

fn vendor(availability: Availability, cost: Option<u32>) -> Source {
    Source::Vendor {
        vendor: "Ergo Glast".to_owned(),
        currency: Some("/Lotus/Types/Items/MiscItems/SomeToken".to_owned()),
        cost,
        availability,
    }
}

#[test]
fn only_a_priced_offer_always_on_sale_is_a_vendor_route() {
    let path = "/Lotus/Some/VendorItem";
    let not_routes = [
        // Live and rotating stock only counts as the worldstate's stock list says.
        vendor(Availability::Rotating, Some(40)),
        vendor(Availability::LiveNow, Some(40)),
        vendor(Availability::Unknown, Some(40)),
        // A price the data doesn't give can't be ranked.
        vendor(Availability::Always, None),
        Source::Vendor {
            vendor: "Ergo Glast".to_owned(),
            currency: None,
            cost: Some(40),
            availability: Availability::Always,
        },
    ];
    for source in not_routes {
        let view = Case::new(
            vec![need(path, 1)],
            vec![(path, facts("Some Item", vec![source.clone()]))],
        )
        .run();
        assert!(view.items.is_empty(), "{source:?} gave {:?}", view.items);
        assert_eq!(view.no_source.len(), 1);
    }
    let view = Case::new(
        vec![need(path, 1)],
        vec![(
            path,
            facts("Some Item", vec![vendor(Availability::Always, Some(40))]),
        )],
    )
    .run();
    assert!(matches!(
        &view.items[0].routes[..],
        [Route::Vendor {
            cost: 40,
            until: None,
            ..
        }]
    ));
}

#[test]
fn a_syndicate_offering_without_a_rank_names_none() {
    let path = "/Lotus/Some/SimarisItem";
    let view = Case::new(
        vec![need(path, 1)],
        vec![(
            path,
            facts(
                "Some Item",
                vec![Source::Syndicate {
                    syndicate: "Cephalon Simaris".to_owned(),
                    vendor: None,
                    rank: None,
                    standing: Some(25_000),
                }],
            ),
        )],
    )
    .run();
    let item = &view.items[0];
    assert!(matches!(
        &item.routes[0],
        Route::Standing { rank: None, .. }
    ));
    assert_eq!(item.summary, "25,000 Cephalon Simaris standing");
}

#[test]
fn refining_is_no_route_to_the_rewards() {
    // A refined relic is made from the Intact one; that plan is F5's, not a way to get a part.
    let path = "/Lotus/Types/Game/Projections/T4VoidProjectionMiragePrimeBGold";
    let view = Case::new(
        vec![need(path, 1)],
        vec![(
            path,
            facts(
                "Axi A3 Relic [Flawless]",
                vec![Source::Refine {
                    from: format!("{AXI_A3}Bronze"),
                    void_traces: 50,
                }],
            ),
        )],
    )
    .run();
    assert!(view.items.is_empty());
    assert_eq!(view.no_source.len(), 1);
}

const ALLOY: &str = "/Lotus/Some/Alloy";
const ALLOY_BP: &str = "/Lotus/Some/AlloyBlueprint";

/// A batch recipe: one build yields 20 for 20 ore and 1,000cr. `consumed` is whether the
/// blueprint is used up by a build (Eidolon alloys keep theirs).
fn alloy_case(missing: u32, consumed: Option<bool>, held: &[(&str, u64)], credits: u64) -> Case {
    let mut alloy = facts("Some Alloy", vec![]);
    alloy.recipes = vec![Recipe {
        blueprint: Some(ALLOY_BP.to_owned()),
        credits: Some(1_000),
        build_secs: Some(60),
        ingredients: vec![Ingredient {
            path: ORE.to_owned(),
            name: "Some Ore".to_owned(),
            count: 20,
        }],
        quantity: Some(20),
        consumed,
    }];
    let mut case = Case::new(vec![need(ALLOY, missing)], vec![(ALLOY, alloy)]);
    case.holdings = holdings(held);
    case.holdings.credits = Some(credits);
    case
}

#[test]
fn a_kept_blueprint_builds_every_batch() {
    // 21 missing at 20 a build is two builds, from the one blueprint, which a build keeps.
    let view = alloy_case(21, Some(false), &[(ALLOY_BP, 1), (ORE, 40)], 2_000).run();
    let item = &view.items[0];
    let build = item.build.as_ref().unwrap();
    assert_eq!(build.builds, 2);
    assert_eq!(build.credits, Some(2_000));
    assert_eq!(build.blueprint.as_ref().unwrap().needed, 1);
    assert_eq!(build.resources[0].needed, 40);
    assert_eq!(item.routes[0], craft(item, true, true));
    assert_eq!(item.summary, "21× craft it · build 2,000cr");

    // 20 missing is one build; one ore short of the second batch is not ready.
    let build = alloy_case(20, Some(false), &[(ALLOY_BP, 1), (ORE, 20)], 1_000)
        .run()
        .items[0]
        .build
        .clone()
        .unwrap();
    assert_eq!((build.builds, build.credits), (1, Some(1_000)));
    let view = alloy_case(21, Some(false), &[(ALLOY_BP, 1), (ORE, 39)], 2_000).run();
    let item = &view.items[0];
    assert_eq!(item.routes[0], craft(item, true, false));
}

#[test]
fn a_consumed_or_unknown_blueprint_is_needed_once_per_build() {
    for consumed in [Some(true), None] {
        let view = alloy_case(21, consumed, &[(ALLOY_BP, 1), (ORE, 40)], 2_000).run();
        let item = &view.items[0];
        assert_eq!(
            item.build
                .as_ref()
                .unwrap()
                .blueprint
                .as_ref()
                .unwrap()
                .needed,
            2
        );
        assert_eq!(item.routes[0], craft(item, false, false), "{consumed:?}");
        let view = alloy_case(21, consumed, &[(ALLOY_BP, 2), (ORE, 40)], 2_000).run();
        let item = &view.items[0];
        assert_eq!(item.routes[0], craft(item, true, true), "{consumed:?}");
    }
}

const DETRON: &str = "/Lotus/Some/Detron";
const DETRON_BP: &str = "/Lotus/Some/DetronBlueprint";
const HANDCANNON_BP: &str = "/Lotus/Some/CorpusHandcannonBlueprint";

/// Two recipes for one result, as DE's export gives Detron: the dearer one sorts first.
fn detron_case(held: &[(&str, u64)]) -> Case {
    let mut detron = facts("Detron", vec![]);
    detron.recipes = vec![
        Recipe {
            blueprint: Some(HANDCANNON_BP.to_owned()),
            credits: Some(25_000),
            ingredients: vec![Ingredient {
                path: NEURODES.to_owned(),
                name: "Neurodes".to_owned(),
                count: 5,
            }],
            ..Recipe::default()
        },
        Recipe {
            blueprint: Some(DETRON_BP.to_owned()),
            credits: Some(15_000),
            ingredients: vec![Ingredient {
                path: OROKIN_CELL.to_owned(),
                name: "Orokin Cell".to_owned(),
                count: 10,
            }],
            ..Recipe::default()
        },
    ];
    let mut case = Case::new(vec![need(DETRON, 1)], vec![(DETRON, detron)]);
    case.holdings = holdings(held);
    case.holdings.credits = Some(15_000);
    case
}

fn crafts(item: &source_planner::ItemRoutes) -> Vec<(Option<String>, bool, bool)> {
    item.routes
        .iter()
        .filter_map(|route| match route {
            Route::Craft {
                blueprint_held,
                ready,
                build,
            } => Some((
                build.blueprint.as_ref().map(|b| b.path.clone()),
                *blueprint_held,
                *ready,
            )),
            _ => None,
        })
        .collect()
}

#[test]
fn every_recipe_is_a_craft_route_and_the_held_one_leads() {
    let view = detron_case(&[(DETRON_BP, 1), (OROKIN_CELL, 10)]).run();
    let item = &view.items[0];
    assert_eq!(
        crafts(item),
        vec![
            (Some(DETRON_BP.to_owned()), true, true),
            (Some(HANDCANNON_BP.to_owned()), false, false),
        ]
    );
    assert_eq!(item.routes[0], craft(item, true, true));
    assert_eq!(item.build.as_ref().unwrap().credits, Some(15_000));
    assert_eq!(item.summary, "craft it · build 15,000cr");

    // Holding the other blueprint turns the order round, with its own prerequisites.
    let view = detron_case(&[(HANDCANNON_BP, 1), (OROKIN_CELL, 10)]).run();
    let item = &view.items[0];
    assert_eq!(
        crafts(item),
        vec![
            (Some(HANDCANNON_BP.to_owned()), true, false),
            (Some(DETRON_BP.to_owned()), false, false),
        ]
    );
    assert_eq!(item.build.as_ref().unwrap().credits, Some(25_000));
    assert_eq!(item.build.as_ref().unwrap().resources[0].path, NEURODES);

    // Neither is ready: the held blueprint leads, though the graph lists it second.
    let view = detron_case(&[(DETRON_BP, 1), (OROKIN_CELL, 9)]).run();
    let item = &view.items[0];
    assert_eq!(
        crafts(item),
        vec![
            (Some(DETRON_BP.to_owned()), true, false),
            (Some(HANDCANNON_BP.to_owned()), false, false),
        ]
    );
    assert_eq!(item.build.as_ref().unwrap().credits, Some(15_000));
}

#[test]
fn unknown_blueprint_stock_buys_the_blueprints_the_builds_take() {
    // 21 missing at 20 a build from one kept blueprint: at most one blueprint to buy.
    let mut case = alloy_case(21, Some(false), &[], 2_000);
    case.holdings.counts = None;
    let alloy = case.facts.get_mut(ALLOY).unwrap();
    alloy.sources = vec![Source::Market {
        platinum: None,
        blueprint_credits: Some(1_000),
    }];
    let item = &case.run().items[0];
    assert!(
        item.routes.contains(&Route::Market {
            credits: Some(1_000),
            platinum: None,
            units: 1.0,
        }),
        "{:?}",
        item.routes
    );
    assert_eq!(
        item.summary,
        "21× 1 Market blueprint 1,000cr · build 2,000cr"
    );
}
