// SPDX-License-Identifier: CC0-1.0

//! The ONE namespace a published event's `Source` may not open with, end to end over the
//! real `MultiServiceRouter`.
//!
//! RULE: the expression `Source` declares excludes a value that LITERALLY opens with the
//! reserved `aws.` namespace and nothing else that resembles it, and that requirement is the
//! MEMBER's — so it holds in whichever templated `PutEvents` parameter block a target states
//! the member in and on whichever event-bus ARN that block stands on; a value the expression
//! admits is stored and reported back verbatim, and one it refuses is answered when the
//! schedule is WRITTEN with the counted clause naming that member's own path, leaving
//! `CreateSchedule` with nothing stored under the refused name and `UpdateSchedule` with the
//! stored target exactly as it was.
//!
//! The suite beside this one (`tests/all/event_bus_v2_target_parameters.rs`) drives WHICH
//! blocks a bus target may carry and the member's length bounds; the rows here span the
//! reserved namespace itself — the near misses of it that are admitted (another separator
//! after the letters, the letters continuing into a longer word, the letters alone, another
//! case of them, the namespace somewhere other than the start) and the forms of it that are
//! refused (the bare prefix and a namespace under it) — across both blocks that declare the
//! member and both ARN forms EventBridge mints a bus with.

use serde_json::{json, Map, Value};

use crate::schedule_invocation::{
    emulator, given_execution_role_for, schedule_read, scheduler, REGION,
};
use crate::wire_harness::{
    account_id, clause, envelope, error_code, error_message, pattern_requirement,
};

/// The expression this service PUBLISHES for `Source`: the modelled `@pattern` of the shape
/// both `EventBridgeParameters$Source` and `EventBridgePutEventsV2Parameters$Source` target
/// (`smithy_query(query="shape", shape="com.amazonaws.scheduler#Source")`) — without the
/// whole-value anchors the model writes it with, which is how this service quotes a pattern.
const PUBLISHED_SOURCE_PATTERN: &str =
    r"(?=[/\.\-_A-Za-z0-9]+)((?!aws\.).*)|(\$(\.[\w_-]+(\[(\d+|\*)\])*)*)";

/// The member a target states the v2 `PutEvents` parameters at.
const V2_MEMBER: &str = "EventBridgePutEventsV2Parameters";

/// The member a target states the `PutEvents` parameters modelled before them at.
const V1_MEMBER: &str = "EventBridgeParameters";

/// A cadence far enough apart that no occurrence of these schedules is owed while the table
/// is written; every schedule below is written `DISABLED` as well, so none of them fires.
const SLOW_CADENCE: &str = "rate(7 days)";

/// The path a clause names the `Source` of `parameters` at: the validating walk spells a
/// path as the dotted lowerCamel member names from the root of the request.
fn source_path(parameters: &str) -> &'static str {
    match parameters {
        V2_MEMBER => "target.eventBridgePutEventsV2Parameters.source",
        _ => "target.eventBridgeParameters.source",
    }
}

/// The ARN of an event bus of the event bus V2 API, in the form that API's own `EventBusArn`
/// pattern pins (`event-busv2/<name>/[a-z0-9]{25}`).
fn bus_v2_arn(name: &str) -> String {
    format!(
        "arn:aws:events:{REGION}:{}:event-busv2/{name}/abcdefghijklmnopqrstuvwxy",
        account_id()
    )
}

/// The ARN of an event bus of the API modelled before it.
fn bus_arn(name: &str) -> String {
    format!("arn:aws:events:{REGION}:{}:event-bus/{name}", account_id())
}

