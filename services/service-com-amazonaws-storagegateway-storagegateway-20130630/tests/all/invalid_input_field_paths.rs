// SPDX-License-Identifier: CC0-1.0

//! WHICH field a refusal for an invalid input names, end to end over HTTP.
//!
//! The rule belongs to the whole service rather than to one operation: the sentence this
//! service refuses an invalid input with names each offending field by the traversal from
//! the operation's input down to the MEMBER whose own value broke a rule the model declares
//! — one segment per structure member it passed through and a `<1-based position>.member`
//! step for each list element it passed THROUGH — so a member inside a list element or
//! inside a nested structure is named where it actually is, not by the top-level member it
//! was reached through. That sentence is the only statement of which field was rejected (the
//! refusal carries no per-field structure), so a caller holding a twenty-element schedule
//! has to be able to find the one element and the one member it is about.
//!
//! Where the traversal ENDS at an element — a list whose ELEMENT shape carries the bound,
//! pattern or range the value broke — the field named is the list MEMBER itself, once
//! however many of its elements broke something: an element is no parameter the caller sent,
//! so a position and the synthetic element step name nothing it could correct.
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
            // The break is in the ELEMENT's own value (`DayOfWeek`'s 0..6), so it is a
            // break of the list member that holds it — the traversal down to that member
            // keeps the element step it passed through to reach it.
            paths: vec!["bandwidthRateLimitIntervals.2.member.daysOfWeek"],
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

/// A `VolumeARN` inside `VolumeARN`'s 50..500 and matching its
/// `^arn:(aws(|-cn|-us-gov|-iso[A-Za-z0-9_-]*|-eusc)):storagegateway:[a-z\-0-9]+:[0-9]+:
/// gateway\/(.+)\/volume\/vol-(\S+)$`, so an element carrying it is never what a row is
/// refused for.
fn well_formed_volume_arn() -> String {
    format!("arn:aws:storagegateway:{REGION}:{ACCOUNT_ID}:gateway/sgw-00001111/volume/vol-00001111")
}

/// A `TapeARN` inside 50..500 and matching `TapeARN`'s
/// `^arn:(...):storagegateway:[a-z\-0-9]+:[0-9]+:tape\/[0-9A-Z]{5,16}$`, with `barcode` as
/// its barcode so a row can build several distinct well-formed elements.
fn well_formed_tape_arn(barcode: &str) -> String {
    format!("arn:aws:storagegateway:{REGION}:{ACCOUNT_ID}:tape/{barcode}")
}

/// A `FileShareARN` inside `FileShareARN`'s 50..500 (that member carries no pattern).
fn well_formed_file_share_arn() -> String {
    format!("arn:aws:storagegateway:{REGION}:{ACCOUNT_ID}:share/share-00001111")
}

/// A value inside `TapeARN`'s 50..500 that its pattern does not admit: a barcode in
/// lowercase, where `[0-9A-Z]{5,16}` admits upper case and digits alone. So the element
/// breaks the PATTERN alone rather than the length as well.
fn tape_arn_breaking_the_pattern_alone() -> String {
    format!("arn:aws:storagegateway:{REGION}:{ACCOUNT_ID}:tape/tape00001111")
}

