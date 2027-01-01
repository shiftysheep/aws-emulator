// SPDX-License-Identifier: CC0-1.0

//! `ReverseGeocodeResultItem$MainAddress`: the member no value of this operation's
//! own `AdditionalFeatures` enum can ask for.
//!
//! The rule: a result member an additional feature stands for is gated only in the
//! operations whose own `*AdditionalFeature` enum declares the value that asks for
//! it; where the enum declares no such value, no request can ask, nothing gates the
//! member, and it is reported wherever the catalog holds what it names, rendered
//! under the result's own political view, language and address naming.
//!
//! `ReverseGeocodeAdditionalFeature` declares TimeZone | Access | Intersections, so
//! the `SecondaryAddresses` value that asks for the relation in GetPlace and
//! Geocode is refused at this operation's boundary — and `MainAddress`, "the main
//! address corresponding to a place of type Secondary Address", is reported for
//! every result that IS a secondary address whose main address the catalog holds.
//!
//! What this suite adds to [`crate::secondary_addresses`], which checks the rule on
//! the seeded building and its two suites, is that the relation is resolved out of
//! the CATALOG rather than keyed to that one record: every row reshapes the catalog
//! the emulator serves — another street address, another designator, several
//! designators, a main address held at the other address type, a street address no
//! record names, and a street address only a point of interest names — and requires
//! the answer the relation's own definition gives for that shape.
//!
//! The emulator is driven as real HTTP through the same router the front door
//! serves, reusing the harness in [`crate::places_catalog`].

use serde_json::{json, Value};
use service_com_amazonaws_geoplaces_placesservice::state::{
    AddressRecord, PlaceRecord, SecondaryAddressComponentRecord,
};
use service_com_amazonaws_geoplaces_placesservice::ComAmazonawsGeoplacesPlacesserviceState as Catalog;

use crate::places_catalog::{items, text, Emulator, Place, VALIDATION_EXCEPTION};

/// The routes of this crate's `OPERATIONS.md`.
const REVERSE_GEOCODE: &str = "/v2/reverse-geocode";
/// See [`REVERSE_GEOCODE`].
const PLACE: &str = "/v2/place";

/// The member under test (`ReverseGeocodeResultItem$MainAddress`), and the one the
/// other direction of the relation is reported by on the shapes that declare it
/// (`GetPlaceResponse$SecondaryAddresses`) — which this result shape does not.
const MAIN_ADDRESS: &str = "MainAddress";
/// See [`MAIN_ADDRESS`].
const SECONDARY_ADDRESSES_MEMBER: &str = "SecondaryAddresses";

/// The values this operation's own enum declares. SOURCE: `smithy_query`
/// query="shape" shape="ReverseGeocodeAdditionalFeature" -> TimeZone | Access |
/// Intersections.
const DECLARED_FEATURES: [&str; 3] = ["TimeZone", "Access", "Intersections"];

/// Values the OTHER operations' feature enums declare and this one does not.
/// SOURCE: `GetPlaceAdditionalFeature` (TimeZone | Phonemes | Access | Contact |
/// SecondaryAddresses | CrossReferences) and `GeocodeAdditionalFeature` (TimeZone |
/// Access | SecondaryAddresses | Intersections).
const UNDECLARED_FEATURES: [&str; 4] = [
    "SecondaryAddresses",
    "Contact",
    "Phonemes",
    "CrossReferences",
];

/// The feature sets a reverse-geocode request can ask for: none at all (the member
/// is modeled `len 1..3`, so nothing asked for means no member) and every value the
/// enum declares.
const ASKED: [&[&str]; 2] = [&[], &DECLARED_FEATURES];

/// The `AddressNamesMode` value this operation declares
/// (`ReverseGeocodeAddressNamesMode`), asked for beside the default naming so the
/// relation is read in two renderings of the same answer.
const ADMINISTRATIVE: &str = "Administrative";

/// The seeded records the rows reshape, each by its catalog name and the
/// `PlaceType` the seed holds it at.
const SUITE_1200: (&str, &str) = ("1301 Second Avenue Suite 1200", "SecondaryAddress");
/// See [`SUITE_1200`].
const SECOND_AVENUE: (&str, &str) = ("1301 Second Avenue", "PointAddress");
/// See [`SUITE_1200`].
const BROAD_STREET: (&str, &str) = ("400 Broad Street", "PointAddress");

