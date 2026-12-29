// SPDX-License-Identifier: CC0-1.0

//! A completed AWS Backup job names an Amazon EC2 artefact that service already reports as
//! finished.
//!
//! The rule under test: **a backup job reaches its terminal `COMPLETED` state only once the
//! artefact the service that OWNS the protected resource minted for its recovery point has itself
//! reached that service's own terminal READY state — so one read taken straight after the job
//! reported `COMPLETED` finds the artefact finished and usable, with no further wait.** For the
//! two protected-resource types Amazon EC2 owns that is the artefact's `State`: an EBS snapshot's
//! `completed` with `Progress` `100%` and the `VolumeId` of the volume it was taken of, and an
//! AMI's `available`; the words are the `SnapshotState` and `ImageState` enums' own
//! (`smithy_query(query="shape",shape="SnapshotState,ImageState")` against the Amazon EC2 model).
//! A caller that honours the job's `COMPLETED` therefore gets an artefact it can act on at once —
//! seed a volume from the snapshot, read and keep the AMI — rather than one still being written,
//! which no waiter would ever see settle if the job's terminal state did not imply it.
//!
//! Two crates have to agree for that to hold (AWS Backup settles the job, Amazon EC2 settles the
//! snapshot and the image on its own clock), so the suite lives here rather than in either crate;
//! the harness it drives both services over is the one the identity suite states
//! ([`crate::backup_ec2_recovery_point_is_its_native_artefact`]).
//!
//! The rows differ along what the rule generalises over: WHICH protected resource the backup is
//! taken of (a volume, an instance), the artefact type and terminal word that earns, the SIZE of
//! the volume behind it, and the Region the whole flow runs in. Each artefact is read exactly
//! ONCE for its state, straight after the job's first `COMPLETED` read — a second look would let a
//! state the job's own terminal state is supposed to imply settle in between, and the suite would
//! stop asserting the rule.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::backup_ec2_recovery_point_is_its_native_artefact::{
    artefact_id, await_instance_running, await_job_completed, backup_ok, ec2, ec2_ok, member,
    router, ACCOUNT, BACKUP_PRINCIPAL, LAUNCH_AMI,
};
use crate::backup_event_rule_target_runs_its_backup_task::role;
use crate::query_wire::{element, elements, opt_element};

/// The actions the backup role is granted: the creating action of each protected-resource type
/// this suite backs up (`AWSBackupServiceRolePolicyForBackup`).
const BACKUP_ROLE_ACTIONS: &[&str] = &["ec2:CreateSnapshot", "ec2:CreateImage"];

/// The id prefixes of the two artefacts, which decide which of Amazon EC2's reads resolves one.
const SNAPSHOT_ID_PREFIX: &str = "snap";
const IMAGE_ID_PREFIX: &str = "ami";

/// "The progress of the snapshot, as a percentage" (`Snapshot$Progress`) for one that holds all of
/// its source's data.
const SNAPSHOT_PROGRESS_COMPLETED: &str = "100%";

/// Which protected resource a row backs up, and so which artefact its recovery point is.
enum Protected {
    /// An Amazon EBS volume of `size` GiB created in `zone`, whose backup is an EBS snapshot.
    Volume {
        zone: &'static str,
        size: &'static str,
    },
    /// An Amazon EC2 instance, whose backup is an AMI.
    Instance,
}

/// One row: the protected resource, the Region it and its backup live in, and the artefact state
/// its recovery point must already be in when the job reports `COMPLETED`.
struct Row {
    case: &'static str,
    region: &'static str,
    vault: &'static str,
    protected: Protected,
    /// The resource type the artefact's ARN addresses it under, and the prefix its id carries.
    resource_type: &'static str,
    id_prefix: &'static str,
    /// The terminal word the owning service reports for a finished artefact of that type: the
    /// `SnapshotState` enum's `completed`, and the `ImageState` enum's `available`.
    ready_state: &'static str,
}

