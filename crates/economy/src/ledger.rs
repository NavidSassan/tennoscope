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
//! The partner's name sits on the separator line, which is matched and dropped whole. The reader
//! fails closed: a dialog without exactly one separator, an item line the catalog cannot resolve
//! to a path, or a log without its session header yields no trade at all. Nothing but resolved
//! paths, quantities, plat and the time ever leaves this module, so unrecognized text (which is
//! where a name would hide if the game changed its wording) is never persisted.

use serde::Serialize;

const CONFIRM: &str = "Dialog::CreateOkCancel(description=Are you sure you want to accept this trade? You are offering:";
const RECEIVE_HEAD: &str = "and will receive from ";
const RECEIVE_TAIL: &str = " the following:";
/// The result dialogs, matched as the dialog call itself so an unrelated line quoting the words
/// (chat is never in EE.log, but a future script line could be) cannot complete a trade.
const RESULT: &str = "Dialog::CreateOk(description=The trade ";
const SUCCESS: &str = "Dialog::CreateOk(description=The trade was successful!";
const SESSION: &str = "Sys [Diag]: Current time:";

/// A dialog item name to its catalog path.
type Resolver = Box<dyn Fn(&str) -> Option<String> + Send>;

/// One item line of a trade, by catalog path.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct TradeLine {
    pub path: String,
    pub quantity: u32,
}

/// A completed trade, in exactly the shape the ledger stores.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Trade {
    /// Stable across re-reads of the same log: the session's UTC start and the dialog's offset.
    pub key: String,
    /// Unix seconds of the confirmation.
    pub observed_unix: i64,
    pub offered: Vec<TradeLine>,
    pub received: Vec<TradeLine>,
    /// Platinum received minus platinum offered.
    pub platinum_delta: i64,
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Offered,
    Received,
}

/// A dialog being read. It holds only what has already resolved: catalog paths, quantities and
/// plat. A line that does not resolve ends the dialog, so no raw dialog text outlives the call
/// that read it.
struct Pending {
    log_seconds: f64,
    side: Side,
    offered: Vec<TradeLine>,
    received: Vec<TradeLine>,
    platinum_offered: i64,
    platinum_received: i64,
    /// The dialog text has ended; the trade waits for its result.
    closed: bool,
}

/// Follows EE.log line by line and yields each completed trade once.
///
/// Read the log from its start: the session header on its first lines is what makes a trade's key
/// stable, and a trade seen without it is not returned.
pub struct TradeLog {
    resolve: Resolver,
    session_unix: Option<i64>,
    pending: Option<Pending>,
}

/// What one line inside a dialog turned out to be.
enum Item {
    Platinum(u32),
    Line(TradeLine),
}

impl TradeLog {
    /// `resolve` maps the dialog's printed item name to a catalog path, or `None` when it is not
    /// a known item. Platinum is recognized here and never passed to it.
    pub fn new(resolve: impl Fn(&str) -> Option<String> + Send + 'static) -> Self {
        Self {
            resolve: Box::new(resolve),
            session_unix: None,
            pending: None,
        }
    }

    pub fn observe_line(&mut self, line: &str) -> Option<Trade> {
        let line = line.trim_end_matches(['\r', '\n']);
        if let Some((_, rest)) = line.split_once(SESSION) {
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
                platinum_offered: 0,
                platinum_received: 0,
                closed: false,
            });
            return None;
        }
        let closed = self.pending.as_ref()?.closed;
        if !closed {
            if !self.read_dialog_line(line) {
                self.pending = None;
            }
            return None;
        }
        if !line.contains(RESULT) {
            return None;
        }
        // Success or not, the dialog is answered.
        let pending = self.pending.take()?;
        if !line.contains(SUCCESS) {
            return None;
        }
        self.finish(pending)
    }

    /// Fold one line of the open dialog into it. `false` means the dialog is not one this reader
    /// recognizes and must be dropped.
    fn read_dialog_line(&mut self, line: &str) -> bool {
        // A timestamped line inside the dialog means the dialog text was cut off.
        if log_seconds(line).is_some() {
            return false;
        }
        let text = line.trim();
        if text.starts_with(RECEIVE_HEAD) && text.ends_with(RECEIVE_TAIL) {
            // The partner's line: matched, never kept. A second one is a dialog we do not know.
            let Some(pending) = self.pending.as_mut() else {
                return false;
            };
            if pending.side == Side::Received {
                return false;
            }
            pending.side = Side::Received;
            return true;
        }
        let (item, end) = match text.find(", title=").or_else(|| text.find(", leftItem=")) {
            Some(at) => (&text[..at], true),
            None => (text, false),
        };
        let item = item.trim();
        let resolved = if item.is_empty() {
            None
        } else {
            match self.resolve_item(item) {
                Some(resolved) => Some(resolved),
                None => return false,
            }
        };
        let Some(pending) = self.pending.as_mut() else {
            return false;
        };
        match (resolved, pending.side) {
            (Some(Item::Platinum(plat)), Side::Offered) => {
                pending.platinum_offered += i64::from(plat)
            }
            (Some(Item::Platinum(plat)), Side::Received) => {
                pending.platinum_received += i64::from(plat)
            }
            (Some(Item::Line(line)), Side::Offered) => pending.offered.push(line),
            (Some(Item::Line(line)), Side::Received) => pending.received.push(line),
            (None, _) => {}
        }
        pending.closed = end;
        // A dialog that ends before naming the other side is not a trade we recognize.
        !end || pending.side == Side::Received
    }

    fn resolve_item(&self, text: &str) -> Option<Item> {
        let (name, quantity) = split_quantity(&strip_rank_glyphs(text));
        if quantity == 0 {
            return None;
        }
        if name.eq_ignore_ascii_case("platinum") {
            return Some(Item::Platinum(quantity));
        }
        let path = (self.resolve)(&name).filter(|path| path.starts_with("/Lotus/"))?;
        Some(Item::Line(TradeLine { path, quantity }))
    }

    /// The trade as it may be stored, or `None` without a session to key it by.
    fn finish(&self, pending: Pending) -> Option<Trade> {
        let session = self.session_unix?;
        let millis = (pending.log_seconds * 1000.0).round() as i64;
        Some(Trade {
            key: format!("{session}:{millis}"),
            observed_unix: session + pending.log_seconds.floor() as i64,
            platinum_delta: pending.platinum_received - pending.platinum_offered,
            offered: pending.offered,
            received: pending.received,
        })
    }
}

/// Arcane ranks arrive as Private Use Area characters the game embeds in the name.
fn strip_rank_glyphs(text: &str) -> String {
    text.chars()
        .filter(|character| !('\u{e000}'..='\u{f8ff}').contains(character))
        .collect::<String>()
        .trim()
        .to_owned()
}

/// `"PLATINUM x 100"` → (`PLATINUM`, 100); anything else is one copy.
fn split_quantity(text: &str) -> (String, u32) {
    if let Some((name, count)) = text.rsplit_once(" x ")
        && let Ok(count) = count.trim().parse::<u32>()
    {
        return (name.trim().to_owned(), count);
    }
    (text.to_owned(), 1)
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
