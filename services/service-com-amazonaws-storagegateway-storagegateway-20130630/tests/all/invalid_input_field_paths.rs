// SPDX-License-Identifier: CC0-1.0

//! WHICH field a refusal for an invalid input names, end to end over HTTP.
//!
//! The rule belongs to the whole service rather than to one operation: the sentence this
//! service refuses an invalid input with names each offending field by the WHOLE traversal
//! from the operation's input to the member that broke a rule the model declares — one
//! segment per structure member it passed through and a `<1-based position>.member` step
//! for each list element — so a member inside a list element or inside a nested structure is
//! named where it actually is, not by the top-level member it was reached through. That
//! sentence is the only statement of which field was rejected (the refusal carries no
//! per-field structure), so a caller holding a twenty-element schedule has to be able to
//! find the one element and the one member it is about.
//!
//! Every member, bound and value set cited is this service's Smithy model's
//! (`smithy_query(query="operation", operation="<Operation>")` and
//! `smithy_query(query="shape", shape="<Shape>")`). A boundary refusal is weighed before any
//! handler runs, so none of these rows needs a stored gateway.
//!
//! The request harness (`emulator`, `call`, `Answer`) is the lifecycle suite's — see
//! `gateway_nfs_share_lifecycle`.

use serde_json::{json, Value};

use crate::gateway_nfs_share_lifecycle::{call, emulator, ACCOUNT_ID, REGION};

/// The fixed half of the sentence. Spelled out here rather than imported, so a change to
/// the wording fails this test.
const INVALID_INPUT_PREFIX: &str = "The following request fields contain invalid input: ";

/// The wire error code a refusal taken BEFORE any handler runs carries.
const BOUNDARY_REFUSAL: &str = "ValidationException";

/// A `GatewayARN` inside `GatewayARN`'s 50..500, so a row that carries it is refused for
/// its OTHER member alone. No gateway of this ARN is ever activated: the refusal under test
/// is taken before the handler that would look one up.
fn well_formed_gateway_arn() -> String {
    format!("arn:aws:storagegateway:{REGION}:{ACCOUNT_ID}:gateway/sgw-00001111")
}

/// A `ResourceARN` inside `ResourceARN`'s 50..500.
fn well_formed_resource_arn() -> String {
    format!("arn:aws:storagegateway:{REGION}:{ACCOUNT_ID}:tape/TAPE00001111")
}

/// One `BandwidthRateLimitInterval` whose five required members all satisfy their bounds
/// (`StartHourOfDay`/`EndHourOfDay` 0..23, `StartMinuteOfHour`/`EndMinuteOfHour` 0..59,
/// `DaysOfWeek` a list of 1..7 days each 0..6), so an element built from it is never what a
/// row is refused for.
fn well_formed_interval() -> Value {
    json!({
        "StartHourOfDay": 1,
        "StartMinuteOfHour": 0,
        "EndHourOfDay": 2,
        "EndMinuteOfHour": 30,
        "DaysOfWeek": [1, 2],
    })
}

/// [`well_formed_interval`] with one member replaced by `value`, which is how a row puts
/// exactly one break at a position it chooses.
fn interval_with(member: &str, value: Value) -> Value {
    let mut interval = well_formed_interval();
    interval[member] = value;
    interval
}

/// One malformed request and the field paths its refusal must name.
struct FieldPathCase {
    name: &'static str,
    operation: &'static str,
    request: Value,
    /// In the order the sentence states them, which is name order.
    paths: Vec<&'static str>,
}