/// Rows whose break is in an ELEMENT's own value: the list member is what the sentence
/// names. They differ along what the rule generalises over — the operation and the member
/// (`VolumeARNs` on two operations, `TapeARNs` on three, `DiskIds`, `FileShareARNList`), the
/// element type (an ARN string with a pattern, an id with a length bound alone), the
/// constraint class broken (below `@length`'s minimum, one past its maximum, outside a
/// `@pattern`), the POSITION of the wrong element (first, second, last of three), HOW MANY
/// elements are wrong (one, two, every one), and whether a flat member is wrong beside it.
/// Every member, element shape and bound cited is this service's Smithy model's
/// (`smithy_query(query="shape", shape="VolumeARNs,TapeARNs,DiskIds,FileShareARNList")`).
fn element_break_cases() -> Vec<FieldPathCase> {
    vec![
        FieldPathCase {
            name: "DescribeCachediSCSIVolumes, one VolumeARN that is no ARN at all",
            operation: "DescribeCachediSCSIVolumes",
            request: json!({ "VolumeARNs": ["vol-00001111"] }),
            paths: vec!["volumeARNs"],
        },
        FieldPathCase {
            name: "DescribeCachediSCSIVolumes, the second VolumeARN inside 50..500 but \
                   outside the pattern",
            operation: "DescribeCachediSCSIVolumes",
            request: json!({ "VolumeARNs": [well_formed_volume_arn(), "x".repeat(60)] }),
            paths: vec!["volumeARNs"],
        },
        FieldPathCase {
            name: "DescribeStorediSCSIVolumes, the same list member on another operation",
            operation: "DescribeStorediSCSIVolumes",
            request: json!({ "VolumeARNs": ["x".repeat(60), well_formed_volume_arn()] }),
            paths: vec!["volumeARNs"],
        },
        FieldPathCase {
            name: "DescribeTapeArchives, a TapeARN outside the pattern alone",
            operation: "DescribeTapeArchives",
            request: json!({ "TapeARNs": [tape_arn_breaking_the_pattern_alone()] }),
            paths: vec!["tapeARNs"],
        },
        FieldPathCase {
            name: "ListTapes, the last of three TapeARNs under the 50 minimum",
            operation: "ListTapes",
            request: json!({
                "TapeARNs": [
                    well_formed_tape_arn("TAPE00001111"),
                    well_formed_tape_arn("TAPE00002222"),
                    "arn:aws:storagegateway:tape/T",
                ],
            }),
            paths: vec!["tapeARNs"],
        },
        FieldPathCase {
            name: "ListTapes, two wrong TapeARNs, which is still one wrong field",
            operation: "ListTapes",
            request: json!({ "TapeARNs": ["short", tape_arn_breaking_the_pattern_alone()] }),
            paths: vec!["tapeARNs"],
        },
        FieldPathCase {
            name: "DescribeTapes, a flat member and an element wrong at once",
            operation: "DescribeTapes",
            // `GatewayARN` is @length 50..500, so this one is under its minimum.
            request: json!({
                "GatewayARN": "arn:aws:storagegateway:eu-west-1:0:gateway/g",
                "TapeARNs": [well_formed_tape_arn("TAPE00001111"), "short"],
            }),
            paths: vec!["gatewayARN", "tapeARNs"],
        },
        FieldPathCase {
            name: "AddCache, an empty DiskId, under DiskId's minimum of 1",
            operation: "AddCache",
            request: json!({
                "GatewayARN": well_formed_gateway_arn(),
                "DiskIds": ["", "disk-00001111"],
            }),
            paths: vec!["diskIds"],
        },
        FieldPathCase {
            name: "AddCache, a DiskId one character past DiskId's maximum of 300",
            operation: "AddCache",
            request: json!({
                "GatewayARN": well_formed_gateway_arn(),
                "DiskIds": ["d".repeat(301)],
            }),
            paths: vec!["diskIds"],
        },
        FieldPathCase {
            name: "DescribeNFSFileShares, one of two FileShareARNs under the 50 minimum",
            operation: "DescribeNFSFileShares",
            request: json!({
                "FileShareARNList": [well_formed_file_share_arn(), "share-00002222"],
            }),
            paths: vec!["fileShareARNList"],
        },
    ]
}

/// RULE: a break in a list ELEMENT's own value is refused naming the list MEMBER the
/// request carries, once, with no element position and no element step in the sentence.
#[tokio::test]
async fn an_element_that_broke_is_refused_at_the_member_that_holds_it() {
    let router = emulator();

    for case in element_break_cases() {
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

/// The sentence a broken element earns does not move with the element: wherever in the list
/// the wrong element sits, the field named is the same list member, so a caller can match
/// the sentence as a constant.
#[tokio::test]
async fn the_sentence_is_the_same_wherever_the_wrong_element_sits() {
    let router = emulator();

    let well_formed = [
        well_formed_tape_arn("TAPE00001111"),
        well_formed_tape_arn("TAPE00002222"),
        well_formed_tape_arn("TAPE00003333"),
        well_formed_tape_arn("TAPE00004444"),
    ];
    // One wrong element among four, at each position in turn.
    for position in 1..=4usize {
        let arns: Vec<String> = (1..=4usize)
            .map(|at| {
                if at == position {
                    "not-an-arn".to_string()
                } else {
                    well_formed[at - 1].clone()
                }
            })
            .collect();
        let answer = call(&router, "ListTapes", json!({ "TapeARNs": arns })).await;
        let expected = format!("{INVALID_INPUT_PREFIX}tapeARNs.");
        assert_eq!(
            answer.message(),
            expected,
            "case \"the wrong tape ARN at position {position}\": expected {expected:?}, got \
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
