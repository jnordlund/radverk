//! Elapsed time in the UI and client-side diagnostics.
pub fn elapsed(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 {
        format!("{h}h {m}m {s}s")
    } else if m > 0 {
        format!("{m}m {s}s")
    } else {
        format!("{s}s")
    }
}

pub fn query_time(ms: u128) -> String {
    if ms < 1000 {
        format!("{ms} ms")
    } else {
        elapsed((ms / 1000) as u64)
    }
}

#[test]
fn units_change_at_minute_and_hour_boundaries() {
    for (seconds, expected) in [
        (0, "0s"),
        (59, "59s"),
        (60, "1m 0s"),
        (923, "15m 23s"),
        (3599, "59m 59s"),
        (3600, "1h 0m 0s"),
        (3959, "1h 5m 59s"),
        (90000, "25h 0m 0s"),
    ] {
        assert_eq!(elapsed(seconds), expected);
    }
    assert_eq!(query_time(999), "999 ms");
    assert_eq!(query_time(60_999), "1m 0s");
}
