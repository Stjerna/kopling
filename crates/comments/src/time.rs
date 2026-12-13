//! Times as comments store them, like `2026-11-01T12:00:00Z`. Always UTC
//! and always this length, so two of them compare as plain strings.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Result, bail};

pub fn now() -> String {
    format(SystemTime::now())
}

pub fn format(time: SystemTime) -> String {
    let secs = time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (days, rest) = (secs / 86_400, secs % 86_400);
    let (y, m, d) = civil_from_days(days as i64);
    let (h, min, s) = (rest / 3600, rest % 3600 / 60, rest % 60);
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{min:02}:{s:02}Z")
}

/// A time as a person or an agent writes it: a while ago, like `30s`,
/// `10m`, `2h` or `3d`, or a UTC time, like `2026-11-01`,
/// `2026-11-01T12:00` or `2026-11-01T12:00:00Z`.
pub fn parse(text: &str, now: SystemTime) -> Result<SystemTime> {
    let wrong =
        || anyhow::anyhow!("`{text}` is not a time. Use one like 10m, 2h, 3d or 2026-11-01T12:00");
    let text = text.trim();
    if let Some(unit) = text.chars().last().filter(char::is_ascii_alphabetic)
        && text[..text.len() - 1].chars().all(|c| c.is_ascii_digit())
        && text.len() > 1
    {
        let n: u64 = text[..text.len() - 1].parse().map_err(|_| wrong())?;
        let secs = match unit {
            's' => n,
            'm' => n * 60,
            'h' => n * 3600,
            'd' => n * 86_400,
            _ => return Err(wrong()),
        };
        return Ok(now
            .checked_sub(Duration::from_secs(secs))
            .unwrap_or(UNIX_EPOCH));
    }
    let text = text.strip_suffix('Z').unwrap_or(text);
    let (date, clock) = text.split_once('T').unwrap_or((text, "00:00"));
    let numbers = |part: &str, sep: char| -> Option<Vec<u32>> {
        part.split(sep).map(|n| n.parse().ok()).collect()
    };
    let (Some(date), Some(clock)) = (numbers(date, '-'), numbers(clock, ':')) else {
        return Err(wrong());
    };
    let (&[y, m, d], &[h, min, ref rest @ ..]) = (date.as_slice(), clock.as_slice()) else {
        return Err(wrong());
    };
    let s = match rest {
        [] => 0,
        [s] => *s,
        _ => return Err(wrong()),
    };
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || h > 23 || min > 59 || s > 59 {
        return Err(wrong());
    }
    let days = days_from_civil(i64::from(y), m, d);
    if days < 0 {
        bail!("`{text}` is before 1970");
    }
    let secs = days as u64 * 86_400 + u64::from(h) * 3600 + u64::from(min) * 60 + u64::from(s);
    Ok(UNIX_EPOCH + Duration::from_secs(secs))
}

/// The date `days` after 1970-01-01. Howard Hinnant's `civil_from_days`.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// Days from 1970-01-01 to a date. Howard Hinnant's `days_from_civil`.
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = i64::from(if m > 2 { m - 3 } else { m + 9 });
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(secs: u64) -> String {
        format(UNIX_EPOCH + Duration::from_secs(secs))
    }

    #[test]
    fn formats_as_utc() {
        assert_eq!(at(0), "1970-01-01T00:00:00Z");
        assert_eq!(at(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(at(1_793_534_400), "2026-11-01T12:00:00Z");
        assert_eq!(at(1_798_761_599), "2026-12-31T23:59:59Z");
    }

    #[test]
    fn parses_times_back() {
        let now = UNIX_EPOCH + Duration::from_secs(1_793_534_400);
        let p = |t: &str| format(parse(t, now).unwrap());
        assert_eq!(p("2026-11-01T12:00:00Z"), "2026-11-01T12:00:00Z");
        assert_eq!(p("2026-11-01T12:00"), "2026-11-01T12:00:00Z");
        assert_eq!(p("2026-11-01"), "2026-11-01T00:00:00Z");
        assert_eq!(p("2000-02-29T00:00"), "2000-02-29T00:00:00Z");
    }

    #[test]
    fn parses_a_while_ago() {
        let now = UNIX_EPOCH + Duration::from_secs(1_793_534_400);
        let p = |t: &str| format(parse(t, now).unwrap());
        assert_eq!(p("30s"), "2026-11-01T11:59:30Z");
        assert_eq!(p("10m"), "2026-11-01T11:50:00Z");
        assert_eq!(p("2h"), "2026-11-01T10:00:00Z");
        assert_eq!(p("3d"), "2026-10-29T12:00:00Z");
    }

    #[test]
    fn refuses_other_text() {
        let now = SystemTime::now();
        for bad in [
            "",
            "m",
            "10x",
            "yesterday",
            "2026-13-01",
            "2026-11-01T25:00",
            "2026-11",
        ] {
            assert!(parse(bad, now).is_err(), "{bad}");
        }
    }
}
