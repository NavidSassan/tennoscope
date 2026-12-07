//! F6's routes for the Planner tab: the needs and the graph from [`AppCore::plan_inputs`], the
//! account as F3's planner file stores it, the daily prices and the local wiki cache.

use std::collections::{BTreeMap, BTreeSet};

use planner_state::SyncView;
use source_planner::wiki::WikiCache;
use source_planner::{
    Holdings, Need, PlanInput, Prices, RoutesView, Sources, Standing, StockOffer, facts_from_graph,
};
use warframe_acquisition::PriceTable;

use crate::{AppCore, PlanInputs};

impl AppCore {
    /// The wiki's acquisition pages, as the shell loaded or refreshed them. Replaces the last.
    pub fn set_wiki_cache(&mut self, cache: WikiCache) {
        self.wiki = cache;
    }

    /// What Baro and Varzia sell right now, from the worldstate the shell last read. Replaces
    /// the last list, so a vendor who left stops being a route at the next worldstate.
    pub fn set_vendor_stock(&mut self, offers: Vec<now_feed::Offer>) {
        self.vendor_stock = offers
            .into_iter()
            .map(|offer| StockOffer {
                item: offer.item,
                vendor: offer.vendor.name().to_owned(),
                currency: offer
                    .currency
                    .path()
                    .unwrap_or(source_planner::REGAL_AYA)
                    .to_owned(),
                cost: offer.cost,
                credits: offer.credits,
                until: offer.until,
            })
            .collect();
    }

    pub(crate) fn vendor_stock(&self) -> &[StockOffer] {
        &self.vendor_stock
    }

    pub(crate) fn planner_routes(&self) -> RoutesView {
        match self.plan_inputs() {
            Ok(inputs) => routes(
                &inputs,
                &self.wiki,
                self.prices.as_deref(),
                &self.vendor_stock,
            ),
            // `available: false`: the tab says which input is missing, not "nothing to get".
            Err(_) => RoutesView::default(),
        }
    }
}

/// Every missing part group and every resource shortfall, routed.
pub(crate) fn routes(
    inputs: &PlanInputs,
    wiki: &WikiCache,
    prices: Option<&PriceTable>,
    stock: &[StockOffer],
) -> RoutesView {
    let needs: Vec<Need> = inputs
        .sets
        .needs()
        .into_iter()
        .map(|need| Need {
            path: need.path,
            count: need.count,
            for_items: need.for_items,
            last: need.last,
        })
        .chain(
            inputs
                .sets
                .resource_shortfall_all()
                .into_iter()
                .map(|short| Need {
                    path: short.path,
                    count: u32::try_from(short.short).unwrap_or(u32::MAX),
                    for_items: short.for_items,
                    last: false,
                }),
        )
        .collect();
    let paths: BTreeSet<&str> = needs
        .iter()
        .flat_map(|need| {
            std::iter::once(need.path.as_str()).chain(need.for_items.iter().map(String::as_str))
        })
        .collect();
    let facts = facts_from_graph(&inputs.graph, paths, Some(wiki));
    // Daily prices are keyed by listing name.
    let daily = prices.map_or_else(BTreeMap::new, |table| {
        needs
            .iter()
            .filter_map(|need| {
                let name = &facts.get(&need.path)?.name;
                Some((need.path.clone(), f64::from(table.price_for(name)?)))
            })
            .collect()
    });
    source_planner::plan(&PlanInput {
        needs: &needs,
        facts: &facts,
        holdings: &holdings(&inputs.sync),
        prices: &Prices {
            live_total: BTreeMap::new(),
            daily,
        },
        stock,
        sources: match inputs.settings.sources {
            planner_state::Sources::RelicsOnly => Sources::RelicsOnly,
            planner_state::Sources::Everything => Sources::Everything,
        },
    })
}

/// F6's one-line route for each of `paths`, one copy each: where to get a card the account
/// holds no copy of. A path with no known source is left out.
pub(crate) fn summaries<'a>(
    inputs: &PlanInputs,
    wiki: &WikiCache,
    prices: Option<&PriceTable>,
    stock: &[StockOffer],
    paths: impl IntoIterator<Item = &'a str>,
) -> BTreeMap<String, String> {
    let needs: Vec<Need> = paths
        .into_iter()
        .map(|path| Need {
            path: path.to_owned(),
            count: 1,
            for_items: Vec::new(),
            last: false,
        })
        .collect();
    let facts = facts_from_graph(
        &inputs.graph,
        needs.iter().map(|need| need.path.as_str()),
        Some(wiki),
    );
    let daily = prices.map_or_else(BTreeMap::new, |table| {
        needs
            .iter()
            .filter_map(|need| {
                let name = &facts.get(&need.path)?.name;
                Some((need.path.clone(), f64::from(table.price_for(name)?)))
            })
            .collect()
    });
    source_planner::plan(&PlanInput {
        needs: &needs,
        facts: &facts,
        holdings: &holdings(&inputs.sync),
        prices: &Prices {
            live_total: BTreeMap::new(),
            daily,
        },
        stock,
        // The card list is not the goal's relic plan: every source counts.
        sources: Sources::Everything,
    })
    .items
    .into_iter()
    .filter(|item| !item.summary.is_empty())
    .map(|item| (item.path, item.summary))
    .collect()
}

/// What the account holds, from the latest sync in F3's file and nothing else. Ranked copies
/// (`<path>#<rank>`) count toward their path.
fn holdings(sync: &SyncView) -> Holdings {
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    for (id, row) in &sync.rows {
        let path = id.split_once('#').map_or(id.as_str(), |(path, _)| path);
        *counts.entry(path.to_owned()).or_default() += u64::from(row.quantity);
    }
    let account = &sync.account;
    Holdings {
        counts: Some(counts),
        credits: account.currencies.credits,
        regal_aya: account.currencies.regal_aya,
        syndicates: account.syndicates.as_ref().map(|syndicates| {
            syndicates
                .iter()
                .map(|s| Standing {
                    tag: s.tag.clone(),
                    standing: s.standing,
                    title: s.title,
                })
                .collect()
        }),
    }
}
