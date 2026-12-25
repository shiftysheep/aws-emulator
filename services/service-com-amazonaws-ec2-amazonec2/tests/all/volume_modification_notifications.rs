// SPDX-License-Identifier: CC0-1.0

//! The event an EBS volume's MODIFICATION is published as, end to end over the wire.
//!
//! THE RULE: a volume modification is not finished when the API answers it — the answer
//! reports a `modifying` modification — so Amazon EBS publishes the work that modification
//! does onto the account's default EventBridge bus as `source` `aws.ec2` / `detail-type`
//! `EBS Volume Notification`, naming the volume in the envelope's `resources` and carrying in
//! the event `detail` the call it is about (`modifyVolume`), the `result` the modification
//! reached once the change was in place, the `cause` of a result that failed and the id of the
//! call that asked for it — the SAME id that call's own answer reports, so a consumer pairs
//! the event with the response it holds. So automation that tracks a volume's modification
//! through events —
//! the alternative to polling `DescribeVolumesModifications` — learns of it instead of
//! polling. A call the service REFUSED started no modification and publishes nothing: the
//! event is the outcome of a modification, not of a call.
//!
//! The rows span what the rule generalises over: WHICH target the modification moves (the
//! size, the volume type, the provisioned IOPS, the provisioned throughput) and the type of
//! volume it moves it on.
//!
//! Nothing here reads this crate's own state: EventBridge and Amazon SQS are mounted BESIDE
//! Amazon EC2 on one engine, exactly as the assembled router mounts them, and every event is
//! read off the queue a real rule on the real default bus delivered it to.

use std::time::Instant;

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_event_bus::{
    DELIVERY_BUDGET, POLL_INTERVAL, assert_envelope, drain, ec2_ok, ec2_refused, emulator, p,
    resources, watched_queue,
};
use super::ec2_query::{element, elements};

/// The `detail-type`, the `detail.event` and the `detail.result` a volume modification is
/// published under, spelled out here rather than imported from the service crate, so a wrong
/// constant in the implementation cannot make this suite pass.
const VOLUME_NOTIFICATION: &str = "EBS Volume Notification";
const MODIFY_VOLUME_EVENT: &str = "modifyVolume";
const OPTIMIZING: &str = "optimizing";

/// The state a volume reports once its create has settled, which is when a modification of it
/// is asked for.
const AVAILABLE: &str = "available";

/// The zone every volume of this suite is created in.
const ZONE: &str = "us-east-1a";

/// One row: the volume a modification is made on and the target that modification moves.
struct Row {
    case: &'static str,
    /// The members the create carries beyond the zone and the size.
    create: Vec<(String, String)>,
    /// The size the volume is created with, in GiB.
    size: &'static str,
    /// The target members the modification asks for.
    target: Vec<(String, String)>,
}
/// One volume created in [`ZONE`], answering the id it was accepted under and the ARN the
/// account knows it by.
async fn create_volume(
    router: &MultiServiceRouter,
    case: &str,
    size: &str,
    extra: &[(String, String)],
) -> (String, String) {
    let mut params = vec![p("AvailabilityZone", ZONE), p("Size", size)];
    params.extend(extra.iter().cloned());
    let body = ec2_ok(router, case, "CreateVolume", &params).await;
    let volume_id = element(&body, "volumeId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateVolume reports a volumeId, got {body}"));
    let volume_arn = element(&body, "volumeArn")
        .unwrap_or_else(|| panic!("case {case:?}: CreateVolume reports a volumeArn, got {body}"));
    (volume_id, volume_arn)
}