/// A `DISABLED` schedule whose target names `arn`, acts as `role` and states `source` in the
/// block `parameters` names. The block member is a value rather than a literal, so one table
/// states every block that declares the member under test.
fn schedule_body(arn: &str, role: &str, parameters: &str, source: &str) -> Value {
    let mut target = Map::new();
    target.insert("Arn".to_string(), json!(arn));
    target.insert("RoleArn".to_string(), json!(role));
    target.insert("Input".to_string(), json!(r#"{"ok": true}"#));
    target.insert(
        parameters.to_string(),
        json!({ "DetailType": "OrderShipped", "Source": source }),
    );
    json!({
        "ScheduleExpression": SLOW_CADENCE,
        "ScheduleExpressionTimezone": "UTC",
        "FlexibleTimeWindow": { "Mode": "OFF" },
        "State": "DISABLED",
        "Target": Value::Object(target),
    })
}

/// The sentence a write stating `source` at `path` is refused with: the counted envelope over
/// the one clause the member's expression states.
fn expected_refusal(source: &str, path: &str) -> String {
    envelope(&[clause(
        source,
        path,
        &pattern_requirement(PUBLISHED_SOURCE_PATTERN),
    )])
}

/// One row of the table: a `Source`, and whether the member's expression admits it.
struct SourceCase {
    /// What makes this value the case it is, named in every assertion of the row.
    case: &'static str,
    /// The `Source` the write states.
    source: &'static str,
    /// Whether the expression the member declares admits that value.
    admitted: bool,
}

/// The reserved namespace, its near misses and the forms of it the expression excludes.
///
/// The look-ahead the expression carries is anchored at the start of the value and spells
/// the namespace literally, so what it excludes is exactly those values opening with the
/// three letters FOLLOWED BY the separator, in that case: every row below differs from the
/// one beside it along one of those parts.
const SOURCE_CASES: [SourceCase; 9] = [
    SourceCase {
        case: "a custom namespace",
        source: "orders.shipping",
        admitted: true,
    },
    SourceCase {
        case: "the reserved letters followed by another separator",
        source: "aws-orders.shipping",
        admitted: true,
    },
    SourceCase {
        case: "the reserved letters continuing into a longer word",
        source: "awsome.orders",
        admitted: true,
    },
    SourceCase {
        case: "the reserved letters alone",
        source: "aws",
        admitted: true,
    },
    SourceCase {
        case: "the reserved namespace in another case",
        source: "AWS.orders.shipping",
        admitted: true,
    },
    SourceCase {
        case: "the reserved namespace somewhere other than the start",
        source: "orders.aws.shipping",
        admitted: true,
    },
    SourceCase {
        case: "the reserved namespace",
        source: "aws.orders.shipping",
        admitted: false,
    },
    SourceCase {
        case: "the bare reserved prefix",
        source: "aws.",
        admitted: false,
    },
    SourceCase {
        case: "another namespace under the reserved one",
        source: "aws.events",
        admitted: false,
    },
];

/// RULE on the CREATE half: a `Source` the member's expression admits is stored and reported
/// back verbatim by this service's own reader, and one it refuses is answered with the
/// counted clause at that member's path while the refused name stays unknown to the service.
///
/// The rows differ along what the rule generalises over: the form of the value against the
/// reserved namespace ([`SOURCE_CASES`]), the block the target states the member in, and the
/// ARN form of the bus that block stands on.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reserved_source_is_refused_on_create_in_either_parameter_block() {
    let case = "a source held to the reserved namespace its member excludes";
    let emulator = emulator();
    let role = given_execution_role_for(&emulator, case, "reserved-source-role", &[]).await;
    // (what the carrier is, the block the member is stated in, the bus it stands on)
    let carriers: [(&str, &str, String); 2] = [
        (
            "the v2 PutEvents block on a bus of that API",
            V2_MEMBER,
            bus_v2_arn("reserved-source-bus"),
        ),
        (
            "the PutEvents block modelled before it",
            V1_MEMBER,
            bus_arn("reserved-source-bus"),
        ),
    ];

    for (carrier_index, (carrier, parameters, arn)) in carriers.iter().enumerate() {
        for (index, row) in SOURCE_CASES.iter().enumerate() {
            let case = format!("{carrier}, {}", row.case);
            let name = format!("reserved-source-{carrier_index}-{index}");
            let (status, answered) = scheduler(
                &emulator,
                "POST",
                &format!("/schedules/{name}"),
                Some(schedule_body(arn, &role, parameters, row.source)),
            )
            .await;

            if row.admitted {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the source {:?} accepted, got {status} {answered}",
                    row.source
                );
                let (status, read) = schedule_read(&emulator, "default", &name).await;
                assert_eq!(
                    (status, read["Target"][*parameters]["Source"].as_str()),
                    (200, Some(row.source)),
                    "case {case:?}: expected the source reported as written, got {status} {read}"
                );
                continue;
            }

            let expected = expected_refusal(row.source, source_path(parameters));
            assert_eq!(
                (status, error_code(&answered).as_str(), error_message(&answered)),
                (400, "ValidationException", expected.clone()),
                "case {case:?}: expected the write refused with {expected:?}, got {status} \
                 {answered}"
            );
            // Nothing was persisted for the refused write, so the name is unknown.
            let (status, read) = schedule_read(&emulator, "default", &name).await;
            assert_eq!(
                (status, error_code(&read).as_str(), error_message(&read)),
                (
                    404,
                    "ResourceNotFoundException",
                    format!("Schedule {name} does not exist.")
                ),
                "case {case:?}: expected the refused name unknown, got {status} {read}"
            );
        }
    }
}

