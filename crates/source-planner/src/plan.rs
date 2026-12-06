use std::cmp::Ordering;
use std::collections::BTreeMap;

use crate::input::{Holdings, ItemFacts, Need, Prices, Recipe, Source, Sources, StockOffer};
use crate::route::{
    Build, Credit, Event, FarmSource, ItemRoutes, Named, Refinement, ResourceUse, Route, RoutesView,
};

const DUCATS: &str = "/Lotus/Types/Items/MiscItems/PrimeBucks";
const AYA: &str = "/Lotus/Types/Items/MiscItems/SchismKey";
/// Regal Aya is an account counter (`PrimeTokens`), not an inventory row.
const REGAL_AYA: &str = "/Lotus/Types/Items/MiscItems/PrimeTokens";

/// Everything one planning pass reads.
#[derive(Clone, Copy, Debug)]
pub struct PlanInput<'a> {
    pub needs: &'a [Need],
    /// Facts per path, for every needed path and every item a need completes.
    pub facts: &'a BTreeMap<String, ItemFacts>,
    pub holdings: &'a Holdings,
    pub prices: &'a Prices,
    /// Vendor offers in stock right now. Baro and Varzia only count from here: the catalog
    /// saying Baro once sold an item is no route while he is away.
    pub stock: &'a [StockOffer],
    pub sources: Sources,
}

pub fn plan(input: &PlanInput<'_>) -> RoutesView {
    let mut view = RoutesView {
        available: true,
        ..RoutesView::default()
    };
    for need in input.needs {
        let name = name_of(input.facts, &need.path);
        let Some(facts) = input.facts.get(&need.path) else {
            view.no_source.push(Named {
                path: need.path.clone(),
                name,
            });
            continue;
        };
        let (mut routes, vaulted) = routes_for(input, need, facts);
        if routes.is_empty() {
            view.no_source.push(Named {
                path: need.path.clone(),
                name,
            });
            continue;
        }
        if input.sources == Sources::RelicsOnly {
            routes.retain(|r| matches!(r, Route::Relic { .. }));
            if routes.is_empty() {
                view.hidden_by_sources += 1;
                continue;
            }
        }
        let build = facts
            .build
            .as_ref()
            .map(|recipe| build_for(recipe, need.count, input.holdings));
        view.items.push(ItemRoutes {
            path: need.path.clone(),
            name,
            count: need.count,
            for_items: need
                .for_items
                .iter()
                .map(|path| Named {
                    path: path.clone(),
                    name: name_of(input.facts, path),
                })
                .collect(),
            vaulted,
            summary: summary(&routes, vaulted, build.as_ref()),
            routes,
            build,
        });
    }
    view
}

fn name_of(facts: &BTreeMap<String, ItemFacts>, path: &str) -> String {
    facts
        .get(path)
        .map_or_else(|| path.to_owned(), |f| f.name.clone())
}