/// One row: a catalog shape, the record reverse-geocoded in it, and the main
/// address the relation names for that record.
struct Row {
    case: &'static str,
    /// Reshapes the catalog the row is checked on, before any request is sent.
    shape: fn(&Emulator),
    /// The record the row reverse-geocodes, by catalog name and the `PlaceType` it
    /// holds AFTER the reshaping.
    subject: (&'static str, &'static str),
    /// The record `MainAddress` must name, by catalog name and the `PlaceType` it
    /// must be reported at, or `None` where the catalog holds no main address for
    /// the subject.
    expected_main: Option<(&'static str, &'static str)>,
}

/// The catalog as the seed leaves it: the building's suite is a secondary address
/// of the building itself.
fn as_seeded(_emulator: &Emulator) {}

/// The suite is moved onto ANOTHER street address the catalog holds, and carries an
/// apartment designator rather than a suite one: the relation follows the street
/// address the record names, not the record it was seeded beside, and not the
/// position it sits at.
fn apartment_on_another_street(emulator: &Emulator) {
    let main = address_record(emulator, BROAD_STREET);
    change_place(emulator, SUITE_1200, move |place| {
        place.address = AddressRecord {
            secondary_address_components: vec![SecondaryAddressComponentRecord::new("Apt", "4B")],
            ..main
        };
    });
}

/// The suite carries SEVERAL designators — a building and a floor — on top of the
/// street address the building's own record names: the relation is decided by the
/// components above the designators, however many of them there are.
fn several_designators(emulator: &Emulator) {
    change_place(emulator, SUITE_1200, |place| {
        place.address.secondary_address_components = vec![
            SecondaryAddressComponentRecord::new("Bldg", "A"),
            SecondaryAddressComponentRecord::new("Fl", "3"),
        ];
    });
}

/// The main address is held as an INTERPOLATED address — the other address type a
/// secondary address adds its designators to. SOURCE: the address types of
/// `com.amazonaws.geoplaces#PlaceType` (PointAddress | InterpolatedAddress |
/// SecondaryAddress).
fn interpolated_main_address(emulator: &Emulator) {
    retype(emulator, SECOND_AVENUE, "InterpolatedAddress");
}

/// The subject names a street address NO other record in the catalog does, so there
/// is no main address to report.
fn no_record_names_the_street_address(emulator: &Emulator) {
    change_place(emulator, SUITE_1200, |place| {
        place.address.address_number = Some("1399".to_string());
    });
}

/// The only other record naming the subject's street address is a point of
/// interest, which is not an address a secondary address adds designators to — so
/// there is no main address to report, even though a record stands at that street
/// address.
fn only_a_point_of_interest_names_it(emulator: &Emulator) {
    retype(emulator, SECOND_AVENUE, "PointOfInterest");
}

/// The rows: the catalog shapes the relation is checked on.
const ROWS: [Row; 6] = [
    Row {
        case: "seeded-suite",
        shape: as_seeded,
        subject: SUITE_1200,
        expected_main: Some(SECOND_AVENUE),
    },
    Row {
        case: "apartment-on-another-street",
        shape: apartment_on_another_street,
        subject: SUITE_1200,
        expected_main: Some(BROAD_STREET),
    },
    Row {
        case: "several-designators",
        shape: several_designators,
        subject: SUITE_1200,
        expected_main: Some(SECOND_AVENUE),
    },
    Row {
        case: "interpolated-main-address",
        shape: interpolated_main_address,
        subject: SUITE_1200,
        expected_main: Some(("1301 Second Avenue", "InterpolatedAddress")),
    },
    Row {
        case: "no-record-names-the-street-address",
        shape: no_record_names_the_street_address,
        subject: SUITE_1200,
        expected_main: None,
    },
    Row {
        case: "only-a-point-of-interest-names-it",
        shape: only_a_point_of_interest_names_it,
        subject: SUITE_1200,
        expected_main: None,
    },
];

/// A row's own shape may make a place of a type the seed does not hold it at, so a
/// row that reverse-geocodes a MAIN address is checked too: a result that is not a
/// secondary address names no main address, whatever the catalog holds beside it.
const MAIN_ADDRESS_SUBJECT: Row = Row {
    case: "the-main-address-itself",
    shape: as_seeded,
    subject: SECOND_AVENUE,
    expected_main: None,
};

/// The catalog record a row names, read out of the engine's own state.
fn seeded(emulator: &Emulator, (name, place_type): (&str, &str)) -> Place {
    emulator
        .catalog()
        .into_iter()
        .find(|place| place.name == name && place.place_type == place_type)
        .unwrap_or_else(|| panic!("the catalog holds {name:?} as a {place_type}"))
}