/// Look at `volume_id` until it reports [`AVAILABLE`], so the modification below is asked for
/// of a volume whose create has settled.
async fn until_available(router: &MultiServiceRouter, case: &str, volume_id: &str) {
    let deadline = Instant::now() + DELIVERY_BUDGET;
    loop {
        let body = ec2_ok(
            router,
            case,
            "DescribeVolumes",
            &[p("VolumeId.1", volume_id)],
        )
        .await;
        if elements(&body, "status").iter().any(|got| got == AVAILABLE) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {volume_id} must reach {AVAILABLE} before it is modified, got {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Whether `event` is a modification notification naming `volume_arn`.
fn modification_of(event: &Value, volume_arn: &str) -> bool {
    event["detail"]["event"].as_str() == Some(MODIFY_VOLUME_EVENT)
        && resources(event).iter().any(|named| named == volume_arn)
}

/// THE RULE over the targets a modification can move.
#[tokio::test]
async fn every_volume_modification_publishes_one_notification_of_its_work() {
    let case = "the volume modification notifications";
    let router = emulator();
    let url = watched_queue(&router, case, "ebs-volume-modifications", VOLUME_NOTIFICATION).await;

    let rows = [
        Row {
            case: "a size increase on a gp3 volume",
            create: vec![p("VolumeType", "gp3")],
            size: "4",
            target: vec![p("Size", "8")],
        },
        Row {
            case: "a volume type change from gp2 to gp3",
            create: vec![p("VolumeType", "gp2")],
            size: "4",
            target: vec![p("VolumeType", "gp3")],
        },
        Row {
            case: "an IOPS change on an io2 volume",
            create: vec![p("VolumeType", "io2"), p("Iops", "100")],
            size: "4",
            target: vec![p("Iops", "200")],
        },
        Row {
            case: "a throughput change on a gp3 volume",
            create: vec![p("VolumeType", "gp3")],
            size: "4",
            target: vec![p("Throughput", "250")],
        },
    ];

    // Every row's volume is created and settled first, so the modifications are started
    // together and the events are read once rather than a span per row.
    let mut volumes: Vec<(String, String)> = Vec::new();
    for row in &rows {
        volumes.push(create_volume(&router, row.case, row.size, &row.create).await);
    }
    for (row, (volume_id, _)) in rows.iter().zip(&volumes) {
        until_available(&router, row.case, volume_id).await;
    }
    // The request id each row's own ModifyVolume answer reported, in row order.
    let mut answered_ids: Vec<String> = Vec::new();
    for (row, (volume_id, _)) in rows.iter().zip(&volumes) {
        let mut params = vec![p("VolumeId", volume_id.clone())];
        params.extend(row.target.iter().cloned());
        let body = ec2_ok(&router, row.case, "ModifyVolume", &params).await;
        let state = element(&body, "modificationState").unwrap_or_default();
        assert!(
            !state.is_empty(),
            "case {:?}: ModifyVolume answers the modification it started, got {body}",
            row.case
        );
        // The id the CALLER was answered under: the event the call causes names that same
        // call, so a consumer pairs the two by it.
        answered_ids.push(element(&body, "requestId").unwrap_or_else(|| {
            panic!(
                "case {:?}: the ModifyVolume answer reports the request it answers, got {body}",
                row.case
            )
        }));
    }

    // Every event the rule delivers, looked for until each row's own modification is among
    // them rather than waited out, so the answer is the one the service published however fast
    // the host runs.
    let deadline = Instant::now() + DELIVERY_BUDGET;
    let mut delivered: Vec<Value> = Vec::new();
    loop {
        delivered.extend(drain(&router, case, &url).await);
        let all_arrived = volumes
            .iter()
            .all(|(_, arn)| delivered.iter().any(|event| modification_of(event, arn)));
        if all_arrived {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: a {MODIFY_VOLUME_EVENT} notification must be delivered for every \
             modification, got {delivered:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    // The id each row's own event carried: the ids tell two modifications apart, so no two
    // rows may report the same one.
    let mut request_ids: Vec<String> = Vec::new();
    for ((row, (volume_id, volume_arn)), answered_id) in
        rows.iter().zip(&volumes).zip(&answered_ids)
    {
        let row_case = row.case;
        let mine: Vec<&Value> = delivered
            .iter()
            .filter(|event| modification_of(event, volume_arn))
            .collect();
        assert_eq!(
            mine.len(),
            1,
            "case {row_case:?}: exactly one {MODIFY_VOLUME_EVENT} notification is published for \
             {volume_arn}, got {mine:?}"
        );
        let event = mine[0];
        assert_envelope(row_case, VOLUME_NOTIFICATION, event);
        assert_eq!(
            resources(event),
            vec![volume_arn.clone()],
            "case {row_case:?}: the envelope names the one volume it is about, got {event}"
        );
        let detail = &event["detail"];
        assert_eq!(
            detail["result"].as_str(),
            Some(OPTIMIZING),
            "case {row_case:?}: the modification reports the state it reached once the change \
             was in place, got {event}"
        );
        assert_eq!(
            detail["cause"].as_str(),
            Some(""),
            "case {row_case:?}: a modification that did not fail states no cause, got {event}"
        );
        let request_id = detail["request-id"].as_str().unwrap_or_else(|| {
            panic!("case {row_case:?}: the detail carries a request-id member, got {event}")
        });
        assert!(
            ::service_common::query_error_envelope::is_request_id(request_id),
            "case {row_case:?}: expected a request id of the 8-4-4-4-12 form, got {request_id:?}"
        );
        assert_eq!(
            request_id, answered_id,
            "case {row_case:?}: the event names the ModifyVolume call it is about by the id that \
             call's answer reported, got {request_id:?} for {answered_id:?}"
        );
        assert!(
            !request_ids.contains(&request_id.to_string()),
            "case {row_case:?}: {request_id:?} was already reported for another modification, \
             got {request_ids:?}"
        );
        request_ids.push(request_id.to_string());

        // The event and the API agree: the modification the event announced is the one a later
        // read reports for the volume, so nothing is published that the service does not stand
        // by.
        let described = ec2_ok(
            &router,
            row_case,
            "DescribeVolumesModifications",
            &[p("VolumeId.1", volume_id.clone())],
        )
        .await;
        let reported = element(&described, "volumeId");
        assert_eq!(
            reported.as_deref(),
            Some(volume_id.as_str()),
            "case {row_case:?}: DescribeVolumesModifications must report the modification of \
             {volume_id}, got {described}"
        );
    }
}

/// THE RULE's other half: the event is the outcome of a MODIFICATION, not of a call — so a
/// `ModifyVolume` the service refuses publishes nothing.
///
/// The refusal and an accepted modification are started together on two volumes of the same
/// kind, and the refused volume is checked once the accepted one's event has arrived: anything
/// the refusal published would have been on the queue by then.
#[tokio::test]
async fn a_refused_modification_publishes_nothing() {
    let case = "a refused volume modification";
    let router = emulator();
    let url = watched_queue(&router, case, "ebs-volume-modification-refusals", VOLUME_NOTIFICATION)
        .await;

    let gp3 = vec![p("VolumeType", "gp3")];
    let (refused_id, refused_arn) = create_volume(&router, case, "8", &gp3).await;
    let (accepted_id, accepted_arn) = create_volume(&router, case, "8", &gp3).await;
    until_available(&router, case, &refused_id).await;
    until_available(&router, case, &accepted_id).await;

    // "The target volume size must be greater than or equal to the existing size of the
    // volume" (`ModifyVolumeRequest$Size`): this call is refused, so it starts no modification.
    let (status, body) = ec2_refused(
        &router,
        case,
        "ModifyVolume",
        &[p("VolumeId", refused_id.clone()), p("Size", "4")],
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: a size decrease is refused, got {status} with {body}"
    );
    ec2_ok(
        &router,
        case,
        "ModifyVolume",
        &[p("VolumeId", accepted_id.clone()), p("Size", "16")],
    )
    .await;

    let deadline = Instant::now() + DELIVERY_BUDGET;
    let mut delivered: Vec<Value> = Vec::new();
    loop {
        delivered.extend(drain(&router, case, &url).await);
        if delivered
            .iter()
            .any(|event| modification_of(event, &accepted_arn))
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the accepted modification of {accepted_id} must be delivered, got \
             {delivered:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    let from_refused: Vec<&Value> = delivered
        .iter()
        .filter(|event| modification_of(event, &refused_arn))
        .collect();
    assert!(
        from_refused.is_empty(),
        "case {case:?}: the refused call started no modification of {refused_id}, so it \
         publishes none, got {from_refused:?}"
    );
}
