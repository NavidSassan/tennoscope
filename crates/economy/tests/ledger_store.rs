//! The coordinator's rule, checked where it matters: on the rows the ledger actually stores.

use economy::{Trade, TradeLog};
use planner_state::{PlannerState, TradeLineRecord, TradeRecord, path_in};
use rusqlite::Connection;

/// plan.py's sanitized dojo trade with its session header; the partner is `SquadmateB`.
const LOG: &str = "\
0.044 Sys [Diag]: Current time: Sun Dec  6 19:45:49 2026 [UTC: Sun Dec  6 18:45:49 2026]
439.743 Script [Info]: Dialog.lua: Dialog::CreateOkCancel(description=SquadmateB wants to trade with you. Would you like to join their trading session?, title= leftItem=/Menu/Confirm_Item_Ok, rightItem=/Menu/Confirm_Item_Cancel)
471.288 Script [Info]: Dialog.lua: Dialog::CreateOkCancel(description=Are you sure you want to accept this trade? You are offering:
Synoid Heliocor
PLATINUM x 15

and will receive from SquadmateB the following:
Lavos Prime Neuroptics Blueprint
Styanax Prime Neuroptics Blueprint, title= leftItem=/Menu/Confirm_Item_Ok, rightItem=/Menu/Confirm_Item_Cancel)
475.453 Script [Info]: Dialog.lua: Dialog::CreateOk(description=The trade was successful!, title= leftItem=/Menu/Confirm_Item_Ok)
";

fn resolve(name: &str) -> Option<String> {
    Some(
        match name {
            "Synoid Heliocor" => "/Lotus/Weapons/Synoid/Heliocor",
            "Lavos Prime Neuroptics Blueprint" => {
                "/Lotus/Types/Recipes/WarframeRecipes/LavosPrimeHelmetBlueprint"
            }
            "Styanax Prime Neuroptics Blueprint" => {
                "/Lotus/Types/Recipes/WarframeRecipes/StyanaxPrimeHelmetBlueprint"
            }
            _ => return None,
        }
        .to_owned(),
    )
}

fn record(trade: &Trade) -> TradeRecord {
    let lines = |lines: &[economy::TradeLine]| {
        lines
            .iter()
            .map(|line| TradeLineRecord {
                item: planner_state::ItemPath::new(line.path.clone()).unwrap(),
                quantity: line.quantity,
            })
            .collect()
    };
    TradeRecord {
        key: trade.key.clone(),
        observed_unix: trade.observed_unix,
        offered: lines(&trade.offered),
        received: lines(&trade.received),
        platinum_delta: trade.platinum_delta,
    }
}

fn columns(connection: &Connection, table: &str) -> Vec<String> {
    let mut statement = connection
        .prepare(&format!(
            "SELECT name FROM pragma_table_info('{table}') ORDER BY cid"
        ))
        .unwrap();
    statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn the_stored_ledger_has_no_counterpart_column_or_value() {
    let directory = tempfile::tempdir().unwrap();
    let file = path_in(directory.path());
    let mut state = PlannerState::open(&file).unwrap();
    let mut log = TradeLog::new(resolve);
    let trades: Vec<Trade> = LOG
        .lines()
        .filter_map(|line| log.observe_line(line))
        .collect();
    assert_eq!(trades.len(), 1);
    // Twice: the second read of the same log stores nothing new.
    for _ in 0..2 {
        for trade in &trades {
            state.record_trade(&record(trade)).unwrap();
        }
    }
    drop(state);

    let connection = Connection::open(&file).unwrap();
    assert_eq!(
        columns(&connection, "trade"),
        ["id", "trade_key", "observed_unix", "platinum_delta"]
    );
    assert_eq!(
        columns(&connection, "trade_line"),
        ["trade_id", "side", "position", "item_path", "quantity"]
    );
    let count: i64 = connection
        .query_row("SELECT count(*) FROM trade", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 1);
    let delta: i64 = connection
        .query_row("SELECT platinum_delta FROM trade", [], |row| row.get(0))
        .unwrap();
    assert_eq!(delta, -15);
    // Every stored value, as text, and the raw file bytes too.
    let mut statement = connection
        .prepare(
            "SELECT trade_key || ' ' || observed_unix || ' ' || platinum_delta FROM trade \
             UNION ALL SELECT side || ' ' || item_path || ' ' || quantity FROM trade_line",
        )
        .unwrap();
    let values: Vec<String> = statement
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(values.len(), 4);
    for value in &values {
        assert!(!value.contains("SquadmateB"), "{value}");
    }
    drop(statement);
    drop(connection);
    let bytes = std::fs::read(&file).unwrap();
    assert!(!bytes.windows(10).any(|window| window == b"SquadmateB"));
}
