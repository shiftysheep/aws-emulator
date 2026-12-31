// SPDX-License-Identifier: CC0-1.0

//! The bounds a request member carries for ITSELF, where the shape it targets carries a
//! wider one.
//!
//! A numeric member of this API is bounded twice: by the shape it targets — the vehicle
//! dimensions, distances and durations of this service all target shapes whose range is the
//! whole unsigned 32-bit span — and by the member itself, which narrows that to what the API
//! accepts there. The service boundary validates a value against the constraints of the
//! SHAPE, so the narrower bound is the one no boundary check applies, and the rule under
//! test is that an operation applies it before it computes anything: a value outside a
//! member's own bound is refused with the modelled `ValidationException`, naming that
//! member's full request path and the bound it broke, whether or not the computation would
//! have read the member at all.
//!
//! The table spans what the rule generalises over rather than one recorded request: the
//! operation called (all five), the member (every vehicle dimension, both auto-circle
//! distances, a stop's service time, each phase of both driver rest cycles), the nesting
//! (a member of a nested structure, an element of a list, a structure two levels down), the
//! source of the bound (one the model declares on the member, one the service documents for
//! a member the model leaves wide), and the value's place relative to it (inside, ON the
//! bound, one past it).

use serde_json::{json, Value};

use crate::routing::{post, routes_service, ISOLINES, MATRIX, OPTIMIZE, ROUTES, SNAP};

/// Two positions on this service's network, near enough one another to be routed.
const FROM: [f64; 2] = [-123.1, 49.28];
const TO: [f64; 2] = [-123.12, 49.26];

/// The maxima the MODEL declares on the members themselves, against the `0..4294967295` of
/// the `DimensionCentimeters` they target
/// (`smithy_query(query="shape", shape="RoadSnapTruckOptions,RouteTruckOptions,
/// IsolineTruckOptions,RouteMatrixTruckOptions,WaypointOptimizationTruckOptions")`).
const MAX_HEIGHT_CM: i64 = 5_000;
const MAX_WIDTH_CM: i64 = 5_000;
const MAX_LENGTH_CM: i64 = 30_000;

/// The maximum the model declares on `RouteMatrixAutoCircle`'s own `Margin` and `MaxRadius`
/// members, against the range of the `DistanceMeters` they target
/// (`smithy_query(query="shape", shape="RouteMatrixAutoCircle")`).
const MAX_AUTO_CIRCLE_M: i64 = 200_000;

/// The maximum this service documents for a duration a waypoint optimization states — a
/// stop's service time or a phase of the driver's rest cycle — which the range the model
/// declares on `DurationSeconds` does not carry.
const MAX_STATED_DURATION_S: i64 = 604_800;

/// One row: the operation's path, the body to post, and the refusal it must answer with as
/// the `fieldList` name and the sentence, or `None` for a request that must be served.
type Row = (&'static str, &'static str, Value, Option<(String, String)>);

/// `'<member>' must not be greater than <maximum>` — how this service states a maximum the
/// MODEL declares on a member.
fn past_modelled_maximum(member: &str, maximum: i64) -> Option<(String, String)> {
    Some((
        member.to_string(),
        format!("'{member}' must not be greater than {maximum}"),
    ))
}

/// `'<member>' must be less than or equal to <maximum>.` — how it states a maximum it
/// DOCUMENTS for a member whose modelled range is wider.
fn past_documented_maximum(member: &str, maximum: i64) -> Option<(String, String)> {
    Some((
        member.to_string(),
        format!("'{member}' must be less than or equal to {maximum}."),
    ))
}

/// A snap of two trace points for a truck carrying `truck` as its options.
fn snap_truck(truck: Value) -> Value {
    json!({
        "TracePoints": [{ "Position": FROM }, { "Position": TO }],
        "TravelMode": "Truck",
        "TravelModeOptions": { "Truck": truck },
    })
}

/// A route for a truck carrying `truck` as its options.
fn route_truck(truck: Value) -> Value {
    json!({
        "Origin": FROM,
        "Destination": TO,
        "TravelMode": "Truck",
        "TravelModeOptions": { "Truck": truck },
    })
}

/// A reachable area for a truck carrying `truck` as its options.
fn isoline_truck(truck: Value) -> Value {
    json!({
        "Origin": FROM,
        "Thresholds": { "Time": [600] },
        "TravelMode": "Truck",
        "TravelModeOptions": { "Truck": truck },
    })
}

