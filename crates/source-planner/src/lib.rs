//! F6, the source planner: every route to each missing item, cheapest first, with one summary
//! line per item.
//!
//! The planner is a pure function of its input. The caller looks every needed path up in F1's
//! item graph ([`ItemFacts`]), reads holdings from F2's account model, prices from
//! warframe.market and relics.run, vendor stock from the worldstate, and the sources toggle from
//! F3's planner state. Nothing here touches the network or a database.
#![forbid(unsafe_code)]

mod graph;
mod input;
mod plan;
mod route;
pub mod wiki;

pub use graph::facts_from_graph;
pub use input::{
    Holdings, Ingredient, ItemFacts, Need, Prices, Recipe, Sources, Standing, StockOffer, WikiText,
};
pub use item_graph::{Adversary, Availability, Chances, Source};
pub use plan::{PlanInput, REGAL_AYA, plan};
pub use route::{
    Build, Credit, Event, FarmSource, ItemRoutes, Named, Refinement, RelicOffer, ResourceUse,
    Route, RoutesView,
};
