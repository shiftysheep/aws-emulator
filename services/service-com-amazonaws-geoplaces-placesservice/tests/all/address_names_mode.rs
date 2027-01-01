// SPDX-License-Identifier: CC0-1.0

//! `AddressNamesMode`: which of the names the catalog holds for an address
//! component a result reports.
//!
//! "Specifies how address names are returned. If not set, the service returns
//! normalized (official) names by default. … When set to `Administrative`, the
//! service returns the official administrative names for address components.
//! `Administrative` currently applies only to addresses in the United States"
//! (`GeocodeRequest$AddressNamesMode`, and the same text on
//! `GetPlaceRequest$AddressNamesMode` and
//! `ReverseGeocodeRequest$AddressNamesMode`).
//!
//! So the member CHOOSES a naming, and every component reports the OFFICIAL
//! administrative name the authority records for the area under both of them:
//! `Address$SubRegion$Name` is "name for the county or sub-region" — the county's
//! own name — and that name is the official administrative one, so a request that
//! asks for `Administrative` is answered with the same names, and the
//! administrative division word a display title writes beside the name belongs to
//! the `Title`/`Label` of the place that IS the sub-region and to no component.
//! A client keying on a component therefore reads one string for one county
//! whether or not the member was sent.
//!
//! Each test is a TABLE whose rows differ along what the rule generalises over —
//! the country of the address, whether its sub-region carries a division word, the
//! granularity of the place, the language the text is rendered in, and the
//! operation that reports the address — rather than along one request.

use serde_json::{json, Value};

use crate::places_catalog::{items, text, Emulator, Place};
use crate::result_item_composition::address;

/// The `AddressNamesMode` value that asks for administrative names, as the model's
/// `GetPlaceAddressNamesMode` / `ReverseGeocodeAddressNamesMode` /
/// `GeocodeAddressNamesMode` enums spell it.
const ADMINISTRATIVE: &str = "Administrative";

/// One row of the naming table: a place in the catalog, and the sub-region name it
/// reports under each naming.
struct NamingRow {
    case: &'static str,
    /// The place the row reads, by its catalog name and `PlaceType` (the catalog
    /// holds some names at more than one level).
    place: (&'static str, &'static str),
    /// `Language` the row asks the text to be rendered in, where it asks for one.
    language: Option<&'static str>,
    /// `Address.SubRegion.Name`, under every naming: the name of the county or
    /// sub-region, which is both its normalized and its official administrative
    /// name.
    name: &'static str,
}

/// The rows: every kind of sub-region the catalog holds, in three countries.
///
/// SOURCE of the names: the catalog's own seeded areas (`us_area` with `county()`
/// or `bare_sub_region()`, and the French and Ukrainian records, in
/// `crate::state`'s seed). A US county is held as `(bare name, division word)`,
/// and the component reports the name; the division word reaches a response only
/// through the `Title`/`Label` of the place that IS the county.
fn rows() -> Vec<NamingRow> {
    vec![
        NamingRow {
            case: "us-county-point-of-interest",
            place: ("Space Needle", "PointOfInterest"),
            language: None,
            name: "King",
        },
        NamingRow {
            case: "us-county-city-district",
            place: ("Capitol Hill", "District"),
            language: None,
            name: "King",
        },
        NamingRow {
            case: "us-county-the-sub-region-itself",
            place: ("King County", "SubRegion"),
            language: None,
            name: "King",
        },
        NamingRow {
            case: "us-county-point-address",
            place: ("400 Broad Street", "PointAddress"),
            language: None,
            name: "King",
        },
        NamingRow {
            case: "us-county-named-like-its-locality",
            place: ("Empire State Building", "PointOfInterest"),
            language: None,
            name: "New York",
        },
        NamingRow {
            case: "us-county-named-unlike-its-locality",
            place: ("Lamar County", "SubRegion"),
            language: None,
            name: "Lamar",
        },
        NamingRow {
            case: "us-county-in-another-region",
            place: ("Golden Gate Bridge", "PointOfInterest"),
            language: None,
            name: "San Francisco",
        },
        NamingRow {
            // A federal district is its own county-equivalent under no division
            // word at all.
            case: "us-sub-region-with-no-division-word",
            place: ("White House", "PointOfInterest"),
            language: None,
            name: "District of Columbia",
        },
        NamingRow {
            // "Administrative currently applies only to addresses in the United
            // States".
            case: "non-us-address",
            place: ("Tour Eiffel", "PointOfInterest"),
            language: None,
            name: "Paris",
        },
        NamingRow {
            case: "non-us-address-in-another-script",
            place: ("Сімферополь", "Locality"),
            language: None,
            name: "Автономна Республіка Крим",
        },
        NamingRow {
            // The naming is chosen on top of the language rendering, not instead
            // of it: an address keeps the name the requested language gives it
            // under either naming.
            case: "non-us-address-rendered-in-another-language",
            place: ("Сімферополь", "Locality"),
            language: Some("en"),
            name: "Autonomous Republic of Crimea",
        },
    ]
}

