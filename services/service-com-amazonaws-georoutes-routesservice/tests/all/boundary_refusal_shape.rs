// SPDX-License-Identifier: CC0-1.0

//! What a request refused on a MODELLED constraint carries on the wire.
//!
//! The model marks two of `ValidationException`'s three members `@required`
//! (`smithy_query(query="shape", shape="com.amazonaws.georoutes#ValidationException")` —
//! `Reason` and `FieldList` beside `Message`), so every refusal this service serves states
//! all three, whether the broken rule was found at the service boundary or inside a handler.
//! The invariant these tables assert is the shape of that body:
//!
//! * `reason` is the class of the refusal — the enum member for a value that broke a rule its
//!   member declares, or the one for a field the request left out;
//! * `fieldList` enumerates the violated RULES, one entry per rule in the order they were
//!   broken, each naming the request element at fault (dotted through nested structures,
//!   subscripted where the offender is an element of a list) and stating that one rule;
//! * `message` is the FIRST violated rule's sentence and nothing but it — never a digest of
//!   several rules, which would equal no rule's own text.
//!
//! The rows span what the rule generalises over: the rule class (`@range` from either bound,
//! `@length` from either bound, `@pattern`, `@uniqueItems`, `@required`), where the offending
//! member sits (top level, nested structure, element of a list), how many rules one value
//! breaks (one, or two at once), and which of the five operations was called.

use serde_json::{json, Value};

use service_com_amazonaws_georoutes_routesservice::ops::types::ROAD_SNAP_HAZARDOUS_CARGO_TYPE_VALUES;

use crate::routing::{post, routes_service, ISOLINES, MATRIX, OPTIMIZE, ROUTES, SNAP};

/// A position well inside the WGS 84 domain and on this service's network.
const GOOD: [f64; 2] = [-123.1, 49.28];

/// A second position, near the first, for the operations that need somewhere to go.
const ALSO_GOOD: [f64; 2] = [-123.12, 49.26];

/// `CountryCode`'s `@pattern`, verbatim from the model
/// (`smithy_query(query="shape", shape="com.amazonaws.georoutes#CountryCode")`): what a
/// refusal of a country code states the value had to match.
const COUNTRY_CODE_PATTERN: &str = "^([A-Z]{2}|[A-Z]{3})$";

/// `Reason` for a value that broke a rule its member declares.
const FIELD_VALIDATION_FAILED: &str = "FieldValidationFailed";

/// `Reason` for a `@required` member the request left out.
const MISSING: &str = "Missing";

/// One row: the case, the operation's path, the body to post, the reason the refusal must
/// state, and the rules its `fieldList` must enumerate — `(name, message)` per rule, in the
/// order the request broke them.
type Row = (
    &'static str,
    &'static str,
    Value,
    &'static str,
    Vec<(String, String)>,
);

/// One violated rule, as a `fieldList` entry reads: the element at fault and the sentence for
/// the rule it broke.
fn rule(name: &str, sentence: &str) -> (String, String) {
    (name.to_string(), sentence.to_string())
}

/// The `(name, message)` pairs a response's `fieldList` carries, in order.
fn field_list(case: &str, answer: &Value) -> Vec<(String, String)> {
    let fields = answer["fieldList"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: fieldList is @required, got {answer:?}"));
    fields
        .iter()
        .map(|field| {
            let read = |member: &str| -> String {
                field[member]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: fieldList entry {member} is @required, got {field:?}")
                    })
                    .to_string()
            };
            (read("name"), read("message"))
        })
        .collect()
}

