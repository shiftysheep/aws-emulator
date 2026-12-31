// SPDX-License-Identifier: CC0-1.0

//! What happens to a SECOND destination change submitted straight after the first,
//! driven end to end over the same `MultiServiceRouter` the emulator serves from.
//!
//! RULE, asserted over a table of inputs rather than for one recorded request: an
//! accepted `UpdateChannel` hands back a `ClusterOperationArn` and no status at
//! all (`smithy_query(query="operation",operation="UpdateChannel")`) and
//! `ChannelStatus` carries `UPDATING`, so rolling the change out is work the
//! accepting call defers: it parks the channel in `UPDATING` under the operation
//! it answered, and the channel returns to `ACTIVE` — with the operation reporting
//! itself finished — only when the clock owes that roll-out its end. A further
//! update submitted while that window holds is therefore refused (HTTP 400
//! `BadRequestException` naming the status the channel is in, so the change
//! already rolling out is never silently overwritten), and one submitted after it
//! has closed is accepted in turn under its own operation; either way the value
//! every reader ends up with is the one the LAST ACCEPTED call carried — no
//! accepted change is lost and no refused call leaves a trace.
//!
//! The same gate refuses an update of a channel that is not `ACTIVE` for the other
//! two reasons it can be: still being created, or on its way out.
//!
//! The rows differ along what the rule generalises over: the destination kind, the
//! value the first accepted update carries (each published bound of the documented
//! range and a value between them, from
//! `smithy_query(query="shape",shape="S3DestinationUpdate")`: "Allowed range: 300
//! to 900"), the value the calls behind it carry, and how many of them follow
//! inside the one window.
//!
//! Every wait here polls for the CONDITION under a deadline far longer than any
//! span the service owes a transition, never for a fixed time, so nothing below
//! depends on how fast the host runs. Which of the two outcomes a call inside the
//! window may have is decided by the clock, so the strict halves below are asked
//! only where the span measured from BEFORE the call that opened that window is
//! still shorter than the one the store owes it: that span can only be longer than
//! the store's own, so a strict assertion runs exactly where the window was
//! certainly still open when the call it grades was served, and a host slow enough
//! to close it meets the other outcome the rule allows rather than a false failure.
//! The harness — `Emulator`, `Reply`, `pct`, `poll_until_channel_active`,
//! `poll_until_operation_complete` — is the shared one in `all/kafka_harness.rs`.

use std::time::Instant;

use std::time::Duration;

use serde_json::Value;
use service_com_amazonaws_kafka_kafka::state::{
    CHANNEL_UPDATE_DELAY, MAX_DATA_FRESHNESS_SECONDS, MIN_DATA_FRESHNESS_SECONDS,
};

use crate::kafka_harness::{
    channel_create_body, channel_not_updatable_message as not_updatable_message, hold_until,
    listed_channel, pct, poll_until_channel_active, poll_until_operation_complete,
    update_channel_freshness as update_channel, ChannelDestination, ClusterRequest, Emulator, Owed,
    Reply, HELD_WINDOW,
};

/// One row: the channel to create, the value the first accepted update carries, the
/// value each call behind it carries, and how many of those follow.
#[derive(Debug, Clone)]
struct Row {
    case: &'static str,
    name: &'static str,
    destination: ChannelDestination,
    /// The `dataFreshnessInSeconds` the create submits.
    created: i32,
    /// The value the first accepted update asks for.
    accepted: i32,
    /// The value every call made straight behind it asks for — different from
    /// `accepted`, so a lost write is visible as the wrong one of the two.
    behind: i32,
    /// How many of those calls are made, back to back.
    overlaps: usize,
}

/// The rows: both destination kinds, the published bounds of the documented range
/// and a value between them as the first accepted value, a different value behind
/// it, and one row that makes more than one call back to back.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "s3 at the documented floor, one call behind",
            name: "race-s3-floor",
            destination: ChannelDestination::S3,
            created: 600,
            accepted: MIN_DATA_FRESHNESS_SECONDS,
            behind: MAX_DATA_FRESHNESS_SECONDS,
            overlaps: 1,
        },
        Row {
            case: "s3 between the bounds, two calls behind",
            name: "race-s3-middle",
            destination: ChannelDestination::S3,
            created: MIN_DATA_FRESHNESS_SECONDS,
            accepted: 450,
            behind: 601,
            overlaps: 2,
        },
        Row {
            case: "iceberg at the documented ceiling, one call behind",
            name: "race-iceberg-ceiling",
            destination: ChannelDestination::Iceberg,
            created: 450,
            accepted: MAX_DATA_FRESHNESS_SECONDS,
            behind: MIN_DATA_FRESHNESS_SECONDS,
            overlaps: 1,
        },
    ]
}