/// The catalog record a row names.
fn seeded(emulator: &Emulator, (name, place_type): (&str, &str)) -> Place {
    emulator
        .catalog()
        .into_iter()
        .find(|place| place.name == name && place.place_type == place_type)
        .unwrap_or_else(|| panic!("case fixture: the catalog seeds {name:?} as a {place_type}"))
}

/// `Address.SubRegion.Name` of one result item or GetPlace body, or the empty
/// string where the place has no sub-region.
fn sub_region_name(item: &Value) -> String {
    address(item)
        .get("SubRegion")
        .map(|sub_region| text(sub_region, "Name"))
        .unwrap_or_default()
}

/// Every `Address.SubRegion.Name` an item carries, its own first and then those of
/// the places it reports beside it — its main address, the crossings near it.
fn nested_sub_region_names(value: &Value) -> Vec<String> {
    let mut names = Vec::new();
    collect_sub_region_names(value, &mut names);
    names
}

/// See [`nested_sub_region_names`].
fn collect_sub_region_names(value: &Value, names: &mut Vec<String>) {
    match value {
        Value::Object(members) => {
            if let Some(sub_region) = members
                .get("Address")
                .and_then(|address| address.get("SubRegion"))
            {
                if let Some(name) = sub_region.get("Name").and_then(Value::as_str) {
                    names.push(name.to_string());
                }
            }
            for nested in members.values() {
                collect_sub_region_names(nested, names);
            }
        }
        Value::Array(values) => {
            for nested in values {
                collect_sub_region_names(nested, names);
            }
        }
        _ => {}
    }
}

/// GetPlace reports the sub-region under the naming the request's
/// `AddressNamesMode` asks for — the name of the county or sub-region, which is
/// its official administrative name too — and changes NOTHING else in the
/// response, so a request that asks for `Administrative` is answered with the
/// same body one that asks for nothing is.
#[tokio::test]
async fn get_place_names_the_address_components_as_address_names_mode_asks() {
    let emulator = Emulator::new();
    for row in rows() {
        let place = seeded(&emulator, row.place);
        // `Language` rides the same query string as `AddressNamesMode`, so the two
        // calls differ in the naming alone.
        let language = row
            .language
            .map(|language| format!("language={language}"))
            .unwrap_or_default();
        let asked: Vec<&str> = ["address-names-mode=Administrative", &language]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect();
        let defaulted = emulator
            .get_ok(row.case, &format!("/v2/place/{}?{language}", place.place_id))
            .await;
        let administrative = emulator
            .get_ok(
                row.case,
                &format!("/v2/place/{}?{}", place.place_id, asked.join("&")),
            )
            .await;

        assert_eq!(
            sub_region_name(&defaulted),
            row.name,
            "case {}: with no AddressNamesMode the sub-region is the name of the county, got {:?}",
            row.case,
            sub_region_name(&defaulted)
        );
        assert_eq!(
            sub_region_name(&administrative),
            row.name,
            "case {}: under AddressNamesMode={ADMINISTRATIVE} the sub-region is that same \
             official administrative name, got {:?}",
            row.case,
            sub_region_name(&administrative)
        );
        assert_eq!(
            administrative, defaulted,
            "case {}: the naming leaves every component under the name the authority records, \
             got {administrative:?} against {defaulted:?}",
            row.case
        );
    }
}

