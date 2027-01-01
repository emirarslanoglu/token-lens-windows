use chrono::{DateTime, Days, NaiveTime, TimeZone};

/// Midnight at the start of the day `days_ago` days before `now`, in the time
/// zone of `now`, as seconds since 1970. Days of 23 or 25 hours are fine.
pub fn start_of_day<Z: TimeZone>(now: &DateTime<Z>, days_ago: u64) -> i64 {
    let day = now
        .date_naive()
        .checked_sub_days(Days::new(days_ago))
        .unwrap_or_default();
    // Where clocks change at midnight, the day starts at the first hour there is.
    (0..24)
        .filter_map(|hour| NaiveTime::from_hms_opt(hour, 0, 0))
        .find_map(|time| {
            now.timezone()
                .from_local_datetime(&day.and_time(time))
                .earliest()
        })
        .map_or(0, |start| start.timestamp())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    #[test]
    fn a_day_starts_at_local_midnight() {
        let zone = FixedOffset::east_opt(3600).unwrap();
        let now = zone.with_ymd_and_hms(2027, 1, 1, 0, 30, 0).unwrap();
        assert_eq!(start_of_day(&now, 0), now.timestamp() - 1800);
        assert_eq!(start_of_day(&now, 29), now.timestamp() - 1800 - 29 * 86_400);
    }
}
