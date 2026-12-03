// SPDX-License-Identifier: AGPL-3.0-or-later
//! Tests of date values and their reading in a zone (R-3.1.17, R-3.1.62).

use proptest::prelude::*;

use super::*;

fn v(s: &str) -> DateValue {
    s.parse().unwrap()
}

fn tz(name: &str) -> TimeZone {
    TimeZone::get(name).unwrap()
}

/// The zones the properties run in: whole-hour, half-hour, southern-hemisphere summer time,
/// and none at all.
const ZONES: [&str; 6] = [
    "Europe/London",
    "Europe/Berlin",
    "America/New_York",
    "Asia/Kolkata",
    "Pacific/Auckland",
    "UTC",
];

#[test]
fn r_3_1_17_parses_the_four_forms() {
    // R-3.1.17
    let d = v("2026-11-28");
    assert_eq!(d, DateValue::Date(Date::new(2026, 11, 28).unwrap()));
    assert_eq!(d.time(), None);
    assert_eq!(d.offset(), None);
    let f = v("2026-11-28T15:00");
    assert!(matches!(f, DateValue::Floating(_)));
    assert!(f.is_floating_time());
    assert_eq!(f.time().unwrap().hour(), 15);
    assert_eq!(f.date(), Date::new(2026, 11, 28).unwrap());
    let utc = v("2026-11-28T14:00Z");
    assert!(matches!(utc, DateValue::Utc(_)));
    assert!(!utc.is_floating_time());
    assert_eq!(utc.offset(), Some(Offset::UTC));
    let x = v("2026-11-28T15:00+01:00");
    assert_eq!(x.offset().unwrap().seconds(), 3600);
    assert_eq!(x.instant(), utc.instant());
    let y = v("2026-11-28T15:00-05:30");
    assert_eq!(y.offset().unwrap().seconds(), -(5 * 3600 + 30 * 60));
    for s in [
        "2026-11-28",
        "2026-11-28T15:00",
        "2026-11-28T15:00Z",
        "2026-11-28T15:00+01:00",
        "2026-11-28T15:00+00:00",
        "2026-01-02T03:04-05:30",
        "0001-01-01T00:00+00:00",
    ] {
        assert_eq!(v(s).to_string(), s);
    }
    // `Z` and `+00:00` are the same instant, written differently (merge compares as written).
    assert_ne!(v("2026-11-28T15:00Z"), v("2026-11-28T15:00+00:00"));
    assert_eq!(
        v("2026-11-28T15:00Z").instant(),
        v("2026-11-28T15:00+00:00").instant()
    );
}

#[test]
fn r_3_1_17_rejects_other_forms() {
    // R-3.1.17
    for s in [
        "",
        "2026-11-2",
        "2026-13-01",
        "2026-02-30",
        "2026/11/28",
        "2026-11-28T15",
        "2026-11-28T15:00:00",
        "2026-11-28T15:00:00Z",
        "2026-11-28T15:00z",
        "2026-11-28T15:00ZZ",
        "2026-11-28Z",
        "2026-11-28 15:00",
        "2026-11-28T24:00",
        "2026-11-28T15:00+1:00",
        "2026-11-28T15:00*01:00",
        "2026-11-28T15:00+24:00",
        "+026-11-28",
        "2026-11-28T1a:00",
        "２０２６-11-28",
        "2026-11-28T15:00+01:00x",
    ] {
        let err = s.parse::<DateValue>().unwrap_err();
        assert!(err.to_string().contains(s), "{s}");
    }
}

#[test]
fn serde_is_the_vault_string() {
    let x = v("2026-11-28T15:00+01:00");
    assert_eq!(
        serde_json::to_string(&x).unwrap(),
        "\"2026-11-28T15:00+01:00\""
    );
    let back: DateValue = serde_json::from_str("\"2026-11-28T15:00+01:00\"").unwrap();
    assert_eq!(back, x);
    let z: DateValue = serde_json::from_str("\"2026-11-28T14:00Z\"").unwrap();
    assert_eq!(z, v("2026-11-28T14:00Z"));
    assert!(serde_json::from_str::<DateValue>("\"tomorrow\"").is_err());
}

