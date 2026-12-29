// SPDX-License-Identifier: CC0-1.0

//! Restoring and COPYING an AWS Backup recovery point of an Amazon EC2 resource produces a
//! resource Amazon EC2 itself holds.
//!
//! The rule under test: **for a protected resource whose recovery point IS a resource of the
//! service that owns it, every operation that produces something from that point produces it in
//! THAT service — a restore creates the resource the artefact holds (a volume from an EBS
//! snapshot, an instance launched from an AMI) and reports its ARN as `CreatedResourceArn`, and a
//! copy creates a SECOND artefact of the same kind, whose own ARN is the copy job's
//! `DestinationRecoveryPointArn`.** Nothing is reported as created that the owning service does
//! not hold, and the resource the backup was taken of is left exactly as it stands: a restore
//! recovers the saved resource beside the live one rather than replacing it.
//!
//! WHAT the created resource is configured as is the restore metadata: the pairs the request
//! states, and behind them the configuration the backup captured of the protected resource, which
//! is what `GetRecoveryPointRestoreMetadata` hands a client for that point. Whether the backup's
//! tags land on it is `CopySourceTagsToRestoredResource`, which is the dimension the volume rows
//! differ along.
//!
//! Two crates have to agree for that to hold (AWS Backup performs the restore and the copy,
//! Amazon EC2 holds the artefact and the resource each produces), so the suite lives here rather
//! than in either crate.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::backup_ec2_recovery_point_is_its_native_artefact::{
    artefact_id, await_instance_running, await_job_completed, backup_ok, ec2, ec2_ok, member,
    router, ACCOUNT, BACKUP_PRINCIPAL, INSTANCE_RUNNING, LAUNCH_AMI, POLL_INTERVAL,
    SETTLE_DEADLINE,
};
use crate::backup_event_rule_target_runs_its_backup_task::role;
use crate::query_wire::{block_of, element, elements, form_encode, items_of};

/// The actions the backup role is granted: the creating action of each protected-resource type
/// this suite backs up (`AWSBackupServiceRolePolicyForBackup`).
const BACKUP_ROLE_ACTIONS: &[&str] = &["ec2:CreateSnapshot", "ec2:CreateImage"];

/// The status a restore job reaches once the resource it was started for exists.
const RESTORE_COMPLETED: &str = "COMPLETED";

/// The state a copy job reaches once the copy exists.
const COPY_COMPLETED: &str = "COMPLETED";

/// The tag the SOURCE volume of each row carries, which the backup includes and a restore asked
/// to copy the backup's tags therefore puts on the volume it creates.
const SOURCE_TAG: (&str, &str) = ("origin", "source-volume");

/// The tags the backups below are taken with, which a restore copies onto the restored resource
/// when it is asked to and a copy's own artefact carries.
fn recovery_point_tags() -> Value {
    json!({ "workload": "orders", "tier": "gold" })
}

/// One row of the volume-restore rule: what the restore states, and what the volume it creates
/// must therefore be.
struct VolumeRow {
    case: &'static str,
    /// The `Metadata` the restore is started with. An empty object states nothing, so every value
    /// comes from the configuration the backup captured.
    metadata: Value,
    /// `CopySourceTagsToRestoredResource`.
    copy_source_tags: bool,
    /// The zone the restored volume must land in.
    expected_zone: &'static str,
    /// The volume type it must be created as.
    expected_type: &'static str,
}