/// A 1x1 matrix for a truck carrying `truck` as its options.
fn matrix_truck(truck: Value) -> Value {
    json!({
        "Origins": [{ "Position": FROM }],
        "Destinations": [{ "Position": TO }],
        "TravelMode": "Truck",
        "TravelModeOptions": { "Truck": truck },
    })
}

/// An optimization over two waypoints for a truck carrying `truck` as its options.
fn optimize_truck(truck: Value) -> Value {
    json!({
        "Origin": FROM,
        "Destination": TO,
        "TravelMode": "Truck",
        "TravelModeOptions": { "Truck": truck },
    })
}

/// A 1x1 matrix bounded by an auto-circle with the stated settings.
fn matrix_auto_circle(settings: Value) -> Value {
    json!({
        "Origins": [{ "Position": FROM }],
        "Destinations": [{ "Position": TO }],
        "RoutingBoundary": { "Geometry": { "AutoCircle": settings } },
    })
}

/// An optimization whose request body carries `extra` beside its two stops.
fn optimize_with(extra: Value) -> Value {
    let mut body = json!({ "Origin": FROM, "Destination": TO });
    for (member, value) in extra.as_object().expect("an object of members") {
        body[member] = value.clone();
    }
    body
}

/// A driver whose long and short cycles state the given durations, in the order
/// `WaypointOptimizationRestCycleDurations` declares them.
fn rest_cycles(long: (i64, i64), short: (i64, i64)) -> Value {
    json!({
        "Driver": {
            "RestCycles": {
                "LongCycle": { "RestDuration": long.0, "WorkDuration": long.1 },
                "ShortCycle": { "RestDuration": short.0, "WorkDuration": short.1 },
            }
        }
    })
}