/// Every route for one need, cheapest first, and whether it is a (V) buy candidate: only
/// vaulted relics drop it and you hold none of them.
fn routes_for(input: &PlanInput<'_>, need: &Need, facts: &ItemFacts) -> (Vec<Route>, bool) {
    let count = f64::from(need.count.max(1));
    let mut routes = Vec::new();
    let mut any_relic = false;
    let mut open_relic = false;
    // Dojo research and quest rewards the wiki states, where the item graph doesn't type that
    // kind of source itself. Each becomes exactly one route.
    let from_wiki: Vec<Source> = facts.wiki.as_ref().map_or_else(Vec::new, |wiki| {
        crate::wiki::typed_sources(&wiki.text)
            .into_iter()
            .filter(|typed| {
                !facts
                    .sources
                    .iter()
                    .any(|s| std::mem::discriminant(s) == std::mem::discriminant(typed))
            })
            .collect()
    });
    for source in facts.sources.iter().chain(&from_wiki) {
        match source {
            Source::Relic {
                relic,
                name,
                chances,
                vaulted,
                ..
            } => {
                any_relic = true;
                let (held, refinement) = relic_holding(input.holdings, relic);
                // A vaulted relic is only a route while you hold one; unknown holdings keep it.
                if *vaulted && held == Some(0) {
                    continue;
                }
                let chance = chances[refinement as usize] / 100.0;
                if chance <= 0.0 {
                    continue;
                }
                open_relic = true;
                routes.push(Route::Relic {
                    relic_path: relic.clone(),
                    relic_name: name.clone(),
                    refinement,
                    chance,
                    runs: count / chance,
                    held,
                    vaulted: *vaulted,
                });
            }
            Source::Mission {
                node,
                mission_type,
                rotation,
                chance,
                quantity,
            } => push_farm(
                &mut routes,
                FarmSource::Mission,
                node,
                Some(mission_type),
                *rotation,
                *chance,
                *quantity,
                count,
            ),
            Source::Bounty {
                place,
                bounty,
                rotation,
                chance,
                quantity,
                ..
            } => push_farm(
                &mut routes,
                FarmSource::Bounty,
                place,
                Some(bounty),
                *rotation,
                *chance,
                *quantity,
                count,
            ),
            Source::Activity {
                name,
                rotation,
                chance,
                quantity,
            } => push_farm(
                &mut routes,
                FarmSource::Activity,
                name,
                None,
                *rotation,
                *chance,
                *quantity,
                count,
            ),
            Source::Enemy {
                enemy,
                chance,
                quantity,
            } => push_farm(
                &mut routes,
                FarmSource::Enemy,
                enemy,
                None,
                None,
                *chance,
                *quantity,
                count,
            ),
            Source::Other {
                location,
                chance,
                quantity,
            } => push_farm(
                &mut routes,
                FarmSource::Other,
                location,
                None,
                None,
                *chance,
                *quantity,
                count,
            ),
            Source::Syndicate {
                syndicate,
                vendor,
                rank,
                standing,
            } => {
                let held = held_standing(input.holdings, syndicate);
                routes.push(Route::Standing {
                    syndicate: syndicate.clone(),
                    vendor: vendor.clone(),
                    rank: rank.clone(),
                    standing: *standing,
                    held_standing: held.map(|(s, _)| s),
                    rank_held: held.and_then(|(_, t)| t),
                });
            }
            Source::Market {
                blueprint_credits: Some(credits),
                ..
            } => routes.push(Route::Market { credits: *credits }),
            Source::Market { .. } => {}
            Source::DojoResearch { lab } => routes.push(Route::Research {
                lab: lab.clone(),
                hours: None,
            }),
            Source::Quest { quest } => routes.push(Route::Event {
                event: Event::Quest,
                name: Some(quest.clone()),
            }),
            Source::Invasion => push_event(&mut routes, Event::Invasion),
            Source::Circuit => push_event(&mut routes, Event::Circuit),
            Source::Nightwave { .. } => push_event(&mut routes, Event::Nightwave),
            Source::Adversary { kind } => push_event(
                &mut routes,
                match kind {
                    crate::Adversary::KuvaLich => Event::KuvaLich,
                    crate::Adversary::SisterOfParvos => Event::SisterOfParvos,
                    crate::Adversary::TechnocyteCoda => Event::TechnocyteCoda,
                },
            ),
            // Only live stock (below) makes these a route.
            Source::Vendor { .. } | Source::Baro { .. } | Source::Varzia { .. } => {}
        }
    }
    for offer in input.stock.iter().filter(|o| o.item == need.path) {
        routes.push(Route::Vendor {
            vendor: offer.vendor.clone(),
            currency: offer.currency.clone(),
            currency_name: currency_name(&offer.currency),
            cost: offer.cost,
            held: if offer.currency == REGAL_AYA {
                input.holdings.regal_aya
            } else {
                input.holdings.count(&offer.currency)
            },
            until: offer.until,
        });
    }
    if let Some(places) = &facts.location {
        routes.push(Route::Location {
            places: places.clone(),
        });
    }
    // A price proves the item trades, whatever the catalog's flag says (Stropha's Stock).
    let live = input.prices.live.get(&need.path).copied();
    let daily = input.prices.daily.get(&need.path).copied();
    if live.is_some() || daily.is_some() {
        routes.push(Route::Buy {
            platinum_live: live,
            platinum_daily: daily,
        });
    }
    // The wiki's text shows where nothing but the wiki says how to get it, and stays next to
    // the routes typed from it as their credited source.
    let structured = routes
        .iter()
        .filter(|r| !matches!(r, Route::Buy { .. }))
        .count();
    if structured == from_wiki.len()
        && let Some(wiki) = &facts.wiki
    {
        routes.push(Route::Text {
            text: wiki.text.clone(),
            credit: Credit::Wiki,
            url: wiki.url.clone(),
        });
    }
    routes.sort_by(cheapest_first);
    (routes, any_relic && !open_relic)
}

