//! Recurring-issue calendar: due dates, local generation instants and cursor
//! search. Mirrors the source's JavaScript Date arithmetic, including month-end
//! clamping, earlier-offset folds and forward-shifted gaps.
use crate::contract::ContractError;
use crate::timezones::Zone;
use chrono::{DateTime, Datelike, Days, Months, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use serde_json::Value;

pub type Result<T> = std::result::Result<T, ContractError>;

/// The calendar fields of a recurring payload; generation time and timezone
/// default to the source's `09:00` and `UTC`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schedule {
    pub first_due: String,
    pub unit: Unit,
    pub interval: u32,
    pub timezone: String,
    pub generation_time: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Day,
    Week,
    Month,
    Year,
}

impl Unit {
    pub fn parse(value: &str) -> Result<Self> {
        Ok(match value {
            "day" => Self::Day,
            "week" => Self::Week,
            "month" => Self::Month,
            "year" => Self::Year,
            _ => return Err(ContractError("unit")),
        })
    }
}

impl Schedule {
    /// Reads `firstDue`, `unit`, `interval` and optional `timezone`/`generationTime`.
    pub fn from_value(value: &Value) -> Result<Self> {
        let first_due = value["firstDue"]
            .as_str()
            .ok_or(ContractError("firstDue"))?
            .to_owned();
        let interval = value["interval"]
            .as_u64()
            .filter(|n| (1..=100).contains(n))
            .ok_or(ContractError("interval"))? as u32;
        Ok(Self {
            first_due,
            unit: Unit::parse(value["unit"].as_str().unwrap_or_default())?,
            interval,
            timezone: value["timezone"].as_str().unwrap_or("UTC").to_owned(),
            generation_time: value["generationTime"]
                .as_str()
                .unwrap_or("09:00")
                .to_owned(),
        })
    }
}

fn anchor(date: &str) -> Result<NaiveDate> {
    NaiveDate::parse_from_str(date, "%Y-%m-%d").map_err(|_| ContractError("date"))
}

/// The due date of occurrence `index` (0 is `firstDue`).
pub fn date(schedule: &Schedule, index: u64) -> Result<String> {
    if index > 9_007_199_254_740_991 {
        return Err(ContractError("recurrence index"));
    }
    let start = anchor(&schedule.first_due)?;
    let amount = u64::from(schedule.interval)
        .checked_mul(index)
        .ok_or(ContractError("recurrence range"))?;
    let result = match schedule.unit {
        Unit::Day | Unit::Week => {
            let days = amount
                .checked_mul(if schedule.unit == Unit::Week { 7 } else { 1 })
                .ok_or(ContractError("recurrence range"))?;
            start.checked_add_days(Days::new(days))
        }
        Unit::Month | Unit::Year => {
            let months = amount
                .checked_mul(if schedule.unit == Unit::Year { 12 } else { 1 })
                .and_then(|m| u32::try_from(m).ok())
                .ok_or(ContractError("recurrence range"))?;
            // chrono clamps to the target month's last day, like the source.
            start.checked_add_months(Months::new(months))
        }
    }
    .ok_or(ContractError("recurrence range"))?;
    if result.year() > 9999 {
        return Err(ContractError("recurrence range"));
    }
    Ok(result.format("%Y-%m-%d").to_string())
}

/// The index whose due date is exactly `date`, if any.
pub fn index_on_date(first_due: &str, unit: Unit, interval: u32, date_value: &str) -> Option<u64> {
    let start = anchor(first_due).ok()?;
    let target = anchor(date_value).ok()?;
    let distance = match unit {
        Unit::Day | Unit::Week => (target - start).num_days(),
        Unit::Month | Unit::Year => {
            i64::from(target.year() - start.year()) * 12 + i64::from(target.month())
                - i64::from(start.month())
        }
    };
    let step = i64::from(interval)
        * match unit {
            Unit::Week => 7,
            Unit::Year => 12,
            _ => 1,
        };
    if step == 0 || distance < 0 || distance % step != 0 {
        return None;
    }
    let index = (distance / step) as u64;
    let schedule = Schedule {
        first_due: first_due.into(),
        unit,
        interval,
        timezone: "UTC".into(),
        generation_time: "09:00".into(),
    };
    (date(&schedule, index).ok()? == date_value).then_some(index)
}

/// Local wall-clock milliseconds of an instant, truncated to whole seconds as
/// the source's Intl formatter does.
fn local_stamp(zone: &Zone, instant: i64) -> Result<i64> {
    let at = DateTime::from_timestamp_millis(instant.div_euclid(1000) * 1000)
        .ok_or(ContractError("date range"))?;
    let local = zone.local(at)?;
    // The source re-parses Intl's year, which only works with four digits.
    if !(1000..=9999).contains(&local.year()) {
        return Err(ContractError("date range"));
    }
    Ok(local.and_utc().timestamp_millis())
}

/// Resolve a local date/time: the earlier instant on folds, shifted forward by
/// the offset change on gaps.
pub fn instant(date_value: &str, time: &str, timezone: &str) -> Result<DateTime<Utc>> {
    let zone = Zone::parse(timezone)?;
    let day = anchor(date_value)?;
    let clock = NaiveTime::parse_from_str(time, "%H:%M").map_err(|_| ContractError("time"))?;
    let target = NaiveDateTime::new(day, clock).and_utc().timestamp_millis();
    let mut offsets = Vec::new();
    for hours in (-48..=48).step_by(12) {
        let sample = target + hours * 3_600_000;
        let offset = local_stamp(&zone, sample)? - sample;
        if !offsets.contains(&offset) {
            offsets.push(offset);
        }
    }
    let candidates: Vec<i64> = offsets.iter().map(|offset| target - offset).collect();
    let mut exact = None;
    let mut forward: Vec<(i64, i64)> = Vec::new();
    for candidate in candidates {
        let local = local_stamp(&zone, candidate)?;
        if local == target {
            exact = Some(exact.map_or(candidate, |e: i64| e.min(candidate)));
        } else if local > target {
            forward.push((local, candidate));
        }
    }
    let chosen = match exact {
        Some(candidate) => candidate,
        None => {
            forward.sort_by_key(|(local, _)| *local);
            forward
                .first()
                .map(|(_, candidate)| *candidate)
                .ok_or(ContractError("recurring local time"))?
        }
    };
    DateTime::from_timestamp_millis(chosen).ok_or(ContractError("date range"))
}

/// The instant at which occurrence `index` becomes due for generation.
pub fn occurrence_at(schedule: &Schedule, index: u64) -> Result<DateTime<Utc>> {
    instant(
        &date(schedule, index)?,
        &schedule.generation_time,
        &schedule.timezone,
    )
}

/// The first index at or after `minimum` whose generation instant is after `now`.
pub fn next_index(schedule: &Schedule, now: DateTime<Utc>, minimum: u64) -> Result<u64> {
    let (mut low, mut high) = (minimum, minimum);
    while occurrence_at(schedule, high)? <= now {
        low = high + 1;
        high = (high + 1).max(high * 2);
    }
    while low < high {
        let middle = (low + high) / 2;
        if occurrence_at(schedule, middle)? <= now {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    Ok(low)
}