/// WHERE the administrative division word belongs: not in the `SubRegion`
/// component of any address, under any naming, but in the display name of the
/// place that IS the sub-region — its `Title` and its `Address.Label`.
///
/// The rows are US county records of the catalog, in four regions: each is
/// displayed by its name and its division word and reports the name alone as the
/// component, whether or not `Administrative` was asked for.
#[tokio::test]
async fn the_division_word_names_the_sub_region_place_and_never_its_component() {
    let emulator = Emulator::new();
    // SOURCE: the catalog's seeded sub-regions (`county()` in `crate::state`'s
    // seed), as `(catalog name, component name)`.
    let rows = [
        ("King County", "King"),
        ("Pierce County", "Pierce"),
        ("Thurston County", "Thurston"),
        ("Spokane County", "Spokane"),
        ("Lamar County", "Lamar"),
    ];
    for (title, component) in rows {
        let place = seeded(&emulator, (title, "SubRegion"));
        for naming in [None, Some(ADMINISTRATIVE)] {
            let query = naming
                .map(|naming| format!("?address-names-mode={naming}"))
                .unwrap_or_default();
            let body = emulator
                .get_ok(title, &format!("/v2/place/{}{query}", place.place_id))
                .await;
            assert_eq!(
                sub_region_name(&body),
                component,
                "case {title} ({naming:?}): the component is the name alone, got {:?}",
                sub_region_name(&body)
            );
            assert!(
                text(&body, "Title").starts_with(title),
                "case {title} ({naming:?}): the place that IS the sub-region is displayed by \
                 its administrative name, got {:?}",
                text(&body, "Title")
            );
        }
    }
}

/// The same rule in the other two operations that model the member: a Geocode
/// query that names the place, and a ReverseGeocode of the place's own position,
/// each asked with and without `AddressNamesMode`.
///
/// Every row of [`rows`] is asked of both, over every result the request answers
/// with: the naming is a property of the ADDRESS, so it cannot depend on the
/// operation reporting it, nor on the place's rank in a page.
#[tokio::test]
async fn geocode_and_reverse_geocode_name_the_address_components_the_same_way() {
    let emulator = Emulator::new();
    let mut named_by_geocode = 0_usize;
    for row in rows() {
        let place = seeded(&emulator, row.place);
        for (operation, path, body) in [
            (
                "Geocode",
                "/v2/geocode",
                json!({"QueryText": place.title, "MaxResults": 10}),
            ),
            (
                "ReverseGeocode",
                "/v2/reverse-geocode",
                // Every place covering the position, so the row's own place is in
                // the page whatever finer places sit at that point.
                json!({"QueryPosition": [place.position[0], place.position[1]], "MaxResults": 100}),
            ),
        ] {
            let case = format!("{}-{operation}", row.case);
            let mut defaulted_body = body.clone();
            let mut administrative_body = body.clone();
            administrative_body["AddressNamesMode"] = json!(ADMINISTRATIVE);
            if let Some(language) = row.language {
                defaulted_body["Language"] = json!(language);
                administrative_body["Language"] = json!(language);
            }
            let defaulted = items(&emulator.post_ok(&case, path, &defaulted_body).await);
            let administrative =
                items(&emulator.post_ok(&case, path, &administrative_body).await);
            assert_eq!(
                defaulted.len(),
                administrative.len(),
                "case {case}: the naming does not change which places answer a query, got \
                 {} against {}",
                defaulted.len(),
                administrative.len()
            );
            assert!(
                !defaulted.is_empty(),
                "case {case}: this request must answer with the place, or the rule is never \
                 reached"
            );
            for (defaulted, administrative) in defaulted.iter().zip(administrative.iter()) {
                // Only an item of the row's own place carries the row's expected
                // name; every other item the query answered with must still be
                // named identically under both namings.
                if text(defaulted, "PlaceId") == place.place_id {
                    if operation == "Geocode" {
                        named_by_geocode += 1;
                    }
                    assert_eq!(
                        (sub_region_name(defaulted), sub_region_name(administrative)),
                        (row.name.to_string(), row.name.to_string()),
                        "case {case}: expected the sub-region named {:?} under both namings, \
                         got {defaulted:?} / {administrative:?}",
                        row.name
                    );
                }
                assert_eq!(
                    administrative, defaulted,
                    "case {case}: the naming leaves every component under the name the \
                     authority records, got {administrative:?} against {defaulted:?}"
                );
            }
        }
    }
    assert!(
        named_by_geocode > 0,
        "case fixture: no geocode query answered with the place it named, so the table never \
         tested the rule on Geocode"
    );
}

/// The sub-regions the catalog seeds in the United States, by the name
/// `Address.SubRegion.Name` reports: the component names the county, and names it
/// the same whether or not `Administrative` was asked for, so this is also the
/// name an administrative answer carries.
///
/// SOURCE: the seeded US areas in `crate::state` — `us_area` holds a sub-region
/// either as `county(name)` or as `bare_sub_region(name)`, and either way the
/// component reports `name`.
const US_SUB_REGION_NAMES: [&str; 8] = [
    "District of Columbia",
    "Denver",
    "King",
    "Lamar",
    "Los Angeles",
    "New York",
    "Pierce",
    "San Francisco",
];