/// THE RULE for an `EBS` recovery point: its restore creates a volume from the snapshot the point
/// IS, in the configuration the restore names.
///
/// The rows differ along what the rule generalises over: whether the restore STATES a value or
/// leaves it to the configuration the backup captured, and whether it asks for the backup's tags.
#[tokio::test]
async fn an_ebs_recovery_point_restores_a_volume_from_its_snapshot() {
    let router = router();
    let region = "us-west-2";
    let source_zone = "us-west-2a";
    let role_arn = role(
        &router,
        "ec2-restore-backup-role",
        BACKUP_PRINCIPAL,
        BACKUP_ROLE_ACTIONS,
    )
    .await;
    let rows = [
        VolumeRow {
            case: "a restore that states nothing and asks for the backup's tags",
            metadata: json!({}),
            copy_source_tags: true,
            expected_zone: source_zone,
            expected_type: "gp3",
        },
        VolumeRow {
            case: "a restore that states nothing and does not ask for them",
            metadata: json!({}),
            copy_source_tags: false,
            expected_zone: source_zone,
            expected_type: "gp3",
        },
        VolumeRow {
            case: "a restore that states another zone and another volume type",
            metadata: json!({ "availabilityZone": "us-west-2b", "volumeType": "gp2" }),
            copy_source_tags: true,
            expected_zone: "us-west-2b",
            expected_type: "gp2",
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let vault = format!("ebs-restore-{index}");
        let backed_up =
            backed_up_volume(&router, case, region, &vault, source_zone, &role_arn).await;
        let (snapshot_arn, snapshot_id) = (backed_up.point_arn, backed_up.snapshot_id);

        let started = backup_ok(
            &router,
            case,
            region,
            "PUT",
            "/restore-jobs",
            Some(json!({
                "RecoveryPointArn": &snapshot_arn,
                "ResourceType": "EBS",
                "IamRoleArn": &role_arn,
                "Metadata": row.metadata,
                "CopySourceTagsToRestoredResource": row.copy_source_tags,
            })),
        )
        .await;
        let restore_job_id = member(case, &started, "/RestoreJobId");
        let ended = await_restore_completed(&router, case, region, &restore_job_id).await;
        let created = member(case, &ended, "/CreatedResourceArn");
        let volume_id = owned_resource_id(&created, region, "volume", "vol").unwrap_or_else(|| {
            panic!(
                "case {case:?}: the restore must create a volume named \
                 arn:aws:ec2:{region}:{ACCOUNT}:volume/vol-<8-17 hex>, got {created:?}"
            )
        });

        // AMAZON EC2 HOLDS IT, and it was created from the snapshot the recovery point is.
        let described = ec2_ok(
            &router,
            case,
            region,
            "DescribeVolumes",
            &[("VolumeId.1", &volume_id)],
        )
        .await;
        for (member_name, expected) in [
            ("snapshotId", snapshot_id.as_str()),
            ("availabilityZone", row.expected_zone),
            ("volumeType", row.expected_type),
        ] {
            let reported = element(&described, member_name);
            assert_eq!(
                reported, expected,
                "case {case:?}: the restored volume's {member_name} must be {expected:?}, got \
                 {reported:?} in {described}"
            );
        }

        // THE TAGS: "if this equals True, tags included in the backup will be copied to the
        // restored resource" — and only then. What the backup INCLUDES is both the tags the
        // start put on the recovery point and the tags the protected resource itself carried.
        let carried = ec2_tags(&described);
        if row.copy_source_tags {
            for (key, value) in [("workload", "orders"), ("tier", "gold"), SOURCE_TAG] {
                assert_eq!(
                    carried.get(key).map(String::as_str),
                    Some(value),
                    "case {case:?}: the restored volume must carry the backup's tag {key:?}, got \
                     {carried:?}"
                );
            }
        } else {
            assert!(
                carried.is_empty(),
                "case {case:?}: a restore that did not ask for the backup's tags must copy none, \
                 got {carried:?}"
            );
        }

        // And the snapshot the restore read is still there: a restore consumes nothing.
        assert!(
            ec2_holds(&router, region, "DescribeSnapshots", "SnapshotId.1", &snapshot_id).await,
            "case {case:?}: the snapshot the restore read must still be held by Amazon EC2"
        );
    }
}

/// THE RULE for an `EC2` recovery point: its restore LAUNCHES an instance from the AMI the point
/// IS, beside the instance the backup was taken of, in the type the restore names.
#[tokio::test]
async fn an_ec2_recovery_point_restores_an_instance_from_its_image() {
    let case = "an instance restore";
    let router = router();
    let region = "us-west-2";
    let role_arn = role(
        &router,
        "ec2-instance-restore-role",
        BACKUP_PRINCIPAL,
        BACKUP_ROLE_ACTIONS,
    )
    .await;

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
    let source_instance = element(&launched, "instanceId");
    await_instance_running(&router, case, region, &source_instance).await;

    let vault = "ec2-instance-restore";
    backup_ok(
        &router,
        case,
        region,
        "PUT",
        &format!("/backup-vaults/{vault}"),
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
            "BackupVaultName": vault,
            "ResourceArn": format!("arn:aws:ec2:{region}:{ACCOUNT}:instance/{source_instance}"),
            "IamRoleArn": &role_arn,
            "RecoveryPointTags": recovery_point_tags(),
        })),
    )
    .await;
    let backup_job_id = member(case, &started, "/BackupJobId");
    await_job_completed(&router, case, region, &backup_job_id).await;
    let image_arn = member(case, &started, "/RecoveryPointArn");
    let image_id = artefact_id(&image_arn, region, "image", "ami").unwrap_or_else(|| {
        panic!("case {case:?}: the backup's recovery point must be an AMI, got {image_arn:?}")
    });

    // THE RESTORE: an instance of the type the metadata names, launched from that image.
    let started = backup_ok(
        &router,
        case,
        region,
        "PUT",
        "/restore-jobs",
        Some(json!({
            "RecoveryPointArn": &image_arn,
            "ResourceType": "EC2",
            "IamRoleArn": &role_arn,
            "Metadata": { "InstanceType": "t3.small" },
            "CopySourceTagsToRestoredResource": true,
        })),
    )
    .await;
    let restore_job_id = member(case, &started, "/RestoreJobId");
    let ended = await_restore_completed(&router, case, region, &restore_job_id).await;
    let created = member(case, &ended, "/CreatedResourceArn");
    let restored_instance =
        owned_resource_id(&created, region, "instance", "i").unwrap_or_else(|| {
            panic!(
                "case {case:?}: the restore must launch an instance named \
                 arn:aws:ec2:{region}:{ACCOUNT}:instance/i-<8-17 hex>, got {created:?}"
            )
        });
    assert_ne!(
        restored_instance, source_instance,
        "case {case:?}: the restore must launch a SECOND instance, not report the source"
    );

    // Amazon EC2 holds it, it came up from the backup's image and in the type the restore named,
    // and it eventually runs.
    let described = ec2_ok(
        &router,
        case,
        region,
        "DescribeInstances",
        &[("InstanceId.1", &restored_instance)],
    )
    .await;
    for (member_name, expected) in [("imageId", image_id.as_str()), ("instanceType", "t3.small")] {
        let reported = element(&described, member_name);
        assert_eq!(
            reported, expected,
            "case {case:?}: the restored instance's {member_name} must be {expected:?}, got \
             {reported:?} in {described}"
        );
    }
    await_instance_running(&router, case, region, &restored_instance).await;

    // And the instance the backup was taken of is untouched: the restore stood a resource up
    // beside it rather than replacing it.
    let source = ec2_ok(
        &router,
        case,
        region,
        "DescribeInstances",
        &[("InstanceId.1", &source_instance)],
    )
    .await;
    let state = block_of(&source, "instanceState").unwrap_or_default();
    assert!(
        elements(state, "name")
            .iter()
            .any(|name| name == INSTANCE_RUNNING),
        "case {case:?}: the instance the backup was taken of must still be running, got {source}"
    );
}

