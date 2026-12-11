use crate::models::{QuotaLedger, QuotaSnapshot};
use chrono::{TimeZone, Utc};
use chrono_tz::America::Los_Angeles;

pub fn current_pacific_date() -> String {
    Utc::now()
        .with_timezone(&Los_Angeles)
        .format("%Y-%m-%d")
        .to_string()
}

pub fn seconds_until_pacific_midnight() -> u64 {
    let now_pt = Utc::now().with_timezone(&Los_Angeles);
    let tomorrow_pt = now_pt.date_naive().succ_opt();
    let Some(next_date) = tomorrow_pt else {
        return 0;
    };
    let Some(naive_midnight) = next_date.and_hms_opt(0, 0, 0) else {
        return 0;
    };
    let next_midnight = Los_Angeles
        .from_local_datetime(&naive_midnight)
        .earliest()
        .unwrap_or(now_pt);
    let diff = next_midnight.signed_duration_since(now_pt).num_seconds();
    diff.max(0) as u64
}

pub fn normalize_ledger_for_today(ledger: &mut QuotaLedger) {
    let today = current_pacific_date();
    if ledger.pacific_date != today {
        ledger.pacific_date = today;
        ledger.used_units = 0;
    }
}

pub fn snapshot_from_ledger(ledger: &QuotaLedger, daily_limit: u32) -> QuotaSnapshot {
    let today = current_pacific_date();
    let used = if ledger.pacific_date == today {
        ledger.used_units
    } else {
        0
    };
    QuotaSnapshot {
        pacific_date: today,
        used_units: used,
        daily_limit,
        remaining_units: daily_limit.saturating_sub(used),
        resets_in_seconds: seconds_until_pacific_midnight(),
    }
}

pub fn estimate_publish_cost(
    is_new_playlist: bool,
    track_count: usize,
    verify_batch: bool,
    existing_playlist_tracks: usize,
) -> u32 {
    let insert_cost = (track_count as u32).saturating_mul(50);
    let create_or_dedupe_cost = if is_new_playlist {
        50
    } else if existing_playlist_tracks == 0 {
        1
    } else {
        ((existing_playlist_tracks as u32) + 49) / 50
    };
    let verify_cost = if verify_batch && track_count > 0 {
        ((track_count as u32) + 49) / 50
    } else {
        0
    };
    create_or_dedupe_cost + insert_cost + verify_cost
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimate_publish_cost_matches_youtube_data_api_units() {
        // New playlist (50) + 50 tracks (2500) + 1 verify batch (1) = 2551
        assert_eq!(estimate_publish_cost(true, 50, true, 0), 2551);
        // New playlist (50) + 10 tracks (500) without verify = 550
        assert_eq!(estimate_publish_cost(true, 10, false, 0), 550);
        // Append to 120-item playlist (3 list pages) + 5 tracks (250) = 253
        assert_eq!(estimate_publish_cost(false, 5, false, 120), 253);
    }

    #[test]
    fn stale_ledger_resets_for_current_pacific_date() {
        let mut ledger = QuotaLedger {
            pacific_date: "2000-01-01".to_string(),
            used_units: 9500,
        };
        let snap = snapshot_from_ledger(&ledger, 10_000);
        assert_eq!(snap.used_units, 0);
        assert_eq!(snap.remaining_units, 10_000);

        normalize_ledger_for_today(&mut ledger);
        assert_eq!(ledger.used_units, 0);
        assert_eq!(ledger.pacific_date, current_pacific_date());
    }
}
