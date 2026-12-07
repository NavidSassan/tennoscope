use economy::{
    LotOffer, MARKET_QUOTE_MAX_AGE_SECS, MarketQuoteCache, QUOTE_CACHE_FILE, RivenAuction,
};

const SEARCH: &str = r#"{"payload":{"auctions":[
 {"buyout_price":80,"visible":true,"closed":false,"is_direct_sell":true,
  "owner":{"ingame_name":"SquadmateB","id":"aaaaaaaaaaaaaaaaaaaa0002"},
  "item":{"weapon_url_name":"soma","re_rolls":4,"attributes":[{"url_name":"critical_chance","positive":true}]}}
]}}"#;

const LOT: LotOffer = LotOffer {
    platinum: 18,
    per_trade: 6,
    quantity: 12,
};

#[test]
fn a_stored_cache_is_read_back_offline_with_its_age() {
    let directory = tempfile::tempdir().unwrap();
    let mut cache = MarketQuoteCache::default();
    cache.insert_offers("/Lotus/A", vec![LOT], 1_000);
    cache.insert_auctions(
        "soma",
        RivenAuction::parse_search(SEARCH.as_bytes()).unwrap(),
        1_000,
    );
    cache.store(directory.path()).unwrap();

    let loaded = MarketQuoteCache::load(directory.path());
    let (offers, age) = loaded.offers("/Lotus/A", 1_000 + 120).unwrap();
    assert_eq!(offers, [LOT]);
    assert_eq!((age.age_secs, age.stale), (120, false));
    assert_eq!(loaded.auctions("soma", 1_000).unwrap().0[0].buyout, 80);
}

#[test]
fn an_old_answer_is_kept_but_marked_stale_and_asked_again() {
    let mut cache = MarketQuoteCache::default();
    cache.insert_offers("/Lotus/Old", vec![LOT], 0);
    cache.insert_offers("/Lotus/New", vec![LOT], 5_000);
    let now = MARKET_QUOTE_MAX_AGE_SECS + 1;
    assert!(cache.offers("/Lotus/Old", now).unwrap().1.stale);
    let paths = vec![
        "/Lotus/Old".to_owned(),
        "/Lotus/New".to_owned(),
        "/Lotus/Never".to_owned(),
    ];
    assert_eq!(cache.needs_refresh(&paths, now), [&paths[0], &paths[2]]);
    assert_eq!(cache.oldest(now).unwrap().fetched_unix, 0);
}

#[test]
fn a_missing_or_unreadable_file_is_an_empty_cache() {
    let directory = tempfile::tempdir().unwrap();
    assert_eq!(
        MarketQuoteCache::load(directory.path()),
        MarketQuoteCache::default()
    );
    std::fs::write(directory.path().join(QUOTE_CACHE_FILE), b"{not json").unwrap();
    assert_eq!(
        MarketQuoteCache::load(directory.path()),
        MarketQuoteCache::default()
    );
    std::fs::write(
        directory.path().join(QUOTE_CACHE_FILE),
        br#"{"schema":999,"offers":{}}"#,
    )
    .unwrap();
    assert_eq!(MarketQuoteCache::load(directory.path()).oldest(0), None);
}

#[test]
fn no_seller_reaches_the_file() {
    let directory = tempfile::tempdir().unwrap();
    let mut cache = MarketQuoteCache::default();
    cache.insert_auctions(
        "soma",
        RivenAuction::parse_search(SEARCH.as_bytes()).unwrap(),
        1,
    );
    cache.store(directory.path()).unwrap();
    let written = std::fs::read_to_string(directory.path().join(QUOTE_CACHE_FILE)).unwrap();
    for leaked in ["SquadmateB", "aaaaaaaaaaaaaaaaaaaa", "owner"] {
        assert!(!written.contains(leaked), "{leaked} in {written}");
    }
}

/// Only an answer young enough to call live prices a route; an item nobody sells prices none.
#[test]
fn only_young_answers_with_a_seller_count_as_live() {
    let mut cache = MarketQuoteCache::default();
    cache.insert_offers("/Lotus/Old", vec![LOT], 0);
    cache.insert_offers("/Lotus/New", vec![LOT], 5_000);
    cache.insert_offers("/Lotus/Unsold", Vec::new(), 5_000);
    let now = 5_000 + MARKET_QUOTE_MAX_AGE_SECS;
    let fresh = cache.fresh_offers(now);
    assert_eq!(fresh.keys().collect::<Vec<_>>(), ["/Lotus/New"]);
    assert_eq!(fresh["/Lotus/New"], [LOT]);
    assert!(cache.fresh_offers(now + 1).is_empty());
}