/// THE RULE for a COPY of an `EBS` recovery point: it mints a SECOND EBS snapshot, carrying the
/// recovery point's tags, and the copy job's `DestinationRecoveryPointArn` is that snapshot's own
/// ARN — so deleting the copy removes only the copy's snapshot.
#[tokio::test]
async fn a_copy_of_an_ebs_recovery_point_mints_an_independent_snapshot() {
    let case = "a copy into another vault";
    let router = router();
    let region = "us-west-2";
    let role_arn = role(
        &router,
        "ec2-copy-backup-role",
        BACKUP_PRINCIPAL,
        BACKUP_ROLE_ACTIONS,
    )
    .await;
    let source_vault = "ebs-copy-source";
    let backed_up = backed_up_volume(
        &router,
        case,
        region,
        source_vault,
        "us-west-2a",
        &role_arn,
    )
    .await;
    let (source_arn, source_snapshot, source_vault_arn) = (
        backed_up.point_arn,
        backed_up.snapshot_id,
        backed_up.vault_arn,
    );
    let destination = backup_ok(
        &router,
        case,
        region,
        "PUT",
        "/backup-vaults/ebs-copy-destination",
        Some(json!({})),
    )
    .await;
    let destination_arn = member(case, &destination, "/BackupVaultArn");

    let started = backup_ok(
        &router,
        case,
        region,
        "PUT",
        "/copy-jobs",
        Some(json!({
            "RecoveryPointArn": &source_arn,
            "SourceBackupVaultName": source_vault,
            "DestinationBackupVaultArn": &destination_arn,
            "IamRoleArn": &role_arn,
        })),
    )
    .await;
    let copy_job_id = member(case, &started, "/CopyJobId");
    let ended = await_copy_completed(&router, case, region, &copy_job_id).await;
    let copied_arn = member(case, &ended, "/CopyJob/DestinationRecoveryPointArn");
    let copied_snapshot = artefact_id(&copied_arn, region, "snapshot", "snap").unwrap_or_else(|| {
        panic!(
            "case {case:?}: the copy's destination recovery point must be an EC2 snapshot named \
             arn:aws:ec2:{region}::snapshot/snap-<8-17 hex>, got {copied_arn:?}"
        )
    });
    assert_ne!(
        copied_snapshot, source_snapshot,
        "case {case:?}: the copy must be a snapshot of its own, not the source's"
    );

    // Amazon EC2 holds the copy, and it carries the recovery point's tags.
    let described = ec2_ok(
        &router,
        case,
        region,
        "DescribeSnapshots",
        &[("SnapshotId.1", &copied_snapshot)],
    )
    .await;
    let carried = ec2_tags(&described);
    for (key, value) in [("workload", "orders"), ("tier", "gold")] {
        assert_eq!(
            carried.get(key).map(String::as_str),
            Some(value),
            "case {case:?}: the copy's snapshot must carry the recovery point's tag {key:?}, got \
             {carried:?}"
        );
    }

    // The copy's own recovery point names the vault the resource was ORIGINALLY backed up in,
    // and the point the backup wrote names none: only a point a copy put here was copied from
    // somewhere.
    let copied_point = backup_ok(
        &router,
        case,
        region,
        "GET",
        &format!(
            "/backup-vaults/ebs-copy-destination/recovery-points/{}",
            form_encode(&copied_arn)
        ),
        None,
    )
    .await;
    assert_eq!(
        member(case, &copied_point, "/SourceBackupVaultArn"),
        source_vault_arn,
        "case {case:?}: the copy's recovery point must name the vault it was copied from, got \
         {copied_point}"
    );
    let source_point = backup_ok(
        &router,
        case,
        region,
        "GET",
        &format!(
            "/backup-vaults/{source_vault}/recovery-points/{}",
            form_encode(&source_arn)
        ),
        None,
    )
    .await;
    assert!(
        source_point.get("SourceBackupVaultArn").is_none(),
        "case {case:?}: the point the backup wrote must name no source vault, got {source_point}"
    );

    // Deleting the COPY removes the copy's snapshot and leaves the source's: the two are
    // different resources.
    backup_ok(
        &router,
        case,
        region,
        "DELETE",
        &format!(
            "/backup-vaults/ebs-copy-destination/recovery-points/{}",
            form_encode(&copied_arn)
        ),
        None,
    )
    .await;
    assert!(
        !ec2_holds(
            &router,
            region,
            "DescribeSnapshots",
            "SnapshotId.1",
            &copied_snapshot
        )
        .await,
        "case {case:?}: Amazon EC2 must hold the copy's snapshot no more once the recovery point \
         it was is deleted"
    );
    assert!(
        ec2_holds(
            &router,
            region,
            "DescribeSnapshots",
            "SnapshotId.1",
            &source_snapshot
        )
        .await,
        "case {case:?}: the source's snapshot must survive the deletion of the copy's"
    );
}

