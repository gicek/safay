//! Checking this device's clock against Cloudflare's, for codes on a device whose clock isn't synchronized (SECURITY.md,
//! Network). Only the user starts a check, and only the user's choice applies its result
//! ([`crate::preferences::Preferences::code_time_offset_ms`]); `src/platform/time_check.rs` sends the request.
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Cloudflare's trace page: plain text whose `ts=` line is the server's Unix time. Not cached, unlike a page's `Date`.
pub const URL: &str = "https://cloudflare.com/cdn-cgi/trace";
/// The page is about 300 bytes.
pub const MAX_BYTES: usize = 4096;
pub const TIMEOUT: Duration = Duration::from_secs(5);
/// A slower answer could be off by half of it.
pub const MAX_ROUND_TRIP: Duration = Duration::from_secs(3);
/// Closer than this, the clock counts as right: the server's time has whole seconds only.
pub const ACCURATE_MS: i64 = 2_000;
/// Farther than this, the clock should be corrected instead (HTTPS certificates are checked against it too).
pub const MAX_OFFSET_MS: i64 = 24 * 60 * 60 * 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checked {
    Accurate,
    /// The server's time minus this device's (ms): positive when this clock is slow.
    Off(i64),
    /// Off by more than [`MAX_OFFSET_MS`].
    TooFar,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// No answer, or not one the trace page gives.
    Network,
    /// The answer took longer than [`MAX_ROUND_TRIP`].
    Slow,
}

/// The result of a request sent at `sent` (this clock) whose answer came `round_trip` later with `body`.
pub fn result(sent: SystemTime, round_trip: Duration, body: &[u8]) -> Result<Checked, Failure> {
    if round_trip > MAX_ROUND_TRIP {
        return Err(Failure::Slow);
    }
    let server = server_ms(body).ok_or(Failure::Network)?;
    let local = unix_ms(sent) + i64::try_from(round_trip.as_millis() / 2).unwrap_or(0);
    let offset = server - local;
    Ok(if offset.abs() < ACCURATE_MS {
        Checked::Accurate
    } else if offset.abs() > MAX_OFFSET_MS {
        Checked::TooFar
    } else {
        Checked::Off(offset)
    })
}

/// The `ts=` line's time (ms). It is cut to whole seconds, so the middle of that second.
fn server_ms(body: &[u8]) -> Option<i64> {
    let text = std::str::from_utf8(body).ok()?;
    let ts: f64 = text.lines().find_map(|l| l.strip_prefix("ts="))?.trim().parse().ok()?;
    (ts.is_finite() && ts > 0.0 && ts < 1e11).then(|| (ts * 1000.0) as i64 + 500)
}

fn unix_ms(at: SystemTime) -> i64 {
    match at.duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_millis()).unwrap_or(i64::MAX),
        Err(e) => -i64::try_from(e.duration().as_millis()).unwrap_or(i64::MAX),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SENT: u64 = 1_797_306_525;
    fn trace(ts: &str) -> Vec<u8> {
        format!("fl=1f1\nh=cloudflare.com\nip=192.0.2.1\nts={ts}\nvisit_scheme=https\n").into_bytes()
    }
    fn at(seconds: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(seconds)
    }
    #[test]
    fn the_offset_is_taken_at_the_middle_of_the_round_trip() {
        // Sent at SENT, answered 1 s later: the server's SENT + 64 s (+ 0.5 s for its cut seconds) against SENT + 0.5 s.
        assert_eq!(result(at(SENT), Duration::from_secs(1), &trace("1797306589.000")), Ok(Checked::Off(64_000)));
        assert_eq!(result(at(SENT), Duration::from_secs(1), &trace("1797306461.000")), Ok(Checked::Off(-64_000)));
    }
    #[test]
    fn a_clock_within_two_seconds_is_accurate() {
        assert_eq!(result(at(SENT), Duration::from_millis(200), &trace("1797306526.000")), Ok(Checked::Accurate));
        assert_eq!(result(at(SENT), Duration::from_millis(200), &trace("1797306524")), Ok(Checked::Accurate));
    }
    #[test]
    fn more_than_a_day_off_is_too_far() {
        assert_eq!(result(at(SENT), Duration::ZERO, &trace("1797406525.000")), Ok(Checked::TooFar));
        assert_eq!(result(at(SENT + 200_000), Duration::ZERO, &trace("1797306525.000")), Ok(Checked::TooFar));
    }
    #[test]
    fn slow_or_unreadable_answers_fail() {
        assert_eq!(result(at(SENT), Duration::from_millis(3_001), &trace("1797306589.000")), Err(Failure::Slow));
        for body in [b"" as &[u8], b"<html>blocked</html>", b"ts=soon\n", b"ts=-5\n", b"ts=NaN\n", &[0xff, 0xfe]] {
            assert_eq!(result(at(SENT), Duration::ZERO, body), Err(Failure::Network));
        }
    }
}
