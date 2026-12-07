use economy::{Liquidity, OrderBookDepth};
use warframe_market::MarketError;

/// Shaped like a real `/v2/orders/item/{slug}` body, with the owners reduced to placeholders.
const BOOK: &str = r#"{"apiVersion":"0.25.0","error":null,"data":[
 {"id":"o1","type":"sell","platinum":10,"quantity":3,"perTrade":1,"visible":true,"subtype":"intact",
  "user":{"id":"aaaaaaaaaaaaaaaaaaaa0001","ingameName":"TestTenno","slug":"testtenno","status":"ingame"}},
 {"id":"o2","type":"sell","platinum":12,"quantity":1,"visible":true,"subtype":"intact",
  "user":{"id":"aaaaaaaaaaaaaaaaaaaa0002","ingameName":"SquadmateB","status":"offline"}},
 {"id":"o3","type":"sell","platinum":30,"quantity":2,"visible":true,"subtype":"radiant",
  "user":{"id":"aaaaaaaaaaaaaaaaaaaa0003","ingameName":"SquadmateC","status":"ingame"}},
 {"id":"o4","type":"sell","platinum":8,"quantity":5,"visible":false,"subtype":"intact",
  "user":{"id":"aaaaaaaaaaaaaaaaaaaa0004","ingameName":"SquadmateD","status":"ingame"}},
 {"id":"o5","type":"buy","platinum":7,"quantity":1,"visible":true,"subtype":"intact",
  "user":{"id":"aaaaaaaaaaaaaaaaaaaa0005","ingameName":"SquadmateE","status":"online"}},
 {"id":"o6","type":"buy","platinum":6,"quantity":1,"visible":true,"subtype":"intact",
  "user":{"id":"aaaaaaaaaaaaaaaaaaaa0006","ingameName":"SquadmateF","status":"ingame"}}
]}"#;

#[test]
fn the_book_counts_visible_orders_of_the_asked_subtype_only() {
    let depth = OrderBookDepth::from_response(BOOK.as_bytes(), Some("intact"), None).unwrap();
    assert_eq!(
        depth,
        OrderBookDepth {
            sell_orders: 2,
            sell_ingame: 1,
            sell_units: 4,
            buy_orders: 2,
            buy_ingame: 1,
        }
    );
    let all = OrderBookDepth::from_response(BOOK.as_bytes(), None, None).unwrap();
    assert_eq!((all.sell_orders, all.sell_ingame), (3, 2));
}

#[test]
fn a_ranked_book_counts_one_rank() {
    let body = r#"{"data":[
      {"type":"sell","visible":true,"quantity":1,"rank":0,"user":{"status":"ingame"}},
      {"type":"sell","visible":true,"quantity":1,"rank":10,"user":{"status":"ingame"}},
      {"type":"sell","visible":true,"quantity":1,"user":{"status":"ingame"}}]}"#;
    let unranked = OrderBookDepth::from_response(body.as_bytes(), None, Some(0)).unwrap();
    assert_eq!(unranked.sell_orders, 2);
    let maxed = OrderBookDepth::from_response(body.as_bytes(), None, Some(10)).unwrap();
    assert_eq!(maxed.sell_orders, 1);
}

#[test]
fn an_unreadable_book_is_malformed_not_empty() {
    assert_eq!(
        OrderBookDepth::from_response(b"<html>", None, None),
        Err(MarketError::Malformed)
    );
}

#[test]
fn months_to_sell_is_the_holding_over_the_trade_rate() {
    let liquidity = Liquidity::new("/Lotus/Mod", 182, None, Some(2));
    assert_eq!(liquidity.months_to_sell, Some(91.0));
    assert_eq!(
        Liquidity::new("/Lotus/Mod", 3, None, None).months_to_sell,
        None
    );
    assert_eq!(
        Liquidity::new("/Lotus/Mod", 3, None, Some(0)).months_to_sell,
        None
    );
}
