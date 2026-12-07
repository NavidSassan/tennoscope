use economy::{Trade, TradeLine, TradeLog};

const HEADER: &str =
    "0.044 Sys [Diag]: Current time: Sun Dec  6 19:45:49 2026 [UTC: Sun Dec  6 18:45:49 2026]\n";

/// The trade in plan.py's sanitized dojo fixture (`eelog_host_orbiter_dojo.log:206-224`). The
/// partner is the fixture placeholder `SquadmateB`.
const DOJO_TRADE: &str = "\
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

/// The platinum trade documented at wiki.warframe.com/w/Chat ("Accessing History"), with the
/// partner replaced by the fixture placeholder.
const PLAT_TRADE: &str = "\
2640.533 Script [Info]: Dialog.lua: Dialog::CreateOkCancel(description=Are you sure you want to accept this trade? You are offering:

 IGNIS WRAITH BLUEPRINT
 
 and will receive from SquadmateB the following:
 
 PLATINUM x 100, leftItem=/Menu/Confirm_Item_Ok, rightItem=/Menu/Confirm_Item_Cancel)
2646.343 Script [Info]: Dialog.lua: Dialog::CreateOk(description=The trade was successful!, leftItem=/Menu/Confirm_Item_Ok)
";

/// A catalog stand-in: the names these fixtures trade, case-insensitively.
fn resolve(name: &str) -> Option<String> {
    let known = [
        ("synoid heliocor", "/Lotus/Weapons/Synoid/Heliocor"),
        (
            "lavos prime neuroptics blueprint",
            "/Lotus/Types/Recipes/WarframeRecipes/LavosPrimeHelmetBlueprint",
        ),
        (
            "styanax prime neuroptics blueprint",
            "/Lotus/Types/Recipes/WarframeRecipes/StyanaxPrimeHelmetBlueprint",
        ),
        (
            "ignis wraith blueprint",
            "/Lotus/Types/Recipes/Weapons/IgnisWraithBlueprint",
        ),
        (
            "arcane energize",
            "/Lotus/Upgrades/CosmeticEnhancers/Utility/EnergizeArcane",
        ),
    ];
    let name = name.to_lowercase();
    known
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, path)| (*path).to_owned())
}

fn read(log: &str) -> Vec<Trade> {
    let mut ledger = TradeLog::new(resolve);
    log.lines()
        .filter_map(|line| ledger.observe_line(line))
        .collect()
}

fn with_header(log: &str) -> String {
    format!("{HEADER}{log}")
}

fn line(path: &str, quantity: u32) -> TradeLine {
    TradeLine {
        path: path.to_owned(),
        quantity,
    }
}

#[test]
fn a_successful_trade_records_both_sides_and_when() {
    let trades = read(&with_header(DOJO_TRADE));
    assert_eq!(trades.len(), 1);
    let trade = &trades[0];
    assert_eq!(trade.offered, [line("/Lotus/Weapons/Synoid/Heliocor", 1)]);
    assert_eq!(
        trade.received,
        [
            line(
                "/Lotus/Types/Recipes/WarframeRecipes/LavosPrimeHelmetBlueprint",
                1
            ),
            line(
                "/Lotus/Types/Recipes/WarframeRecipes/StyanaxPrimeHelmetBlueprint",
                1
            ),
        ]
    );
    assert_eq!(trade.platinum_delta, 0);
    // 2026-12-06 18:45:49 UTC is 1796582749; the dialog opened 471 s into the session.
    assert_eq!(trade.observed_unix, 1_796_582_749 + 471);
    assert_eq!(trade.key, "1796582749:471288");
}

#[test]
fn platinum_counts_toward_the_delta_and_is_not_an_item_line() {
    let trades = read(&with_header(PLAT_TRADE));
    assert_eq!(trades.len(), 1);
    assert_eq!(
        trades[0].offered,
        [line("/Lotus/Types/Recipes/Weapons/IgnisWraithBlueprint", 1)]
    );
    assert_eq!(trades[0].received, []);
    assert_eq!(trades[0].platinum_delta, 100);
}

