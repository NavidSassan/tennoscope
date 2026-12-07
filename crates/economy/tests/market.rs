use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

use economy::{
    LotOffer, MarketQuoteCache, RIVEN_SEARCH_GAP, fetch_order_book, fetch_riven_auctions,
    live_offers, refresh_offers,
};
use warframe_acquisition::{MARKET_MIN_GAP, RequestPacer};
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
        r#"{{"data":{{"buy":[],"sell":[{{"platinum":{price},"visible":true,"perTrade":1,"quantity":1,"user":{{"ingameName":"SquadmateB","status":"ingame"}}}}]}}}}"#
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
    let (offers, error) = live_offers(&transport, &items(), &paths);
    assert_eq!(error, None);
    assert_eq!(offers.len(), 1);
    assert_eq!(
        offers[&paths[0]],
        [LotOffer {
            platinum: 4,
            per_trade: 1,
            quantity: 1
        }]
    );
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
    let (offers, _) = live_offers(&transport, &items(), &paths);
    assert!(offers.is_empty());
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
    let (offers, error) = live_offers(&transport, &items(), &paths);
    assert_eq!(error, Some(MarketError::RateLimited));
    assert_eq!(offers.len(), 1);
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

/// A bulk seller's lot is kept whole: 18p buys six, not 3p one.
#[test]
fn a_bulk_lot_keeps_its_price_and_size() {
    let body = r#"{"data":{"sell":[
      {"platinum":18,"perTrade":6,"quantity":12,"visible":true,"user":{"ingameName":"SquadmateB","status":"ingame"}},
      {"platinum":2,"perTrade":1,"quantity":3,"visible":true,"user":{"status":"offline"}}]}}"#;
    let transport = FakeTransport::new(vec![reply(200, body)]);
    let paths = vec!["/Lotus/Types/Recipes/Weapons/BratonPrimeBlueprint".to_owned()];
    let (offers, _) = live_offers(&transport, &items(), &paths);
    assert_eq!(
        offers[&paths[0]],
        [LotOffer {
            platinum: 18,
            per_trade: 6,
            quantity: 12
        }]
    );
}

/// Sends like `MarketHttp`: claims its own slot on the shared pacer, then records when it sent.
struct PacedTransport {
    pacer: RequestPacer,
    sent: Mutex<Vec<Instant>>,
}