/// A request that breaks a rule its model declares is refused with the whole modelled
/// `ValidationException`: the reason for the class of refusal, one `fieldList` entry per
/// violated rule naming the element at fault, and the first rule's sentence as the message.
#[tokio::test]
async fn a_modelled_refusal_states_the_reason_the_field_list_and_the_first_rule() {
    let router = routes_service();
    let isoline = |options: Value| -> Value {
        json!({ "Origin": GOOD, "Thresholds": { "Time": [60] }, "TravelModeOptions": options })
    };
    let matrix = |extra: Value| -> Value {
        let mut body = json!({
            "Origins": [{ "Position": GOOD }],
            "Destinations": [{ "Position": ALSO_GOOD }],
            "RoutingBoundary": { "Unbounded": true },
        });
        for (member, value) in extra.as_object().expect("an object of members") {
            body[member] = value.clone();
        }
        body
    };
    let route = |extra: Value| -> Value {
        let mut body = json!({ "Origin": GOOD, "Destination": ALSO_GOOD });
        for (member, value) in extra.as_object().expect("an object of members") {
            body[member] = value.clone();
        }
        body
    };
    // Twelve entries drawn from the eleven the model's enum declares, so the list breaks its
    // `@length max 11` and necessarily repeats a value: one of them has to.
    let over_long_cargos: Vec<&str> = ROAD_SNAP_HAZARDOUS_CARGO_TYPE_VALUES
        .iter()
        .copied()
        .chain(std::iter::once(ROAD_SNAP_HAZARDOUS_CARGO_TYPE_VALUES[0]))
        .collect();
    // As many entries as the member allows, one of them repeated: inside the size bound, so
    // what the collection contains is examined.
    let repeating_cargos: Vec<&str> = ROAD_SNAP_HAZARDOUS_CARGO_TYPE_VALUES
        .iter()
        .copied()
        .take(ROAD_SNAP_HAZARDOUS_CARGO_TYPE_VALUES.len() - 1)
        .chain(std::iter::once(ROAD_SNAP_HAZARDOUS_CARGO_TYPE_VALUES[0]))
        .collect();
    let cases: Vec<Row> = vec![
        // `@range` with a minimum only, on a member of a nested per-mode options structure.
        (
            "an isoline car occupancy below the minimum",
            ISOLINES,
            isoline(json!({ "Car": { "Occupancy": 0 } })),
            FIELD_VALIDATION_FAILED,
            vec![rule(
                "TravelModeOptions.Car.Occupancy",
                "'TravelModeOptions.Car.Occupancy' must not be less than 1",
            )],
        ),
        // `@range 0..200000`, broken from below, two structures deep.
        (
            "a matrix auto-circle margin below the minimum",
            MATRIX,
            matrix(json!({
                "RoutingBoundary": { "Geometry": { "AutoCircle": { "Margin": -1 } } }
            })),
            FIELD_VALIDATION_FAILED,
            vec![rule(
                "RoutingBoundary.Geometry.AutoCircle.Margin",
                "'RoutingBoundary.Geometry.AutoCircle.Margin' must not be less than 0",
            )],
        ),
        // The same range broken from ABOVE. Each member declares `@range 0..200000` itself,
        // narrower than the range of the shape it targets, so this bound is stated by the
        // handler rather than by the boundary walk — the sentence names the member either
        // way, and so does the entry.
        (
            "a matrix auto-circle margin past the maximum",
            MATRIX,
            matrix(json!({
                "RoutingBoundary": { "Geometry": { "AutoCircle": { "Margin": 200001 } } }
            })),
            FIELD_VALIDATION_FAILED,
            vec![rule(
                "RoutingBoundary.Geometry.AutoCircle.Margin",
                "'RoutingBoundary.Geometry.AutoCircle.Margin' must not be greater than 200000",
            )],
        ),
        (
            "a matrix auto-circle maximum radius past the maximum",
            MATRIX,
            matrix(json!({
                "RoutingBoundary": { "Geometry": { "AutoCircle": { "MaxRadius": 200001 } } }
            })),
            FIELD_VALIDATION_FAILED,
            vec![rule(
                "RoutingBoundary.Geometry.AutoCircle.MaxRadius",
                "'RoutingBoundary.Geometry.AutoCircle.MaxRadius' must not be greater than 200000",
            )],
        ),
        // ONE value breaking TWO rules of its element shape: a one-character country code is
        // both shorter than `@length min 2` and unlike the `@pattern`. Both rules are
        // enumerated, in the order broken, and the message states the first alone.
        (
            "a matrix excluded country code of one character",
            MATRIX,
            matrix(json!({ "Exclude": { "Countries": ["U"] } })),
            FIELD_VALIDATION_FAILED,
            vec![
                rule(
                    "Exclude.Countries[0]",
                    "'Exclude.Countries[0]' must have length at least 2",
                ),
                rule(
                    "Exclude.Countries[0]",
                    &format!("'Exclude.Countries[0]' must match regex {COUNTRY_CODE_PATTERN}"),
                ),
            ],
        ),
        // The same rule pair one position further into the list, so the subscript is the
        // element's own.
        (
            "a matrix excluded country code of one character in second place",
            MATRIX,
            matrix(json!({ "Exclude": { "Countries": ["USA", "u"] } })),
            FIELD_VALIDATION_FAILED,
            vec![
                rule(
                    "Exclude.Countries[1]",
                    "'Exclude.Countries[1]' must have length at least 2",
                ),
                rule(
                    "Exclude.Countries[1]",
                    &format!("'Exclude.Countries[1]' must match regex {COUNTRY_CODE_PATTERN}"),
                ),
            ],
        ),
        // `@length max 1` on a string three structures deep.
        (
            "a truck license plate last character of two characters",
            ROUTES,
            route(json!({
                "TravelMode": "Truck",
                "TravelModeOptions": { "Truck": { "LicensePlate": { "LastCharacter": "AB" } } }
            })),
            FIELD_VALIDATION_FAILED,
            vec![rule(
                "TravelModeOptions.Truck.LicensePlate.LastCharacter",
                "'TravelModeOptions.Truck.LicensePlate.LastCharacter' must have length at most 1",
            )],
        ),
        // `@range 0..4294967295` on a duration, broken from above: the maximum is the model's
        // own, so the sentence states a number no request chose.
        (
            "a destination service duration past the modelled maximum",
            OPTIMIZE,
            json!({
                "Origin": GOOD,
                "Destination": ALSO_GOOD,
                "DestinationOptions": { "ServiceDuration": 4294967296_i64 },
            }),
            FIELD_VALIDATION_FAILED,
            vec![rule(
                "DestinationOptions.ServiceDuration",
                "'DestinationOptions.ServiceDuration' must not be greater than 4294967295",
            )],
        ),
        // `@length 2..2` on a position carried by an element of a list of structures: the
        // entry names the element's position and the member within it.
        (
            "a trace point position of three coordinates",
            SNAP,
            json!({
                "TracePoints": [
                    { "Position": [-123.1, 49.28, 70.0] },
                    { "Position": ALSO_GOOD }
                ]
            }),
            FIELD_VALIDATION_FAILED,
            vec![rule(
                "TracePoints[0].Position",
                "'TracePoints[0].Position' must have length at most 2",
            )],
        ),
        // A LIST whose own SIZE rule is broken while its elements also repeat: the size rule is
        // all the refusal states, because uniqueness is a fact about what the collection
        // CONTAINS and a collection whose size is already wrong is not examined for it.
        (
            "more hazardous cargos than the member allows, with a repeat",
            SNAP,
            json!({
                "TracePoints": [{ "Position": GOOD }, { "Position": ALSO_GOOD }],
                "TravelMode": "Truck",
                "TravelModeOptions": { "Truck": { "HazardousCargos": over_long_cargos } },
            }),
            FIELD_VALIDATION_FAILED,
            vec![rule(
                "TravelModeOptions.Truck.HazardousCargos",
                "'TravelModeOptions.Truck.HazardousCargos' must have length at most 11",
            )],
        ),
        // The other half of that rule: a list whose size is WITHIN its bound is examined for
        // what it contains, so the repeat is the rule it breaks.
        (
            "as many hazardous cargos as the member allows, with a repeat",
            SNAP,
            json!({
                "TracePoints": [{ "Position": GOOD }, { "Position": ALSO_GOOD }],
                "TravelMode": "Truck",
                "TravelModeOptions": { "Truck": { "HazardousCargos": repeating_cargos } },
            }),
            FIELD_VALIDATION_FAILED,
            vec![rule(
                "TravelModeOptions.Truck.HazardousCargos",
                "'TravelModeOptions.Truck.HazardousCargos' must not contain duplicate values",
            )],
        ),
        // The same rule over the ELEMENTS of an over-long list: `Languages` is `@length max 10`
        // and a `LanguageTag` element is `@length 2..35`, so a request that breaks both is
        // stated by the size rule alone.
        (
            "more languages than the member allows, one of them too short",
            ROUTES,
            route(json!({ "Languages": ["en", "fr", "de", "es", "it", "pt", "nl", "sv", "da", "no", "x"] })),
            FIELD_VALIDATION_FAILED,
            vec![rule(
                "Languages",
                "'Languages' must have length at most 10",
            )],
        ),
        // A `@required` member the request left out is the other refusal class, and states the
        // other reason.
        (
            "a route with no destination at all",
            ROUTES,
            json!({ "Origin": GOOD }),
            MISSING,
            vec![rule("Destination", "'Destination' must not be null.")],
        ),
        (
            "a snap with no trace points at all",
            SNAP,
            json!({ "TravelMode": "Car" }),
            MISSING,
            vec![rule("TracePoints", "'TracePoints' must not be null.")],
        ),
    ];

    for (case, path, body, reason, rules) in cases {
        let (status, answer, _) = post(&router, path, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a 400 refusal, got {status} with {answer:?}"
        );
        assert_eq!(
            answer["__type"].as_str(),
            Some("ValidationException"),
            "case {case:?}: a refused request is the modelled ValidationException, got {answer:?}"
        );
        assert_eq!(
            answer["reason"].as_str(),
            Some(reason),
            "case {case:?}: expected reason {reason:?}, got {answer:?}"
        );
        let fields = field_list(case, &answer);
        assert_eq!(
            fields, rules,
            "case {case:?}: expected the fieldList {rules:?}, got {fields:?}"
        );
        let first = rules
            .first()
            .expect("every row states at least one violated rule");
        assert_eq!(
            answer["message"].as_str(),
            Some(first.1.as_str()),
            "case {case:?}: the message is the first violated rule's sentence alone, expected {:?}, got {answer:?}",
            first.1
        );
    }
}