/// The rows differ along everything the rule generalises over: the KIND of traversal (a
/// member of a list element, a member of a nested structure, a scalar element of a list
/// nested in a list element, a flat top-level member), the POSITION of the offending element
/// in its list (first, third, two at once), the constraint class broken (`@range` above and
/// below, `@length`, a value no enum admits), the member named, and the operation.
fn field_path_cases() -> Vec<FieldPathCase> {
    vec![
        FieldPathCase {
            name: "the first interval's StartHourOfDay, one past its maximum of 23",
            operation: "UpdateBandwidthRateLimitSchedule",
            request: json!({
                "GatewayARN": well_formed_gateway_arn(),
                "BandwidthRateLimitIntervals": [interval_with("StartHourOfDay", json!(24))],
            }),
            paths: vec!["bandwidthRateLimitIntervals.1.member.startHourOfDay"],
        },
        FieldPathCase {
            name: "the third interval's EndMinuteOfHour, one past its maximum of 59",
            operation: "UpdateBandwidthRateLimitSchedule",
            request: json!({
                "GatewayARN": well_formed_gateway_arn(),
                "BandwidthRateLimitIntervals": [
                    well_formed_interval(),
                    well_formed_interval(),
                    interval_with("EndMinuteOfHour", json!(60)),
                ],
            }),
            paths: vec!["bandwidthRateLimitIntervals.3.member.endMinuteOfHour"],
        },
        FieldPathCase {
            name: "a different member wrong in each of two intervals",
            operation: "UpdateBandwidthRateLimitSchedule",
            request: json!({
                "GatewayARN": well_formed_gateway_arn(),
                "BandwidthRateLimitIntervals": [
                    interval_with("StartMinuteOfHour", json!(-1)),
                    interval_with("EndHourOfDay", json!(24)),
                ],
            }),
            paths: vec![
                "bandwidthRateLimitIntervals.1.member.startMinuteOfHour",
                "bandwidthRateLimitIntervals.2.member.endHourOfDay",
            ],
        },
        FieldPathCase {
            name: "the second interval's second day of week, one past its maximum of 6",
            operation: "UpdateBandwidthRateLimitSchedule",
            request: json!({
                "GatewayARN": well_formed_gateway_arn(),
                "BandwidthRateLimitIntervals": [
                    well_formed_interval(),
                    interval_with("DaysOfWeek", json!([0, 7])),
                ],
            }),
            paths: vec!["bandwidthRateLimitIntervals.2.member.daysOfWeek.2.member"],
        },
        FieldPathCase {
            name: "a nested AutomaticUpdatePolicy no value of the enum admits",
            operation: "UpdateMaintenanceStartTime",
            request: json!({
                "GatewayARN": well_formed_gateway_arn(),
                "HourOfDay": 3,
                "MinuteOfHour": 30,
                // `AutomaticUpdatePolicy` admits `ALL_VERSIONS` and
                // `EMERGENCY_VERSIONS_ONLY`.
                "SoftwareUpdatePreferences": { "AutomaticUpdatePolicy": "WEEKLY_VERSIONS" },
            }),
            paths: vec!["softwareUpdatePreferences.automaticUpdatePolicy"],
        },
        FieldPathCase {
            name: "a flat member and a nested member wrong in one request",
            operation: "UpdateMaintenanceStartTime",
            request: json!({
                "GatewayARN": well_formed_gateway_arn(),
                "HourOfDay": 24,
                "MinuteOfHour": 30,
                "SoftwareUpdatePreferences": { "AutomaticUpdatePolicy": "NEVER" },
            }),
            paths: vec!["hourOfDay", "softwareUpdatePreferences.automaticUpdatePolicy"],
        },
        FieldPathCase {
            name: "the second tag's Key, one character past its maximum of 128",
            operation: "AddTagsToResource",
            request: json!({
                "ResourceARN": well_formed_resource_arn(),
                "Tags": [
                    { "Key": "kept", "Value": "kept" },
                    { "Key": "k".repeat(129), "Value": "too-long-key" },
                ],
            }),
            paths: vec!["tags.2.member.key"],
        },
        FieldPathCase {
            name: "a flat top-level member, which is still named by itself",
            operation: "UpdateMaintenanceStartTime",
            request: json!({
                "GatewayARN": "arn:aws:storagegateway:eu-west-1:0:gateway/g",
                "HourOfDay": 3,
                "MinuteOfHour": 30,
            }),
            paths: vec!["gatewayARN"],
        },
    ]
}

/// A break under a structured input member is refused naming the whole path to the member
/// that broke, element positions and nested member names included.
#[tokio::test]
async fn a_refusal_names_the_whole_path_to_the_member_that_broke() {
    let router = emulator();

    for case in field_path_cases() {
        let FieldPathCase {
            name,
            operation,
            request,
            paths,
        } = case;
        let answer = call(&router, operation, request).await;
        assert_eq!(
            answer.status, 400,
            "case {name}: expected HTTP 400 from {operation}, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            BOUNDARY_REFUSAL,
            "case {name}: expected {BOUNDARY_REFUSAL}, got {:?}",
            answer.body
        );
        let expected = format!("{INVALID_INPUT_PREFIX}{}.", paths.join(", "));
        assert_eq!(
            answer.message(),
            expected,
            "case {name}: expected {expected:?}, got {:?}",
            answer.message()
        );
    }
}

/// The path names the element the break is IN: moving one break along a list moves the
/// position the sentence states with it, so no row's answer could come from the list member
/// alone.
#[tokio::test]
async fn the_position_named_follows_the_element_that_broke() {
    let router = emulator();

    // One wrong interval among four, at each position in turn.
    for position in 1..=4usize {
        let intervals: Vec<Value> = (1..=4usize)
            .map(|at| {
                if at == position {
                    interval_with("StartHourOfDay", json!(24))
                } else {
                    well_formed_interval()
                }
            })
            .collect();
        let answer = call(
            &router,
            "UpdateBandwidthRateLimitSchedule",
            json!({
                "GatewayARN": well_formed_gateway_arn(),
                "BandwidthRateLimitIntervals": intervals,
            }),
        )
        .await;
        let expected = format!(
            "{INVALID_INPUT_PREFIX}bandwidthRateLimitIntervals.{position}.member.\
             startHourOfDay."
        );
        assert_eq!(
            answer.message(),
            expected,
            "case \"the wrong interval at position {position}\": expected {expected:?}, got \
             {:?}",
            answer.message()
        );
    }
}

/// A required member absent from a list element — found while the request is READ rather
/// than while the value it was read into is walked — is named at the same kind of path.
#[tokio::test]
async fn an_absent_member_of_a_list_element_is_named_where_it_is_missing() {
    let router = emulator();

    let mut interval = well_formed_interval();
    interval
        .as_object_mut()
        .expect("the interval is a JSON object")
        .remove("EndHourOfDay");
    let answer = call(
        &router,
        "UpdateBandwidthRateLimitSchedule",
        json!({
            "GatewayARN": well_formed_gateway_arn(),
            "BandwidthRateLimitIntervals": [well_formed_interval(), interval],
        }),
    )
    .await;
    assert_eq!(
        answer.status, 400,
        "case \"an interval missing a required member\": expected HTTP 400, got {} with {:?}",
        answer.status, answer.body
    );
    let message = answer.message();
    assert!(
        message.starts_with(INVALID_INPUT_PREFIX) && message.ends_with("endHourOfDay."),
        "case \"an interval missing a required member\": expected the path to end at the \
         absent member, got {message:?}"
    );
}