/// What a row backed up: the recovery point's ARN, the snapshot id it names, and the ARN of the
/// vault it was backed up into.
struct BackedUpVolume {
    point_arn: String,
    snapshot_id: String,
    vault_arn: String,
}

/// Create a gp3 volume in `zone` carrying [`SOURCE_TAG`], back it up into the vault `vault` with
/// this suite's recovery-point tags, and answer what that produced.
async fn backed_up_volume(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    vault: &str,
    zone: &str,
    role_arn: &str,
) -> BackedUpVolume {
    let created = ec2_ok(
        router,
        case,
        region,
        "CreateVolume",
        &[
            ("AvailabilityZone", zone),
            ("VolumeType", "gp3"),
            ("Size", "1"),
            ("TagSpecification.1.ResourceType", "volume"),
            ("TagSpecification.1.Tag.1.Key", SOURCE_TAG.0),
            ("TagSpecification.1.Tag.1.Value", SOURCE_TAG.1),
        ],
    )
    .await;
    let volume_id = element(&created, "volumeId");
    let vault_created = backup_ok(
        router,
        case,
        region,
        "PUT",
        &format!("/backup-vaults/{vault}"),
        Some(json!({})),
    )
    .await;
    let vault_arn = member(case, &vault_created, "/BackupVaultArn");
    let started = backup_ok(
        router,
        case,
        region,
        "PUT",
        "/backup-jobs",
        Some(json!({
            "BackupVaultName": vault,
            "ResourceArn": format!("arn:aws:ec2:{region}:{ACCOUNT}:volume/{volume_id}"),
            "IamRoleArn": role_arn,
            "RecoveryPointTags": recovery_point_tags(),
        })),
    )
    .await;
    let job_id = member(case, &started, "/BackupJobId");
    await_job_completed(router, case, region, &job_id).await;
    let point_arn = member(case, &started, "/RecoveryPointArn");
    let snapshot_id = artefact_id(&point_arn, region, "snapshot", "snap").unwrap_or_else(|| {
        panic!("case {case:?}: the backup's recovery point must be a snapshot, got {point_arn:?}")
    });
    BackedUpVolume {
        point_arn,
        snapshot_id,
        vault_arn,
    }
}