#[allow(clippy::too_many_arguments)]
fn push_farm(
    routes: &mut Vec<Route>,
    source: FarmSource,
    place: &str,
    activity: Option<&String>,
    rotation: Option<char>,
    percent: f64,
    quantity: u32,
    count: f64,
) {
    let chance = percent / 100.0;
    let quantity = quantity.max(1);
    if chance <= 0.0 {
        return;
    }
    routes.push(Route::Farm {
        source,
        place: place.to_owned(),
        activity: activity.cloned(),
        rotation: rotation.map(String::from),
        chance,
        quantity,
        runs: count / (f64::from(quantity) * chance),
    });
}

fn push_event(routes: &mut Vec<Route>, event: Event) {
    routes.push(Route::Event { event, name: None });
}

/// Held copies across all refinements, and the best refinement you hold (Intact when none).
fn relic_holding(holdings: &Holdings, relic: &str) -> (Option<u64>, Refinement) {
    let mut total = Some(0);
    let mut best = Refinement::Intact;
    for refinement in Refinement::ALL {
        let held = holdings.count(&format!("{relic}{}", refinement.path_suffix()));
        if held.unwrap_or(0) > 0 {
            best = refinement;
        }
        total = total.zip(held).map(|(a, b)| a + b);
    }
    (total, best)
}

/// The inventory's affiliation tag per syndicate display name, as WFCD writes the name.
/// *(verify)* against a real `Affiliations` array; the tags come from SpaceNinjaServer.
const SYNDICATE_TAGS: &[(&str, &str)] = &[
    ("Steel Meridian", "SteelMeridianSyndicate"),
    ("Arbiters of Hexis", "ArbitersSyndicate"),
    ("Cephalon Suda", "CephalonSudaSyndicate"),
    ("The Perrin Sequence", "PerrinSyndicate"),
    ("Red Veil", "RedVeilSyndicate"),
    ("New Loka", "NewLokaSyndicate"),
    ("Cephalon Simaris", "LibrarySyndicate"),
    ("Conclave", "ConclaveSyndicate"),
    ("Ostron", "CetusSyndicate"),
    ("The Quills", "QuillsSyndicate"),
    ("Solaris United", "SolarisSyndicate"),
    ("Vox Solaris", "VoxSyndicate"),
    ("Ventkids", "VentKidsSyndicate"),
    ("Entrati", "EntratiSyndicate"),
    ("Necraloid", "NecraloidSyndicate"),
    ("The Holdfasts", "ZarimanSyndicate"),
    ("Kahl's Garrison", "KahlSyndicate"),
    ("Cavia", "EntratiLabSyndicate"),
    ("The Hex", "HexSyndicate"),
];

/// (standing, rank) you hold with a syndicate. `None` while the account or the tag is unknown;
/// a known account without the syndicate holds zero standing at an unknown rank.
fn held_standing(holdings: &Holdings, syndicate: &str) -> Option<(i64, Option<i32>)> {
    let tag = SYNDICATE_TAGS
        .iter()
        .find(|(name, _)| *name == syndicate)?
        .1;
    let standings = holdings.syndicates.as_ref()?;
    Some(
        standings
            .iter()
            .find(|s| s.tag == tag)
            .map_or((0, None), |s| (s.standing, s.title)),
    )
}

fn currency_name(path: &str) -> String {
    match path {
        DUCATS => "Orokin Ducats".to_owned(),
        AYA => "Aya".to_owned(),
        REGAL_AYA => "Regal Aya".to_owned(),
        other => other.rsplit('/').next().unwrap_or(other).to_owned(),
    }
}

