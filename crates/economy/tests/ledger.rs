use economy::{Trade, TradeLine, TradeLog};

/// The trade in plan.py's sanitized dojo fixture (`eelog_host_orbiter_dojo.log:206-224`), plus the
/// session header it opens with.
const DOJO_TRADE: &str = "\
0.044 Sys [Diag]: Current time: Sun Dec  6 19:45:49 2026 [UTC: Sun Dec  6 18:45:49 2026]
439.743 Script [Info]: Dialog.lua: Dialog::CreateOkCancel(description=SquadmateB wants to trade with you. Would you like to join their trading session?, title= leftItem=/Menu/Confirm_Item_Ok, rightItem=/Menu/Confirm_Item_Cancel)
440.717 Script [Info]: Dialog.lua: Dialog::SendResult(4)
440.880 Script [Info]: Trade.lua: DBG: HudVis 1
471.288 Script [Info]: Dialog.lua: Dialog::CreateOkCancel(description=Are you sure you want to accept this trade? You are offering:
Synoid Heliocor

and will receive from SquadmateB the following:
Lavos Prime Neuroptics Blueprint
Styanax Prime Neuroptics Blueprint, title= leftItem=/Menu/Confirm_Item_Ok, rightItem=/Menu/Confirm_Item_Cancel)
474.615 Script [Info]: Dialog.lua: Dialog::SendResult(4)
475.453 Script [Info]: Dialog.lua: Dialog::CreateOk(description=The trade was successful!, title= leftItem=/Menu/Confirm_Item_Ok)
476.437 Script [Info]: Dialog.lua: Dialog::SendResult(4)
";

/// The wiki's documented platinum trade (wiki.warframe.com/w/Chat, "Accessing History").
const PLAT_TRADE: &str = "\
2640.533 Script [Info]: Dialog.lua: Dialog::CreateOkCancel(description=Are you sure you want to accept this trade? You are offering:

 IGNIS WRAITH BLUEPRINT
 
 and will receive from TradingPartnerPlayer the following:
 
 PLATINUM x 100, leftItem=/Menu/Confirm_Item_Ok, rightItem=/Menu/Confirm_Item_Cancel)
2646.343 Script [Info]: Dialog.lua: Dialog::CreateOk(description=The trade was successful!, leftItem=/Menu/Confirm_Item_Ok)
";

fn read(log: &str) -> Vec<Trade> {
    let mut ledger = TradeLog::new();
    log.lines()
        .filter_map(|line| ledger.observe_line(line))
        .collect()
}

fn line(name: &str, quantity: u32) -> TradeLine {
    TradeLine {
        name: name.to_owned(),
        quantity,
    }
}

#[test]
fn a_successful_trade_records_both_sides_and_when() {
    let trades = read(DOJO_TRADE);
    assert_eq!(trades.len(), 1);
    let trade = &trades[0];
    assert_eq!(trade.offered, [line("Synoid Heliocor", 1)]);
    assert_eq!(
        trade.received,
        [
            line("Lavos Prime Neuroptics Blueprint", 1),
            line("Styanax Prime Neuroptics Blueprint", 1),
        ]
    );
    assert_eq!(trade.platinum_delta, 0);
    // 2026-12-06 18:45:49 UTC is 1796582749; the dialog opened 471 s into the session.
    assert_eq!(trade.observed_unix, Some(1_796_582_749 + 471));
    assert_eq!(trade.key, "1796582749:471288");
}

#[test]
fn platinum_counts_toward_the_delta_with_its_quantity() {
    let trades = read(PLAT_TRADE);
    assert_eq!(trades.len(), 1);
    assert_eq!(trades[0].offered, [line("IGNIS WRAITH BLUEPRINT", 1)]);
    assert_eq!(trades[0].received, [line("Platinum", 100)]);
    assert_eq!(trades[0].platinum_delta, 100);
    // No session header in this excerpt: the trade is kept, without a wall-clock time.
    assert_eq!(trades[0].observed_unix, None);
}

#[test]
fn a_cancelled_or_failed_trade_records_nothing() {
    for result in [
        "Dialog::CreateOk(description=The trade was cancelled by TradingPartnerPlayer, leftItem=/Menu/Confirm_Item_Ok)",
        "Dialog::CreateOk(description=The trade failed., leftItem=/Menu/Confirm_Item_Ok)",
    ] {
        let log = PLAT_TRADE.replace(
            "Dialog::CreateOk(description=The trade was successful!, leftItem=/Menu/Confirm_Item_Ok)",
            result,
        );
        assert_eq!(read(&log), []);
    }
}

#[test]
fn a_second_confirmation_replaces_an_unanswered_first() {
    let log = format!(
        "{}{}",
        PLAT_TRADE.lines().take(7).collect::<Vec<_>>().join("\n") + "\n",
        PLAT_TRADE
    );
    assert_eq!(read(&log).len(), 1);
}

/// Re-reading the same log after a restart yields the same keys, which the ledger table makes
/// unique, so a trade is stored once however often the file is read.
#[test]
fn re_reading_the_log_gives_the_same_keys() {
    let first: Vec<String> = read(DOJO_TRADE).into_iter().map(|t| t.key).collect();
    let second: Vec<String> = read(DOJO_TRADE).into_iter().map(|t| t.key).collect();
    assert_eq!(first, second);
}

#[test]
fn the_trading_partner_never_reaches_the_ledger() {
    let trades = [read(DOJO_TRADE), read(PLAT_TRADE)].concat();
    let rendered = format!("{trades:?}{}", serde_json::to_string(&trades).unwrap());
    for partner in ["SquadmateB", "TradingPartnerPlayer"] {
        assert!(!rendered.contains(partner), "{partner} leaked: {rendered}");
    }
}

#[test]
fn arcane_rank_glyphs_are_dropped_from_the_name() {
    let log = PLAT_TRADE.replace("IGNIS WRAITH BLUEPRINT", "Arcane Energize\u{e003}");
    assert_eq!(read(&log)[0].offered, [line("Arcane Energize", 1)]);
}
