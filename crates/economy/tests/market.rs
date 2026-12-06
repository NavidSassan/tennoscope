use std::sync::Mutex;

use economy::{fetch_order_book, live_lowest_sells};
use warframe_market::{MarketError, MarketItems, MarketRequest, MarketResponse, MarketTransport};

struct FakeTransport {
    replies: Mutex<Vec<Result<MarketResponse, MarketError>>>,
    seen: Mutex<Vec<MarketRequest>>,
}

impl FakeTransport {
    fn new(replies: Vec<Result<MarketResponse, MarketError>>) -> Self {
        Self {
            replies: Mutex::new(replies),
            seen: Mutex::new(Vec::new()),
        }
    }

    fn urls(&self) -> Vec<String> {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .map(|request| request.url.clone())
            .collect()
    }
}

impl MarketTransport for FakeTransport {
    fn send(&self, request: MarketRequest) -> Result<MarketResponse, MarketError> {
        self.seen.lock().unwrap().push(request);
        let mut replies = self.replies.lock().unwrap();
        if replies.is_empty() {
            return Err(MarketError::Unreachable);
        }
        replies.remove(0)
    }
}

fn reply(status: u16, body: &str) -> Result<MarketResponse, MarketError> {
    Ok(MarketResponse {
        status,
        authorization: None,
        body: body.as_bytes().to_vec(),
    })
}

const ITEMS: &str = r#"{"data":[
 {"id":"braton_bp","gameRef":"/Lotus/Types/Recipes/Weapons/BratonPrimeBlueprint","i18n":{"en":{"name":"Braton Prime Blueprint"}}},
 {"id":"axi_a1","gameRef":"/Lotus/Types/Game/Projections/T4VoidProjectionA","subtypes":["intact","exceptional","flawless","radiant"],"bulkTradable":true,"i18n":{"en":{"name":"Axi A1 Relic"}}},
 {"id":"loki_sys","gameRef":"/Lotus/Types/Recipes/WarframeRecipes/LokiPrimeSystemsBlueprint","i18n":{"en":{"name":"Loki Prime Systems Blueprint"}}}
]}"#;

fn top(price: u32) -> String {
    format!(
        r#"{{"data":{{"buy":[],"sell":[{{"platinum":{price},"visible":true,"perTrade":1,"user":{{"ingameName":"SquadmateB","status":"ingame"}}}}]}}}}"#
    )
}

fn items() -> MarketItems {
    MarketItems::from_response(ITEMS.as_bytes()).unwrap()
}

#[test]
fn live_prices_are_keyed_by_path_and_asked_anonymously() {
    let transport = FakeTransport::new(vec![reply(200, &top(4))]);
    let paths = vec![
        "/Lotus/Types/Recipes/Weapons/BratonPrimeBlueprint".to_owned(),
        // Not listed on warframe.market: skipped without a request.
        "/Lotus/Types/Recipes/Weapons/Unlisted".to_owned(),
    ];
    let (prices, error) = live_lowest_sells(&transport, &items(), &paths);
    assert_eq!(error, None);
    assert_eq!(prices.len(), 1);
    assert_eq!(prices[&paths[0]], 4);
    assert_eq!(
        transport.urls(),
        ["https://api.warframe.market/v2/orders/itemId/braton_bp/top"]
    );
    assert!(transport.seen.lock().unwrap()[0].token.is_none());
}

#[test]
fn a_refined_relic_is_asked_about_its_own_subtype() {
    let transport = FakeTransport::new(vec![reply(200, r#"{"data":{"sell":[]}}"#)]);
    let paths = vec!["/Lotus/Types/Game/Projections/T4VoidProjectionAPlatinum".to_owned()];
    let (prices, _) = live_lowest_sells(&transport, &items(), &paths);
    assert!(prices.is_empty());
    assert_eq!(
        transport.urls(),
        ["https://api.warframe.market/v2/orders/itemId/axi_a1/top?subtype=radiant"]
    );
}

/// A 429 stops the batch: the rest of the paths are not asked, and what was priced is kept.
#[test]
fn a_rate_limit_stops_the_batch_and_keeps_what_was_priced() {
    let transport = FakeTransport::new(vec![
        reply(200, &top(4)),
        reply(429, "{}"),
        reply(200, &top(9)),
    ]);
    let paths = vec![
        "/Lotus/Types/Recipes/Weapons/BratonPrimeBlueprint".to_owned(),
        "/Lotus/Types/Recipes/WarframeRecipes/LokiPrimeSystemsBlueprint".to_owned(),
        "/Lotus/Types/Game/Projections/T4VoidProjectionA".to_owned(),
    ];
    let (prices, error) = live_lowest_sells(&transport, &items(), &paths);
    assert_eq!(error, Some(MarketError::RateLimited));
    assert_eq!(prices.len(), 1);
    assert_eq!(transport.urls().len(), 2);
}

#[test]
fn the_order_book_is_read_for_a_listed_path_only() {
    let transport = FakeTransport::new(vec![reply(
        200,
        r#"{"data":[{"type":"sell","visible":true,"quantity":2,"user":{"status":"ingame"}}]}"#,
    )]);
    let depth = fetch_order_book(
        &transport,
        &items(),
        "/Lotus/Types/Recipes/Weapons/BratonPrimeBlueprint",
    )
    .unwrap()
    .unwrap();
    assert_eq!((depth.sell_orders, depth.sell_units), (1, 2));
    assert_eq!(
        fetch_order_book(&transport, &items(), "/Lotus/Nope").unwrap(),
        None
    );
    assert_eq!(transport.urls().len(), 1);
}