/// The address the catalog holds for one record.
fn address_record(emulator: &Emulator, (name, place_type): (&str, &str)) -> AddressRecord {
    let state = emulator.engine().state::<Catalog>();
    let catalog = state.lock();
    catalog
        .places
        .iter()
        .find(|place| place.title == name && place.place_type == place_type)
        .unwrap_or_else(|| panic!("the catalog holds {name:?} as a {place_type}"))
        .address
        .clone()
}

/// Reshape one record of the catalog the emulator serves, so the rule can be
/// checked on relations the seed data does not happen to hold.
fn change_place(
    emulator: &Emulator,
    (name, place_type): (&str, &str),
    change: impl FnOnce(&mut PlaceRecord),
) {
    let state = emulator.engine().state::<Catalog>();
    let mut catalog = state.lock();
    let place = catalog
        .places
        .iter_mut()
        .find(|place| place.title == name && place.place_type == place_type)
        .unwrap_or_else(|| panic!("the catalog holds {name:?} as a {place_type}"));
    change(place);
}

/// Hold one record at another `PlaceType`.
fn retype(emulator: &Emulator, place: (&str, &str), place_type: &str) {
    let place_type = place_type.to_string();
    change_place(emulator, place, move |record| {
        record.place_type = place_type;
    });
}

/// The GetPlace path for one handle, under the naming the result was read in.
fn get_place_path(place_id: &str, naming: Option<&str>) -> String {
    match naming {
        Some(naming) => format!("{PLACE}/{place_id}?address-names-mode={naming}"),
        None => format!("{PLACE}/{place_id}"),
    }
}

/// `Address.SubRegion.Name` of one reported place, or the empty string where it has
/// no sub-region.
fn sub_region_name(reported: &Value) -> String {
    reported
        .get("Address")
        .and_then(|address| address.get("SubRegion"))
        .map(|sub_region| text(sub_region, "Name"))
        .unwrap_or_default()
}

/// The reverse-geocode result item reported FOR one place: the position it stands
/// at resolves to the places that cover it, and the item under test is the one
/// carrying its handle.
async fn reverse_geocoded(
    emulator: &Emulator,
    case: &str,
    place: &Place,
    asked: &[&str],
    naming: Option<&str>,
) -> Value {
    let mut body = json!({
        "QueryPosition": [place.position[0], place.position[1]],
        "MaxResults": 100,
    });
    if !asked.is_empty() {
        body["AdditionalFeatures"] = json!(asked);
    }
    if let Some(naming) = naming {
        body["AddressNamesMode"] = json!(naming);
    }
    let response = emulator.post_ok(case, REVERSE_GEOCODE, &body).await;
    items(&response)
        .into_iter()
        .find(|item| text(item, "PlaceId") == place.place_id)
        .unwrap_or_else(|| panic!("case {case}: expected the query to report the place under test"))
}

/// How a case names the feature set it asked for.
fn label(asked: &[&str]) -> String {
    if asked.is_empty() {
        return "nothing-asked".to_string();
    }
    asked.join("+")
}