/// A value outside the bound its own member carries is refused by that member and that
/// bound; a value ON the bound is inside it and is served.
#[tokio::test]
async fn a_member_bound_the_service_boundary_does_not_apply_is_applied_by_the_operation() {
    let router = routes_service();
    let cases: Vec<Row> = vec![
        // The vehicle dimensions, across every operation that declares a truck block, and
        // across the three maxima the members declare.
        (
            "a snapped truck taller than its member allows",
            SNAP,
            snap_truck(json!({ "Height": MAX_HEIGHT_CM + 1 })),
            past_modelled_maximum("TravelModeOptions.Truck.Height", MAX_HEIGHT_CM),
        ),
        (
            "a snapped truck on the height its member allows",
            SNAP,
            snap_truck(json!({ "Height": MAX_HEIGHT_CM })),
            None,
        ),
        (
            "a snapped truck wider than its member allows",
            SNAP,
            snap_truck(json!({ "Width": MAX_WIDTH_CM + 1 })),
            past_modelled_maximum("TravelModeOptions.Truck.Width", MAX_WIDTH_CM),
        ),
        (
            "a snapped truck longer than its member allows",
            SNAP,
            snap_truck(json!({ "Length": MAX_LENGTH_CM + 1 })),
            past_modelled_maximum("TravelModeOptions.Truck.Length", MAX_LENGTH_CM),
        ),
        (
            "a snapped truck on the length its member allows",
            SNAP,
            snap_truck(json!({ "Length": MAX_LENGTH_CM })),
            None,
        ),
        (
            "a routed truck taller above its first axle than that member allows",
            ROUTES,
            route_truck(json!({ "HeightAboveFirstAxle": MAX_HEIGHT_CM + 1 })),
            past_modelled_maximum("TravelModeOptions.Truck.HeightAboveFirstAxle", MAX_HEIGHT_CM),
        ),
        (
            "a routed truck on the height above its first axle that member allows",
            ROUTES,
            route_truck(json!({ "HeightAboveFirstAxle": MAX_HEIGHT_CM })),
            None,
        ),
        (
            "a routed truck longer than its member allows",
            ROUTES,
            route_truck(json!({ "Length": MAX_LENGTH_CM + 1 })),
            past_modelled_maximum("TravelModeOptions.Truck.Length", MAX_LENGTH_CM),
        ),
        (
            "an isoline for a truck wider than its member allows",
            ISOLINES,
            isoline_truck(json!({ "Width": MAX_WIDTH_CM + 1 })),
            past_modelled_maximum("TravelModeOptions.Truck.Width", MAX_WIDTH_CM),
        ),
        (
            "an isoline for a truck inside every dimension its members allow",
            ISOLINES,
            isoline_truck(json!({ "Height": 400, "Width": 250, "Length": 1_200 })),
            None,
        ),
        (
            "a matrix for a truck taller than its member allows",
            MATRIX,
            matrix_truck(json!({ "Height": MAX_HEIGHT_CM + 1 })),
            past_modelled_maximum("TravelModeOptions.Truck.Height", MAX_HEIGHT_CM),
        ),
        (
            "an optimization for a truck longer than its member allows",
            OPTIMIZE,
            optimize_truck(json!({ "Length": MAX_LENGTH_CM + 1 })),
            past_modelled_maximum("TravelModeOptions.Truck.Length", MAX_LENGTH_CM),
        ),
        (
            "an optimization for a truck on the length its member allows",
            OPTIMIZE,
            optimize_truck(json!({ "Length": MAX_LENGTH_CM })),
            None,
        ),
        // Both distances of the auto-circle carry the same maximum, and each is reported
        // under its own path — the joint rule on the pair is a different rule, reached only
        // once both members are in range.
        (
            "an auto-circle margin past the maximum its member allows",
            MATRIX,
            matrix_auto_circle(json!({ "Margin": MAX_AUTO_CIRCLE_M + 1 })),
            past_modelled_maximum("RoutingBoundary.Geometry.AutoCircle.Margin", MAX_AUTO_CIRCLE_M),
        ),
        (
            "an auto-circle maximum radius past the maximum its member allows",
            MATRIX,
            matrix_auto_circle(json!({ "MaxRadius": MAX_AUTO_CIRCLE_M + 1 })),
            past_modelled_maximum(
                "RoutingBoundary.Geometry.AutoCircle.MaxRadius",
                MAX_AUTO_CIRCLE_M,
            ),
        ),
        (
            "an auto-circle margin on the maximum its member allows",
            MATRIX,
            matrix_auto_circle(json!({ "Margin": MAX_AUTO_CIRCLE_M })),
            None,
        ),
        (
            "an auto-circle whose members are in range but whose total is not",
            MATRIX,
            matrix_auto_circle(json!({ "Margin": 100_000, "MaxRadius": 150_000 })),
            Some((
                "RoutingBoundary.Geometry.AutoCircle".to_string(),
                "The total of MaxRadius and Margin must be less than or equal to 200000 meters."
                    .to_string(),
            )),
        ),
        // The durations a waypoint optimization states, under the maximum the service
        // documents for them: the destination's, a waypoint's (named by its position in the
        // submitted list), and each phase of both rest cycles.
        (
            "a destination service time past the documented maximum",
            OPTIMIZE,
            optimize_with(json!({
                "DestinationOptions": { "ServiceDuration": MAX_STATED_DURATION_S + 1 }
            })),
            past_documented_maximum("DestinationOptions.ServiceDuration", MAX_STATED_DURATION_S),
        ),
        (
            "a destination service time on the documented maximum",
            OPTIMIZE,
            optimize_with(json!({
                "DestinationOptions": { "ServiceDuration": MAX_STATED_DURATION_S }
            })),
            None,
        ),
        (
            "the second waypoint's service time past the documented maximum",
            OPTIMIZE,
            optimize_with(json!({
                "Waypoints": [
                    { "Position": TO, "ServiceDuration": 60 },
                    { "Position": FROM, "ServiceDuration": MAX_STATED_DURATION_S + 1 },
                ]
            })),
            past_documented_maximum("Waypoints[1].ServiceDuration", MAX_STATED_DURATION_S),
        ),
        (
            "a long-cycle rest past the documented maximum",
            OPTIMIZE,
            optimize_with(rest_cycles((MAX_STATED_DURATION_S + 1, 3_600), (900, 1_800))),
            past_documented_maximum(
                "Driver.RestCycles.LongCycle.RestDuration",
                MAX_STATED_DURATION_S,
            ),
        ),
        (
            "a long-cycle work phase past the documented maximum",
            OPTIMIZE,
            optimize_with(rest_cycles((3_600, MAX_STATED_DURATION_S + 1), (900, 1_800))),
            past_documented_maximum(
                "Driver.RestCycles.LongCycle.WorkDuration",
                MAX_STATED_DURATION_S,
            ),
        ),
        (
            "a short-cycle rest past the documented maximum",
            OPTIMIZE,
            optimize_with(rest_cycles((3_600, 36_000), (MAX_STATED_DURATION_S + 1, 1_800))),
            past_documented_maximum(
                "Driver.RestCycles.ShortCycle.RestDuration",
                MAX_STATED_DURATION_S,
            ),
        ),
        (
            "a short-cycle work phase past the documented maximum",
            OPTIMIZE,
            optimize_with(rest_cycles((3_600, 36_000), (900, MAX_STATED_DURATION_S + 1))),
            past_documented_maximum(
                "Driver.RestCycles.ShortCycle.WorkDuration",
                MAX_STATED_DURATION_S,
            ),
        ),
        (
            "rest cycles on the documented maximum",
            OPTIMIZE,
            optimize_with(rest_cycles(
                (MAX_STATED_DURATION_S, MAX_STATED_DURATION_S),
                (MAX_STATED_DURATION_S, MAX_STATED_DURATION_S),
            )),
            None,
        ),
    ];

    for (case, path, body, refused) in cases {
        let (status, answer, _) = post(&router, path, &body).await;
        let Some((member, sentence)) = refused else {
            assert_eq!(
                status, 200,
                "case {case:?}: a value inside every bound its members carry must be served, \
                 got {status} with {answer:?}"
            );
            continue;
        };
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
            answer["message"].as_str(),
            Some(sentence.as_str()),
            "case {case:?}: expected the message {sentence:?}, got {:?}",
            answer["message"]
        );
        assert_eq!(
            answer["reason"].as_str(),
            Some("FieldValidationFailed"),
            "case {case:?}: a broken field rule is reported as FieldValidationFailed, got {answer:?}"
        );
        let fields = answer["fieldList"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: fieldList is required, got {answer:?}"));
        assert_eq!(
            fields.len(),
            1,
            "case {case:?}: one broken rule is one fieldList entry, got {fields:?}"
        );
        assert_eq!(
            fields[0]["name"].as_str(),
            Some(member.as_str()),
            "case {case:?}: expected the offending member {member:?} named, got {fields:?}"
        );
        assert_eq!(
            fields[0]["message"].as_str(),
            Some(sentence.as_str()),
            "case {case:?}: the fieldList entry restates the message, got {fields:?}"
        );
    }
}

