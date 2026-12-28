// SPDX-License-Identifier: CC0-1.0

//! Secondary addresses: the places a result is RELATED to by its secondary
//! designators, and the feature that asks for them.
//!
//! The rule: an address that includes secondary designators — "a Suite or Unit
//! Number, Building, or Floor information" — is a secondary address of the place
//! whose street address it adds them to, and the two name each other through the
//! members the result shapes declare for them (`SecondaryAddresses` on the main
//! address, `MainAddress` on the secondary one), each reported only when the
//! request asked for the `SecondaryAddresses` additional feature and only where
//! the catalog holds the relation.
//!
//! The table crosses:
//!
//! * the places the relation may name — a main address with secondary addresses
//!   inside it, each of those secondary addresses, and three places the relation
//!   names nothing for (a main address with no units, a landmark, a settlement);
//! * the feature sets a request can ask them in — none at all, the value alone,
//!   the value beside the other features these operations declare, and those
//!   other features without it;
//! * the two operations whose own `*AdditionalFeature` enum declares the value
//!   (`GetPlaceAdditionalFeature`, `GeocodeAdditionalFeature`), so neither can
//!   satisfy the rule with a projection of its own.
//!
//! A feature gates a member only in the operations whose own `*AdditionalFeature`
//! enum declares the value that asks for it. `ReverseGeocodeResultItem$MainAddress`
//! is declared on a result whose enum (TimeZone | Access | Intersections) names no
//! such value, so no request can ask for the relation there and nothing gates the
//! member: the last table below reverse-geocodes the same places under every
//! feature set that operation accepts and requires the main address of a secondary
//! address to be reported in each of them.
//!
//! A reported relation is also read BACK: every related `PlaceId` resolves
//! through GetPlace to the same place, rendered the same way, and the relation
//! agrees in both directions.
//!
//! The emulator is driven as real HTTP through the same router the front door
//! serves, reusing the harness in [`crate::places_catalog`].

use serde_json::{json, Value};

use crate::places_catalog::{items, position, text, Emulator, Place};

/// The routes of this crate's `OPERATIONS.md`.
const PLACE: &str = "/v2/place";
/// See [`PLACE`].
const GEOCODE: &str = "/v2/geocode";
/// See [`PLACE`].
const REVERSE_GEOCODE: &str = "/v2/reverse-geocode";

/// The `AdditionalFeatures` value that asks for the relation, from
/// `GetPlaceAdditionalFeature` (TimeZone | Phonemes | Access | Contact |
/// SecondaryAddresses | CrossReferences) and `GeocodeAdditionalFeature` (TimeZone
/// | Access | SecondaryAddresses | Intersections).
const SECONDARY_ADDRESSES: &str = "SecondaryAddresses";

/// The two members it asks for (`GetPlaceResponse$MainAddress`,
/// `GetPlaceResponse$SecondaryAddresses`, and the same two on
/// `GeocodeResultItem`).
const MAIN_ADDRESS: &str = "MainAddress";
/// See [`MAIN_ADDRESS`].
const SECONDARY_ADDRESSES_MEMBER: &str = "SecondaryAddresses";

/// Every member an additional feature gates in these two operations: the relation
/// above and the three the rest of the features ask for. Asking for one feature
/// must change nothing outside this set.
const GATED_MEMBERS: [&str; 5] = [
    MAIN_ADDRESS,
    SECONDARY_ADDRESSES_MEMBER,
    "TimeZone",
    "AccessPoints",
    "Contacts",
];

/// One place of the table: a seeded record and the relation the catalog holds for
/// it.
struct Row {
    /// The catalog record's own name.
    name: &'static str,
    place_type: &'static str,
    /// The secondary designators this place's own address carries, as
    /// `(Designator, Number)` — the members of
    /// `com.amazonaws.geoplaces#SecondaryAddressComponent`.
    designators: &'static [(&'static str, &'static str)],
    /// The records that are secondary addresses OF this place, in the order the
    /// response reports them.
    secondary: &'static [&'static str],
    /// The record this place is a secondary address OF.
    main: Option<&'static str>,
}

