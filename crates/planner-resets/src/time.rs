//! Reset boundaries, in unix seconds (UTC). Daily resets fall at 00:00 UTC and weekly ones at
//! Monday 00:00 UTC: Teshin, the Circuit, the Archon Hunt, Netracells and Nightwave's weeklies
//! all roll over then (OpenWF's `1734307200` epoch is a Monday for the same reason).

pub const DAY: i64 = 86_400;
pub const WEEK: i64 = 7 * DAY;
/// 1970-01-01 was a Thursday, so the first Monday 00:00 UTC is four days later.
const FIRST_MONDAY: i64 = 4 * DAY;

/// The start of the UTC day containing `now`.
pub fn daily_reset_start(now: i64) -> i64 {
    now - now.rem_euclid(DAY)
}

/// The Monday 00:00 UTC that started the week containing `now`.
pub fn weekly_reset_start(now: i64) -> i64 {
    now - (now - FIRST_MONDAY).rem_euclid(WEEK)
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's `days_from_civil`).
pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The next time at or after `now` that lies on `anchor + k * period`.
pub fn next_on_cycle(anchor: i64, period: i64, now: i64) -> i64 {
    let since = (now - anchor).rem_euclid(period);
    if since == 0 {
        now
    } else {
        now + period - since
    }
}
