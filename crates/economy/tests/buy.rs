use economy::{BuyQuote, BuyReason, LotOffer, buy_verdict, executable_cost, sell_offers_top};

fn lot(platinum: u32, per_trade: u32, quantity: u32) -> LotOffer {
    LotOffer {
        platinum,
        per_trade,
        quantity,
    }
}

fn quote(live: &[LotOffer], daily: Option<f64>, count: u32, runs: Option<f64>) -> BuyQuote<'_> {
    BuyQuote {
        live,
        unit_daily: daily,
        count,
        farm_runs: runs,
    }
}

#[test]
fn a_vaulted_part_with_a_live_order_is_bought() {
    let offers = [lot(12, 1, 5)];
    let verdict = buy_verdict(&quote(&offers, Some(9.0), 2, None), 3.0).unwrap();
    assert_eq!(verdict.reason, BuyReason::NoFarmRoute);
    assert_eq!((verdict.cost, verdict.estimate), (24.0, false));
}

/// The count multiplies the price and not the runs: F6's runs already cover the whole count.
#[test]
fn buying_wins_only_when_the_whole_count_costs_less_than_the_runs() {
    let twelve = [lot(12, 1, 5)];
    // 2 × 12p = 24p against 9 runs × 3p = 27p: buy.
    let verdict = buy_verdict(&quote(&twelve, None, 2, Some(9.0)), 3.0).unwrap();
    assert_eq!(verdict.reason, BuyReason::CheaperThanFarming);
    assert_eq!(verdict.farm_cost, Some(27.0));
    // 2 × 15p = 30p against 27p: farm.
    assert_eq!(
        buy_verdict(&quote(&[lot(15, 1, 5)], None, 2, Some(9.0)), 3.0),
        None
    );
    // A tie is a saving in time.
    assert!(buy_verdict(&quote(&[lot(9, 1, 5)], None, 3, Some(9.0)), 3.0).is_some());
}

/// A lot of six for 18p does not sell one copy for 3p: one copy costs the whole lot.
#[test]
fn a_bulk_lot_is_priced_as_the_whole_lot() {
    let six = [lot(18, 6, 6)];
    assert_eq!(executable_cost(&six, 1), Some(18));
    // 18p against 2 runs × 3p = 6p: farming wins, though 3p per unit would have said buy.
    assert_eq!(buy_verdict(&quote(&six, None, 1, Some(2.0)), 3.0), None);
}

#[test]
fn the_cheapest_executable_combination_of_lots_is_found() {
    let offers = [lot(18, 6, 6), lot(5, 1, 2), lot(40, 1, 10)];
    // One copy: the 5p single beats the cheaper-per-unit lot of six.
    assert_eq!(executable_cost(&offers, 1), Some(5));
    // Two: two singles, 10p.
    assert_eq!(executable_cost(&offers, 2), Some(10));
    // Four: the lot of six (18p) beats 5 + 5 + 40 + 40.
    assert_eq!(executable_cost(&offers, 4), Some(18));
    // Seven: the lot plus one single.
    assert_eq!(executable_cost(&offers, 7), Some(23));
    // More than is on offer is not purchasable.
    assert_eq!(executable_cost(&[lot(5, 1, 2)], 3), None);
}

/// The reviewer's case: 7.4p × 3 = 22.2p against 22p of farming. A daily estimate never claims to
/// beat farming, whatever it rounds to.
#[test]
fn a_daily_estimate_never_beats_farming() {
    assert_eq!(
        buy_verdict(&quote(&[], Some(7.4), 3, Some(11.0)), 2.0),
        None
    );
    assert_eq!(
        buy_verdict(&quote(&[], Some(1.0), 3, Some(11.0)), 2.0),
        None
    );
}

#[test]
fn a_daily_estimate_stands_in_only_where_trading_is_the_only_route() {
    let verdict = buy_verdict(&quote(&[], Some(7.4), 3, None), 3.0).unwrap();
    assert!(verdict.estimate);
    assert!((verdict.cost - 22.2).abs() < 1e-9);
    assert_eq!(verdict.reason, BuyReason::NoFarmRoute);
}

#[test]
fn an_unpriced_item_has_no_buy_verdict() {
    assert_eq!(buy_verdict(&quote(&[], None, 1, None), 3.0), None);
    assert_eq!(
        buy_verdict(&quote(&[lot(0, 1, 1)], Some(f64::NAN), 1, None), 3.0),
        None
    );
}

fn top(orders: &str) -> Vec<LotOffer> {
    let body = format!(r#"{{"data":{{"buy":[],"sell":[{orders}]}}}}"#);
    sell_offers_top(body.as_bytes(), None).unwrap()
}

/// From warframe.market's JSON to the verdict, so a parse that invents stock cannot hide behind a
/// handcrafted offer.
#[test]
fn a_lot_with_less_stock_than_one_trade_sells_nothing() {
    let offers = top(
        r#"{"platinum":18,"perTrade":6,"quantity":1,"visible":true,"user":{"status":"ingame"}}"#,
    );
    assert_eq!(offers, []);
    // Nothing executable and a farm route: no verdict, rather than six copies for 18p.
    assert_eq!(buy_verdict(&quote(&offers, None, 1, Some(10.0)), 3.0), None);
}

#[test]
fn an_order_with_zero_or_no_stated_quantity_sells_nothing() {
    for order in [
        r#"{"platinum":4,"perTrade":1,"quantity":0,"visible":true,"user":{"status":"ingame"}}"#,
        r#"{"platinum":4,"perTrade":1,"visible":true,"user":{"status":"ingame"}}"#,
    ] {
        let offers = top(order);
        assert_eq!(offers, [], "{order}");
        assert_eq!(buy_verdict(&quote(&offers, None, 1, None), 3.0), None);
    }
}

#[test]
fn declared_stock_bounds_what_the_verdict_may_buy() {
    let offers = top(concat!(
        r#"{"platinum":18,"perTrade":6,"quantity":6,"visible":true,"user":{"status":"ingame"}},"#,
        r#"{"platinum":5,"perTrade":1,"quantity":2,"visible":true,"user":{"status":"ingame"}}"#
    ));
    // One copy: the 5p single, against 3 runs × 3p.
    let one = buy_verdict(&quote(&offers, None, 1, Some(3.0)), 3.0).unwrap();
    assert_eq!((one.cost, one.reason), (5.0, BuyReason::CheaperThanFarming));
    // Nine copies: six from the lot and two singles is only eight, so nothing is executable.
    assert_eq!(
        buy_verdict(&quote(&offers, None, 9, Some(100.0)), 3.0),
        None
    );
}