/// `Address.SubRegion.Name` an item must report under `Administrative`: the name
/// the authority records for the area, which is the one it already reports.
fn expected_administrative(case: &str, item: &Value) -> String {
    let name = sub_region_name(item);
    let country_code2 = address(item)
        .get("Country")
        .map(|country| text(country, "Code2"))
        .unwrap_or_default();
    if name.is_empty() || country_code2 != "US" {
        return name;
    }
    assert!(
        US_SUB_REGION_NAMES.contains(&name.as_str()),
        "case {case}: the catalog seeds a US sub-region {name:?} this table does not name"
    );
    name
}

/// One ReverseGeocode request: the place whose position it queries, and the request
/// members it sends BESIDE `QueryPosition` and the naming.
struct ReverseRow {
    case: &'static str,
    /// The place whose own position the request resolves, by catalog name and
    /// `PlaceType`.
    place: (&'static str, &'static str),
    /// The other members of the request, as a JSON object.
    extra: Value,
}

/// The rows: each sends a different member beside the naming, over positions in
/// three countries and in every kind of US sub-region the catalog holds.
///
/// SOURCE of the member names and their accepted values: `ReverseGeocodeRequest`
/// (`AdditionalFeatures` of `ReverseGeocodeAdditionalFeatureList`, `Filter`'s
/// `IncludePlaceTypes` of `ReverseGeocodeFilterPlaceType`, `Heading`, `IntendedUse`,
/// `Language`, `MaxResults`, `PoliticalView`, `QueryRadius`).
fn reverse_rows() -> Vec<ReverseRow> {
    vec![
        ReverseRow {
            // No member beside the position at all: the default page of one.
            case: "default-page-size",
            place: ("Space Needle", "PointOfInterest"),
            extra: json!({}),
        },
        ReverseRow {
            case: "whole-covering-stack",
            place: ("Space Needle", "PointOfInterest"),
            extra: json!({"MaxResults": 100}),
        },
        ReverseRow {
            case: "within-a-radius",
            place: ("Space Needle", "PointOfInterest"),
            extra: json!({"QueryRadius": 5_000, "MaxResults": 100}),
        },
        ReverseRow {
            case: "place-type-filter",
            place: ("Space Needle", "PointOfInterest"),
            extra: json!({"Filter": {"IncludePlaceTypes": ["Locality"]}, "MaxResults": 100}),
        },
        ReverseRow {
            case: "additional-features",
            place: ("Space Needle", "PointOfInterest"),
            extra: json!({"AdditionalFeatures": ["TimeZone", "Access"], "MaxResults": 100}),
        },
        ReverseRow {
            case: "intended-use-storage",
            place: ("Empire State Building", "PointOfInterest"),
            extra: json!({"IntendedUse": "Storage", "MaxResults": 100}),
        },
        ReverseRow {
            case: "heading",
            place: ("Golden Gate Bridge", "PointOfInterest"),
            extra: json!({"Heading": 90, "MaxResults": 100}),
        },
        ReverseRow {
            case: "language",
            place: ("Lamar County", "SubRegion"),
            extra: json!({"Language": "en", "MaxResults": 100}),
        },
        ReverseRow {
            // A US sub-region that is its own county-equivalent: nothing to rename.
            case: "sub-region-with-no-division-word",
            place: ("White House", "PointOfInterest"),
            extra: json!({"MaxResults": 100}),
        },
        ReverseRow {
            case: "non-us-position",
            place: ("Tour Eiffel", "PointOfInterest"),
            extra: json!({"MaxResults": 100}),
        },
        ReverseRow {
            case: "non-us-position-under-a-political-view",
            place: ("Сімферополь", "Locality"),
            extra: json!({"PoliticalView": "RU", "MaxResults": 100}),
        },
        ReverseRow {
            case: "non-us-position-rendered-in-another-language",
            place: ("Сімферополь", "Locality"),
            extra: json!({"Language": "en", "MaxResults": 100}),
        },
    ]
}

