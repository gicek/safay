//! A time check's request (SECURITY.md, Network): one GET of Cloudflare's trace page, sent as built with no credentials
//! through the shared executor (no redirects, fixed timeouts, the body read up to its limit). `safay_app::time_check`
//! reads the answer.
use super::http::Executor;
use safay_app::{
    cloudset::{HttpRequest, Method},
    time_check::{self, Checked, Failure, MAX_BYTES, TIMEOUT, URL},
};
use std::time::{Instant, SystemTime};

/// How far this device's clock is from Cloudflare's. Blocking: run off the UI thread.
pub fn check() -> Result<Checked, Failure> {
    let executor = Executor::new(TIMEOUT, TIMEOUT, MAX_BYTES);
    let sent = SystemTime::now();
    let started = Instant::now();
    let response = executor.execute_with_limit(HttpRequest::new(Method::Get, URL), None, MAX_BYTES).map_err(|_| Failure::Network)?;
    let round_trip = started.elapsed();
    if response.status != 200 {
        return Err(Failure::Network);
    }
    time_check::result(sent, round_trip, &response.body)
}
