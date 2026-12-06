//! Routes per missing item. Paths, chances, prices and held counts are cut from the real WFCD
//! catalog, relic table, relics.run prices and the scrubbed DB copy (2026-12-06); the wiki text is
//! synthetic, because wiki content is never committed.

use std::collections::BTreeMap;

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
        rarity: Some("Rare".to_owned()),
        chances: RARE,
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
        live: BTreeMap::new(),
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
                platinum_live: None,
                platinum_daily: Some(27.0),
            },
        ]
    );
    // A vaulted relic you hold still drops it: not a buy-only (V) part.
    assert!(!item.vaulted);
    assert_eq!(item.summary, "~50 runs of Axi A3 Intact or 27p");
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
    assert_eq!(*held, Some(7));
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
            platinum_live: None,
            platinum_daily: Some(30.0),
        }]
    );
    assert_eq!(item.summary, "(V) 30p");
}

#[test]
fn a_live_order_is_quoted_before_the_daily_price() {
    let mut case = akbolto_case();
    case.prices.live.insert(AKBOLTO_RECEIVER.to_owned(), 25);
    let item = &case.run().items[0];
    assert!(item.routes.contains(&Route::Buy {
        platinum_live: Some(25),
        platinum_daily: Some(27.0),
    }));
    assert_eq!(item.summary, "~50 runs of Axi A3 Intact or 25p");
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
    assert_eq!(item.summary, "~21 runs of Deimos/Formido rot A");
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
    assert_eq!(item.summary, "~3 runs of Nightmare Granum Void rot C or 2p");
}

#[test]
fn a_syndicate_offering_shows_the_standing_you_hold() {
    let blade = facts(
        "Onorix Blade",
        vec![Source::Syndicate {
            syndicate: "New Loka".to_owned(),
            vendor: None,
            rank: "Bountiful".to_owned(),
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
            rank: "Bountiful".to_owned(),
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
            rank: "Bountiful".to_owned(),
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
            ducats: 350,
            credits: 110_000,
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
            held: Some(210),
            until: Some(1_796_800_000),
        }]
    );
    assert_eq!(item.summary, "350 Orokin Ducats at Baro Ki'Teer");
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
    assert_eq!(item.summary, "Ceres, Saturn, and Deimos");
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
    neuroptics.build = Some(Recipe {
        credits: Some(15_000),
        build_secs: Some(43_200),
        ingredients: vec![Ingredient {
            path: NEURODES.to_owned(),
            name: "Neurodes".to_owned(),
            count: 3,
        }],
    });
    let mut case = Case::new(
        vec![need(GAUSS_NEUROPTICS, 2)],
        vec![(GAUSS_NEUROPTICS, neuroptics)],
    );
    case.holdings = holdings(&[(NEURODES, 4)]);
    let item = &case.run().items[0];
    assert_eq!(
        item.build,
        Some(Build {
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
        "~28 runs of Sedna/Kappa rot C · build 30,000cr"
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
