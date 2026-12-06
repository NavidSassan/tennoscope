//! The trade ledger, read from the game's own trade dialogs in EE.log.
//!
//! Settled source (requirements F13 *(verify)*): EE.log is the only one that sees every in-game
//! trade with both sides. warframe.market's v2 API has no history of the player's trades (closing
//! an order returns one Transaction and nothing lists them later), and an inventory diff sees
//! platinum and item counts move without knowing which trade moved them. The game writes the
//! confirmation dialog, with both sides' items and platinum, and then the result:
//!
//! ```text
//! 471.288 Script [Info]: Dialog.lua: Dialog::CreateOkCancel(description=Are you sure you want to accept this trade? You are offering:
//! Synoid Heliocor
//!
//! and will receive from <partner> the following:
//! Lavos Prime Neuroptics Blueprint
//! Styanax Prime Neuroptics Blueprint, title= leftItem=/Menu/Confirm_Item_Ok, rightItem=/Menu/Confirm_Item_Cancel)
//! 475.453 Script [Info]: Dialog.lua: Dialog::CreateOk(description=The trade was successful!, title= leftItem=/Menu/Confirm_Item_Ok)
//! ```
//!
//! The partner's name is on exactly one line, which is recognised and dropped whole; it never
//! reaches a field. A cancellation line also names a player and is likewise only matched, never
//! kept. Item names are what the dialog prints; the caller resolves them to paths through the
//! catalog, because the log carries no path.

use serde::Serialize;

const CONFIRM: &str = "Dialog::CreateOkCancel(description=Are you sure you want to accept this trade? You are offering:";
const RECEIVE: &str = "and will receive from ";
const SUCCESS: &str = "The trade was successful!";
const FAILED: &str = "The trade failed";
const CANCELLED: &str = "The trade was cancelled";
const SESSION: &str = "Sys [Diag]: Current time:";

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct TradeLine {
    pub name: String,
    pub quantity: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Trade {
    /// Stable across re-reads of the same log: the session's UTC start and the dialog's offset.
    pub key: String,
    /// Unix seconds of the confirmation, when the session start was read.
    pub observed_unix: Option<i64>,
    pub offered: Vec<TradeLine>,
    pub received: Vec<TradeLine>,
    /// Platinum received minus platinum offered.
    pub platinum_delta: i64,
}

enum Side {
    Offered,
    Received,
}

struct Pending {
    log_seconds: f64,
    side: Side,
    offered: Vec<TradeLine>,
    received: Vec<TradeLine>,
    /// The dialog text has ended; the trade waits for its result.
    closed: bool,
}

/// Follows EE.log line by line and yields each completed trade once.
#[derive(Default)]
pub struct TradeLog {
    session_unix: Option<i64>,
    pending: Option<Pending>,
}

impl TradeLog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn observe_line(&mut self, line: &str) -> Option<Trade> {
        let line = line.trim_end_matches(['\r', '\n']);
        if let Some(rest) = line.split_once(SESSION).map(|(_, rest)| rest) {
            self.session_unix = rest
                .split_once("[UTC: ")
                .and_then(|(_, utc)| parse_ctime(utc.trim_end_matches(']')));
            self.pending = None;
            return None;
        }
        if line.contains(CONFIRM) {
            self.pending = log_seconds(line).map(|log_seconds| Pending {
                log_seconds,
                side: Side::Offered,
                offered: Vec::new(),
                received: Vec::new(),
                closed: false,
            });
            return None;
        }
        let pending = self.pending.as_mut()?;
        if !pending.closed {
            // A timestamped line inside the dialog means the dialog text was cut off: drop it
            // rather than record half a trade.
            if log_seconds(line).is_some() {
                self.pending = None;
                return None;
            }
            let text = line.trim();
            if text.starts_with(RECEIVE) {
                pending.side = Side::Received;
                return None;
            }
            let (item, end) = match text.find(", title=").or_else(|| text.find(", leftItem=")) {
                Some(at) => (&text[..at], true),
                None => (text, false),
            };
            if let Some(item) = parse_item(item) {
                match pending.side {
                    Side::Offered => pending.offered.push(item),
                    Side::Received => pending.received.push(item),
                }
            }
            pending.closed = end;
            return None;
        }
        if line.contains(SUCCESS) {
            let pending = self.pending.take()?;
            return Some(self.finish(pending));
        }
        if line.contains(FAILED) || line.contains(CANCELLED) {
            self.pending = None;
        }
        None
    }

    fn finish(&self, pending: Pending) -> Trade {
        let platinum = |lines: &[TradeLine]| -> i64 {
            lines
                .iter()
                .filter(|line| line.name.eq_ignore_ascii_case("platinum"))
                .map(|line| i64::from(line.quantity))
                .sum()
        };
        let millis = (pending.log_seconds * 1000.0).round() as i64;
        Trade {
            key: format!("{}:{millis}", self.session_unix.unwrap_or(0)),
            observed_unix: self
                .session_unix
                .map(|start| start + pending.log_seconds.floor() as i64),
            platinum_delta: platinum(&pending.received) - platinum(&pending.offered),
            offered: pending.offered,
            received: pending.received,
        }
    }
}

/// `"PLATINUM x 100"` → Platinum ×100; `"Lavos Prime Neuroptics Blueprint"` → ×1.
///
/// Arcane ranks arrive as Private Use Area characters the game embeds in the name; they are
/// dropped so the name matches the catalog's.
fn parse_item(text: &str) -> Option<TradeLine> {
    let text: String = text
        .chars()
        .filter(|character| !('\u{e000}'..='\u{f8ff}').contains(character))
        .collect();
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let (name, quantity) = match text.rsplit_once(" x ") {
        Some((name, count)) => match count.trim().parse::<u32>() {
            Ok(count) => (name.trim(), count),
            Err(_) => (text, 1),
        },
        None => (text, 1),
    };
    let name = if name.eq_ignore_ascii_case("platinum") {
        "Platinum".to_owned()
    } else {
        name.to_owned()
    };
    Some(TradeLine { name, quantity })
}

/// The seconds-since-launch prefix every EE.log line starts with.
fn log_seconds(line: &str) -> Option<f64> {
    let (head, rest) = line.split_once(' ')?;
    if !rest.contains(" [") {
        return None;
    }
    head.parse::<f64>()
        .ok()
        .filter(|seconds| seconds.is_finite())
}

/// `Sun Dec  6 18:45:49 2026` (C's `ctime` layout, UTC) → Unix seconds.
fn parse_ctime(text: &str) -> Option<i64> {
    let mut parts = text.split_whitespace();
    let _weekday = parts.next()?;
    let month = match parts.next()? {
        "Jan" => 1,
        "Feb" => 2,
        "Mar" => 3,
        "Apr" => 4,
        "May" => 5,
        "Jun" => 6,
        "Jul" => 7,
        "Aug" => 8,
        "Sep" => 9,
        "Oct" => 10,
        "Nov" => 11,
        "Dec" => 12,
        _ => return None,
    };
    let day: i64 = parts.next()?.parse().ok()?;
    let mut clock = parts.next()?.split(':').map(str::parse::<i64>);
    let (hour, minute, second) = (
        clock.next()?.ok()?,
        clock.next()?.ok()?,
        clock.next()?.ok()?,
    );
    let year: i64 = parts.next()?.parse().ok()?;
    // Days from civil, Howard Hinnant's algorithm.
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hour * 3_600 + minute * 60 + second)
}