/// THE RULE, over the protected-resource types whose recovery point is an artefact of Amazon EC2.
#[tokio::test]
async fn a_completed_backup_job_names_a_settled_ec2_artefact() {
    let router = router();
    // The role every backup below is performed under, created where IAM holds it.
    let role_arn = role(
        &router,
        "ec2-artefact-state-backup-role",
        BACKUP_PRINCIPAL,
        BACKUP_ROLE_ACTIONS,
    )
    .await;
    let rows = [
        Row {
            case: "an Amazon EBS volume backup",
            region: "us-west-2",
            vault: "ec2-artefact-state-volumes",
            protected: Protected::Volume {
                zone: "us-west-2a",
                size: "1",
            },
            resource_type: "snapshot",
            id_prefix: SNAPSHOT_ID_PREFIX,
            ready_state: "completed",
        },
        Row {
            case: "a larger Amazon EBS volume backup in another Region",
            region: "eu-central-1",
            vault: "ec2-artefact-state-wide-volumes",
            protected: Protected::Volume {
                zone: "eu-central-1b",
                size: "12",
            },
            resource_type: "snapshot",
            id_prefix: SNAPSHOT_ID_PREFIX,
            ready_state: "completed",
        },
        Row {
            case: "an Amazon EC2 instance backup",
            region: "eu-central-1",
            vault: "ec2-artefact-state-instances",
            protected: Protected::Instance,
            resource_type: "image",
            id_prefix: IMAGE_ID_PREFIX,
            ready_state: "available",
        },
    ];

    for row in &rows {
        let case = row.case;
        let region = row.region;
        // The protected resource itself, created in the service that owns it.
        let (resource_arn, source_volume) = match &row.protected {
            Protected::Volume { zone, size } => {
                let created = ec2_ok(
                    &router,
                    case,
                    region,
                    "CreateVolume",
                    &[
                        ("AvailabilityZone", zone),
                        ("VolumeType", "gp3"),
                        ("Size", size),
                    ],
                )
                .await;
                let volume_id = element(&created, "volumeId");
                (
                    format!("arn:aws:ec2:{region}:{ACCOUNT}:volume/{volume_id}"),
                    Some(volume_id),
                )
            }
            Protected::Instance => {
                let launched = ec2_ok(
                    &router,
                    case,
                    region,
                    "RunInstances",
                    &[
                        ("ImageId", LAUNCH_AMI),
                        ("InstanceType", "t3.micro"),
                        ("MinCount", "1"),
                        ("MaxCount", "1"),
                    ],
                )
                .await;
                let instance_id = element(&launched, "instanceId");
                // An AMI is made of an instance "that is either running or stopped"
                // (`CreateImage`), so the backup is taken once the instance is up — the
                // CONDITION, looked for in a loop.
                await_instance_running(&router, case, region, &instance_id).await;
                (
                    format!("arn:aws:ec2:{region}:{ACCOUNT}:instance/{instance_id}"),
                    None,
                )
            }
        };

        // The vault the backup lands in, and the backup itself.
        backup_ok(
            &router,
            case,
            region,
            "PUT",
            &format!("/backup-vaults/{}", row.vault),
            Some(json!({})),
        )
        .await;
        let started = backup_ok(
            &router,
            case,
            region,
            "PUT",
            "/backup-jobs",
            Some(json!({
                "BackupVaultName": row.vault,
                "ResourceArn": &resource_arn,
                "IamRoleArn": &role_arn,
            })),
        )
        .await;
        let job_id = member(case, &started, "/BackupJobId");

        // The job settles, and the artefact its recovery point IS is read ONCE from here on.
        let settled = await_job_completed(&router, case, region, &job_id).await;
        let read_arn = member(case, &settled, "/RecoveryPointArn");
        let artefact = artefact_id(&read_arn, region, row.resource_type, row.id_prefix)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the recovery point must be an EC2 {} named \
                     arn:aws:ec2:{region}::{}/{}-<8-17 hex>, got {read_arn:?}",
                    row.resource_type, row.resource_type, row.id_prefix
                )
            });
        let reported = artefact_read(&router, case, region, row.id_prefix, &artefact).await;
        let states = artefact_states(&reported, row.id_prefix);
        assert_eq!(
            states,
            vec![row.ready_state.to_string()],
            "case {case:?}: the completed job's artefact {artefact:?} must be reported once, in \
             state {:?}, got {reported}",
            row.ready_state
        );

        match (&row.protected, source_volume) {
            (Protected::Volume { zone, size }, Some(volume_id)) => {
                // A finished snapshot has transferred all of its source's data and names the
                // volume it was taken of.
                assert_eq!(
                    elements(&reported, "progress"),
                    vec![SNAPSHOT_PROGRESS_COMPLETED.to_string()],
                    "case {case:?}: the finished snapshot must report all of its source \
                     transferred, got {reported}"
                );
                assert_eq!(
                    elements(&reported, "volumeId"),
                    vec![volume_id],
                    "case {case:?}: the snapshot must name the volume it was taken of, got \
                     {reported}"
                );
                assert_eq!(
                    opt_element(&reported, "volumeSize").as_deref(),
                    Some(*size),
                    "case {case:?}: the snapshot must report the size of the volume it was taken \
                     of, got {reported}"
                );
                // And it is usable as what the documented restore-by-hand path takes it for: the
                // source a volume is seeded from, which comes back carrying its data's size.
                let seeded = ec2_ok(
                    &router,
                    case,
                    region,
                    "CreateVolume",
                    &[("AvailabilityZone", zone), ("SnapshotId", &artefact)],
                )
                .await;
                assert_eq!(
                    (
                        opt_element(&seeded, "snapshotId").as_deref(),
                        opt_element(&seeded, "size").as_deref(),
                    ),
                    (Some(artefact.as_str()), Some(*size)),
                    "case {case:?}: a volume seeded from {artefact:?} must be that snapshot's \
                     data, got {seeded}"
                );
            }
            (Protected::Instance, _) => {
                // The AMI a backup made is Amazon EC2's to report and AWS Backup's to remove, so
                // that service refuses a caller's own deregistration of it — and the image is
                // still there, and still finished, afterwards: a refused call changes no state.
                let (refused_status, refused_text) =
                    ec2(&router, region, "DeregisterImage", &[("ImageId", &artefact)]).await;
                assert_eq!(
                    refused_status, 400,
                    "case {case:?}: Amazon EC2 must refuse a caller's own deregistration of \
                     {artefact:?}, got {refused_status} with {refused_text}"
                );
                let after = artefact_read(&router, case, region, row.id_prefix, &artefact).await;
                assert_eq!(
                    artefact_states(&after, row.id_prefix),
                    vec![row.ready_state.to_string()],
                    "case {case:?}: {artefact:?} must still be reported in state {:?} after the \
                     refusal, got {after}",
                    row.ready_state
                );
            }
            (Protected::Volume { .. }, None) => {
                panic!("case {case:?}: a volume row names the volume its backup was taken of")
            }
        }
    }
}

/// What the service that owns the artefact reports for it, asked through the read of the resource
/// type its id names.
async fn artefact_read(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    id_prefix: &str,
    artefact: &str,
) -> String {
    let (action, parameter) = if id_prefix == SNAPSHOT_ID_PREFIX {
        ("DescribeSnapshots", "SnapshotId.1")
    } else {
        ("DescribeImages", "ImageId.1")
    };
    ec2_ok(router, case, region, action, &[(parameter, artefact)]).await
}

/// The `State` of every artefact such a read reported, under the element name the resource type's
/// own model member carries (`Snapshot$State` is written `status`, `Image$State` `imageState`).
fn artefact_states(reported: &str, id_prefix: &str) -> Vec<String> {
    let name = if id_prefix == SNAPSHOT_ID_PREFIX {
        "status"
    } else {
        "imageState"
    };
    elements(reported, name)
}