/// The id a resource ARN of this ACCOUNT names, for a resource addressed as
/// `arn:aws:ec2:<region>:<account>:<resource_type>/<id prefix>-<hex>` — `None` for an ARN of any
/// other form.
///
/// The hex id widths are Amazon EC2's own, exactly as
/// [`crate::backup_ec2_recovery_point_is_its_native_artefact::artefact_id`] reads them for the
/// account-less form a snapshot and an image are addressed in; a volume and an instance carry the
/// account, which is what this reads.
///
/// `pub(crate)` for the reason the harness it sits beside is: the sibling suite that drives the
/// INSTANCE halves of these two rules ([`crate::backup_ec2_copy_and_restore`]) reads the ARN a
/// restore reports the same way, and `tests/all/main.rs` is one crate root.
pub(crate) fn owned_resource_id(
    arn: &str,
    region: &str,
    resource_type: &str,
    id_prefix: &str,
) -> Option<String> {
    let expected_prefix = format!("arn:aws:ec2:{region}:{ACCOUNT}:{resource_type}/{id_prefix}-");
    let digits = arn.strip_prefix(&expected_prefix)?;
    let well_formed = (8..=17).contains(&digits.len())
        && digits
            .chars()
            .all(|digit| digit.is_ascii_digit() || ('a'..='f').contains(&digit));
    well_formed.then(|| format!("{id_prefix}-{digits}"))
}

/// The tags Amazon EC2 reports on a resource, as the map a client reads them as.
///
/// Each pair is read from the `<item>` of the `tagSet` that carries BOTH halves, for the reason
/// `query_wire::pairs_of` records for the awsQuery shape of the same list: a tag that omitted one
/// half would misalign every pair after it.
///
/// `pub(crate)` for the reason [`owned_resource_id`] is.
pub(crate) fn ec2_tags(xml: &str) -> std::collections::BTreeMap<String, String> {
    block_of(xml, "tagSet")
        .map(|tags| {
            items_of(tags)
                .into_iter()
                .filter_map(|item| {
                    let key = elements(item, "key").into_iter().next()?;
                    let value = elements(item, "value").into_iter().next()?;
                    Some((key, value))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Whether Amazon EC2 reports the resource `resource_id` as one it holds, asked through `action`.
///
/// A read of a resource the account no longer holds is REFUSED rather than answered empty, and an
/// answer that names it is that resource being there, so both endings are this one reading.
async fn ec2_holds(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    parameter: &str,
    resource_id: &str,
) -> bool {
    let (status, text) = ec2(router, region, action, &[(parameter, resource_id)]).await;
    status == 200 && text.contains(resource_id)
}

/// Look at the restore job `restore_job_id` until AWS Backup reports it completed, and answer that
/// read: the CONDITION is what the wait ends on, and a job that ended any other way fails the case
/// at once, carrying the reason it reported.
///
/// `pub(crate)` for the reason [`owned_resource_id`] is.
pub(crate) async fn await_restore_completed(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    restore_job_id: &str,
) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let read = backup_ok(
            router,
            case,
            region,
            "GET",
            &format!("/restore-jobs/{restore_job_id}"),
            None,
        )
        .await;
        match read.get("Status").and_then(Value::as_str) {
            Some(RESTORE_COMPLETED) => return read,
            Some("FAILED" | "ABORTED") => panic!(
                "case {case:?}: the restore must create the resource, it ended instead with {read}"
            ),
            _ => {}
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the restore job {restore_job_id} must settle completed, last read \
             {read}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The same for the copy job `copy_job_id`.
pub(crate) async fn await_copy_completed(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    copy_job_id: &str,
) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let read = backup_ok(
            router,
            case,
            region,
            "GET",
            &format!("/copy-jobs/{copy_job_id}"),
            None,
        )
        .await;
        match read.pointer("/CopyJob/State").and_then(Value::as_str) {
            Some(COPY_COMPLETED) => return read,
            Some("FAILED") => panic!(
                "case {case:?}: the copy must produce its destination recovery point, it ended \
                 instead with {read}"
            ),
            _ => {}
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the copy job {copy_job_id} must settle completed, last read {read}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
