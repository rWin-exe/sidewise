//! Dates in the computer's own time zone.
use jiff::{Timestamp, tz::TimeZone};
use std::time::SystemTime;

fn text_in(t: SystemTime, zone: TimeZone) -> String {
    Timestamp::try_from(t).map_or("?".into(), |t| t.to_zoned_datetime(zone).strftime("%Y-%m-%d %H:%M").to_string())
}

pub fn date_text(t: SystemTime) -> String {
    text_in(t, TimeZone::system())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn dates() {
        let t = SystemTime::UNIX_EPOCH + Duration::from_secs(1_750_000_000);
        assert_eq!(text_in(t, TimeZone::UTC), "2025-06-15 15:06");
        assert_eq!(text_in(t, TimeZone::fixed(jiff::tz::offset(2))), "2025-06-15 17:06");
        assert_eq!(date_text(t).len(), 16);
    }
}
