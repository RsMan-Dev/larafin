//! The activity log of the last days as CSV, read from Jellyfin's log, newest first, until it reaches the cutoff.

use std::collections::HashMap;

use crate::{api, bare, csv, text};

const HEADER: [&str; 6] = ["Date", "Severity", "Type", "Name", "ShortOverview", "User"];

pub fn csv_of(days: u64, now: u64) -> Result<Vec<u8>, String> {
    let since = now.saturating_sub(days * 86_400);
    let users: HashMap<String, String> = api("/Users")?.as_array().into_iter().flatten().map(|u| (bare(&text(u, "Id")), text(u, "Name"))).collect();
    let mut rows = Vec::new();
    let mut start = 0;
    loop {
        let page = api(&format!("/System/ActivityLog/Entries?minDate={}&StartIndex={start}&Limit=500", iso(since)))?;
        let entries = page["Items"].as_array().map(Vec::as_slice).unwrap_or_default();
        for e in entries {
            let user = users.get(&bare(&text(e, "UserId"))).cloned().unwrap_or_default();
            rows.push(vec![text(e, "Date"), text(e, "Severity"), text(e, "Type"), text(e, "Name"), text(e, "ShortOverview"), user]);
        }
        start += entries.len();
        if entries.is_empty() || start as u64 >= page["TotalRecordCount"].as_u64().unwrap_or(0) {
            break;
        }
    }
    Ok(csv::document(&HEADER, &rows))
}

/// `yyyy-mm-ddThh:mm:ssZ` of a Unix time, in UTC.
fn iso(secs: u64) -> String {
    let day = secs % 86_400;
    format!("{}T{:02}:{:02}:{:02}Z", ymd(secs), day / 3600, day % 3600 / 60, day % 60)
}

/// `yyyy-mm-dd` of a Unix time, in UTC.
fn ymd(secs: u64) -> String {
    let z = secs / 86_400 + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    #[test]
    fn writes_the_instant() {
        assert_eq!(super::iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(super::iso(1_767_225_600 + 3723), "2026-01-01T01:02:03Z");
    }
}