/// The places the rule is checked on: the seeded building and its two suites, and
/// three places no secondary address belongs to.
const ROWS: [Row; 6] = [
    Row {
        name: "1301 Second Avenue",
        place_type: "PointAddress",
        designators: &[],
        secondary: &[
            "1301 Second Avenue Suite 1200",
            "1301 Second Avenue Suite 2500",
        ],
        main: None,
    },
    Row {
        name: "1301 Second Avenue Suite 1200",
        place_type: "SecondaryAddress",
        designators: &[("Ste", "1200")],
        secondary: &[],
        main: Some("1301 Second Avenue"),
    },
    Row {
        name: "1301 Second Avenue Suite 2500",
        place_type: "SecondaryAddress",
        designators: &[("Ste", "2500")],
        secondary: &[],
        main: Some("1301 Second Avenue"),
    },
    // A street address the catalog holds no unit of, a landmark and a settlement:
    // places the relation names nothing for, whatever the request asks.
    Row {
        name: "400 Broad Street",
        place_type: "PointAddress",
        designators: &[],
        secondary: &[],
        main: None,
    },
    Row {
        name: "Space Needle",
        place_type: "PointOfInterest",
        designators: &[],
        secondary: &[],
        main: None,
    },
    Row {
        name: "Seattle",
        place_type: "Locality",
        designators: &[],
        secondary: &[],
        main: None,
    },
];

/// The feature sets a request can ask the relation in: none at all (the member is
/// omitted, since `AdditionalFeatures` is modeled `len 1..6`), the value alone,
/// the value beside the other features both operations declare, and those other
/// features without it.
const ASKED: [&[&str]; 4] = [
    &[],
    &[SECONDARY_ADDRESSES],
    &["TimeZone", "Access", SECONDARY_ADDRESSES],
    &["TimeZone", "Access"],
];

/// The catalog record a row names, read out of the engine's own state.
fn seeded(emulator: &Emulator, name: &str, place_type: &str) -> Place {
    emulator
        .catalog()
        .into_iter()
        .find(|place| place.name == name && place.place_type == place_type)
        .unwrap_or_else(|| panic!("the catalog seeds {name:?} as a {place_type}"))
}

/// The GetPlace path for one place, asking for `asked`.
fn get_place_path(place: &Place, asked: &[&str]) -> String {
    let mut path = format!("{PLACE}/{}", place.place_id);
    for (index, feature) in asked.iter().enumerate() {
        let separator = if index == 0 { '?' } else { '&' };
        path.push_str(&format!("{separator}additional-features={feature}"));
    }
    path
}

/// What one operation reports FOR one place, asking for `asked`: the GetPlace
/// response itself, or the geocode result item carrying that handle.
async fn reported(
    emulator: &Emulator,
    case: &str,
    operation: &str,
    place: &Place,
    asked: &[&str],
) -> Value {
    if operation == "GetPlace" {
        return emulator
            .get_ok(case, &get_place_path(place, asked))
            .await;
    }
    let mut body = json!({"QueryText": place.label, "MaxResults": 100});
    if !asked.is_empty() {
        body["AdditionalFeatures"] = json!(asked);
    }
    let response = emulator.post_ok(case, GEOCODE, &body).await;
    items(&response)
        .into_iter()
        .find(|item| text(item, "PlaceId") == place.place_id)
        .unwrap_or_else(|| {
            panic!("case {case}: expected the query to report the place under test")
        })
}

/// `value` with every gated member removed: what asking for a feature must leave
/// alone.
fn without_gated(value: &Value) -> Value {
    let mut stripped = value.clone();
    if let Some(members) = stripped.as_object_mut() {
        for member in GATED_MEMBERS {
            members.remove(member);
        }
    }
    stripped
}

/// The handles a reported `SecondaryAddresses` list names, in order.
fn related_handles(reported: &Value) -> Vec<String> {
    reported
        .get(SECONDARY_ADDRESSES_MEMBER)
        .and_then(Value::as_array)
        .map(|related| related.iter().map(|place| text(place, "PlaceId")).collect())
        .unwrap_or_default()
}

/// The `(Designator, Number)` pairs an `Address` reports under
/// `SecondaryAddressComponents`.
fn designators(address: &Value) -> Vec<(String, String)> {
    address
        .get("SecondaryAddressComponents")
        .and_then(Value::as_array)
        .map(|components| {
            components
                .iter()
                .map(|component| (text(component, "Designator"), text(component, "Number")))
                .collect()
        })
        .unwrap_or_default()
}