/// ReverseGeocode reads `AddressNamesMode` beside every other member of the
/// request: whatever the page size, the radius, the place-type filter, the
/// additional features, the intended use, the heading, the political view or the
/// language asked with it, each item of the answer reports its sub-region under the
/// name the authority records for it — and the two answers differ in nothing,
/// because every component the catalog holds is already the official
/// administrative one.
#[tokio::test]
async fn reverse_geocode_names_the_components_beside_every_other_request_member() {
    let emulator = Emulator::new();
    let mut checked_items = 0_usize;
    for row in reverse_rows() {
        let place = seeded(&emulator, row.place);
        let mut defaulted_body = json!({"QueryPosition": [place.position[0], place.position[1]]});
        let members = row
            .extra
            .as_object()
            .unwrap_or_else(|| panic!("case fixture: {}'s extra members are an object", row.case));
        for (member, value) in members {
            defaulted_body[member] = value.clone();
        }
        let mut administrative_body = defaulted_body.clone();
        administrative_body["AddressNamesMode"] = json!(ADMINISTRATIVE);

        let defaulted = items(
            &emulator
                .post_ok(row.case, "/v2/reverse-geocode", &defaulted_body)
                .await,
        );
        let administrative = items(
            &emulator
                .post_ok(row.case, "/v2/reverse-geocode", &administrative_body)
                .await,
        );
        assert!(
            !defaulted.is_empty(),
            "case {}: this request must answer with at least one place, or the rule is never \
             reached",
            row.case
        );
        let handles = |page: &[Value]| -> Vec<String> {
            page.iter().map(|item| text(item, "PlaceId")).collect()
        };
        assert_eq!(
            handles(&defaulted),
            handles(&administrative),
            "case {}: the naming changes neither which places answer nor their order, got {:?} \
             against {:?}",
            row.case,
            handles(&administrative),
            handles(&defaulted)
        );

        for (defaulted_item, administrative_item) in defaulted.iter().zip(administrative.iter()) {
            let expected = expected_administrative(row.case, defaulted_item);
            assert_eq!(
                sub_region_name(administrative_item),
                expected,
                "case {}: under AddressNamesMode={ADMINISTRATIVE} expected the sub-region named \
                 {expected:?}, got {:?}",
                row.case,
                sub_region_name(administrative_item)
            );
            checked_items += 1;
            // The naming reaches every address the item carries, not its own
            // alone: a place it reports beside itself — its main address, the
            // crossings near it — is rendered under the same naming, and belongs
            // to the same sub-region, so one name answers for all of them.
            for names in [
                nested_sub_region_names(defaulted_item),
                nested_sub_region_names(administrative_item),
            ] {
                assert!(
                    names.iter().all(|name| *name == expected),
                    "case {}: expected every address of the item to name the sub-region \
                     {expected:?}, got {names:?}",
                    row.case
                );
            }
            assert_eq!(
                administrative_item, defaulted_item,
                "case {}: the naming leaves every component under the name the authority \
                 records, got {administrative_item:?} against {defaulted_item:?}",
                row.case
            );
        }
    }
    assert!(
        checked_items > 0,
        "case fixture: no item was read, so the table never reached the administrative naming"
    );
}

/// An operation that models no `AddressNamesMode` reports the same names as one
/// that does: SearchText, SearchNearby, Autocomplete and Suggest have no naming to
/// choose, and a US county comes back under its own name there as everywhere else.
#[tokio::test]
async fn an_operation_without_the_member_reports_the_normalized_names() {
    let emulator = Emulator::new();
    let place = seeded(&emulator, ("Space Needle", "PointOfInterest"));

    // A request that DOES ask for administrative names first: the naming is a
    // property of the response it was asked on, never of the catalog.
    let administrative = emulator
        .get_ok(
            "primed",
            &format!(
                "/v2/place/{}?address-names-mode={ADMINISTRATIVE}",
                place.place_id
            ),
        )
        .await;
    assert_eq!(
        sub_region_name(&administrative),
        "King",
        "case primed: expected the name the authority records, got {:?}",
        sub_region_name(&administrative)
    );

    for (case, path, body) in [
        (
            "search-text",
            "/v2/search-text",
            json!({"QueryText": "Space Needle", "MaxResults": 10}),
        ),
        (
            "search-nearby",
            "/v2/search-nearby",
            json!({"QueryPosition": [place.position[0], place.position[1]], "QueryRadius": 1_000}),
        ),
    ] {
        let returned = items(&emulator.post_ok(case, path, &body).await);
        let found = returned
            .iter()
            .find(|item| text(item, "PlaceId") == place.place_id)
            .unwrap_or_else(|| panic!("case {case}: this request must answer with the place"));
        assert_eq!(
            sub_region_name(found),
            "King",
            "case {case}: an operation with no AddressNamesMode reports the name of the \
             county, got {:?}",
            sub_region_name(found)
        );
    }
}
