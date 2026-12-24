// SPDX-License-Identifier: CC0-1.0

//! The parameter blocks a templated EventBridge target states for the event bus v2 API —
//! `Target.EventBridgePutEventsV2Parameters` and `Target.EventBridgePutRawEventsParameters`
//! — end to end over the real `MultiServiceRouter`.
//!
//! RULE: a member this service's model declares is part of every operation that carries its
//! shape, so a schedule's target is persisted and reported member-for-member as written,
//! and every constraint such a member declares is the service's requirement — including a
//! `@pattern` the request boundary cannot compile, which the service applies itself when
//! the schedule is WRITTEN, at the path of whichever member carries the value.
//!
//! WHICH of those blocks a target may carry at all is the rule beside it: a block is
//! supported where this service performs the API operation it templates for the target
//! named, and both v2 blocks template a call on an event bus — so each is served on an
//! event-bus target and refused `Parameters <member> not supported for the target.` on every
//! other target kind (`tests/all/templated_target_parameters.rs` drives that table). What a
//! target states in either block is what the invocation carries.
//!
//! The boundary's own constraint walk is answered FIRST, which the second test pins: a
//! `Source` outside the expression its member declares is reported as that broken
//! expression whichever block carries it, because the member's constraint is judged before
//! the cross-member rule about the block.
//!
//! The rows span the class rather than one case: they differ along WHICH parameter block
//! the target states, along the values it carries (a source and detail type, a metadata map
//! of one pair and of several), and — for the constraint — along which branch of the
//! expression the value satisfies and which member carries it.

use serde_json::{json, Map, Value};

use crate::schedule_invocation::{
    at_expression_body, emulator, given_execution_role_for, schedule_read, scheduler,
    seconds_from_now, REGION,
};
use crate::wire_harness::{account_id, error_code, error_message};

/// How far ahead of the clock the schedules below state their one occurrence: far enough
/// that no clock tick reaches it while the table is written.
const FAR_OFF: u64 = 3_600;

/// The member a target states the v2 `PutEvents` parameters at.
const V2_MEMBER: &str = "EventBridgePutEventsV2Parameters";

/// The member a target states the `PutEvents` parameters that were modelled before it at.
const V1_MEMBER: &str = "EventBridgeParameters";

/// The member a target states the raw-events parameters at.
const RAW_MEMBER: &str = "EventBridgePutRawEventsParameters";

/// The ARN of an event bus of the account's own, which is what a templated EventBridge
/// target names. The bus itself is reached only when an occurrence is performed, so the
/// rows that only WRITE a schedule name one without creating it.
fn bus_arn(name: &str) -> String {
    format!("arn:aws:events:{REGION}:{}:event-bus/{name}", account_id())
}

/// A target naming the bus `arn`, acting as `role`, carrying `input`, and stating `block`
/// at the member `parameters` names. The member is a value rather than a literal, so one
/// table can state every block a target may carry.
fn bus_target(arn: &str, role: &str, input: &str, parameters: &str, block: &Value) -> Value {
    let mut target = Map::new();
    target.insert("Arn".to_string(), json!(arn));
    target.insert("RoleArn".to_string(), json!(role));
    target.insert("Input".to_string(), json!(input));
    target.insert(parameters.to_string(), block.clone());
    Value::Object(target)
}

/// A one-time schedule whose target is `target`, stated `seconds` ahead of the clock.
fn schedule_body(target: Value, seconds: u64) -> Value {
    json!({
        "ScheduleExpression": format!("at({})", at_expression_body(seconds_from_now(seconds))),
        "ScheduleExpressionTimezone": "UTC",
        "FlexibleTimeWindow": { "Mode": "OFF" },
        "State": "ENABLED",
        "Target": target,
    })
}

/// The path a clause names a `Source` at: the walk spells a path as the dotted lowerCamel
/// member names from the root of the request.
fn source_path(parameters: &str) -> &'static str {
    match parameters {
        V2_MEMBER => "target.eventBridgePutEventsV2Parameters.source",
        _ => "target.eventBridgeParameters.source",
    }
}