/// The relation is reported only when the request asked for its feature, only for
/// a place the catalog holds it for, and asking for it changes nothing else.
#[tokio::test]
async fn the_secondary_address_relation_is_reported_only_when_the_request_asks_for_it() {
    let emulator = Emulator::new();
    let mut reported_relations = 0_usize;
    for row in &ROWS {
        let place = seeded(&emulator, row.name, row.place_type);
        let expected_secondary: Vec<String> = row
            .secondary
            .iter()
            .map(|name| seeded(&emulator, name, "SecondaryAddress").place_id)
            .collect();
        let expected_main = row
            .main
            .map(|name| seeded(&emulator, name, "PointAddress").place_id);

        for operation in ["GetPlace", "Geocode"] {
            // What the operation reports when nothing was asked for: the baseline
            // every other feature set must agree with outside the gated members.
            let case = format!("{}/{operation}/nothing-asked", row.name);
            let baseline = reported(&emulator, &case, operation, &place, &[]).await;
            let ungated = without_gated(&baseline);

            for asked in ASKED {
                let case = format!(
                    "{}/{operation}/{}",
                    row.name,
                    if asked.is_empty() {
                        "nothing-asked".to_string()
                    } else {
                        asked.join("+")
                    }
                );
                let reported = reported(&emulator, &case, operation, &place, asked).await;
                let requested = asked.contains(&SECONDARY_ADDRESSES);

                let main = reported.get(MAIN_ADDRESS);
                assert_eq!(
                    main.is_some(),
                    requested && expected_main.is_some(),
                    "case {case}: expected MainAddress to be reported: {} (the request \
                     asked for {asked:?}, the catalog holds {:?}), got {main:?}",
                    requested && expected_main.is_some(),
                    row.main
                );
                if let (Some(main), Some(expected)) = (main, expected_main.as_ref()) {
                    assert_eq!(
                        &text(main, "PlaceId"),
                        expected,
                        "case {case}: expected the main address {:?}, got {main:?}",
                        row.main
                    );
                    assert_eq!(
                        text(main, "PlaceType"),
                        "PointAddress",
                        "case {case}: a main address is reported at its own granularity, \
                         got {main:?}"
                    );
                    reported_relations += 1;
                }

                let secondary = reported.get(SECONDARY_ADDRESSES_MEMBER);
                let expect_secondary = requested && !expected_secondary.is_empty();
                assert_eq!(
                    secondary.is_some(),
                    expect_secondary,
                    "case {case}: expected SecondaryAddresses to be reported: \
                     {expect_secondary} (the request asked for {asked:?}, the catalog \
                     holds {:?}), got {secondary:?}",
                    row.secondary
                );
                if secondary.is_some() {
                    assert_eq!(
                        related_handles(&reported),
                        expected_secondary,
                        "case {case}: expected the secondary addresses {:?}, got {:?}",
                        row.secondary,
                        secondary
                    );
                    reported_relations += 1;
                }

                assert_eq!(
                    without_gated(&reported),
                    ungated,
                    "case {case}: expected asking for {asked:?} to change nothing but \
                     the gated members, got {:?} instead of {ungated:?}",
                    without_gated(&reported)
                );
            }
        }
    }
    // The table cannot pass by never reporting a relation: the building and its
    // two suites each report one in both operations, under the two feature sets
    // that name the value.
    assert!(
        reported_relations >= 12,
        "expected the table to report the relation for the places that have one, got \
         {reported_relations}"
    );
}

