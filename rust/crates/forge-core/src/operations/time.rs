//! The ISO subset of ECMAScript `Date.parse` used by operator configuration.
//! Unsupported legacy spellings are rejected, which fails probes closed.

/// Milliseconds since the epoch, or `None` where `Date.parse` would return
/// NaN for an ISO-shaped value. Date-only forms are UTC; date-time forms
/// without an offset are read as UTC, the deployed process time zone.
pub fn parse(value: &str) -> Option<i64> {
    let b = value.as_bytes();
    let digits = |from: usize, len: usize| -> Option<i64> {
        let part = b.get(from..from + len)?;
        part.iter()
            .all(u8::is_ascii_digit)
            .then(|| std::str::from_utf8(part).ok()?.parse().ok())?
    };
    let (year, mut at) = match b.first()? {
        b'+' | b'-' => {
            let year = digits(1, 6)?;
            if b[0] == b'-' && year == 0 {
                return None;
            }
            (if b[0] == b'-' { -year } else { year }, 7)
        }
        _ => (digits(0, 4)?, 4),
    };
    let (mut month, mut day) = (1, 1);
    if b.get(at) == Some(&b'-') {
        month = digits(at + 1, 2)?;
        at += 3;
        if b.get(at) == Some(&b'-') {
            day = digits(at + 1, 2)?;
            at += 3;
        }
    }
    // V8 accepts any day from 1 to 31 and normalizes it into the next month.
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let date =
        chrono::NaiveDate::from_ymd_opt(i32::try_from(year).ok()?, u32::try_from(month).ok()?, 1)?
            .checked_add_days(chrono::Days::new(u64::try_from(day - 1).ok()?))?;
    let mut millis = date.and_hms_opt(0, 0, 0)?.and_utc().timestamp_millis();
    if at == b.len() {
        return Some(millis);
    }
    if b.get(at) != Some(&b'T') {
        return None;
    }
    let hour = digits(at + 1, 2)?;
    if b.get(at + 3) != Some(&b':') {
        return None;
    }
    let minute = digits(at + 4, 2)?;
    at += 6;
    let mut second = 0;
    let mut fraction = 0;
    if b.get(at) == Some(&b':') {
        second = digits(at + 1, 2)?;
        at += 3;
        if b.get(at) == Some(&b'.') {
            let start = at + 1;
            let mut end = start;
            while b.get(end).is_some_and(u8::is_ascii_digit) {
                end += 1;
            }
            if end == start {
                return None;
            }
            let text = std::str::from_utf8(&b[start..end.min(start + 3)]).ok()?;
            fraction = format!("{text:0<3}").parse::<i64>().ok()?;
            at = end;
        }
    }
    if hour > 24
        || minute > 59
        || second > 59
        || (hour == 24 && (minute, second, fraction) != (0, 0, 0))
    {
        return None;
    }
    let offset = match b.get(at) {
        None => 0,
        Some(b'Z') if at + 1 == b.len() => 0,
        Some(sign @ (b'+' | b'-')) if at + 6 == b.len() && b[at + 3] == b':' => {
            let hours = digits(at + 1, 2)?;
            let minutes = digits(at + 4, 2)?;
            if hours > 23 || minutes > 59 {
                return None;
            }
            let total = (hours * 60 + minutes) * 60_000;
            if *sign == b'+' { total } else { -total }
        }
        _ => return None,
    };
    millis += ((hour * 60 + minute) * 60 + second) * 1000 + fraction - offset;
    (millis.abs() <= 8_640_000_000_000_000).then_some(millis)
}

/// `Date.prototype.toISOString` for a millisecond timestamp.
pub fn iso(millis: i64) -> String {
    chrono::DateTime::from_timestamp_millis(millis)
        .unwrap_or_default()
        .format("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}

pub fn now_millis() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