impl MarketTransport for PacedTransport {
    fn send(&self, _request: MarketRequest) -> Result<MarketResponse, MarketError> {
        self.pacer.take_slot(MARKET_MIN_GAP);
        self.sent.lock().unwrap().push(Instant::now());
        reply(200, r#"{"payload":{"auctions":[]}}"#)
    }
}

/// The reviewer's race: two searches started together must still leave 4 s apart, measured at the
/// transport, not at the search's own claim.
#[test]
fn concurrent_riven_searches_leave_at_least_the_search_gap_apart() {
    let pacer = RequestPacer::new();
    let transport = Arc::new(PacedTransport {
        pacer: pacer.clone(),
        sent: Mutex::new(Vec::new()),
    });
    let searches: Vec<_> = ["soma", "braton"]
        .into_iter()
        .map(|slug| {
            let transport = Arc::clone(&transport);
            std::thread::spawn(move || fetch_riven_auctions(&*transport, slug).unwrap())
        })
        .collect();
    for search in searches {
        search.join().unwrap();
    }
    let mut sent = transport.sent.lock().unwrap().clone();
    sent.sort();
    assert_eq!(sent.len(), 2);
    let gap = sent[1] - sent[0];
    assert!(gap >= RIVEN_SEARCH_GAP, "searches left {gap:?} apart");
}

const BRATON: &str = "/Lotus/Types/Recipes/Weapons/BratonPrimeBlueprint";
const LOKI: &str = "/Lotus/Types/Recipes/WarframeRecipes/LokiPrimeSystemsBlueprint";
/// A relic is listed per refinement; this is the Radiant one.
const AXI: &str = "/Lotus/Types/Game/Projections/T4VoidProjectionAPlatinum";

fn paths(list: &[&str]) -> Vec<String> {
    list.iter().map(|path| (*path).to_owned()).collect()
}

#[test]
fn public_books_and_riven_quotes_survive_an_offline_restart() {
    use economy::{refresh_order_books, refresh_riven_quotes};
    let weapon = "/Lotus/Weapons/TestBow";
    let transport = FakeTransport::new(vec![
        reply(
            200,
            r#"{"data":[{"type":"buy","visible":true,"user":{"status":"ingame"}}]}"#,
        ),
        reply(
            200,
            r#"{"data":[{"slug":"test_bow","gameRef":"/Lotus/Weapons/TestBow"}]}"#,
        ),
        reply(200, r#"{"data":[]}"#),
        reply(200, r#"{"payload":{"auctions":[]}}"#),
    ]);
    let mut cache = MarketQuoteCache::default();
    let wanted = paths(&[BRATON, LOKI]);
    let books = refresh_order_books(&transport, &items(), &mut cache, &wanted, 1, 1_000);
    assert_eq!((books.asked, books.remaining), (1, 1));
    let rivens = refresh_riven_quotes(&transport, &mut cache, &paths(&[weapon, weapon]), 3, 1_000);
    assert_eq!(
        (rivens.asked, rivens.remaining, rivens.stopped),
        (2, 0, None)
    );
    assert!(
        transport
            .seen
            .lock()
            .unwrap()
            .iter()
            .all(|request| request.token.is_none())
    );

    let dir = tempfile::tempdir().unwrap();
    cache.store(dir.path()).unwrap();
    let mut cache = MarketQuoteCache::load(dir.path());
    assert_eq!(cache.order_book(BRATON, 1_001).unwrap().0.buy_ingame, 1);
    assert!(cache.auctions("test_bow", 1_001).unwrap().0.is_empty());
    let offline = FakeTransport::new(vec![reply(429, "")]);
    let books = refresh_order_books(&offline, &items(), &mut cache, &wanted, 12, 1_001);
    assert_eq!(
        (books.asked, books.remaining, books.stopped),
        (0, 1, Some(MarketError::RateLimited))
    );
    assert_eq!(
        offline.urls(),
        ["https://api.warframe.market/v2/orders/itemId/loki_sys"]
    );
    assert_eq!(
        refresh_riven_quotes(&offline, &mut cache, &paths(&[weapon]), 3, 1_001).asked,
        0
    );
    assert_eq!(offline.urls().len(), 1);
}

/// One refresh asks at most `limit` listings, says how many are still due, and an item nobody
/// sells is remembered as asked so the next press spends its request elsewhere.
#[test]
fn a_refresh_asks_only_what_is_due_and_within_its_limit() {
    let mut cache = MarketQuoteCache::default();
    let wanted = paths(&[BRATON, "/Lotus/Types/Recipes/Weapons/Unlisted", LOKI, AXI]);

    let transport = FakeTransport::new(vec![
        reply(200, &top(4)),
        reply(200, r#"{"data":{"sell":[]}}"#),
    ]);
    let first = refresh_offers(&transport, &items(), &mut cache, &wanted, 2, 1_000);
    assert_eq!((first.asked, first.remaining, first.stopped), (2, 1, None));
    assert_eq!(
        transport.urls(),
        [
            "https://api.warframe.market/v2/orders/itemId/braton_bp/top",
            "https://api.warframe.market/v2/orders/itemId/loki_sys/top"
        ]
    );
    assert_eq!(cache.fresh_offers(1_000).len(), 1);
    assert_eq!(cache.fresh_offers(1_000)[BRATON][0].platinum, 4);

    // The second press asks only the one listing still due: not the priced one, not the one
    // with no seller, and never the item warframe.market does not list.
    let transport = FakeTransport::new(vec![reply(200, &top(30))]);
    let second = refresh_offers(&transport, &items(), &mut cache, &wanted, 2, 1_060);
    assert_eq!(
        (second.asked, second.remaining, second.stopped),
        (1, 0, None)
    );
    assert_eq!(
        transport.urls(),
        ["https://api.warframe.market/v2/orders/itemId/axi_a1/top?subtype=radiant"]
    );

    // Nothing due: no request at all.
    let transport = FakeTransport::new(Vec::new());
    let third = refresh_offers(&transport, &items(), &mut cache, &wanted, 2, 1_120);
    assert_eq!((third.asked, third.remaining, third.stopped), (0, 0, None));
    assert!(transport.urls().is_empty());
}

/// A 429 ends the refresh at once. The listing it was asked about stays due.
#[test]
fn a_rate_limited_refresh_stops_and_leaves_the_rest_due() {
    let mut cache = MarketQuoteCache::default();
    let wanted = paths(&[BRATON, LOKI, AXI]);
    let transport = FakeTransport::new(vec![reply(200, &top(4)), reply(429, "{}")]);
    let outcome = refresh_offers(&transport, &items(), &mut cache, &wanted, 10, 1_000);
    assert_eq!(outcome.asked, 1);
    assert_eq!(outcome.remaining, 2);
    assert_eq!(outcome.stopped, Some(MarketError::RateLimited));
    assert_eq!(transport.urls().len(), 2);
    assert_eq!(
        cache.needs_refresh(&wanted, 1_000),
        [&wanted[1], &wanted[2]]
    );
}