/// The channel this row describes, created under `cluster_arn` and settled, with
/// its ARN handed back.
async fn settled_channel(emulator: &Emulator, cluster_arn: &str, row: &Row) -> String {
    let created = emulator
        .create_channel(
            cluster_arn,
            channel_create_body(row.destination, row.name, row.created),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {}: expected CreateChannel to be accepted, got {} {}",
        row.case, created.status, created.body
    );
    let arn = created
        .at("/channelArn")
        .as_str()
        .unwrap_or_else(|| panic!("case {}: CreateChannel returned no channelArn", row.case))
        .to_string();
    poll_until_channel_active(emulator, cluster_arn, &arn, row.case).await;
    arn
}

/// The operation ARN an accepted `UpdateChannel` answered, which is what the caller
/// polls.
fn operation_of(accepted: &Reply, case: &str) -> String {
    accepted
        .at("/clusterOperationArn")
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: UpdateChannel returned no operation ARN"))
        .to_string()
}

/// RULE: an accepted `UpdateChannel` parks the channel in `UPDATING` under the
/// operation it answered, so every call made straight behind it is refused on that
/// status and changes nothing, the accepted value stands when the channel is back
/// in service, and the same call is then accepted in turn under an operation of
/// its own.
#[tokio::test]
async fn an_update_made_behind_another_is_refused_while_the_window_holds() {
    let emulator = Emulator::new();
    let cluster = emulator.create_ok(&ClusterRequest::named("racing")).await;

    for row in rows() {
        let channel = settled_channel(&emulator, &cluster, &row).await;

        // Taken BEFORE the accepting call, so what it measures can only be LONGER
        // than the window the store measures from the instant it SERVED that call.
        let started = Instant::now();
        let accepted =
            update_channel(&emulator, &cluster, &channel, row.destination, row.accepted).await;
        assert_eq!(
            accepted.status, 200,
            "case {}: expected UpdateChannel to be accepted, got {} {}",
            row.case, accepted.status, accepted.body
        );
        let operation = operation_of(&accepted, row.case);

        // The window the accepted call opened is held open by the instant the
        // service stored for it, so every call below is made inside it however long
        // the calls before it take.
        hold_until(&emulator, Owed::ChannelPhase(&channel), HELD_WINDOW);

        // The FIRST read after the accepting call: the channel is rolling the
        // change out, under the operation that call answered, with the value it
        // carried already in the record — which is what makes the overlapping
        // call below a refusal rather than a lost write.
        let described = emulator.describe_channel(&cluster, &channel).await;
        let read_inside_the_window = started.elapsed() < CHANNEL_UPDATE_DELAY;
        assert_eq!(
            described.at(row.destination.freshness_pointer()).as_i64(),
            Some(i64::from(row.accepted)),
            "case {}: expected the accepting call's value to be in the record, got {}",
            row.case,
            described.body
        );
        if read_inside_the_window {
            assert_eq!(
                (
                    described.at("/status").as_str(),
                    described.at("/clusterOperationArn").as_str(),
                ),
                (Some("UPDATING"), Some(operation.as_str())),
                "case {}: expected the channel inside its update window under the operation \
                 rolling it out, got {}",
                row.case,
                described.body
            );
        }

        // Each call made straight behind it meets a channel that is not `ACTIVE`,
        // so each is refused on that status and leaves the record exactly as the
        // accepted call left it: neither the value nor the in-flight operation
        // moves, and no operation of its own is filed.
        let mut operations = vec![operation.clone()];
        // The value and the operation of the last ACCEPTED call, which are what every
        // reader must find in the record: a call the window refused moves neither, and a
        // call served past a window that had closed is itself an acceptance and moves
        // both.
        let mut standing = row.accepted;
        let mut in_flight = operation.clone();
        let mut window_opened_at = started;
        for attempt in 1..=row.overlaps {
            let case = format!("{} (behind {attempt})", row.case);
            let behind =
                update_channel(&emulator, &cluster, &channel, row.destination, row.behind).await;
            let made_inside_the_window = window_opened_at.elapsed() < CHANNEL_UPDATE_DELAY;
            let refused = (
                behind.status,
                behind.error_code(),
                behind.error_message(),
            ) == (
                400,
                "BadRequestException",
                not_updatable_message("UPDATING").as_str(),
            );
            if made_inside_the_window {
                assert!(
                    refused,
                    "case {case}: expected an update inside the window to be refused on the \
                     channel's status, got {} {}",
                    behind.status,
                    behind.body
                );
            } else {
                // The window the clock owes may have closed before this call was served,
                // in which case the channel was back in service and this call is the
                // accepted one — never a second acceptance inside one window, and never
                // any other error.
                assert!(
                    refused || behind.status == 200,
                    "case {case}: expected the status refusal or an update accepted past the \
                     window, got {} {}",
                    behind.status,
                    behind.body
                );
            }
            if behind.status == 200 {
                let later = operation_of(&behind, &case);
                assert!(
                    !operations.contains(&later),
                    "case {case}: every accepted update is its own operation, got {later:?} again"
                );
                operations.push(later.clone());
                in_flight = later;
                standing = row.behind;
                window_opened_at = Instant::now();
            }
            let after = emulator.describe_channel(&cluster, &channel).await;
            let read_inside_the_window = window_opened_at.elapsed() < CHANNEL_UPDATE_DELAY;
            assert_eq!(
                after.at(row.destination.freshness_pointer()).as_i64(),
                Some(i64::from(standing)),
                "case {case}: the record must carry the value of the last accepted call, got {}",
                after.body
            );
            if read_inside_the_window {
                assert_eq!(
                    after.at("/clusterOperationArn").as_str(),
                    Some(in_flight.as_str()),
                    "case {case}: the record must carry the operation of the last accepted \
                     call while that call's window holds, got {}",
                    after.body
                );
            }
        }

        // The accepted value stands once the channel is back in service: every
        // refused call behind it changed nothing.
        hold_until(&emulator, Owed::ChannelPhase(&channel), Duration::ZERO);
        let settled = poll_until_channel_active(&emulator, &cluster, &channel, row.case).await;
        assert_eq!(
            settled.at(row.destination.freshness_pointer()).as_i64(),
            Some(i64::from(standing)),
            "case {}: expected the accepted value to stand, got {}",
            row.case,
            settled.body
        );

        // And once the window has closed, the same call is accepted in turn, under
        // an operation of its own, with the value IT carried standing: the gate is
        // the channel's status, not a ban on updating twice.
        let behind =
            update_channel(&emulator, &cluster, &channel, row.destination, row.behind).await;
        assert_eq!(
            behind.status, 200,
            "case {}: expected an update of a channel back in service to be accepted, got {} {}",
            row.case, behind.status, behind.body
        );
        let later = operation_of(&behind, row.case);
        assert!(
            !operations.contains(&later),
            "case {}: every accepted update is its own operation, got {later:?} again",
            row.case
        );
        operations.push(later);
        let settled = poll_until_channel_active(&emulator, &cluster, &channel, row.case).await;
        assert_eq!(
            settled.at(row.destination.freshness_pointer()).as_i64(),
            Some(i64::from(row.behind)),
            "case {}: expected the last accepted value to stand, got {}",
            row.case,
            settled.body
        );
        // A settled channel reports no operation in flight, which
        // `ChannelInfo$ClusterOperationArn` is reported for exactly while the
        // channel is not settled.
        let listed = listed_channel(&emulator, &cluster, &channel, row.case).await;
        assert_eq!(
            (
                listed.get("status").and_then(Value::as_str),
                listed.get("clusterOperationArn").and_then(Value::as_str),
            ),
            (Some("ACTIVE"), None),
            "case {}: expected the listing to report a settled channel under no in-flight \
             operation, got {listed}",
            row.case
        );
        for operation in &operations {
            let finished = poll_until_operation_complete(&emulator, operation, row.case).await;
            assert!(
                finished
                    .at("/clusterOperationInfo/endTime")
                    .as_str()
                    .is_some(),
                "case {}: a finished operation must report its end time, got {}",
                row.case,
                finished.body
            );
        }
    }
}