/// Every parameter block a templated EventBridge target may state is persisted as written
/// and reported back member-for-member by the service's own reader.
///
/// The rows differ along which block the target states and along the values inside it: the
/// source/detail-type pair the `PutEvents` blocks carry, a metadata map of one pair and one
/// of several.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn each_eventbridge_parameter_block_round_trips_through_the_reader() {
    let case = "a templated EventBridge target's parameter block";
    let emulator = emulator();
    let role = given_execution_role_for(&emulator, case, "bus-v2-round-trip-role", &[]).await;
    let arn = bus_arn("round-trip-bus");
    // (case, the member the target states the block at, the block)
    let rows: [(&str, &str, Value); 6] = [
        (
            "the v2 PutEvents block",
            V2_MEMBER,
            json!({ "Source": "orders.nightly", "DetailType": "Nightly Roll-Up" }),
        ),
        (
            "the v2 PutEvents block with a reference-path source",
            V2_MEMBER,
            json!({ "Source": "$.detail.source", "DetailType": "Re-sourced" }),
        ),
        (
            "the raw-events block carrying one metadata pair",
            RAW_MEMBER,
            json!({ "Metadata": { "tenant": "acme" } }),
        ),
        (
            "the raw-events block carrying several metadata pairs",
            RAW_MEMBER,
            json!({ "Metadata": { "tenant": "acme", "tier": "gold", "run.id": "7" } }),
        ),
        (
            "the PutEvents block modelled before them",
            V1_MEMBER,
            json!({ "Source": "returns.intake", "DetailType": "Return Received" }),
        ),
        (
            "the PutEvents block modelled before them, with a reference-path source",
            V1_MEMBER,
            json!({ "Source": "$.detail.source", "DetailType": "Re-sourced" }),
        ),
    ];

    for (index, (row, parameters, block)) in rows.iter().enumerate() {
        let name = format!("bus-v2-round-trip-{index}");
        let input = json!({ "probe": row }).to_string();
        let target = bus_target(&arn, &role, &input, parameters, block);
        let (status, created) = scheduler(
            &emulator,
            "POST",
            &format!("/schedules/{name}"),
            Some(schedule_body(target, FAR_OFF)),
        )
        .await;

        assert_eq!(
            status, 200,
            "case {row:?}: expected the target accepted, got {status} {created}"
        );

        let (status, read) = schedule_read(&emulator, "default", &name).await;
        assert_eq!(
            status, 200,
            "case {row:?}: expected the schedule read back, got {status} {read}"
        );
        assert_eq!(
            &read["Target"][parameters],
            block,
            "case {row:?}: expected {parameters} reported as {block}, got {}",
            read["Target"]
        );
    }
}