/// RULE on the UPDATE half: the same expression decides an update, and a refused update
/// leaves the stored target carrying the source it was written with, while an admitted one
/// moves it.
///
/// Each carrier gets one standing schedule, written with a source the expression admits, and
/// every row of the table is then pushed onto it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reserved_source_is_refused_on_update_and_changes_nothing() {
    /// The source every standing schedule below is written with.
    const STANDING_SOURCE: &str = "orders.standing";
    let case = "an update held to the reserved namespace its member excludes";
    let emulator = emulator();
    let role = given_execution_role_for(&emulator, case, "reserved-update-role", &[]).await;
    // (what the carrier is, the block the member is stated in, the bus it stands on)
    let carriers: [(&str, &str, String); 2] = [
        (
            "the v2 PutEvents block on a bus of that API",
            V2_MEMBER,
            bus_v2_arn("reserved-update-bus"),
        ),
        (
            "the PutEvents block modelled before it",
            V1_MEMBER,
            bus_arn("reserved-update-bus"),
        ),
    ];

    for (carrier_index, (carrier, parameters, arn)) in carriers.iter().enumerate() {
        let name = format!("reserved-update-{carrier_index}");
        let (status, created) = scheduler(
            &emulator,
            "POST",
            &format!("/schedules/{name}"),
            Some(schedule_body(arn, &role, parameters, STANDING_SOURCE)),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {carrier:?}: expected the standing schedule written, got {status} {created}"
        );

        // What the standing schedule carries at this point in the table: the last source an
        // update was allowed to move it to.
        let mut standing = STANDING_SOURCE;
        for row in &SOURCE_CASES {
            let case = format!("{carrier}, {}", row.case);
            let (status, answered) = scheduler(
                &emulator,
                "PUT",
                &format!("/schedules/{name}"),
                Some(schedule_body(arn, &role, parameters, row.source)),
            )
            .await;

            if row.admitted {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the update to {:?} accepted, got {status} \
                     {answered}",
                    row.source
                );
                standing = row.source;
            } else {
                let expected = expected_refusal(row.source, source_path(parameters));
                assert_eq!(
                    (status, error_code(&answered).as_str(), error_message(&answered)),
                    (400, "ValidationException", expected.clone()),
                    "case {case:?}: expected the update refused with {expected:?}, got {status} \
                     {answered}"
                );
            }

            let (status, read) = schedule_read(&emulator, "default", &name).await;
            assert_eq!(
                (status, read["Target"][*parameters]["Source"].as_str()),
                (200, Some(standing)),
                "case {case:?}: expected the stored source {standing:?}, got {status} {read}"
            );
        }
    }
}