/// Runs first (relics and farming, by expected runs), then what costs in-game currency or
/// standing, then plat, then the wiki's text. Plat is real money, so any in-game route comes
/// before it.
fn cheapest_first(a: &Route, b: &Route) -> Ordering {
    fn tier(route: &Route) -> (u8, f64) {
        match route {
            Route::Relic { runs, .. } | Route::Farm { runs, .. } => (0, *runs),
            Route::Vendor { .. } => (1, 0.0),
            Route::Standing { .. } => (2, 0.0),
            Route::Market { credits } => (3, f64::from(*credits)),
            Route::Research { .. } => (4, 0.0),
            Route::Event { .. } => (5, 0.0),
            Route::Location { .. } => (6, 0.0),
            Route::Buy { .. } => (7, 0.0),
            Route::Text { .. } => (8, 0.0),
        }
    }
    let (ta, ca) = tier(a);
    let (tb, cb) = tier(b);
    ta.cmp(&tb).then(ca.total_cmp(&cb))
}

fn build_for(recipe: &Recipe, count: u32, holdings: &Holdings) -> Build {
    let copies = u64::from(count.max(1));
    Build {
        credits: recipe.credits.map(|c| u64::from(c) * copies),
        build_secs: recipe.build_secs.map(u64::from),
        resources: recipe
            .ingredients
            .iter()
            .map(|ingredient| ResourceUse {
                path: ingredient.path.clone(),
                name: ingredient.name.clone(),
                held: holdings.count(&ingredient.path),
                needed: ingredient.count * copies,
            })
            .collect(),
    }
}

/// \"~50 runs of Axi A3 Intact or 27p · build 30,000cr\": the cheapest in-game route, then the
/// plat price, then the build cost.
fn summary(routes: &[Route], vaulted: bool, build: Option<&Build>) -> String {
    let mut parts = Vec::new();
    if let Some(first) = routes.iter().find(|r| !matches!(r, Route::Buy { .. })) {
        parts.push(describe(first));
    }
    if let Some(buy) = routes.iter().find_map(|r| match r {
        Route::Buy {
            platinum_live,
            platinum_daily,
        } => platinum_live
            .map(f64::from)
            .or(*platinum_daily)
            .map(|p| format!("{}p", p.round())),
        _ => None,
    }) {
        parts.push(buy);
    }
    let mut line = parts.join(" or ");
    if vaulted {
        line.insert_str(0, "(V) ");
    }
    if let Some(credits) = build.and_then(|b| b.credits).filter(|c| *c > 0) {
        line.push_str(&format!(" · build {}cr", thousands(credits)));
    }
    line
}

fn describe(route: &Route) -> String {
    match route {
        Route::Relic {
            relic_name,
            refinement,
            runs,
            ..
        } => format!("{} of {relic_name} {}", runs_text(*runs), refinement.name()),
        Route::Farm {
            place,
            rotation,
            runs,
            ..
        } => {
            let rotation = rotation
                .as_deref()
                .map_or_else(String::new, |r| format!(" rot {r}"));
            format!("{} of {place}{rotation}", runs_text(*runs))
        }
        Route::Vendor {
            vendor,
            currency_name,
            cost,
            ..
        } => format!("{cost} {currency_name} at {vendor}"),
        Route::Standing {
            syndicate, rank, ..
        } => format!("{syndicate} standing ({rank})"),
        Route::Market { credits } => {
            format!("Market blueprint {}cr", thousands(u64::from(*credits)))
        }
        Route::Research { lab: Some(lab), .. } => format!("Dojo research ({lab})"),
        Route::Research { lab: None, .. } => "Dojo research".to_owned(),
        Route::Event { event, name } => match (event, name) {
            (Event::Quest, Some(quest)) => format!("quest: {quest}"),
            (Event::Quest, None) => "a quest".to_owned(),
            (Event::Invasion, _) => "invasions".to_owned(),
            (Event::Circuit, _) => "the Circuit".to_owned(),
            (Event::Nightwave, _) => "Nightwave".to_owned(),
            (Event::KuvaLich, _) => "a Kuva Lich".to_owned(),
            (Event::SisterOfParvos, _) => "a Sister of Parvos".to_owned(),
            (Event::TechnocyteCoda, _) => "a Technocyte Coda".to_owned(),
        },
        Route::Location { places } => places.clone(),
        Route::Text { .. } => "see the wiki".to_owned(),
        Route::Buy { .. } => String::new(),
    }
}

fn runs_text(runs: f64) -> String {
    let runs = runs.round().max(1.0);
    if runs == 1.0 {
        "~1 run".to_owned()
    } else {
        format!("~{runs} runs")
    }
}

fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}