/// RULE, from the other side: the status the refusal names is the channel's OWN,
/// read from its record at the instant the call is served — so the gate that takes
/// an update of a channel in service refuses a channel on its way out naming
/// `DELETING`, and nothing in the sentence comes from the request.
#[tokio::test]
async fn the_refusal_names_whichever_non_terminal_status_the_channel_holds() {
    let emulator = Emulator::new();
    let cluster = emulator.create_ok(&ClusterRequest::named("stated")).await;

    let row = Row {
        case: "a channel on its way out",
        name: "state-deleting",
        destination: ChannelDestination::S3,
        created: 600,
        accepted: 450,
        behind: 900,
        overlaps: 1,
    };
    let channel = settled_channel(&emulator, &cluster, &row).await;
    let stored = emulator.describe_channel(&cluster, &channel).await;
    let deleted = emulator
        .call(
            "DELETE",
            &format!("/v1/clusters/{}/channels/{}", pct(&cluster), pct(&channel)),
            None,
        )
        .await;
    assert_eq!(
        deleted.status, 200,
        "case {}: expected DeleteChannel to be accepted, got {} {}",
        row.case, deleted.status, deleted.body
    );
    let refused =
        update_channel(&emulator, &cluster, &channel, row.destination, row.accepted).await;
    assert_eq!(
        (
            refused.status,
            refused.error_code(),
            refused.error_message()
        ),
        (
            400,
            "BadRequestException",
            not_updatable_message("DELETING").as_str()
        ),
        "case {}: expected the refusal to name the status the channel is in, got {} {}",
        row.case,
        refused.status,
        refused.body
    );
    let after = emulator.describe_channel(&cluster, &channel).await;
    assert_eq!(
        after.at(row.destination.freshness_pointer()).as_i64(),
        stored.at(row.destination.freshness_pointer()).as_i64(),
        "case {}: a refused update must leave the stored value alone, got {}",
        row.case,
        after.body
    );
}
