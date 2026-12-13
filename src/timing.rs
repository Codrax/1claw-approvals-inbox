// Timestamps, the expiry countdown and "3m ago" labels.

use chrono::{DateTime, Utc};

pub fn parse_ts(s: &str) -> Option<DateTime<Utc>> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    DateTime::parse_from_rfc3339(s)
        .map(|t| t.with_timezone(&Utc))
        .ok()
        // some rows come without the zone: treat them as UTC
        .or_else(|| chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f").ok().map(|n| n.and_utc()))
}

/// Seconds left until `expires`, negative once it has passed.
pub fn remaining(expires: Option<DateTime<Utc>>, now: DateTime<Utc>) -> Option<i64> {
    expires.map(|e| (e - now).num_seconds())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Urgency {
    Expired,
    Urgent,
    Soon,
    Calm,
    /// no expiry set
    Open,
}

pub fn urgency(left: Option<i64>) -> Urgency {
    match left {
        None => Urgency::Open,
        Some(s) if s <= 0 => Urgency::Expired,
        Some(s) if s < 120 => Urgency::Urgent,
        Some(s) if s < 15 * 60 => Urgency::Soon,
        _ => Urgency::Calm,
    }
}

/// "45s", "4m 05s", "2h 10m", "3d 4h", "expired"
pub fn countdown(left: Option<i64>) -> String {
    let Some(s) = left else { return "no expiry".into() };
    if s <= 0 {
        return "expired".into();
    }
    let (d, h, m, sec) = (s / 86400, s % 86400 / 3600, s % 3600 / 60, s % 60);
    if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}h {m:02}m")
    } else if m > 0 {
        format!("{m}m {sec:02}s")
    } else {
        format!("{sec}s")
    }
}

/// Fraction of the request's lifetime that is left, for the little bar.
pub fn life_left(created: Option<DateTime<Utc>>, expires: Option<DateTime<Utc>>, now: DateTime<Utc>) -> Option<f32> {
    let (c, e) = (created?, expires?);
    let total = (e - c).num_seconds();
    if total <= 0 {
        return Some(0.0);
    }
    Some(((e - now).num_seconds() as f32 / total as f32).clamp(0.0, 1.0))
}

pub fn ago(t: Option<DateTime<Utc>>, now: DateTime<Utc>) -> String {
    let Some(t) = t else { return "-".into() };
    let s = (now - t).num_seconds();
    match s {
        i64::MIN..=9 => "just now".into(),
        10..=59 => format!("{s}s ago"),
        60..=3599 => format!("{}m ago", s / 60),
        3600..=86399 => format!("{}h ago", s / 3600),
        _ => format!("{}d ago", s / 86400),
    }
}

pub fn local(t: Option<DateTime<Utc>>) -> String {
    t.map(|t| t.with_timezone(&chrono::Local).format("%d %b %H:%M").to_string()).unwrap_or_else(|| "-".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Utc> {
        parse_ts(s).unwrap()
    }

    #[test]
    fn parses_with_and_without_zone() {
        assert_eq!(at("2026-12-01T10:00:00Z"), at("2026-12-01T11:00:00+01:00"));
        assert_eq!(at("2026-12-01T10:00:00.123456"), at("2026-12-01T10:00:00.123456Z"));
        assert!(parse_ts("").is_none());
        assert!(parse_ts("yesterday").is_none());
    }

    #[test]
    fn countdown_text() {
        assert_eq!(countdown(Some(45)), "45s");
        assert_eq!(countdown(Some(245)), "4m 05s");
        assert_eq!(countdown(Some(2 * 3600 + 600)), "2h 10m");
        assert_eq!(countdown(Some(3 * 86400 + 4 * 3600 + 5)), "3d 4h");
        assert_eq!(countdown(Some(0)), "expired");
        assert_eq!(countdown(Some(-30)), "expired");
        assert_eq!(countdown(None), "no expiry");
    }

    #[test]
    fn urgency_levels() {
        let now = at("2026-12-01T10:00:00Z");
        let left = |s: &str| remaining(Some(at(s)), now);
        assert_eq!(urgency(left("2026-12-01T09:59:00Z")), Urgency::Expired);
        assert_eq!(urgency(left("2026-12-01T10:01:00Z")), Urgency::Urgent);
        assert_eq!(urgency(left("2026-12-01T10:10:00Z")), Urgency::Soon);
        assert_eq!(urgency(left("2026-12-01T12:00:00Z")), Urgency::Calm);
        assert_eq!(urgency(None), Urgency::Open);
        assert!(Urgency::Urgent < Urgency::Calm);
    }

    #[test]
    fn life_and_ago() {
        let now = at("2026-12-01T10:05:00Z");
        let f = life_left(Some(at("2026-12-01T10:00:00Z")), Some(at("2026-12-01T10:10:00Z")), now).unwrap();
        assert!((f - 0.5).abs() < 0.01);
        assert_eq!(life_left(None, Some(now), now), None);
        assert_eq!(ago(Some(at("2026-12-01T10:04:58Z")), now), "just now");
        assert_eq!(ago(Some(at("2026-12-01T10:02:00Z")), now), "3m ago");
        assert_eq!(ago(Some(at("2026-11-29T10:05:00Z")), now), "2d ago");
    }
}
