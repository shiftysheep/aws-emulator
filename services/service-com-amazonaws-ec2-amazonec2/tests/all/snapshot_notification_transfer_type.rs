// SPDX-License-Identifier: CC0-1.0

//! The TRANSFER TYPE an EBS snapshot notification carries, end to end over the wire.
//!
//! THE RULE: the outcome Amazon EBS publishes for a snapshot reports that snapshot's own
//! transfer type in the event `detail`'s `transferType` member — "indicates whether the
//! snapshot copy was created with a standard or time-based snapshot copy operation"
//! (`Snapshot$TransferType`): `time-based` for a copy that asked for a completion duration
//! and `standard` for one that did not, "completed on a best-effort basis". The word the event
//! publishes is the word `DescribeSnapshots` reports for the same snapshot, so a consumer that
//! branches on how a copy was transferred classifies it off the event instead of reading the
//! snapshot back.
//!
//! Each event also names the CALL it is the outcome of by the id that call's own answer
//! reported, so a consumer pairs an event with the response it holds.
//!
//! The rows span what the rule generalises over: whether a completion duration was asked for
//! at all, and WHICH one — both published bounds of the modelled range (15 and 2,880 minutes)
//! and a whole-increment value between them — plus a snapshot that is no copy at all, which
//! the store settles a `standard` transfer for.
//!
//! Nothing here reads this crate's own state: EventBridge and Amazon SQS are mounted BESIDE
//! Amazon EC2 on one engine, exactly as the assembled router mounts them, and every event is
//! read off the queue a real rule on the real default bus delivered it to.

use std::time::Instant;

use serde_json::Value;

use super::ec2_event_bus::{
    DELIVERY_BUDGET, POLL_INTERVAL, REGION, assert_envelope, drain, ec2_ok, emulator, p,
    resources, watched_queue,
};
use super::ec2_query::element;

/// The `detail-type` every notification about one EBS snapshot is published under, spelled
/// out here rather than imported from the service crate, so a wrong constant in the
/// implementation cannot make this suite pass.
const SNAPSHOT_NOTIFICATION: &str = "EBS Snapshot Notification";

/// The two words `Snapshot$TransferType` publishes, spelled out for the same reason.
const STANDARD: &str = "standard";
const TIME_BASED: &str = "time-based";

/// The zone the source volume of this suite is created in.
const ZONE: &str = "us-east-1a";

/// The name the rule and the queue of this suite carry.
const WATCHER: &str = "ebs-snapshot-transfer-type";

/// The ARN an EBS snapshot event names the snapshot `snapshot_id` by: these events carry the
/// Region in the field an ARN carries the account in and leave the Region field empty.
fn snapshot_event_arn(snapshot_id: &str) -> String {
    format!("arn:aws:ec2::{REGION}:snapshot/{snapshot_id}")
}

/// Whether `event` names `snapshot_arn` in its `resources`.
fn names_snapshot(event: &Value, snapshot_arn: &str) -> bool {
    resources(event).iter().any(|named| named == snapshot_arn)
}

/// One row: the snapshot whose event is read, the completion duration its action asked for and
/// the transfer type both the event and the API must report for it.
struct Row {
    case: &'static str,
    /// The completion duration the copy asked for in minutes, and `None` for an action that
    /// asked for none — the `createSnapshot` row asks for none and is no copy either.
    completion_duration: Option<&'static str>,
    /// The id of the snapshot the row is about, filled in once the action has been made.
    snapshot_id: String,
    /// The request id the action's own answer reported, which the event must name the call by.
    answered_id: String,
    /// The transfer type the event's `detail` must carry.
    transfer_type: &'static str,
}

