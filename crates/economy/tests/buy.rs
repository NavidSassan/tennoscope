use economy::{BuyQuote, BuyReason, buy_verdict};

fn quote(live: Option<u32>, daily: Option<f64>, count: u32, runs: Option<f64>) -> BuyQuote {
    BuyQuote {
        unit_live: live,
        unit_daily: daily,
        count,
        farm_runs: runs,
    }
}

#[test]
fn a_vaulted_part_with_a_price_is_bought() {
    let verdict = buy_verdict(&quote(Some(12), Some(9.0), 2, None), 3.0).unwrap();
    assert_eq!(verdict.reason, BuyReason::NoFarmRoute);
    assert_eq!(verdict.cost, 24);
    assert!(verdict.live);
}

/// The count multiplies the price and not the runs: F6's runs already cover the whole count.
#[test]
fn buying_wins_only_when_the_whole_count_costs_less_than_the_runs() {
    // 2 × 12p = 24p against 9 runs × 3p = 27p: buy.
    let verdict = buy_verdict(&quote(Some(12), None, 2, Some(9.0)), 3.0).unwrap();
    assert_eq!(verdict.reason, BuyReason::CheaperThanFarming);
    assert_eq!(verdict.farm_cost, Some(27.0));
    // 2 × 15p = 30p against 27p: farm.
    assert_eq!(buy_verdict(&quote(Some(15), None, 2, Some(9.0)), 3.0), None);
    // A tie is a saving in time.
    assert!(buy_verdict(&quote(Some(9), None, 3, Some(9.0)), 3.0).is_some());
}

#[test]
fn the_daily_price_stands_in_only_without_a_live_order() {
    let daily = buy_verdict(&quote(None, Some(7.4), 1, None), 3.0).unwrap();
    assert_eq!((daily.cost, daily.live), (7, false));
    let live = buy_verdict(&quote(Some(20), Some(7.4), 1, None), 3.0).unwrap();
    assert_eq!((live.cost, live.live), (20, true));
}

#[test]
fn an_unpriced_item_has_no_buy_verdict() {
    assert_eq!(buy_verdict(&quote(None, None, 1, None), 3.0), None);
    assert_eq!(
        buy_verdict(&quote(Some(0), Some(f64::NAN), 1, None), 3.0),
        None
    );
}
