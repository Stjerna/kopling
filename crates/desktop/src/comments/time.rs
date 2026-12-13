//! Times, in words: "3 hours ago". No GPUI.

use std::time::{SystemTime, UNIX_EPOCH};

/// Seconds since 1970 now.
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// "3 hours ago", rounded down to the biggest whole unit, for a time
/// `seconds` after 1970, seen at `now`.
pub fn ago(seconds: i64, now: i64) -> String {
    let diff = (now - seconds).max(0);
    const UNITS: [(i64, &str); 6] = [
        (365 * 86400, "year"),
        (30 * 86400, "month"),
        (7 * 86400, "week"),
        (86400, "day"),
        (3600, "hour"),
        (60, "minute"),
    ];
    for (size, name) in UNITS {
        let n = diff / size;
        if n >= 1 {
            let s = if n == 1 { "" } else { "s" };
            return format!("{n} {name}{s} ago");
        }
    }
    "just now".into()
}

/// A time like `2026-11-01T12:00:00Z`, or with an offset like `+02:00`,
/// in seconds since 1970. `None` when it isn't one.
pub fn parse(text: &str) -> Option<i64> {
    let (date, rest) = text.split_once('T')?;
    let mut ymd = date.split('-').map(|n| n.parse::<i64>().ok());
    let (y, m, d) = (ymd.next()??, ymd.next()??, ymd.next()??);
    // The offset: `Z`, `+hh:mm` or `-hh:mm`, after the time.
    let at = rest.find(['Z', 'z', '+', '-']).unwrap_or(rest.len());
    let (time, zone) = rest.split_at(at);
    let mut hms = time.split(':');
    let h: i64 = hms.next()?.parse().ok()?;
    let min: i64 = hms.next()?.parse().ok()?;
    // Seconds may have a fraction.
    let s: f64 = hms.next().unwrap_or("0").parse().ok()?;
    let offset = match zone.chars().next() {
        Some(sign @ ('+' | '-')) => {
            let (oh, om) = zone[1..].split_once(':').unwrap_or((&zone[1..], "0"));
            let off = oh.parse::<i64>().ok()? * 3600 + om.parse::<i64>().ok()? * 60;
            if sign == '+' { off } else { -off }
        }
        _ => 0,
    };
    Some(days(y, m, d) * 86400 + h * 3600 + min * 60 + s as i64 - offset)
}

/// Days from 1970-01-01 to a date, by Howard Hinnant's method.
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_long_ago_in_the_biggest_whole_unit() {
        let now = 1_000_000_000;
        assert_eq!(ago(now - 5, now), "just now");
        assert_eq!(ago(now - 60, now), "1 minute ago");
        assert_eq!(ago(now - 3 * 3600 - 59, now), "3 hours ago");
        assert_eq!(ago(now - 8 * 86400, now), "1 week ago");
        assert_eq!(ago(now - 400 * 86400, now), "1 year ago");
        // A clock a little behind says just now.
        assert_eq!(ago(now + 30, now), "just now");
    }

    #[test]
    fn reads_the_servers_times() {
        assert_eq!(parse("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse("2026-11-01T12:00:00Z"), Some(1_793_534_400));
        assert_eq!(parse("2026-11-01T14:00:00.5+02:00"), Some(1_793_534_400));
        assert_eq!(parse("2000-02-29T00:00:00Z"), Some(951_782_400));
        assert_eq!(parse("not a time"), None);
    }
}
