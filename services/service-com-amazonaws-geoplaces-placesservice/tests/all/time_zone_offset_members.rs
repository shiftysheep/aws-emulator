// SPDX-License-Identifier: CC0-1.0

//! The two members `TimeZone` spells ONE offset from UTC with.
//!
//! `Offset` is a `SensitiveString` of `len 0..6` — the whole reading, sign
//! included, in the civil `±HH:MM` spelling that length holds — and
//! `OffsetSeconds` targets `DurationSeconds` and declares `range(min: 0)`, so it
//! carries the MAGNITUDE of that same reading: a count of seconds its own range
//! refuses is not a reading of anything. The two therefore always describe one
//! offset, and the number never leaves the range the member declares, whichever
//! side of Greenwich the zone sits.
//!
//! The rows span what the rule generalises over — the direction of the offset,
//! whole hours, half and three-quarter hours, the widest offset a zone has, and a
//! reading wider than any — and every row is checked through each of the six
//! operations that report a `TimeZone`, since they share one projection. A second
//! table spans the SEEDED catalog, so no zone the service ships can report a
//! number outside the member's range.

use serde_json::Value;
use service_com_amazonaws_geoplaces_placesservice::state::TimeZoneRecord;
use service_com_amazonaws_geoplaces_placesservice::ComAmazonawsGeoplacesPlacesserviceState as Catalog;

use crate::additional_feature_gating::{
    declared, project, reported_for, request, seeded, FEATURE_TIME_ZONE, PROJECTIONS,
};
use crate::places_catalog::{text, Emulator, Place};

/// The inclusive maximum of the modeled `DurationSeconds` range that
/// `TimeZone$OffsetSeconds` targets (`range 0..4294967295`).
const OFFSET_SECONDS_MAX: i64 = 4_294_967_295;

/// One reading of where a zone sits, and the two members that report it.
struct Row {
    case: &'static str,
    /// A real IANA zone name that sits this far from UTC, which is what
    /// `TimeZone$Name` reports.
    zone: &'static str,
    /// Seconds from UTC, signed: negative west of Greenwich.
    offset_from_utc_seconds: i64,
    /// `Offset`, the signed civil spelling of that reading.
    offset: &'static str,
    /// `OffsetSeconds`, the magnitude of it.
    offset_seconds: i64,
}

/// Readings spanning the class: UTC itself, both directions, whole hours, a half
/// hour and a three-quarter hour, the widest offset a zone of the IANA time-zone
/// database has in either direction (14 hours), and a reading wider than any zone's
/// — which is held to that width so both members keep their modeled forms. The
/// zone names are the IANA zones that really sit at each of those offsets.
const ROWS: [Row; 11] = [
    Row {
        case: "utc",
        zone: "Etc/UTC",
        offset_from_utc_seconds: 0,
        offset: "+00:00",
        offset_seconds: 0,
    },
    Row {
        case: "west-whole-hour",
        zone: "America/Los_Angeles",
        offset_from_utc_seconds: -28_800,
        offset: "-08:00",
        offset_seconds: 28_800,
    },
    Row {
        case: "west-one-hour",
        zone: "Atlantic/Cape_Verde",
        offset_from_utc_seconds: -3_600,
        offset: "-01:00",
        offset_seconds: 3_600,
    },
    Row {
        case: "east-whole-hour",
        zone: "Europe/Paris",
        offset_from_utc_seconds: 3_600,
        offset: "+01:00",
        offset_seconds: 3_600,
    },
    Row {
        case: "west-half-hour",
        zone: "America/St_Johns",
        offset_from_utc_seconds: -12_600,
        offset: "-03:30",
        offset_seconds: 12_600,
    },
    Row {
        case: "east-half-hour",
        zone: "Asia/Kolkata",
        offset_from_utc_seconds: 19_800,
        offset: "+05:30",
        offset_seconds: 19_800,
    },
    Row {
        case: "east-three-quarter-hour",
        zone: "Asia/Kathmandu",
        offset_from_utc_seconds: 20_700,
        offset: "+05:45",
        offset_seconds: 20_700,
    },
    Row {
        case: "widest-east",
        zone: "Pacific/Kiritimati",
        offset_from_utc_seconds: 50_400,
        offset: "+14:00",
        offset_seconds: 50_400,
    },
    Row {
        case: "widest-west",
        zone: "Etc/GMT+12",
        offset_from_utc_seconds: -43_200,
        offset: "-12:00",
        offset_seconds: 43_200,
    },
    Row {
        case: "past-the-widest-east",
        zone: "Etc/UTC",
        offset_from_utc_seconds: i64::MAX,
        offset: "+14:00",
        offset_seconds: 50_400,
    },
    Row {
        case: "past-the-widest-west",
        zone: "Etc/UTC",
        offset_from_utc_seconds: i64::MIN,
        offset: "-14:00",
        offset_seconds: 50_400,
    },
];