/// THE RULE over the transfer types a snapshot can be published with.
#[tokio::test]
async fn every_snapshot_outcome_publishes_the_transfer_type_of_its_snapshot() {
    let case = "the snapshot transfer types";
    let router = emulator();
    let url = watched_queue(&router, case, WATCHER, SNAPSHOT_NOTIFICATION).await;

    // The source every copy below is made from: a snapshot of a volume of the account, which
    // is itself a snapshot that is no copy.
    let created = ec2_ok(
        &router,
        case,
        "CreateVolume",
        &[p("AvailabilityZone", ZONE), p("Size", "4")],
    )
    .await;
    let volume_id = element(&created, "volumeId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateVolume reports a volumeId, got {created}"));
    let body = ec2_ok(
        &router,
        case,
        "CreateSnapshot",
        &[p("VolumeId", volume_id.clone())],
    )
    .await;
    let source = element(&body, "snapshotId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateSnapshot reports its snapshot, got {body}"));
    let source_answered_id = element(&body, "requestId").unwrap_or_else(|| {
        panic!("case {case:?}: the CreateSnapshot answer reports its request, got {body}")
    });

    let mut rows = vec![Row {
        case: "a snapshot that is no copy",
        completion_duration: None,
        snapshot_id: source.clone(),
        answered_id: source_answered_id,
        transfer_type: STANDARD,
    }];
    for (row_case, completion_duration, transfer_type) in [
        ("a copy that asked for no completion duration", None, STANDARD),
        (
            "a copy at the smallest completion duration",
            Some("15"),
            TIME_BASED,
        ),
        (
            "a copy at a whole increment between the bounds",
            Some("720"),
            TIME_BASED,
        ),
        (
            "a copy at the largest completion duration",
            Some("2880"),
            TIME_BASED,
        ),
    ] {
        let mut params = vec![
            p("SourceSnapshotId", source.clone()),
            p("SourceRegion", REGION),
        ];
        if let Some(minutes) = completion_duration {
            params.push(p("CompletionDurationMinutes", minutes));
        }
        let body = ec2_ok(&router, row_case, "CopySnapshot", &params).await;
        let copy_id = element(&body, "snapshotId").unwrap_or_else(|| {
            panic!("case {row_case:?}: CopySnapshot reports its copy, got {body}")
        });
        let answered_id = element(&body, "requestId").unwrap_or_else(|| {
            panic!("case {row_case:?}: the CopySnapshot answer reports its request, got {body}")
        });
        rows.push(Row {
            case: row_case,
            completion_duration,
            snapshot_id: copy_id,
            answered_id,
            transfer_type,
        });
    }

    // Every event the rule delivers, looked for until each row's own outcome is among them
    // rather than waited out, so the answer is the one the service published however fast the
    // host runs.
    let deadline = Instant::now() + DELIVERY_BUDGET;
    let mut delivered: Vec<Value> = Vec::new();
    loop {
        delivered.extend(drain(&router, case, &url).await);
        let all_arrived = rows.iter().all(|row| {
            delivered
                .iter()
                .any(|event| names_snapshot(event, &snapshot_event_arn(&row.snapshot_id)))
        });
        if all_arrived {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: an outcome must be delivered for every snapshot, got {delivered:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    for row in &rows {
        let row_case = row.case;
        let arn = snapshot_event_arn(&row.snapshot_id);
        let mine: Vec<&Value> = delivered
            .iter()
            .filter(|event| names_snapshot(event, &arn))
            .collect();
        assert_eq!(
            mine.len(),
            1,
            "case {row_case:?}: exactly one outcome is published for {arn}, got {mine:?}"
        );
        let event = mine[0];
        assert_envelope(row_case, SNAPSHOT_NOTIFICATION, event);
        let published = event["detail"]["transferType"].as_str();
        assert_eq!(
            published,
            Some(row.transfer_type),
            "case {row_case:?}: a snapshot whose completion duration was {:?} is published with \
             the transferType {:?}, got {published:?} in {event}",
            row.completion_duration,
            row.transfer_type
        );

        // And the event names the CALL it is the outcome of by the id that call's own answer
        // reported, so a consumer pairs the event with the response it holds.
        let named = event["detail"]["request-id"].as_str();
        assert_eq!(
            named,
            Some(row.answered_id.as_str()),
            "case {row_case:?}: the outcome names the call by the id its answer reported {:?}, \
             got {named:?} in {event}",
            row.answered_id
        );

        // The event and the API agree: the transfer type the outcome published is the one a
        // later read of the snapshot reports, so nothing is published that the service does
        // not stand by.
        let described = ec2_ok(
            &router,
            row_case,
            "DescribeSnapshots",
            &[p("SnapshotId.1", row.snapshot_id.clone())],
        )
        .await;
        let reported = element(&described, "transferType");
        assert_eq!(
            reported.as_deref(),
            Some(row.transfer_type),
            "case {row_case:?}: DescribeSnapshots must report the transferType {:?} for {}, got \
             {reported:?} in {described}",
            row.transfer_type,
            row.snapshot_id
        );
    }
}
