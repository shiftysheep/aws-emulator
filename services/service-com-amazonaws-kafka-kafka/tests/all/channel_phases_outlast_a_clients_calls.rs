// SPDX-License-Identifier: CC0-1.0

//! The transient phases of a CHANNEL, as the client that started one sees them,
//! driven end to end over the same `MultiServiceRouter` the emulator serves from
//! (the shared harness in `tests/all/kafka_harness.rs`).
//!
//! RULE under test: a channel's clock-owed transition is an OBSERVABLE phase of the
//! record. The call that starts it answers the transient status, every reader
//! reports that status from the record — naming the operation carrying the work out
//! — and the calls the phase refuses are refused in the service's own sentence, for
//! as long as the instant the service STORED for the transition is ahead; only the
//! CLOCK reaching that instant puts `ACTIVE` on the record, and the first read taken
//! afterwards reports it with the accepted value standing.
//!
//! The rows differ along what the rule generalises over: WHICH phase is in flight —
//! the `CREATING` a create left the channel in and the `UPDATING` an accepted
//! destination change left it in — and which destination kind the channel delivers
//! to, since the value the phase carries lives under a different member for each.
//!
//! Nothing here sleeps for a span and nothing asserts on elapsed time: each phase is
//! held open by moving the instant the service stored for it ahead
//! (`kafka_harness::hold_until`), so every call below lands inside the phase however
//! fast the host runs, and every wait polls for the CONDITION under a deadline far
//! above any span this service owes.

use std::time::Duration;

use serde_json::Value;
use service_com_amazonaws_kafka_kafka::state::{
    MAX_DATA_FRESHNESS_SECONDS, MIN_DATA_FRESHNESS_SECONDS,
};

use crate::kafka_harness::{
    channel_create_body, channel_not_updatable_message, hold_until, listed_channel,
    poll_until_active, poll_until_channel_active, update_channel_freshness, ChannelDestination,
    ClusterRequest, Emulator, Owed, HELD_WINDOW,
};

/// One row: the destination kind the channel delivers to, the name it is created
/// under, the `dataFreshnessInSeconds` the create submits and the one the accepted
/// update asks for — the published bounds of the documented range
/// (`smithy_query(query="shape",shape="S3DestinationUpdate")`: "Allowed range: 300
/// to 900"), so the value the phase carries is one the service admits.
struct Row {
    case: &'static str,
    name: &'static str,
    destination: ChannelDestination,
    created: i32,
    accepted: i32,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "s3",
            name: "phase-s3",
            destination: ChannelDestination::S3,
            created: MIN_DATA_FRESHNESS_SECONDS,
            accepted: MAX_DATA_FRESHNESS_SECONDS,
        },
        Row {
            case: "iceberg",
            name: "phase-iceberg",
            destination: ChannelDestination::Iceberg,
            created: MAX_DATA_FRESHNESS_SECONDS,
            accepted: MIN_DATA_FRESHNESS_SECONDS,
        },
    ]
}

/// What a row expects both readers to report about the channel at one point of its
/// life: the status, the operation carrying the work out, and the stored
/// `dataFreshnessInSeconds`.
struct Phase<'a> {
    status: &'a str,
    operation: &'a str,
    freshness: i32,
}

/// Assert both readers report `phase`:
/// `DescribeChannelResponse$ClusterOperationArn` is "the ARN of the in-flight
/// cluster operation", while `ChannelInfo`'s is "returned only while the channel is
/// in CREATING, UPDATING, or DELETING" — so the listing reports it exactly while the
/// channel is not settled.
async fn assert_phase(
    emulator: &Emulator,
    cluster_arn: &str,
    channel_arn: &str,
    row: &Row,
    case: &str,
    phase: Phase<'_>,
) {
    let Phase {
        status,
        operation,
        freshness,
    } = phase;
    let described = emulator.describe_channel(cluster_arn, channel_arn).await;
    assert_eq!(
        (
            described.at("/status").as_str(),
            described.at("/clusterOperationArn").as_str(),
            described.at(row.destination.freshness_pointer()).as_i64(),
        ),
        (Some(status), Some(operation), Some(i64::from(freshness))),
        "case {case}: expected DescribeChannel to report {status} under {operation:?} at \
         {freshness}, got {}",
        described.body
    );
    let listed = listed_channel(emulator, cluster_arn, channel_arn, case).await;
    assert_eq!(
        (
            listed.get("status").and_then(Value::as_str),
            listed.get("clusterOperationArn").and_then(Value::as_str),
        ),
        (Some(status), (status != "ACTIVE").then_some(operation)),
        "case {case}: expected the listing to report the same phase, naming an in-flight \
         operation exactly while the channel is not settled, got {listed}"
    );
}