/// A reported relation is a reported PLACE: every handle it names resolves through
/// GetPlace to the same place, rendered the same way, carrying the secondary
/// designators its address holds — and the relation agrees in both directions, the
/// unit naming the main address that names it.
#[tokio::test]
async fn a_reported_relation_resolves_back_through_get_place() {
    let emulator = Emulator::new();
    for row in &ROWS {
        let place = seeded(&emulator, row.name, row.place_type);
        let case = format!("{}/round-trip", row.name);
        let reported = emulator
            .get_ok(&case, &get_place_path(&place, &[SECONDARY_ADDRESSES]))
            .await;

        // The place's own address reports the designators the catalog holds for
        // it, and no others.
        let address = reported.get("Address").cloned().unwrap_or(Value::Null);
        let expected_designators: Vec<(String, String)> = row
            .designators
            .iter()
            .map(|(designator, number)| ((*designator).to_string(), (*number).to_string()))
            .collect();
        assert_eq!(
            designators(&address),
            expected_designators,
            "case {case}: expected the secondary designators {:?}, got {address:?}",
            row.designators
        );
        // A secondary address writes its designators on the street line of the
        // assembled label, where the regional postal rules put them.
        for (designator, number) in row.designators {
            assert!(
                text(&address, "Label").contains(&format!("{designator} {number}")),
                "case {case}: expected the label to write {designator} {number}, got {:?}",
                text(&address, "Label")
            );
        }

        for related in reported
            .get(SECONDARY_ADDRESSES_MEMBER)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .chain(reported.get(MAIN_ADDRESS))
        {
            let handle = text(related, "PlaceId");
            let case = format!("{}/related/{}", row.name, text(related, "Title"));
            let read_back = emulator
                .get_ok(
                    &case,
                    &format!("{PLACE}/{handle}?additional-features={SECONDARY_ADDRESSES}"),
                )
                .await;
            for member in ["PlaceId", "PlaceType", "Title"] {
                assert_eq!(
                    text(related, member),
                    text(&read_back, member),
                    "case {case}: a related place reports the {member} GetPlace resolves \
                     its handle to, got {related:?}"
                );
            }
            assert_eq!(
                position(related),
                position(&read_back),
                "case {case}: a related place reports the position GetPlace resolves its \
                 handle to, got {related:?}"
            );
            assert_eq!(
                related.get("Address"),
                read_back.get("Address"),
                "case {case}: a related place reports the address GetPlace resolves its \
                 handle to, got {related:?}"
            );
            // The relation holds in both directions: a secondary address of this
            // place names this place as its main address, and the main address of
            // this place reports this place among its secondary addresses.
            if text(related, "PlaceType") == "SecondaryAddress" {
                assert_eq!(
                    text(&read_back.get(MAIN_ADDRESS).cloned().unwrap_or(Value::Null), "PlaceId"),
                    place.place_id,
                    "case {case}: a secondary address names the place it belongs to as \
                     its main address, got {read_back:?}"
                );
            } else {
                assert!(
                    related_handles(&read_back).contains(&place.place_id),
                    "case {case}: a main address reports the secondary address that \
                     names it, got {read_back:?}"
                );
            }
        }
    }
}

/// The relation is a property of the ADDRESSES, so it holds for every place the
/// catalog carries: a place reports a main address exactly when it is a secondary
/// address, and secondary addresses exactly when another record adds designators
/// to its own street address.
///
/// The rows are the whole catalog, read through the operation itself: the
/// addresses the first pass reports decide what the second pass must find.
#[tokio::test]
async fn every_place_reports_the_relation_its_own_address_names() {
    let emulator = Emulator::new();
    // Each place as GetPlace reports it, asking for the relation.
    let mut answers: Vec<(Place, Value)> = Vec::new();
    for place in emulator.catalog() {
        let case = format!("{}/catalog-wide", place.name);
        let reported = emulator
            .get_ok(&case, &get_place_path(&place, &[SECONDARY_ADDRESSES]))
            .await;
        answers.push((place, reported));
    }

    // The street address a reported place names, above its secondary designators:
    // the components a secondary address shares with its main address.
    let street_address = |reported: &Value| {
        let address = reported.get("Address").cloned().unwrap_or(Value::Null);
        (
            text(&address, "AddressNumber"),
            text(&address, "Street"),
            text(&address, "Locality"),
            text(&address, "PostalCode"),
        )
    };
    let secondary_of = |reported: &Value| {
        answers
            .iter()
            .filter(|(other, answer)| {
                other.place_type == "SecondaryAddress"
                    && street_address(answer) == street_address(reported)
            })
            .map(|(other, _)| other.place_id.clone())
            .collect::<Vec<_>>()
    };

    let mut with_relation = 0_usize;
    for (place, reported) in &answers {
        let case = format!("{}/catalog-wide", place.name);
        let is_secondary = place.place_type == "SecondaryAddress";
        assert_eq!(
            reported.get(MAIN_ADDRESS).is_some(),
            is_secondary,
            "case {case}: a main address is reported exactly for a place of type \
             SecondaryAddress (this one is a {}), got {:?}",
            place.place_type,
            reported.get(MAIN_ADDRESS)
        );
        // An address type is what a secondary address hangs off, so only those can
        // report secondary addresses of their own.
        let expected = if is_secondary || place.place_type != "PointAddress" {
            Vec::new()
        } else {
            secondary_of(reported)
        };
        assert_eq!(
            related_handles(reported),
            expected,
            "case {case}: expected the secondary addresses of this street address, got \
             {:?}",
            reported.get(SECONDARY_ADDRESSES_MEMBER)
        );
        if reported.get(MAIN_ADDRESS).is_some() || !expected.is_empty() {
            with_relation += 1;
        }
    }
    assert!(
        with_relation >= 3,
        "expected the catalog to hold a relation to report, got {with_relation} places \
         reporting one"
    );
}