/// Record `offset_from_utc_seconds` as the zone one place sits in, so the rule is
/// checked over readings the seed data does not itself hold.
fn record_zone(emulator: &Emulator, place_id: &str, zone: &str, offset_from_utc_seconds: i64) {
    let state = emulator.engine().state::<Catalog>();
    let mut catalog = state.lock();
    let place = catalog
        .places
        .iter_mut()
        .find(|place| place.place_id == place_id)
        .expect("the catalog holds the place under test");
    place.time_zone = Some(TimeZoneRecord {
        name: zone.to_string(),
        offset_from_utc_seconds,
    });
}

/// The `TimeZone` one operation reports for `place`, asking for the feature that
/// gates it.
async fn reported_time_zone(
    emulator: &Emulator,
    case: &str,
    operation: &str,
    place: &Place,
) -> Value {
    let projection = PROJECTIONS
        .iter()
        .find(|projection| projection.operation == operation)
        .expect("the operation reports a TimeZone");
    let asked = declared(projection, &[FEATURE_TIME_ZONE]);
    let (path, body) = request(operation, place, &asked);
    let case = format!("{case}/{operation}");
    let response = project(emulator, &case, &path, body.as_ref()).await;
    let reported = reported_for(&response, &place.place_id)
        .unwrap_or_else(|| panic!("case {case}: expected the operation to report the place"));
    reported
        .get("TimeZone")
        .cloned()
        .unwrap_or_else(|| panic!("case {case}: expected a reported TimeZone, got {reported:?}"))
}

/// `OffsetSeconds`, which carries a modeled `@default` of 0, so an absent member
/// reads as zero.
fn offset_seconds(time_zone: &Value) -> i64 {
    time_zone
        .get("OffsetSeconds")
        .and_then(Value::as_i64)
        .unwrap_or(0)
}

/// The magnitude, in seconds, of an offset written `±HH:MM`, or `None` for text
/// that is not written that way.
fn magnitude_of(offset: &str) -> Option<i64> {
    let digits = offset.strip_prefix('-').or_else(|| offset.strip_prefix('+'))?;
    let (hours, minutes) = digits.split_once(':')?;
    if hours.len() != 2 || minutes.len() != 2 {
        return None;
    }
    Some(hours.parse::<i64>().ok()? * 3_600 + minutes.parse::<i64>().ok()? * 60)
}

/// Every operation that reports a `TimeZone` reports the offset as the signed text
/// plus the non-negative count of seconds that text's magnitude names.
#[tokio::test]
async fn the_offset_text_signs_the_reading_the_offset_seconds_count_measures() {
    let emulator = Emulator::new();
    let place = seeded(&emulator, "Space Needle", "PointOfInterest");
    for row in &ROWS {
        record_zone(
            &emulator,
            &place.place_id,
            row.zone,
            row.offset_from_utc_seconds,
        );
        for projection in &PROJECTIONS {
            let case = format!("{}/{}", row.case, projection.operation);
            let time_zone =
                reported_time_zone(&emulator, row.case, projection.operation, &place).await;
            assert_eq!(
                text(&time_zone, "Name"),
                row.zone,
                "case {case}: expected the recorded zone name, got {time_zone:?}"
            );
            assert_eq!(
                text(&time_zone, "Offset"),
                row.offset,
                "case {case}: expected Offset {:?}, got {time_zone:?}",
                row.offset
            );
            let actual = offset_seconds(&time_zone);
            assert_eq!(
                actual, row.offset_seconds,
                "case {case}: expected OffsetSeconds {}, got {actual}",
                row.offset_seconds
            );
            assert!(
                (0..=OFFSET_SECONDS_MAX).contains(&actual),
                "case {case}: expected OffsetSeconds inside the range the member \
                 declares (0..={OFFSET_SECONDS_MAX}), got {actual}"
            );
        }
    }
}

/// No zone the seeded catalog ships reports a count of seconds the member's range
/// refuses, and the count always measures the offset the text beside it signs.
#[tokio::test]
async fn every_seeded_zone_reports_a_count_its_own_text_agrees_with() {
    let emulator = Emulator::new();
    let mut reported = 0_usize;
    for place in emulator.catalog() {
        let case = format!("seeded/{}", place.name);
        let asked = [FEATURE_TIME_ZONE];
        let (path, body) = request("GetPlace", &place, &asked);
        let response = project(&emulator, &case, &path, body.as_ref()).await;
        let Some(time_zone) = response.get("TimeZone") else {
            continue;
        };
        reported += 1;
        let offset = text(time_zone, "Offset");
        let magnitude = magnitude_of(&offset).unwrap_or_else(|| {
            panic!("case {case}: expected Offset written as ±HH:MM, got {offset:?}")
        });
        let actual = offset_seconds(time_zone);
        assert!(
            (0..=OFFSET_SECONDS_MAX).contains(&actual),
            "case {case}: expected OffsetSeconds inside the range the member declares \
             (0..={OFFSET_SECONDS_MAX}), got {actual}"
        );
        assert_eq!(
            actual, magnitude,
            "case {case}: expected OffsetSeconds to measure the offset {offset:?} its \
             own text signs ({magnitude}), got {actual}"
        );
    }
    // The catalog has to have reported zones at all, so the table cannot pass by
    // finding none: the seed records a time zone for most of its places.
    assert!(
        reported > 10,
        "expected the seeded catalog to report time zones, got {reported}"
    );
}
