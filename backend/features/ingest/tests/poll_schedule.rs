//! Seam 2: which scheduled runs poll Templates (daily always; every 6h only
//! in the last 5 days of the UTC month).

use ingest::domain::usecases::poll_templates::{in_month_end_window, poll_due, utc_date};

/// Unix seconds of `y-m-d` 00:00 UTC (test helper, independent formula).
fn at(y: i64, m: u32, d: u32, hour: i64) -> i64 {
    let (y, m) = if m <= 2 { (y - 1, m + 12) } else { (y, m) };
    let days =
        365 * y + y / 4 - y / 100 + y / 400 + (153 * (i64::from(m) - 3) + 2) / 5 + i64::from(d)
            - 719_469;
    days * 86_400 + hour * 3600
}

#[test]
fn utc_date_reads_the_calendar() {
    assert_eq!(utc_date(0), (1970, 1, 1));
    assert_eq!(utc_date(1_798_797_600), (2027, 1, 1));
    assert_eq!(utc_date(at(2028, 2, 29, 23)), (2028, 2, 29));
    assert_eq!(utc_date(at(2026, 12, 31, 18)), (2026, 12, 31));
}

#[test]
fn month_end_window_is_the_last_five_days() {
    // 31-day month: 27..=31.
    assert!(!in_month_end_window(at(2027, 1, 26, 18)));
    assert!(in_month_end_window(at(2027, 1, 27, 0)));
    assert!(in_month_end_window(at(2027, 1, 31, 18)));
    assert!(!in_month_end_window(at(2027, 2, 1, 0)));
    // 30-day month: 26..=30.
    assert!(!in_month_end_window(at(2027, 4, 25, 12)));
    assert!(in_month_end_window(at(2027, 4, 26, 0)));
    // February: 24..=28, leap year 25..=29.
    assert!(in_month_end_window(at(2027, 2, 24, 0)));
    assert!(!in_month_end_window(at(2028, 2, 24, 0)));
    assert!(in_month_end_window(at(2028, 2, 25, 6)));
}

#[test]
fn jobs_decide_by_name_and_date() {
    let mid = at(2027, 1, 10, 3);
    let end = at(2027, 1, 30, 6);
    assert_eq!(poll_due("poll-templates", mid), Some(true));
    assert_eq!(poll_due("poll-templates", end), Some(true));
    assert_eq!(poll_due("poll-templates-month-end", mid), Some(false));
    assert_eq!(poll_due("poll-templates-month-end", end), Some(true));
    assert_eq!(poll_due("end-expired-trials", mid), None);
}