/// The feature sets a reverse-geocode request can ask for, from
/// `ReverseGeocodeAdditionalFeature` (TimeZone | Access | Intersections): none at
/// all, each value alone, and all three. None of them asks for the secondary
/// address relation, because that enum declares no value that does.
const REVERSE_GEOCODE_ASKED: [&[&str]; 5] = [
    &[],
    &["TimeZone"],
    &["Access"],
    &["Intersections"],
    &["TimeZone", "Access", "Intersections"],
];

/// `MainAddress` is gated by a feature only where the operation's own
/// `*AdditionalFeature` enum declares the value that asks for it. `ReverseGeocode`
/// declares none, so no request to it can ask for the relation and nothing gates
/// the member: a reverse-geocode result that IS a secondary address names its main
/// address under every feature set the operation accepts, and a result that is not
/// one names none.
///
/// The other direction has no member on that result shape at all, so no
/// reverse-geocode result reports `SecondaryAddresses` whatever it asks for.
#[tokio::test]
async fn reverse_geocode_reports_a_main_address_no_feature_can_ask_for() {
    let emulator = Emulator::new();
    let mut reported_relations = 0_usize;
    for row in &ROWS {
        let place = seeded(&emulator, row.name, row.place_type);
        let expected_main = row
            .main
            .map(|name| seeded(&emulator, name, "PointAddress").place_id);

        for asked in REVERSE_GEOCODE_ASKED {
            let case = format!(
                "{}/ReverseGeocode/{}",
                row.name,
                if asked.is_empty() {
                    "nothing-asked".to_string()
                } else {
                    asked.join("+")
                }
            );
            // A position resolves to the places that cover it, so each row is
            // reverse-geocoded at its own position and read back by its handle.
            let mut body = json!({
                "QueryPosition": [place.position[0], place.position[1]],
                "MaxResults": 100,
            });
            if !asked.is_empty() {
                body["AdditionalFeatures"] = json!(asked);
            }
            let response = emulator.post_ok(&case, REVERSE_GEOCODE, &body).await;
            let item = items(&response)
                .into_iter()
                .find(|item| text(item, "PlaceId") == place.place_id)
                .unwrap_or_else(|| {
                    panic!("case {case}: expected the query to report the place under test")
                });

            let main = item.get(MAIN_ADDRESS);
            assert_eq!(
                main.is_some(),
                expected_main.is_some(),
                "case {case}: expected MainAddress to be reported: {} (the request asked \
                 for {asked:?}, the catalog holds {:?}), got {main:?}",
                expected_main.is_some(),
                row.main
            );
            if let (Some(main), Some(expected)) = (main, expected_main.as_ref()) {
                assert_eq!(
                    &text(main, "PlaceId"),
                    expected,
                    "case {case}: expected the main address {:?}, got {main:?}",
                    row.main
                );
                assert_eq!(
                    text(main, "PlaceType"),
                    "PointAddress",
                    "case {case}: a main address is reported at its own granularity, got \
                     {main:?}"
                );
                // The related place is a reported PLACE: its handle resolves to the
                // same place, rendered the same way.
                let read_back = emulator
                    .get_ok(&case, &format!("{PLACE}/{}", text(main, "PlaceId")))
                    .await;
                for member in ["PlaceId", "PlaceType", "Title"] {
                    assert_eq!(
                        text(main, member),
                        text(&read_back, member),
                        "case {case}: a main address reports the {member} GetPlace \
                         resolves its handle to, got {main:?}"
                    );
                }
                assert_eq!(
                    main.get("Address"),
                    read_back.get("Address"),
                    "case {case}: a main address reports the address GetPlace resolves \
                     its handle to, got {main:?}"
                );
                assert_eq!(
                    position(main),
                    position(&read_back),
                    "case {case}: a main address reports the position GetPlace resolves \
                     its handle to, got {main:?}"
                );
                reported_relations += 1;
            }

            let secondary = item.get(SECONDARY_ADDRESSES_MEMBER);
            assert!(
                secondary.is_none(),
                "case {case}: ReverseGeocodeResultItem declares no SecondaryAddresses \
                 member, got {secondary:?}"
            );
        }
    }
    // The table cannot pass by never reporting one: the two seeded suites each
    // report their main address under every feature set above.
    assert!(
        reported_relations >= 2 * REVERSE_GEOCODE_ASKED.len(),
        "expected every feature set to report the relation for both suites, got \
         {reported_relations}"
    );
}
