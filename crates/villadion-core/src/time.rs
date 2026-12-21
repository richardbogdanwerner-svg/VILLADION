//! UTC clock helpers without external date libraries.

use std::time::{SystemTime, UNIX_EPOCH};

/// Current UTC time as an ISO 8601 string, for example `2026-01-01T00:00:00+00:00`.
pub fn utc_now_iso() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    unix_to_iso(secs)
}

/// Convert Unix seconds to ISO 8601 UTC (`YYYY-MM-DDTHH:MM:SS+00:00`).
pub fn unix_to_iso(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}+00:00",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// Howard Hinnant's civil-from-days algorithm (days since 1970-01-01).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m as u32, d as u32)
}

/// Current Unix time in seconds.
pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_dates_convert() {
        assert_eq!(unix_to_iso(0), "1970-01-01T00:00:00+00:00");
        assert_eq!(unix_to_iso(1_700_000_000), "2023-11-14T22:13:20+00:00");
        assert_eq!(unix_to_iso(951_782_400), "2000-02-29T00:00:00+00:00");
    }

    #[test]
    fn now_looks_like_iso() {
        let now = utc_now_iso();
        assert_eq!(now.len(), 25);
        assert!(now.ends_with("+00:00"));
        assert!(now.starts_with("20"));
    }
}