/// A request that breaks ONE member's bound on several members at once is refused for all of
/// them: the `fieldList` carries an entry per violated rule, in the order the members are
/// read, and the refusal's own `message` is the first of those sentences.
#[tokio::test]
async fn several_members_past_their_bound_are_all_named() {
    let router = routes_service();
    let over = MAX_STATED_DURATION_S + 1;
    let cases: [(&str, Value, Vec<String>); 3] = [
        (
            "both stops and both cycles past the documented maximum",
            optimize_with(json!({
                "Waypoints": [{ "Position": TO, "ServiceDuration": over }],
                "DestinationOptions": { "ServiceDuration": over },
                "Driver": {
                    "RestCycles": {
                        "LongCycle": { "RestDuration": over, "WorkDuration": 3_600 },
                        "ShortCycle": { "RestDuration": 900, "WorkDuration": over },
                    }
                },
            })),
            vec![
                "Waypoints[0].ServiceDuration".to_string(),
                "DestinationOptions.ServiceDuration".to_string(),
                "Driver.RestCycles.LongCycle.RestDuration".to_string(),
                "Driver.RestCycles.ShortCycle.WorkDuration".to_string(),
            ],
        ),
        (
            "two waypoints past the documented maximum",
            optimize_with(json!({
                "Waypoints": [
                    { "Position": TO, "ServiceDuration": over },
                    { "Position": FROM, "ServiceDuration": over },
                ]
            })),
            vec![
                "Waypoints[0].ServiceDuration".to_string(),
                "Waypoints[1].ServiceDuration".to_string(),
            ],
        ),
        (
            "one cycle phase past the documented maximum",
            optimize_with(rest_cycles((over, 3_600), (900, 1_800))),
            vec!["Driver.RestCycles.LongCycle.RestDuration".to_string()],
        ),
    ];

    for (case, body, offending) in cases {
        let (status, answer, _) = post(&router, OPTIMIZE, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a 400 refusal, got {status} with {answer:?}"
        );
        let fields = answer["fieldList"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: fieldList is required, got {answer:?}"));
        let named: Vec<String> = fields
            .iter()
            .map(|field| field["name"].as_str().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            named, offending,
            "case {case:?}: expected one entry per violated rule, got {fields:?}"
        );
        let first = past_documented_maximum(&offending[0], MAX_STATED_DURATION_S)
            .expect("the sentence of the first violated rule");
        assert_eq!(
            answer["message"].as_str(),
            Some(first.1.as_str()),
            "case {case:?}: the message is the first violated rule's sentence alone, got {:?}",
            answer["message"]
        );
    }
}