/// A `Source` outside the expression its member declares is refused when the schedule is
/// WRITTEN — by `CreateSchedule` and by `UpdateSchedule` alike — whichever parameter block
/// carries it, and the clause names THAT member's own path. A value the expression admits is
/// accepted in either block on an event-bus target.
///
/// The rows differ along the block carrying the member and along which part of the
/// expression the value walks: its opening character class, the namespace its look-ahead
/// excludes, and the near misses of that namespace, which it does NOT exclude.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_source_outside_the_expression_is_refused_in_either_parameter_block() {
    // The expression this service PUBLISHES for the member: the modelled `@pattern` of
    // `Source` — the shape `EventBridgeParameters$Source` and
    // `EventBridgePutEventsV2Parameters$Source` both target
    // (`smithy_query(query="shape", shape="com.amazonaws.scheduler#Source")`) — without
    // the whole-value anchors the model writes it with, which is how this service quotes a
    // pattern.
    const PUBLISHED_SOURCE_PATTERN: &str =
        r"(?=[/\.\-_A-Za-z0-9]+)((?!aws\.).*)|(\$(\.[\w_-]+(\[(\d+|\*)\])*)*)";
    /// The source the standing schedule below is written with, and the one a refused update
    /// must leave it carrying.
    const STANDING_SOURCE: &str = "orders.standing";
    let case = "a source held to the expression its member declares";
    let emulator = emulator();
    let role = given_execution_role_for(&emulator, case, "bus-v2-source-role", &[]).await;
    let arn = bus_arn("source-pattern-bus");
    let input = json!({ "probe": "pattern" }).to_string();
    let sourced = |parameters: &str, source: &str| {
        bus_target(
            &arn,
            &role,
            &input,
            parameters,
            &json!({ "Source": source, "DetailType": "Pattern Probe" }),
        )
    };

    // One standing schedule, written with the block a bus target supports, so a refused
    // update is read back against the source it was written with.
    const STANDING: &str = "bus-v2-standing";
    let (status, created) = scheduler(
        &emulator,
        "POST",
        &format!("/schedules/{STANDING}"),
        Some(schedule_body(sourced(V1_MEMBER, STANDING_SOURCE), FAR_OFF)),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the standing schedule written, got {status} {created}"
    );

    // (case, the member carrying the block, the Source, whether the expression admits it)
    let rows: [(&str, &str, &str, bool); 7] = [
        (
            "a custom namespace in the v2 block",
            V2_MEMBER,
            "orders.nightly",
            true,
        ),
        (
            "a path-like namespace in the v2 block",
            V2_MEMBER,
            "/orders/nightly",
            true,
        ),
        // The look-ahead is anchored at the start, so this is not the reserved prefix.
        (
            "the reserved letters without the dot, in the v2 block",
            V2_MEMBER,
            "aws",
            true,
        ),
        (
            "the reserved namespace in the v2 block",
            V2_MEMBER,
            "aws.scheduler",
            false,
        ),
        (
            "a value opening outside the character class, in the v2 block",
            V2_MEMBER,
            " orders",
            false,
        ),
        // The constraint is the MEMBER's, so the block modelled before the v2 one is held
        // to it exactly as the v2 one is.
        (
            "the reserved namespace in the block modelled before it",
            V1_MEMBER,
            "aws.events",
            false,
        ),
        (
            "a custom namespace in the block modelled before it",
            V1_MEMBER,
            "returns.intake",
            true,
        ),
    ];

    for (index, (row, parameters, source, admitted)) in rows.iter().enumerate() {
        let name = format!("bus-v2-source-{index}");
        // What the write is answered with: the broken expression where the value is outside
        // it, and nothing at all for a value the expression admits — both blocks stand on
        // the event-bus target these rows name.
        let expected = if *admitted {
            None
        } else {
            Some(format!(
                "1 validation error detected: Value '{source}' at '{}' failed to satisfy \
                 constraint: Member must satisfy regular expression pattern: \
                 {PUBLISHED_SOURCE_PATTERN}",
                source_path(parameters)
            ))
        };

        let (status, body) = scheduler(
            &emulator,
            "POST",
            &format!("/schedules/{name}"),
            Some(schedule_body(sourced(parameters, source), FAR_OFF)),
        )
        .await;
        let Some(expected) = expected else {
            assert_eq!(
                status, 200,
                "case {row:?}: expected the source {source:?} accepted, got {status} {body}"
            );
            continue;
        };
        assert_eq!(
            (status, error_code(&body).as_str(), error_message(&body)),
            (400, "ValidationException", expected.clone()),
            "case {row:?}: expected the write refused with {expected:?}, got {status} {body}"
        );
        // Nothing was stored for a refused write.
        let (status, read) = schedule_read(&emulator, "default", &name).await;
        assert_eq!(
            status, 404,
            "case {row:?}: expected no schedule stored, got {status} {read}"
        );

        // The same answer on the UPDATE path, and nothing of the standing schedule is
        // changed by the refusal.
        let (status, refused) = scheduler(
            &emulator,
            "PUT",
            &format!("/schedules/{STANDING}"),
            Some(schedule_body(sourced(parameters, source), FAR_OFF)),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused).as_str(), error_message(&refused)),
            (400, "ValidationException", expected.clone()),
            "case {row:?}: expected the update refused with the same sentence, got {status} \
             {refused}"
        );
        let (status, read) = schedule_read(&emulator, "default", STANDING).await;
        assert_eq!(
            (status, read["Target"][V1_MEMBER]["Source"].as_str()),
            (200, Some(STANDING_SOURCE)),
            "case {row:?}: expected the stored source unchanged, got {status} {read}"
        );
    }
}