/// RULE: see the module docs — the `CREATING` a create leaves a channel in is
/// observable until the instant the service stored for its activation falls due, and
/// the `UPDATING` an accepted destination change leaves it in is observable until
/// the instant stored for that roll-out falls due. In both phases every reader
/// reports the status under the operation carrying the work out, an `UpdateChannel`
/// is refused in the service's own sentence naming that status, and the first read
/// taken once the instant is due reports `ACTIVE` with the accepted value standing.
#[tokio::test]
async fn a_channels_phases_are_observable_until_their_instants_fall_due() {
    let emulator = Emulator::new();
    let cluster = emulator.create_ok(&ClusterRequest::named("phases")).await;
    poll_until_active(&emulator, &cluster, "the channels' cluster").await;

    for row in rows() {
        // PHASE 1 — the `CREATING` the create announced, held open by the instant
        // the service stored for the channel's activation.
        let created = emulator
            .create_channel(
                &cluster,
                channel_create_body(row.destination, row.name, row.created),
            )
            .await;
        assert_eq!(
            created.status, 200,
            "case {}: expected CreateChannel to be accepted, got {} {}",
            row.case, created.status, created.body
        );
        let channel = created
            .at("/channelArn")
            .as_str()
            .unwrap_or_else(|| panic!("case {}: CreateChannel returned no channelArn", row.case))
            .to_string();
        let create_operation = created
            .at("/clusterOperationArn")
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {}: CreateChannel returned no clusterOperationArn",
                    row.case
                )
            })
            .to_string();
        hold_until(&emulator, Owed::ChannelPhase(&channel), HELD_WINDOW);
        let case = format!("{}/creating", row.case);
        assert_phase(
            &emulator,
            &cluster,
            &channel,
            &row,
            &case,
            Phase {
                status: "CREATING",
                operation: create_operation.as_str(),
                freshness: row.created,
            },
        )
        .await;
        let refused = update_channel_freshness(
            &emulator,
            &cluster,
            &channel,
            row.destination,
            row.accepted,
        )
        .await;
        assert_eq!(
            (
                refused.status,
                refused.error_code(),
                refused.error_message()
            ),
            (
                400,
                "BadRequestException",
                channel_not_updatable_message("CREATING").as_str()
            ),
            "case {case}: expected an update of a channel that is still being created to be \
             refused on its status, got {} {}",
            refused.status,
            refused.body
        );

        // The phase ENDS when the instant it was held before falls due, and the
        // refusal left the record exactly as the create did.
        hold_until(&emulator, Owed::ChannelPhase(&channel), Duration::ZERO);
        poll_until_channel_active(&emulator, &cluster, &channel, &case).await;
        assert_phase(
            &emulator,
            &cluster,
            &channel,
            &row,
            &case,
            Phase {
                status: "ACTIVE",
                operation: create_operation.as_str(),
                freshness: row.created,
            },
        )
        .await;

        // PHASE 2 — the `UPDATING` an accepted destination change announced, held
        // open by the instant the service stored for that roll-out.
        let accepted = update_channel_freshness(
            &emulator,
            &cluster,
            &channel,
            row.destination,
            row.accepted,
        )
        .await;
        assert_eq!(
            accepted.status, 200,
            "case {}: expected UpdateChannel to be accepted once the channel is ACTIVE, got {} {}",
            row.case, accepted.status, accepted.body
        );
        let update_operation = accepted
            .at("/clusterOperationArn")
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {}: an accepted UpdateChannel returned no clusterOperationArn",
                    row.case
                )
            })
            .to_string();
        assert_ne!(
            update_operation, create_operation,
            "case {}: an accepted update is its own operation",
            row.case
        );
        hold_until(&emulator, Owed::ChannelPhase(&channel), HELD_WINDOW);
        let case = format!("{}/updating", row.case);
        assert_phase(
            &emulator,
            &cluster,
            &channel,
            &row,
            &case,
            Phase {
                status: "UPDATING",
                operation: update_operation.as_str(),
                freshness: row.accepted,
            },
        )
        .await;
        let refused = update_channel_freshness(
            &emulator,
            &cluster,
            &channel,
            row.destination,
            row.created,
        )
        .await;
        assert_eq!(
            (
                refused.status,
                refused.error_code(),
                refused.error_message()
            ),
            (
                400,
                "BadRequestException",
                channel_not_updatable_message("UPDATING").as_str()
            ),
            "case {case}: expected an update made inside the window to be refused on the \
             channel's status, got {} {}",
            refused.status,
            refused.body
        );

        // And this phase ends the same way, with the accepted value standing and the
        // refusal behind it having changed nothing.
        hold_until(&emulator, Owed::ChannelPhase(&channel), Duration::ZERO);
        poll_until_channel_active(&emulator, &cluster, &channel, &case).await;
        assert_phase(
            &emulator,
            &cluster,
            &channel,
            &row,
            &case,
            Phase {
                status: "ACTIVE",
                operation: update_operation.as_str(),
                freshness: row.accepted,
            },
        )
        .await;
    }
}
