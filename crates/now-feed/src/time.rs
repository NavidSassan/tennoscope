//! Unix-second time handling for warframestat's ISO-8601 strings, without a date crate: the feed
//! only ever needs "UTC instant to seconds" and "seconds to a countdown".

/// `2026-12-06T22:43:11.491Z` (or `+00:00`) to unix seconds, fraction dropped.
///
/// Anything else is `None`, including warframestat's `+275760-09-13T00:00:00.000Z`, the
/// placeholder expiry it gives a missing arbitration: a deadline nobody can meet is no deadline.
pub fn parse_timestamp(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    if bytes.len() < 20 || bytes[4] != b'-' || bytes[7] != b'-' || bytes[10] != b'T' {
        return None;
    }
    if bytes[13] != b':' || bytes[16] != b':' {
        return None;
    }
    let number = |range: std::ops::Range<usize>| -> Option<i64> {
        let digits = text.get(range)?;
        if !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        digits.parse().ok()
    };
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    let mut rest = &text[19..];
    if let Some(fraction) = rest.strip_prefix('.') {
        let digits = fraction.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        rest = &fraction[digits..];
    }
    if rest != "Z" && rest != "+00:00" {
        return None;
    }
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 {
        return None;
    }
    if second > 60 {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second)
}

/// Howard Hinnant's `days_from_civil`: days since 1970-01-01 in the proleptic Gregorian calendar.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month_index = (month + 9) % 12;
    let day_of_year = (153 * month_index + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// Unix seconds to `2026-12-06T22:43:11.000Z`, the form [`parse_timestamp`] reads.
pub fn format_timestamp(unix: i64) -> String {
    let (days, secs) = (unix.div_euclid(86_400), unix.rem_euclid(86_400));
    // Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.000Z",
        secs / 3_600,
        secs % 3_600 / 60,
        secs % 60
    )
}

/// The next Monday 00:00 UTC strictly after `unix`: Warframe's weekly reset, when the Circuit,
/// Archon Hunt, Teshin and the rest of the weekly rotations change.
pub fn next_weekly_reset(unix: i64) -> i64 {
    let day = unix.div_euclid(86_400);
    // 1970-01-01 was a Thursday, so Monday is day 4 of the epoch's week.
    let since_monday = (day + 3).rem_euclid(7);
    (day - since_monday + 7) * 86_400
}

/// A short countdown for a card: `3d 4h`, `2h 5m`, `41m`, or `ending` once under a minute.
pub fn time_left(expires_at: i64, now: i64) -> String {
    let left = expires_at - now;
    if left < 60 {
        return "ending".to_owned();
    }
    let (days, hours, minutes) = (left / 86_400, left % 86_400 / 3_600, left % 3_600 / 60);
    if days > 0 {
        format!("{days}d {hours}h")
    } else if hours > 0 {
        format!("{hours}h {minutes}m")
    } else {
        format!("{minutes}m")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Expected values from GNU `date -u -d ... +%s`, not from this code.
    #[test]
    fn parses_warframestat_timestamps() {
        assert_eq!(
            parse_timestamp("2026-12-06T22:43:11.491Z"),
            Some(1_796_596_991)
        );
        assert_eq!(parse_timestamp("2026-12-07T00:00:00Z"), Some(1_796_601_600));
        assert_eq!(
            parse_timestamp("2000-02-29T12:00:00+00:00"),
            Some(951_825_600)
        );
        assert_eq!(parse_timestamp("1970-01-01T00:00:00.000Z"), Some(0));
    }

    #[test]
    fn rejects_what_is_not_a_utc_instant() {
        assert_eq!(parse_timestamp("+275760-09-13T00:00:00.000Z"), None);
        assert_eq!(parse_timestamp("2026-12-06T22:43:11+02:00"), None);
        assert_eq!(parse_timestamp("2026-13-06T22:43:11Z"), None);
        assert_eq!(parse_timestamp("2026-12-06 22:43:11Z"), None);
        assert_eq!(parse_timestamp("2026-12-06T22:43:11.Z"), None);
        assert_eq!(parse_timestamp(""), None);
    }

    #[test]
    fn formats_what_it_parses() {
        assert_eq!(format_timestamp(1_796_596_991), "2026-12-06T22:43:11.000Z");
        assert_eq!(format_timestamp(951_825_600), "2000-02-29T12:00:00.000Z");
        assert_eq!(format_timestamp(0), "1970-01-01T00:00:00.000Z");
    }

    #[test]
    fn weekly_reset_is_the_next_monday_midnight() {
        // Sunday 2026-12-06 23:33:20 -> Monday 2026-12-07 00:00.
        assert_eq!(next_weekly_reset(1_796_600_000), 1_796_601_600);
        // Exactly at the reset, the next one is a week later.
        assert_eq!(next_weekly_reset(1_796_601_600), 1_796_601_600 + 7 * 86_400);
        // Monday 00:00:01 also waits a week.
        assert_eq!(next_weekly_reset(1_796_601_601), 1_796_601_600 + 7 * 86_400);
    }

    #[test]
    fn countdown_wording() {
        assert_eq!(time_left(100, 100), "ending");
        assert_eq!(time_left(159, 100), "ending");
        assert_eq!(time_left(41 * 60 + 100, 100), "41m");
        assert_eq!(time_left(2 * 3600 + 5 * 60 + 100, 100), "2h 5m");
        assert_eq!(time_left(3 * 86_400 + 4 * 3600 + 100, 100), "3d 4h");
    }
}
