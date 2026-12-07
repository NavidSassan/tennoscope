use std::cmp::Ordering;
use std::collections::BTreeMap;

use crate::input::{Holdings, ItemFacts, Need, Prices, Recipe, Sources, StockOffer};
use crate::route::{
    Build, Credit, Event, FarmSource, ItemRoutes, Named, Refinement, RelicOffer, ResourceUse,
    Route, RoutesView,
};
use crate::{Availability, Chances, Source};

const DUCATS: &str = "/Lotus/Types/Items/MiscItems/PrimeBucks";
const AYA: &str = "/Lotus/Types/Items/MiscItems/SchismKey";
/// Regal Aya is an account counter (`PrimeTokens`), not an inventory row; this stands for it
/// until F8's `Currency` enum replaces the string on the rebase.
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
    let unknown = ItemFacts::default();
    for need in input.needs {
        let name = name_of(input.facts, &need.path);
        // A path the graph doesn't know may still have a price or stock: every source is
        // evaluated before an item is called sourceless.
        let facts = input.facts.get(&need.path).unwrap_or(&unknown);
        let mut routes = routes_for(input, need, facts);
        if routes.is_empty() {
            view.no_source.push(Named {
                path: need.path.clone(),
                name,
            });
            continue;
        }
        // The preferred recipe's build: crafts go in in preference order and sort stably.
        let build = routes.iter().find_map(|r| match r {
            Route::Craft { build, .. } => Some(build.clone()),
            _ => None,
        });
        if input.sources == Sources::RelicsOnly {
            routes.retain(|r| {
                matches!(
                    r,
                    Route::Relic { .. } | Route::Vendor { relic: Some(_), .. }
                )
            });
            if routes.is_empty() {
                view.hidden_by_sources += 1;
                continue;
            }
        }
        let vaulted = only_vaulted_relics(facts);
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
            summary: summary(&routes, need.count, vaulted, build.as_ref()),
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

/// (V), as the Python reference's `vault_status`: relics drop it and every one of them is
/// vaulted. What you hold doesn't change it; it says the relic farm is closed.
fn only_vaulted_relics(facts: &ItemFacts) -> bool {
    let mut relics = facts
        .sources
        .iter()
        .filter_map(|s| match s {
            Source::Relic { vaulted, .. } => Some(*vaulted),
            _ => None,
        })
        .peekable();
    relics.peek().is_some() && relics.all(|vaulted| vaulted)
}

/// Every route for one need, cheapest first.
fn routes_for(input: &PlanInput<'_>, need: &Need, facts: &ItemFacts) -> Vec<Route> {
    let count = f64::from(need.count.max(1));
    let mut routes = Vec::new();
    // Dojo research and quest rewards the wiki states, where the item graph doesn't type that
    // kind of source itself.
    let wiki = facts
        .wiki
        .as_ref()
        .filter(|w| !w.text.trim().is_empty() && !w.url.is_empty());
    let from_wiki: Vec<Source> = wiki.map_or_else(Vec::new, |wiki| {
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
    // Every recipe, the one to build first: ready, then with its blueprints held.
    let crafts = crafts(facts, need.count, input);
    // Blueprints still to get for the preferred recipe: `None` while it names none or the
    // inventory is unknown.
    let blueprint_short = crafts.first().and_then(|craft| craft.blueprint_short);
    // What the preferred recipe's builds take in blueprints, held or not: the most a Market
    // blueprint route buys while stock is unknown.
    let blueprints_needed = crafts.first().and_then(|craft| match &craft.route {
        Route::Craft { build, .. } => build.blueprint.as_ref().map(|bp| bp.needed),
        _ => None,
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
                if let Some(route) =
                    relic_route(input.holdings, relic, name, chances, *vaulted, count)
                {
                    routes.push(route);
                }
                // A vendor selling the relic itself (Varzia's Prime Resurgence) is a route to
                // its rewards, vaulted or not. It sells Intact copies.
                let chance = match chances {
                    Chances::Refinements(chances) => chances[Refinement::Intact as usize],
                    Chances::Unrefinable(chance) => *chance,
                } / 100.0;
                for offer in input.stock.iter().filter(|o| o.item == *relic) {
                    if chance > 0.0 {
                        routes.push(vendor_route(
                            input.holdings,
                            offer,
                            count / chance,
                            Some(RelicOffer {
                                relic_path: relic.clone(),
                                relic_name: name.clone(),
                                chance,
                            }),
                        ));
                    }
                }
            }
            Source::Mission {
                node,
                mission_type,
                rotation,
                chance,
                quantity,
            } => routes.extend(farm(
                FarmSource::Mission,
                node,
                Some(mission_type),
                None,
                *rotation,
                *chance,
                *quantity,
                need.count,
            )),
            Source::Bounty {
                place,
                bounty,
                rotation,
                stage,
                chance,
                quantity,
            } => routes.extend(farm(
                FarmSource::Bounty,
                place,
                Some(bounty),
                stage.as_ref(),
                *rotation,
                *chance,
                *quantity,
                need.count,
            )),
            Source::Activity {
                name,
                rotation,
                chance,
                quantity,
            } => routes.extend(farm(
                FarmSource::Activity,
                name,
                None,
                None,
                *rotation,
                *chance,
                *quantity,
                need.count,
            )),
            Source::Enemy {
                enemy,
                chance,
                quantity,
            } => routes.extend(farm(
                FarmSource::Enemy,
                enemy,
                None,
                None,
                None,
                *chance,
                *quantity,
                need.count,
            )),
            Source::Other {
                location,
                chance,
                quantity,
            } => routes.extend(farm(
                FarmSource::Other,
                location,
                None,
                None,
                None,
                *chance,
                *quantity,
                need.count,
            )),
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
                platinum,
                blueprint_credits,
            } => {
                // Two routes: the blueprint for credits (then built) and the finished item for
                // platinum (nothing to build).
                if blueprint_credits.is_some() && blueprint_short != Some(0) {
                    routes.push(Route::Market {
                        credits: *blueprint_credits,
                        platinum: None,
                        units: blueprint_short
                            .or(blueprints_needed)
                            .map_or(count, |short| short as f64),
                    });
                }
                if platinum.is_some() {
                    routes.push(Route::Market {
                        credits: None,
                        platinum: *platinum,
                        units: count,
                    });
                }
            }
            Source::DojoResearch { lab } => routes.push(Route::Research {
                lab: lab.clone(),
                hours: None,
            }),
            // Permanent vendor stock (F14: Teshin, Arbitration Honors). Rotating and live stock
            // is a route only as the worldstate's stock list (below) says, and an offer without
            // its price can't be ranked.
            Source::Vendor {
                vendor,
                currency: Some(currency),
                cost: Some(cost),
                availability: Availability::Always,
            } => routes.push(vendor_route(
                input.holdings,
                &StockOffer {
                    item: need.path.clone(),
                    vendor: vendor.clone(),
                    currency: currency.clone(),
                    cost: u64::from(*cost),
                    credits: None,
                    until: None,
                },
                count,
                None,
            )),
            Source::Quest { quest } => push_event(&mut routes, Event::Quest, Some(quest), None),
            Source::Invasion => push_event(&mut routes, Event::Invasion, None, None),
            Source::Circuit => push_event(&mut routes, Event::Circuit, None, None),
            Source::Nightwave { cred } => push_event(&mut routes, Event::Nightwave, None, *cred),
            Source::Adversary { kind } => push_event(
                &mut routes,
                match kind {
                    crate::Adversary::KuvaLich => Event::KuvaLich,
                    crate::Adversary::SisterOfParvos => Event::SisterOfParvos,
                    crate::Adversary::TechnocyteCoda => Event::TechnocyteCoda,
                },
                None,
                None,
            ),
            // Only live stock (below) makes these a route: the catalog saying Baro once sold it
            // is no route while he is away.
            Source::Vendor { .. } | Source::Baro { .. } | Source::Varzia { .. } => {}
            // Refining a relic is F5's plan, not a way to get a part.
            Source::Refine { .. } => {}
        }
    }
    for offer in input.stock.iter().filter(|o| o.item == need.path) {
        routes.push(vendor_route(input.holdings, offer, count, None));
    }
    if let Some(places) = &facts.location {
        routes.push(Route::Location {
            places: places.clone(),
        });
    }
    // Crafting stays its own route wherever a recipe is known, next to buying it finished.
    routes.extend(crafts.into_iter().map(|craft| craft.route));
    // A price proves the item trades, whatever the catalog's flag says (Stropha's Stock).
    let total_live = input.prices.live_total.get(&need.path).copied();
    let unit_daily = input.prices.daily.get(&need.path).copied();
    if total_live.is_some() || unit_daily.is_some() {
        routes.push(Route::Buy {
            total_live,
            unit_daily,
            total_daily: unit_daily.map(|p| p * count),
        });
    }
    // The wiki's text shows where nothing but the wiki says how to get the item, and next to
    // every route read out of it, as that route's credited source.
    let structured = routes.iter().any(|r| !matches!(r, Route::Buy { .. }));
    if let Some(wiki) = wiki
        && (!structured || !from_wiki.is_empty())
    {
        routes.push(Route::Text {
            text: wiki.text.clone(),
            credit: Credit::Wiki,
            url: wiki.url.clone(),
        });
    }
    routes.sort_by(cheapest_first);
    routes
}

/// One recipe's Craft route, with the blueprints it still lacks.
struct Craft {
    route: Route,
    blueprint_short: Option<u64>,
}

/// A Craft route per recipe, ready ones first, then those whose blueprints are held; ties keep
/// the item graph's order.
fn crafts(facts: &ItemFacts, count: u32, input: &PlanInput<'_>) -> Vec<Craft> {
    let mut crafts: Vec<Craft> = facts
        .recipes
        .iter()
        .map(|recipe| {
            let build = build_for(recipe, count, input);
            let blueprint_short = build
                .blueprint
                .as_ref()
                .and_then(|bp| bp.held.map(|held| bp.needed.saturating_sub(held)));
            let blueprint_held = blueprint_short == Some(0);
            let ready = blueprint_held && can_build(recipe, build.builds, input.holdings);
            Craft {
                route: Route::Craft {
                    blueprint_held,
                    ready,
                    build,
                },
                blueprint_short,
            }
        })
        .collect();
    crafts.sort_by_key(|craft| match craft.route {
        Route::Craft {
            ready,
            blueprint_held,
            ..
        } => (!ready, !blueprint_held),
        _ => (true, true),
    });
    crafts
}

/// Whether the ingredients and credits for `builds` builds are known to be held.
fn can_build(recipe: &Recipe, builds: u64, holdings: &Holdings) -> bool {
    let credits = recipe
        .credits
        .zip(holdings.credits)
        .is_some_and(|(cost, held)| u64::from(cost) * builds <= held);
    credits
        && recipe.ingredients.iter().all(|ingredient| {
            holdings
                .count(&ingredient.path)
                .is_some_and(|held| held >= ingredient.count * builds)
        })
}

/// Crack a relic: at the refinement you hold with the best chance for this reward. A vaulted
/// relic is a route only while you may hold one; an unvaulted one also when you hold none,
/// because you can farm it.
fn relic_route(
    holdings: &Holdings,
    relic: &str,
    name: &str,
    chances: &Chances,
    vaulted: bool,
    count: f64,
) -> Option<Route> {
    // A relic that cannot be refined (Requiem Eterna) is held under its bare path, at its one
    // chance; it reads as Intact.
    let refinable = matches!(chances, Chances::Refinements(_));
    let chances = match *chances {
        Chances::Refinements(chances) => chances,
        Chances::Unrefinable(chance) => {
            let mut only = [0.0; 4];
            only[Refinement::Intact as usize] = chance;
            only
        }
    };
    let held_at = |refinement: Refinement| {
        if refinable {
            holdings.count(&format!("{relic}{}", refinement.path_suffix()))
        } else if refinement == Refinement::Intact {
            holdings.count(relic)
        } else {
            holdings.count(relic).map(|_| 0)
        }
    };
    let best = Refinement::ALL
        .into_iter()
        .filter(|r| held_at(*r).unwrap_or(0) > 0)
        // Ties go to the lower refinement: it costs fewer traces to have.
        .max_by(|a, b| {
            chances[*a as usize]
                .total_cmp(&chances[*b as usize])
                .then(b.cmp(a))
        });
    let known = holdings.counts.is_some();
    if vaulted && known && best.is_none() {
        return None;
    }
    let refinement = best.unwrap_or(Refinement::Intact);
    let chance = chances[refinement as usize] / 100.0;
    (chance > 0.0).then(|| Route::Relic {
        relic_path: relic.to_owned(),
        relic_name: name.to_owned(),
        refinement,
        chance,
        runs: count / chance,
        held: held_at(refinement),
        vaulted,
    })
}

#[allow(clippy::too_many_arguments)]
fn farm(
    source: FarmSource,
    place: &str,
    activity: Option<&String>,
    stage: Option<&String>,
    rotation: Option<char>,
    percent: f64,
    quantity: u32,
    missing: u32,
) -> Option<Route> {
    let chance = percent / 100.0;
    let quantity = quantity.max(1);
    // Drops come in whole stacks: one unit short of 500/drop still takes one drop.
    let drops = missing.max(1).div_ceil(quantity);
    (chance > 0.0).then(|| Route::Farm {
        source,
        place: place.to_owned(),
        activity: activity.cloned(),
        stage: stage.cloned(),
        rotation: rotation.map(String::from),
        chance,
        quantity,
        runs: f64::from(drops) / chance,
    })
}

fn push_event(routes: &mut Vec<Route>, event: Event, name: Option<&String>, cost: Option<u32>) {
    routes.push(Route::Event {
        event,
        name: name.cloned(),
        cost,
    });
}

fn vendor_route(
    holdings: &Holdings,
    offer: &StockOffer,
    units: f64,
    relic: Option<RelicOffer>,
) -> Route {
    Route::Vendor {
        vendor: offer.vendor.clone(),
        currency: offer.currency.clone(),
        currency_name: currency_name(&offer.currency),
        cost: offer.cost,
        credits: offer.credits,
        units,
        held: if offer.currency == REGAL_AYA {
            holdings.regal_aya
        } else {
            holdings.count(&offer.currency)
        },
        until: offer.until,
        relic,
    }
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
/// before it. Offers in the same currency rank by their total for the missing count, extra
/// credits breaking ties; offers in different currencies are never converted into each other.
fn cheapest_first(a: &Route, b: &Route) -> Ordering {
    /// (tier, currency, total, extra credits, tie-break).
    fn key(route: &Route) -> (u8, &str, f64, f64, u8) {
        let total = |unit: Option<u64>, units: f64| unit.map_or(0.0, |u| u as f64 * units);
        match route {
            // Everything for the build is held: build now.
            Route::Craft { ready: true, .. } => (0, "", 0.0, 0.0, 0),
            // An enemy's count is kills, and a mission holds many: it never outranks a route
            // measured in runs by comparing the two.
            Route::Farm {
                source: FarmSource::Enemy,
                runs,
                ..
            } => (0, "~kills", *runs, 0.0, 1),
            // Where a resource drops, by the catalog's "Location:" line: it leads a reward
            // table that happens to list the resource too (38 Orokin Cells are not 114 bounties).
            Route::Location { .. } => (0, "", 0.0, 0.0, 1),
            Route::Relic { runs, .. } | Route::Farm { runs, .. } => (0, "", *runs, 0.0, 1),
            // A relic and the item itself sold for the same currency compare on their totals;
            // the certain direct offer wins a tie over expected cracks.
            Route::Vendor {
                relic,
                currency,
                cost,
                credits,
                units,
                ..
            } => (
                1,
                currency.as_str(),
                total(Some(*cost), *units),
                total(*credits, *units),
                u8::from(relic.is_some()),
            ),
            Route::Standing { standing, .. } => (2, "", standing.map_or(0.0, f64::from), 0.0, 0),
            Route::Market {
                credits: Some(c),
                units,
                ..
            } => (3, "", f64::from(*c) * units, 0.0, 0),
            Route::Research { .. } => (4, "", 0.0, 0.0, 0),
            Route::Craft { .. } => (5, "", 0.0, 0.0, 0),
            Route::Event { .. } => (6, "", 0.0, 0.0, 0),
            Route::Market {
                platinum, units, ..
            } => (8, "", platinum.map_or(0.0, f64::from) * units, 0.0, 0),
            Route::Buy { .. } => (9, "", 0.0, 0.0, 0),
            Route::Text { .. } => (10, "", 0.0, 0.0, 0),
        }
    }
    let (ta, ca, pa, sa, ba) = key(a);
    let (tb, cb, pb, sb, bb) = key(b);
    ta.cmp(&tb)
        .then(ca.cmp(cb))
        .then(pa.total_cmp(&pb))
        .then(sa.total_cmp(&sb))
        .then(ba.cmp(&bb))
}

/// Routes that hand over the finished item, so the recipe's build cost isn't theirs.
fn delivers_finished(route: &Route) -> bool {
    matches!(
        route,
        Route::Market {
            credits: None,
            platinum: Some(_),
            ..
        } | Route::Vendor { relic: None, .. }
    )
}

fn build_for(recipe: &Recipe, count: u32, input: &PlanInput<'_>) -> Build {
    let per_build = u64::from(recipe.quantity.unwrap_or(1).max(1));
    let builds = u64::from(count.max(1)).div_ceil(per_build);
    // A build that keeps its blueprint needs one for all of them.
    let blueprints = if recipe.consumed == Some(false) {
        1
    } else {
        builds
    };
    let holdings = input.holdings;
    Build {
        builds,
        blueprint: recipe.blueprint.as_ref().map(|path| ResourceUse {
            path: path.clone(),
            name: name_of(input.facts, path),
            held: holdings.count(path),
            needed: blueprints,
        }),
        credits: recipe.credits.map(|c| u64::from(c) * builds),
        build_secs: recipe.build_secs.map(u64::from),
        resources: recipe
            .ingredients
            .iter()
            .map(|ingredient| ResourceUse {
                path: ingredient.path.clone(),
                name: ingredient.name.clone(),
                held: holdings.count(&ingredient.path),
                needed: ingredient.count * builds,
            })
            .collect(),
    }
}

/// "2× ~33 runs of Axi A3 Flawless or ~24p · build 30,000cr": the missing count, the cheapest
/// in-game route, the plat price for all of them (`~` for the daily estimate), the build cost.
fn summary(routes: &[Route], count: u32, vaulted: bool, build: Option<&Build>) -> String {
    let mut parts = Vec::new();
    let first = routes.iter().find(|r| !matches!(r, Route::Buy { .. }));
    if let Some(first) = first {
        parts.push(describe(first, count));
    }
    if let Some(buy) = routes.iter().find_map(|r| match r {
        Route::Buy {
            total_live: Some(total),
            ..
        } => Some(format!("{total}p")),
        Route::Buy {
            total_daily: Some(total),
            ..
        } => Some(format!("~{}p", total.round())),
        _ => None,
    }) {
        parts.push(buy);
    }
    let mut line = parts.join(" or ");
    if count > 1 {
        line.insert_str(0, &format!("{count}× "));
    }
    if vaulted {
        line.insert_str(0, "(V) ");
    }
    if let Some(credits) = build
        .filter(|_| first.is_some_and(|r| !delivers_finished(r)))
        .and_then(|b| b.credits)
        .filter(|c| *c > 0)
    {
        line.push_str(&format!(" · build {}cr", thousands(credits)));
    }
    line
}

fn describe(route: &Route, count: u32) -> String {
    let copies = u64::from(count.max(1));
    match route {
        Route::Relic {
            relic_name,
            refinement,
            runs,
            ..
        } => format!("{} of {relic_name} {}", runs_text(*runs), refinement.name()),
        Route::Farm {
            source: FarmSource::Enemy,
            place,
            runs,
            ..
        } => format!("{} of {place}", runs_text(*runs).replace("run", "kill")),
        Route::Farm {
            source: FarmSource::Other,
            place,
            ..
        } => place.clone(),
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
            credits,
            units,
            relic,
            ..
        } => {
            let total = |unit: u64| (unit as f64 * units).ceil() as u64;
            let credits =
                credits.map_or_else(String::new, |c| format!(" + {}cr", thousands(total(c))));
            let price = format!("{} {currency_name}{credits}", thousands(total(*cost)));
            match relic {
                Some(relic) => format!(
                    "~{price} at {vendor} ({}, {})",
                    relic.relic_name,
                    runs_text(*units)
                        .replace("runs", "cracks")
                        .replace("run", "crack")
                ),
                None => format!("{price} at {vendor}"),
            }
        }
        Route::Standing {
            syndicate,
            rank,
            standing,
            ..
        } => {
            let rank = rank
                .as_ref()
                .map_or_else(String::new, |r| format!(" ({r})"));
            match standing {
                Some(s) => format!(
                    "{} {syndicate} standing{rank}",
                    thousands(u64::from(*s) * copies)
                ),
                None => format!("{syndicate} standing{rank}"),
            }
        }
        Route::Market {
            credits: Some(c),
            units,
            ..
        } => {
            let total = thousands((f64::from(*c) * units).round() as u64);
            if *units == copies as f64 {
                format!("Market blueprint {total}cr")
            } else if *units == 1.0 {
                format!("1 Market blueprint {total}cr")
            } else {
                format!("{units} Market blueprints {total}cr")
            }
        }
        Route::Market {
            platinum: Some(p),
            units,
            ..
        } => format!(
            "{}p at the in-game Market",
            (f64::from(*p) * units).round() as u64
        ),
        Route::Market { .. } => "the in-game Market".to_owned(),
        Route::Research { lab: Some(lab), .. } => format!("Dojo research ({lab})"),
        Route::Research { lab: None, .. } => "Dojo research".to_owned(),
        Route::Event { event, name, cost } => match (event, name) {
            (Event::Quest, Some(quest)) => format!("quest: {quest}"),
            (Event::Quest, None) => "a quest".to_owned(),
            (Event::Invasion, _) => "invasions".to_owned(),
            (Event::Circuit, _) => "the Circuit".to_owned(),
            (Event::Nightwave, _) => match cost {
                Some(cred) => format!("Nightwave, {} cred", u64::from(*cred) * copies),
                None => "Nightwave".to_owned(),
            },
            (Event::KuvaLich, _) => "a Kuva Lich".to_owned(),
            (Event::SisterOfParvos, _) => "a Sister of Parvos".to_owned(),
            (Event::TechnocyteCoda, _) => "a Technocyte Coda".to_owned(),
        },
        Route::Location { places } => places.clone(),
        Route::Craft { .. } => "craft it".to_owned(),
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
