// SPDX-License-Identifier: AGPL-3.0-or-later
//! The browser's time zone (R-3.6.32, R-3.1.62) from what the browser reports, kept apart from
//! the `js_sys` calls so it is tested natively.

use jiff::tz::{Offset, TimeZone};

/// The zone for `name`, the IANA name `Intl` resolves (looked up in the tzdb jiff bundles on
/// wasm32), else the fixed offset of `offset_minutes`, which is what `Date.getTimezoneOffset`
/// returns: minutes from local time to UTC, so UTC+1 is `-60`. An offset jiff cannot hold
/// gives UTC.
#[must_use]
pub fn zone_from(name: Option<&str>, offset_minutes: f64) -> TimeZone {
    name.and_then(|n| TimeZone::get(n).ok()).unwrap_or_else(|| {
        let seconds = -offset_minutes * 60.0;
        if !seconds.is_finite() || seconds.abs() > f64::from(i32::MAX) {
            return TimeZone::UTC;
        }
        #[allow(clippy::cast_possible_truncation)] // finite and within i32, checked above
        let seconds = seconds.round() as i32;
        Offset::from_seconds(seconds).map_or(TimeZone::UTC, TimeZone::fixed)
    })
}