#[test]
fn r_3_1_62_an_instant_is_read_in_the_viewers_zone() {
    // R-3.1.62: a `Z` value is shown in the viewer's zone; a floating one as written.
    let z = v("2026-11-28T23:30Z");
    let paris = tz("Europe/Paris");
    assert_eq!(z.local(&paris), (date(2026, 11, 29), Some(time(0, 30))));
    assert_eq!(z.local_date(&TimeZone::UTC), date(2026, 11, 28));
    assert_eq!(z.local_date(&tz("America/New_York")), date(2026, 11, 28));
    assert_eq!(z.shown_in(&paris), v("2026-11-29T00:30"));
    let f = v("2026-11-28T23:30");
    assert_eq!(f.local(&paris), (date(2026, 11, 28), Some(time(23, 30))));
    assert_eq!(f.shown_in(&paris), f);
    assert_eq!(v("2026-11-28").shown_in(&paris), v("2026-11-28"));
    assert_eq!(v("2026-11-28").local(&paris), (date(2026, 11, 28), None));
    // An offset value is an instant too.
    assert_eq!(
        v("2026-11-28T15:00-05:00").local(&paris),
        (date(2026, 11, 28), Some(time(21, 0)))
    );
    // Half-hour zones.
    assert_eq!(
        v("2026-11-28T12:00Z").local(&tz("Asia/Kolkata")),
        (date(2026, 11, 28), Some(time(17, 30)))
    );
}

#[test]
fn r_3_1_62_local_times_are_stored_in_utc() {
    // R-3.1.62: Berlin is UTC+1 in winter and UTC+2 in summer.
    let berlin = tz("Europe/Berlin");
    let winter = DateValue::from_local(date(2026, 11, 28), Some(time(13, 0)), &berlin);
    assert_eq!(winter.to_string(), "2026-11-28T12:00Z");
    let summer = DateValue::from_local(date(2026, 7, 28), Some(time(13, 0)), &berlin);
    assert_eq!(summer.to_string(), "2026-07-28T11:00Z");
    assert_eq!(
        DateValue::from_local(date(2026, 7, 28), None, &berlin).to_string(),
        "2026-07-28"
    );
    // What a caller gives: zone-less is local, an offset is an instant, both written with `Z`.
    assert_eq!(
        v("2026-11-28T13:00").stored(&berlin).to_string(),
        "2026-11-28T12:00Z"
    );
    assert_eq!(
        v("2026-11-28T13:00+05:30").stored(&berlin).to_string(),
        "2026-11-28T07:30Z"
    );
    assert_eq!(
        v("2026-11-28T13:00Z").stored(&berlin).to_string(),
        "2026-11-28T13:00Z"
    );
    assert_eq!(v("2026-11-28").stored(&berlin).to_string(), "2026-11-28");
    // A local time the clocks skip (02:30 on 29 March in Berlin) is read as after the change;
    // a repeated one (02:30 on 25 October) as the first.
    assert_eq!(
        DateValue::from_local(date(2026, 3, 29), Some(time(2, 30)), &berlin).to_string(),
        "2026-03-29T01:30Z"
    );
    assert_eq!(
        DateValue::from_local(date(2026, 10, 25), Some(time(2, 30)), &berlin).to_string(),
        "2026-10-25T00:30Z"
    );
}

#[test]
fn r_3_1_62_a_value_outside_the_written_years_stays_as_written() {
    // R-3.1.62: the four-digit years bound what can be written.
    let auckland = tz("Pacific/Auckland");
    let late = v("9999-12-31T23:00Z");
    assert_eq!(
        late.local(&auckland),
        (date(9999, 12, 31), Some(time(23, 0)))
    );
    let early = DateValue::from_local(date(0, 1, 1), Some(time(0, 0)), &auckland);
    assert_eq!(early.to_string(), "0000-01-01T00:00");
}

#[test]
fn r_3_1_62_moving_to_another_date_keeps_the_local_time() {
    // R-3.1.62, R-3.6.14: 09:00 in Berlin stays 09:00 across the change to summer time.
    let berlin = tz("Europe/Berlin");
    let winter = v("2026-03-27T08:00Z"); // 09:00 CET
    let moved = winter.on_local_date(date(2026, 3, 30), &berlin);
    assert_eq!(moved.to_string(), "2026-03-30T07:00Z"); // 09:00 CEST
    assert_eq!(
        v("2026-03-27T09:00").on_local_date(date(2026, 3, 30), &berlin),
        v("2026-03-30T09:00")
    );
    assert_eq!(
        v("2026-03-27").on_local_date(date(2026, 3, 30), &berlin),
        v("2026-03-30")
    );
    // An offset value is rewritten in UTC.
    assert_eq!(
        v("2026-03-27T09:00+01:00")
            .on_local_date(date(2026, 3, 30), &berlin)
            .to_string(),
        "2026-03-30T07:00Z"
    );
}

fn date(y: i16, m: i8, d: i8) -> Date {
    Date::new(y, m, d).unwrap()
}

fn time(h: i8, m: i8) -> Time {
    Time::new(h, m, 0, 0).unwrap()
}