#[test]
fn a_cancelled_or_failed_trade_records_nothing() {
    for result in [
        "Dialog::CreateOk(description=The trade was cancelled by SquadmateB, leftItem=/Menu/Confirm_Item_Ok)",
        "Dialog::CreateOk(description=The trade failed., leftItem=/Menu/Confirm_Item_Ok)",
    ] {
        let log = with_header(PLAT_TRADE).replace(
            "Dialog::CreateOk(description=The trade was successful!, leftItem=/Menu/Confirm_Item_Ok)",
            result,
        );
        assert_eq!(read(&log), []);
    }
}

/// The reviewer's repro: a separator the reader does not recognize must not turn the partner's
/// line into an item. Every variation of the dialog's structure fails closed.
#[test]
fn an_unrecognized_dialog_structure_records_nothing() {
    let dojo = with_header(DOJO_TRADE);
    let separator = "and will receive from SquadmateB the following:";
    for broken in [
        dojo.replace(separator, "And will receive from SquadmateB the following:"),
        dojo.replace(separator, "and will receive from SquadmateB:"),
        // No separator at all.
        dojo.replace(&format!("{separator}\n"), ""),
        // Two separators.
        dojo.replace(separator, &format!("{separator}\n{separator}")),
    ] {
        assert_eq!(read(&broken), [], "accepted: {broken}");
    }
}

#[test]
fn an_item_the_catalog_cannot_resolve_drops_the_whole_trade() {
    let log = with_header(DOJO_TRADE).replace("Synoid Heliocor", "Something SquadmateB Said");
    assert_eq!(read(&log), []);
}

/// Without the session header there is no stable key, so nothing is returned; a later read from
/// the start of the file then records the trade exactly once under the key a re-read reproduces.
#[test]
fn a_tail_first_read_records_nothing_and_a_full_replay_records_once() {
    assert_eq!(read(DOJO_TRADE), []);
    let full = with_header(DOJO_TRADE);
    let first: Vec<String> = read(&full).into_iter().map(|t| t.key).collect();
    let second: Vec<String> = read(&full).into_iter().map(|t| t.key).collect();
    assert_eq!(first, ["1796582749:471288"]);
    assert_eq!(first, second);
}

#[test]
fn a_second_confirmation_replaces_an_unanswered_first() {
    let opening: String = PLAT_TRADE
        .lines()
        .take(7)
        .map(|line| format!("{line}\n"))
        .collect();
    let log = with_header(&format!("{opening}{PLAT_TRADE}"));
    assert_eq!(read(&log).len(), 1);
}

#[test]
fn the_trading_partner_never_reaches_the_ledger() {
    let trades = [
        read(&with_header(DOJO_TRADE)),
        read(&with_header(PLAT_TRADE)),
    ]
    .concat();
    assert_eq!(trades.len(), 2);
    let rendered = format!("{trades:?}{}", serde_json::to_string(&trades).unwrap());
    assert!(
        !rendered.contains("SquadmateB"),
        "partner leaked: {rendered}"
    );
}

/// What the ledger stores is exactly these fields: item paths, quantities, plat and time. There is
/// no field a counterpart's name or id could ever be written into.
#[test]
fn a_stored_trade_has_no_counterpart_field() {
    let trade = &read(&with_header(DOJO_TRADE))[0];
    let keys = |value: serde_json::Value| {
        let mut keys: Vec<String> = value.as_object().unwrap().keys().cloned().collect();
        keys.sort_unstable();
        keys
    };
    assert_eq!(
        keys(serde_json::to_value(trade).unwrap()),
        [
            "key",
            "observed_unix",
            "offered",
            "platinum_delta",
            "received"
        ]
    );
    assert_eq!(
        keys(serde_json::to_value(&trade.received[0]).unwrap()),
        ["path", "quantity"]
    );
}