/// ReverseGeocode reports the main address the CATALOG holds for a result that is a
/// secondary address, under every feature set its own enum accepts and in every
/// rendering of the answer — and reports none where the catalog holds no main
/// address for the result.
#[tokio::test]
async fn reverse_geocode_reports_the_main_address_the_catalog_holds() {
    let mut reported_relations = 0_usize;
    let mut compared_renderings = 0_usize;
    for row in ROWS.iter().chain(std::iter::once(&MAIN_ADDRESS_SUBJECT)) {
        // Each row is served its own emulator, so one row's reshaping of the
        // catalog is never read by another.
        let emulator = Emulator::new();
        (row.shape)(&emulator);
        let subject = seeded(&emulator, row.subject);
        let expected_main = row.expected_main.map(|main| seeded(&emulator, main));

        for asked in ASKED {
            // The sub-region the main address is reported under in each rendering:
            // the relation is rendered as the result it hangs off is, so the two
            // name the same area under both namings.
            let mut named: Vec<String> = Vec::new();
            for naming in [None, Some(ADMINISTRATIVE)] {
                let case = format!(
                    "{}/{}/{}",
                    row.case,
                    label(asked),
                    naming.unwrap_or("default-naming")
                );
                let item = reverse_geocoded(&emulator, &case, &subject, asked, naming).await;

                let main = item.get(MAIN_ADDRESS);
                assert_eq!(
                    main.is_some(),
                    expected_main.is_some(),
                    "case {case}: expected MainAddress to be reported: {} (the catalog \
                     holds {:?} as the main address of this result, and the request asked \
                     for {asked:?}), got {main:?}",
                    expected_main.is_some(),
                    row.expected_main
                );

                if let (Some(main), Some(expected)) = (main, expected_main.as_ref()) {
                    assert_eq!(
                        text(main, "PlaceId"),
                        expected.place_id,
                        "case {case}: expected the main address {:?}, got {main:?}",
                        row.expected_main
                    );
                    assert_eq!(
                        text(main, "PlaceType"),
                        expected.place_type,
                        "case {case}: a main address is reported at the granularity the \
                         catalog holds it at, got {main:?}"
                    );
                    // The related place is a reported PLACE: its handle resolves to
                    // the same place, rendered the same way.
                    let read_back = emulator
                        .get_ok(&case, &get_place_path(&expected.place_id, naming))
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
                         its handle to under the same naming, got {main:?}"
                    );
                    assert_eq!(
                        main.get("Position"),
                        read_back.get("Position"),
                        "case {case}: a main address reports the position GetPlace \
                         resolves its handle to, got {main:?}"
                    );
                    named.push(sub_region_name(main));
                    // The relation is rendered as the result it hangs off is: the
                    // two stand in the same sub-region, so they name it the same.
                    assert_eq!(
                        sub_region_name(main),
                        sub_region_name(&item),
                        "case {case}: expected the main address to name the sub-region the \
                         result itself names, got {main:?}"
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

            // "When set to Administrative, the service returns the official
            // administrative names for address components"
            // (`ReverseGeocodeRequest$AddressNamesMode`): the name of a county IS
            // its official administrative name — the division word its display
            // title writes beside it is no part of the component — so the two
            // renderings of the same main address name its sub-region the same.
            if named.len() == 2 {
                assert_eq!(
                    named[0],
                    named[1],
                    "case {}/{}: expected the main address to name its sub-region the same \
                     with and without {ADMINISTRATIVE}, got {:?} and {:?}",
                    row.case,
                    label(asked),
                    named[0],
                    named[1]
                );
                compared_renderings += 1;
            }
        }
    }

    // The table cannot pass by never reporting the relation: four of the shapes
    // hold one, each read under two feature sets and two renderings.
    assert!(
        reported_relations >= 4 * ASKED.len() * 2,
        "expected every shape holding a main address to report it in each rendering, \
         got {reported_relations}"
    );
    assert!(
        compared_renderings >= 4 * ASKED.len(),
        "expected both renderings of every reported relation to be compared, got \
         {compared_renderings}"
    );
}

/// The member is reported WITHOUT any feature asking for it, because no request to
/// this operation can ask: the value that asks for the relation in the operations
/// whose enums declare it is refused here at the boundary, with the modeled
/// `ValidationException`, while every value this enum does declare is accepted.
#[tokio::test]
async fn reverse_geocode_refuses_the_feature_values_its_own_enum_does_not_declare() {
    let emulator = Emulator::new();
    let subject = seeded(&emulator, SUITE_1200);
    let body = |features: &[&str]| {
        json!({
            "QueryPosition": [subject.position[0], subject.position[1]],
            "MaxResults": 100,
            "AdditionalFeatures": features,
        })
    };

    for feature in DECLARED_FEATURES {
        let call = emulator.post(REVERSE_GEOCODE, &body(&[feature])).await;
        assert_eq!(
            call.status,
            200,
            "case {feature}: a value this operation's enum declares is accepted, got {} \
             with {}",
            call.status,
            String::from_utf8_lossy(&call.body)
        );
    }

    for feature in UNDECLARED_FEATURES {
        let call = emulator.post(REVERSE_GEOCODE, &body(&[feature])).await;
        assert_eq!(
            call.status,
            400,
            "case {feature}: a value this operation's enum does not declare is refused, \
             got {} with {}",
            call.status,
            String::from_utf8_lossy(&call.body)
        );
        assert_eq!(
            call.error_code(),
            VALIDATION_EXCEPTION,
            "case {feature}: expected the modeled {VALIDATION_EXCEPTION}, got {:?}",
            call.error_code()
        );
    }

    // No feature was asked for at all, and the relation is reported all the same.
    let item = reverse_geocoded(&emulator, "nothing-asked", &subject, &[], None).await;
    assert_eq!(
        text(
            &item.get(MAIN_ADDRESS).cloned().unwrap_or(Value::Null),
            "PlaceId"
        ),
        seeded(&emulator, SECOND_AVENUE).place_id,
        "case nothing-asked: expected the main address to be reported with no feature \
         asking for it, got {item:?}"
    );
}