/// Any written value; years where every zone's offsets are whole minutes.
fn any_value() -> impl Strategy<Value = DateValue> {
    (
        1970i16..=2100,
        1i8..=12,
        1i8..=28,
        0i8..=23,
        0i8..=59,
        0u8..4,
        -(14 * 60)..=(14 * 60),
    )
        .prop_map(|(y, mo, d, h, mi, kind, off)| {
            let dt = date(y, mo, d).to_datetime(time(h, mi));
            match kind {
                0 => DateValue::Date(dt.date()),
                1 => DateValue::Floating(dt),
                2 => DateValue::Utc(dt),
                _ => DateValue::Fixed(dt, Offset::from_seconds(off * 60).unwrap()),
            }
        })
}

/// A local date and time in the years every zone writes to the minute.
fn any_local() -> impl Strategy<Value = DateTime> {
    (1970i16..=2100, 1i8..=12, 1i8..=28, 0i8..=23, 0i8..=59)
        .prop_map(|(y, mo, d, h, mi)| date(y, mo, d).to_datetime(time(h, mi)))
}

/// An instant to the minute, 1970 to 2100.
fn any_instant() -> impl Strategy<Value = Timestamp> {
    (0i64..=(130 * 365 * 24 * 60)).prop_map(|m| Timestamp::from_second(m * 60).unwrap())
}

proptest! {
    #[test]
    fn r_3_1_17_every_value_round_trips(value in any_value()) {
        // R-3.1.17: parse then write changes nothing.
        let text = value.to_string();
        prop_assert_eq!(text.parse::<DateValue>().unwrap(), value);
        prop_assert_eq!(text.parse::<DateValue>().unwrap().to_string(), text);
    }

    #[test]
    fn r_3_1_62_local_to_utc_to_local_is_identity(local in any_local(), zone in 0usize..ZONES.len()) {
        // R-3.1.62: a local time that exists in the zone comes back as it was given.
        let zone = tz(ZONES[zone]);
        let gap = matches!(
            zone.to_ambiguous_timestamp(local).offset(),
            jiff::tz::AmbiguousOffset::Gap { .. }
        );
        prop_assume!(!gap);
        let stored = DateValue::from_local(local.date(), Some(local.time()), &zone);
        prop_assert!(matches!(stored, DateValue::Utc(_)));
        prop_assert_eq!(stored.local(&zone), (local.date(), Some(local.time())));
        prop_assert_eq!(stored.to_string().parse::<DateValue>().unwrap(), stored);
    }

    #[test]
    fn r_3_1_62_utc_to_local_to_utc_is_identity(at in any_instant(), zone in 0usize..ZONES.len()) {
        // R-3.1.62: an instant shown in a zone and stored again is the same instant, unless
        // its local time is the second of a repeated hour (stored as the first, R-3.1.62).
        let zone = tz(ZONES[zone]);
        let value = DateValue::from_instant(at).unwrap();
        let (d, t) = value.local(&zone);
        let local = d.to_datetime(t.unwrap());
        let fold = matches!(
            zone.to_ambiguous_timestamp(local).offset(),
            jiff::tz::AmbiguousOffset::Fold { .. }
        );
        let again = DateValue::from_local(d, t, &zone);
        if fold {
            prop_assert!(again.instant().unwrap() <= at);
        } else {
            prop_assert_eq!(again, value);
        }
        prop_assert_eq!(again.instant().unwrap().as_second() % 60, 0);
    }

    #[test]
    fn r_3_2_5_the_day_is_the_local_date_in_the_zone(at in any_instant(), zone in 0usize..ZONES.len()) {
        // R-3.2.5: a timed value's day is its date in the viewer's zone.
        let zone = tz(ZONES[zone]);
        let value = DateValue::from_instant(at).unwrap();
        prop_assert_eq!(value.local_date(&zone), at.to_zoned_datetime(zone.clone()).date());
        // A floating time's day is its written date in every zone.
        let floating = DateValue::Floating(at.to_zoned_datetime(TimeZone::UTC).datetime());
        prop_assert_eq!(floating.local_date(&zone), floating.date());
    }

    #[test]
    fn r_3_1_62_a_reschedule_keeps_the_local_time_across_dst(
        at in any_instant(),
        days in -400i64..=400,
        zone in 0usize..ZONES.len(),
    ) {
        // R-3.6.14: moving to another date keeps the local time of day, whatever the offsets.
        let zone = tz(ZONES[zone]);
        let value = DateValue::from_instant(at).unwrap();
        let (d, t) = value.local(&zone);
        let target = d.checked_add(jiff::Span::new().days(days)).unwrap();
        let moved = value.on_local_date(target, &zone);
        let local = target.to_datetime(t.unwrap());
        let gap = matches!(
            zone.to_ambiguous_timestamp(local).offset(),
            jiff::tz::AmbiguousOffset::Gap { .. }
        );
        prop_assume!(!gap);
        prop_assert_eq!(moved.local(&zone), (target, t));
    }
}
