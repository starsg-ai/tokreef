use jiff::{
    civil::Date,
    tz::{TimeZone, TimeZoneDatabase},
    SignedDuration, Timestamp,
};
use std::{sync::OnceLock, time::Duration};

static TZ: OnceLock<TimeZone> = OnceLock::new();
const FALLBACK: &str = "Asia/Shanghai";
const LOCAL_TIME: &str = "%Y-%m-%dT%H:%M:%S";

fn load(name: &str) -> TimeZone {
    // Use the same embedded IANA data even when the host has a system tzdb.
    let db = TimeZoneDatabase::bundled();
    db.get(name).unwrap_or_else(|_| {
        eprintln!("Unrecognized timezone. Using Asia/Shanghai.");
        db.get(FALLBACK).expect("bundled tzdb must include Asia/Shanghai")
    })
}

pub fn init(name: &str) {
    TZ.get_or_init(|| load(name));
}

fn zone() -> &'static TimeZone {
    TZ.get_or_init(|| load(FALLBACK))
}

pub fn unix_seconds() -> i64 {
    Timestamp::now().as_second()
}

pub(crate) fn local(timestamp: Timestamp) -> String {
    timestamp
        .to_zoned_datetime(zone().clone())
        .strftime(LOCAL_TIME)
        .to_string()
}

pub fn now() -> String {
    local(Timestamp::now())
}

pub fn today() -> Date {
    Timestamp::now().to_zoned_datetime(zone().clone()).date()
}

pub fn now_date() -> String {
    today().to_string()
}

pub fn now_month_start() -> String {
    today().strftime("%Y-%m-01").to_string()
}

pub fn now_end_of_day() -> String {
    today().strftime("%Y-%m-%dT23:59:59").to_string()
}

pub fn now_minus_days(days: u32) -> String {
    local(
        Timestamp::now()
            .saturating_sub(SignedDuration::from_hours(i64::from(days) * 24))
            .expect("fixed durations have no calendar units"),
    )
}

pub fn now_plus_hours(hours: i64) -> String {
    local(
        Timestamp::now()
            .saturating_add(SignedDuration::from_secs(hours.saturating_mul(3600)))
            .expect("fixed durations have no calendar units"),
    )
}

/// Resolve the wall clock first, then measure elapsed time. During a fall-back
/// the first occurrence wins. During a spring gap Jiff advances by the gap.
fn next_run(now: Timestamp, tz: &TimeZone, hour: i8) -> Result<Timestamp, jiff::Error> {
    let date = now.to_zoned_datetime(tz.clone()).date();
    let target = tz.to_timestamp(date.at(hour, 0, 0, 0))?;
    if target > now {
        Ok(target)
    } else {
        tz.to_timestamp(date.tomorrow()?.at(hour, 0, 0, 0))
    }
}

pub fn until_daily(hour: u32) -> Duration {
    let now = Timestamp::now();
    if hour < 24 {
        if let Ok(target) = next_run(now, zone(), hour as i8) {
            if let Ok(wait) = Duration::try_from(now.duration_until(target)) {
                return wait;
            }
        }
    }
    tracing::warn!("Invalid daily schedule, retrying in one hour");
    Duration::from_secs(3600)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundled_zones_and_local_midnight() {
        let instant: Timestamp = "2024-02-29T16:00:00Z".parse().unwrap();
        assert_eq!(
            instant
                .to_zoned_datetime(load(FALLBACK))
                .strftime(LOCAL_TIME)
                .to_string(),
            "2024-03-01T00:00:00"
        );
        assert_eq!(
            instant.to_zoned_datetime(load("UTC")).date().to_string(),
            "2024-02-29"
        );
        assert_eq!(load("Invalid/Zone"), load(FALLBACK));
    }
    #[test]
    fn scheduling_handles_gap_and_repeated_hour_once() {
        let ny = load("America/New_York");
        let run = |start: &str, h| next_run(start.parse().unwrap(), &ny, h).unwrap().to_string();
        assert_eq!(run("2024-03-10T06:30:00Z", 2), "2024-03-10T07:00:00Z");
        assert_eq!(run("2024-11-03T04:30:00Z", 1), "2024-11-03T05:00:00Z");
        assert_eq!(run("2024-11-03T05:30:00Z", 1), "2024-11-04T06:00:00Z");
    }
}