#[test]
fn arcane_rank_glyphs_are_dropped_from_the_name() {
    let log = with_header(PLAT_TRADE).replace("IGNIS WRAITH BLUEPRINT", "Arcane Energize\u{e003}");
    assert_eq!(
        read(&log)[0].offered,
        [line(
            "/Lotus/Upgrades/CosmeticEnhancers/Utility/EnergizeArcane",
            1
        )]
    );
}

/// Only the game's own result dialog answers a trade, not any line that quotes its words.
#[test]
fn only_the_result_dialog_completes_a_trade() {
    let log = with_header(DOJO_TRADE).replace(
        "475.453 Script [Info]: Dialog.lua: Dialog::CreateOk(description=The trade was successful!, title= leftItem=/Menu/Confirm_Item_Ok)",
        "475.453 Script [Info]: Something.lua: The trade was successful!",
    );
    assert_eq!(read(&log), []);
}

/// An unknown line ends the dialog where it is read: a valid success afterwards finds nothing open.
#[test]
fn an_unknown_line_ends_the_dialog_at_once() {
    let log = with_header(DOJO_TRADE).replace(
        "and will receive from SquadmateB the following:",
        "And will receive from SquadmateB the following:\nand will receive from SquadmateB the following:",
    );
    assert_eq!(read(&log), []);
}

#[test]
fn a_dialog_that_closes_before_the_other_side_records_nothing() {
    let log = with_header(PLAT_TRADE).replace(
        " IGNIS WRAITH BLUEPRINT\n",
        " IGNIS WRAITH BLUEPRINT, leftItem=/Menu/Confirm_Item_Ok)\n",
    );
    assert_eq!(read(&log), []);
}

/// The app tails EE.log from its end, so it reads the session header from the file's head and
/// hands it over. The tail then yields the same key a full replay does.
#[test]
fn a_tail_read_with_the_session_handed_over_matches_the_full_replay() {
    let mut tail = TradeLog::new(resolve);
    tail.set_session_start(1_796_582_749);
    let keys: Vec<String> = tail
        .observe_bytes(DOJO_TRADE.as_bytes())
        .into_iter()
        .map(|trade| trade.key)
        .collect();
    let full: Vec<String> = read(&with_header(DOJO_TRADE))
        .into_iter()
        .map(|trade| trade.key)
        .collect();
    assert_eq!(keys, full);
}

/// Bytes arrive in arbitrary chunks; a line split across two reads is joined before it is read.
#[test]
fn bytes_split_mid_line_are_joined() {
    let log = with_header(DOJO_TRADE);
    let bytes = log.as_bytes();
    for split in [1, 100, bytes.len() / 2, bytes.len() - 3] {
        let mut ledger = TradeLog::new(resolve);
        let mut trades = ledger.observe_bytes(&bytes[..split]);
        trades.extend(ledger.observe_bytes(&bytes[split..]));
        assert_eq!(trades.len(), 1, "split at {split}");
    }
}

#[test]
fn the_name_index_ignores_case_and_refuses_a_shared_name() {
    let index = economy::NameIndex::new([
        (
            "/Lotus/Types/Recipes/Weapons/IgnisWraithBlueprint",
            "Ignis Wraith Blueprint",
        ),
        ("/Lotus/Weapons/Grimoire/One", "Grimoire"),
        ("/Lotus/Weapons/Grimoire/Two", "Grimoire"),
        ("not a path", "Junk"),
    ]);
    assert_eq!(
        index.resolve("IGNIS WRAITH BLUEPRINT").as_deref(),
        Some("/Lotus/Types/Recipes/Weapons/IgnisWraithBlueprint")
    );
    assert_eq!(index.resolve("Grimoire"), None);
    assert_eq!(index.resolve("Junk"), None);
}
