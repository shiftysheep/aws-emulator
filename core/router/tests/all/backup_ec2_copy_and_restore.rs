// SPDX-License-Identifier: CC0-1.0

//! A COPY of an AWS Backup recovery point of an Amazon EC2 INSTANCE, and the user data a RESTORE
//! of one does not carry.
//!
//! The rule under test: **for a protected resource whose recovery point IS a resource of the
//! service that owns it, a copy of that point is an INDEPENDENT resource of the same kind — so a
//! copy of an EC2-instance backup is a second AMI, with an id of its own, which Amazon EC2 resolves
//! and the destination vault holds — and a restore of such a point LAUNCHES an instance from the
//! backup's image carrying nothing the backup captured none of**: an AMI holds the image of the
//! instance's volumes and not the data its launch supplied, so a restored instance carries none of
//! the source instance's user data while that instance keeps its own and goes on running.
//!
//! It complements [`crate::backup_ec2_restore_and_copy`], which drives the same two rules over an
//! Amazon EBS volume (the snapshot a copy mints, the volume a restore creates and the configuration
//! it is created with) and the instance restore's own configuration. The two halves THIS suite
//! covers are the ones that have no EBS counterpart: the AMI a copy of an instance backup mints,
//! and the user data an instance carries.
//!
//! Two crates have to agree for either to hold (AWS Backup owns the recovery point, the copy job
//! and the restore job; Amazon EC2 holds the instance, the image and every artefact), so the suite
//! lives here rather than in either crate, and it drives them over the one harness
//! [`crate::backup_ec2_recovery_point_is_its_native_artefact`] carries.
//!
//! Member and value source: `smithy_query(query="operation",
//! operation="StartCopyJob,DescribeCopyJob,StartRestoreJob,DescribeRestoreJob,
//! GetRecoveryPointRestoreMetadata")`.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::backup_ec2_recovery_point_is_its_native_artefact::{
    artefact_id, await_instance_running, await_job_completed, backup_ok, ec2_holds_artefact, ec2_ok,
    member, router, ACCOUNT, BACKUP_PRINCIPAL, INSTANCE_RUNNING, LAUNCH_AMI,
};
use crate::backup_ec2_restore_and_copy::{
    await_copy_completed, await_restore_completed, ec2_tags, owned_resource_id,
};
use crate::backup_event_rule_target_runs_its_backup_task::role;
use crate::query_wire::{block_of, element, elements, form_encode, opt_element};

/// The Region every call below is made in: what these two rules are about is the resource each
/// call produces, and the Region a recovery point's ARN carries is already pinned by the suite
/// this one shares its harness with.
const REGION: &str = "us-west-2";

/// The actions the backup role is granted: the creating action of the protected-resource type this
/// suite backs up (`AWSBackupServiceRolePolicyForBackup`).
const BACKUP_ROLE_ACTIONS: &[&str] = &["ec2:CreateImage"];

/// The user data the SOURCE instance is launched with, base64 as that member takes it ("the user
/// data to make available to the instance … the value is base64 encoded",
/// `RunInstancesRequest$UserData`).
const SOURCE_USER_DATA: &str = "ZWNobyBoZWxsbw==";

/// The tag the source instance carries, which the backup includes and a restore asked for the
/// backup's tags therefore puts on the instance it launches.
const SOURCE_TAG: (&str, &str) = ("origin", "source-instance");

/// The ARN a backup vault of this account is addressed by in [`REGION`] ("for example,
/// `arn:aws:backup:us-east-1:123456789012:backup-vault:aBackupVault`", the model doc for
/// `StartCopyJob$DestinationBackupVaultArn`).
fn vault_arn(name: &str) -> String {
    format!("arn:aws:backup:{REGION}:{ACCOUNT}:backup-vault:{name}")
}

/// Create the backup vault `name`.
async fn create_vault(router: &MultiServiceRouter, case: &str, name: &str) {
    backup_ok(
        router,
        case,
        REGION,
        "PUT",
        &format!("/backup-vaults/{name}"),
        Some(json!({})),
    )
    .await;
}

/// Launch one Amazon EC2 instance carrying the suite's tag and user data, wait for it to come up,
/// and answer its id.
async fn source_instance(router: &MultiServiceRouter, case: &str) -> String {
    let (tag_key, tag_value) = SOURCE_TAG;
    let launched = ec2_ok(
        router,
        case,
        REGION,
        "RunInstances",
        &[
            ("ImageId", LAUNCH_AMI),
            ("InstanceType", "t3.micro"),
            ("MinCount", "1"),
            ("MaxCount", "1"),
            ("UserData", SOURCE_USER_DATA),
            ("TagSpecification.1.ResourceType", "instance"),
            ("TagSpecification.1.Tag.1.Key", tag_key),
            ("TagSpecification.1.Tag.1.Value", tag_value),
        ],
    )
    .await;
    let instance_id = element(&launched, "instanceId");
    await_instance_running(router, case, REGION, &instance_id).await;
    instance_id
}

/// Back the instance `instance_id` up into `vault` and answer the ARN of the AMI the backup made,
/// once AWS Backup reports the job finished.
async fn backed_up_instance(
    router: &MultiServiceRouter,
    case: &str,
    vault: &str,
    instance_id: &str,
    role_arn: &str,
) -> String {
    create_vault(router, case, vault).await;
    let started = backup_ok(
        router,
        case,
        REGION,
        "PUT",
        "/backup-jobs",
        Some(json!({
            "BackupVaultName": vault,
            "ResourceArn": format!("arn:aws:ec2:{REGION}:{ACCOUNT}:instance/{instance_id}"),
            "IamRoleArn": role_arn,
        })),
    )
    .await;
    let job_id = member(case, &started, "/BackupJobId");
    let settled = await_job_completed(router, case, REGION, &job_id).await;
    member(case, &settled, "/RecoveryPointArn")
}

/// The `<instancesSet>` block Amazon EC2 reports for the instance `instance_id`, or the empty
/// string when it holds none.
async fn reported_instance(router: &MultiServiceRouter, case: &str, instance_id: &str) -> String {
    let described = ec2_ok(
        router,
        case,
        REGION,
        "DescribeInstances",
        &[("InstanceId.1", instance_id)],
    )
    .await;
    block_of(&described, "instancesSet")
        .map(ToString::to_string)
        .unwrap_or_default()
}

/// The `userData` attribute Amazon EC2 reports for `instance_id`: the base64 text its launch
/// carried, or the empty string for an instance launched with none.
async fn reported_user_data(router: &MultiServiceRouter, case: &str, instance_id: &str) -> String {
    let described = ec2_ok(
        router,
        case,
        REGION,
        "DescribeInstanceAttribute",
        &[("InstanceId", instance_id), ("Attribute", "userData")],
    )
    .await;
    block_of(&described, "userData")
        .and_then(|block| opt_element(block, "value"))
        .unwrap_or_default()
}

/// THE COPY HALF: a copy of an EC2-instance recovery point mints an INDEPENDENT AMI, which Amazon
/// EC2 resolves and the destination vault holds under that image's own ARN.
#[tokio::test]
async fn a_copy_of_an_ec2_instance_recovery_point_mints_an_independent_image() {
    let case = "a copy of an instance backup into another vault";
    let router = router();
    let role_arn = role(
        &router,
        "ec2-instance-copy-role",
        BACKUP_PRINCIPAL,
        BACKUP_ROLE_ACTIONS,
    )
    .await;
    let source_vault = "ec2-instance-copy-source";
    let destination_vault = "ec2-instance-copy-destination";
    let instance_id = source_instance(&router, case).await;
    let source_point =
        backed_up_instance(&router, case, source_vault, &instance_id, &role_arn).await;
    let source_image = artefact_id(&source_point, REGION, "image", "ami").unwrap_or_else(|| {
        panic!("case {case:?}: the recovery point must be an EC2 image, got {source_point:?}")
    });
    create_vault(&router, case, destination_vault).await;

    let started = backup_ok(
        &router,
        case,
        REGION,
        "PUT",
        "/copy-jobs",
        Some(json!({
            "RecoveryPointArn": &source_point,
            "SourceBackupVaultName": source_vault,
            "DestinationBackupVaultArn": vault_arn(destination_vault),
            "IamRoleArn": &role_arn,
        })),
    )
    .await;
    let settled = await_copy_completed(
        &router,
        case,
        REGION,
        &member(case, &started, "/CopyJobId"),
    )
    .await;

    // THE IDENTITY: the copy's own recovery point is an AMI of Amazon EC2's, with an id of its own.
    let copied_point = member(case, &settled, "/CopyJob/DestinationRecoveryPointArn");
    let copied_image = artefact_id(&copied_point, REGION, "image", "ami").unwrap_or_else(|| {
        panic!(
            "case {case:?}: the copy's recovery point must be an EC2 image named \
             arn:aws:ec2:{REGION}::image/ami-<8-17 hex>, got {copied_point:?}"
        )
    });
    assert_ne!(
        copied_image, source_image,
        "case {case:?}: the copy is an INDEPENDENT image, got the source's id back"
    );
    assert!(
        ec2_holds_artefact(&router, REGION, "ami", &copied_image).await,
        "case {case:?}: Amazon EC2 must report {copied_image:?} as a resource it holds"
    );
    // And the source's own image is still there: a copy adds a resource rather than moving one.
    assert!(
        ec2_holds_artefact(&router, REGION, "ami", &source_image).await,
        "case {case:?}: Amazon EC2 must still report the source's image {source_image:?}"
    );

    // AND AWS BACKUP HOLDS IT as the destination vault's recovery point, under that same ARN.
    let listed = backup_ok(
        &router,
        case,
        REGION,
        "GET",
        &format!("/backup-vaults/{destination_vault}/recovery-points/"),
        None,
    )
    .await;
    let held: Vec<String> = listed["RecoveryPoints"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .filter_map(|point| {
            point
                .get("RecoveryPointArn")
                .and_then(Value::as_str)
                .map(ToString::to_string)
        })
        .collect();
    assert!(
        held.contains(&copied_point),
        "case {case:?}: the destination vault's recovery points must name {copied_point:?}, got \
         {held:?}"
    );
    let described = backup_ok(
        &router,
        case,
        REGION,
        "GET",
        &format!(
            "/backup-vaults/{destination_vault}/recovery-points/{}",
            form_encode(&copied_point)
        ),
        None,
    )
    .await;
    assert_eq!(
        member(case, &described, "/RecoveryPointArn"),
        copied_point,
        "case {case:?}: the read of the copy's recovery point must report its own ARN, got \
         {described}"
    );
}

/// THE RESTORE HALF: the instance a restore launches from the backup's image carries NONE of the
/// source instance's user data, while that instance keeps its own and goes on running.
#[tokio::test]
async fn a_restored_instance_carries_none_of_the_source_instances_user_data() {
    let case = "an instance restore beside the running source";
    let router = router();
    let role_arn = role(
        &router,
        "ec2-instance-restore-user-data-role",
        BACKUP_PRINCIPAL,
        BACKUP_ROLE_ACTIONS,
    )
    .await;
    let vault = "ec2-instance-user-data";
    let instance_id = source_instance(&router, case).await;
    let point_arn = backed_up_instance(&router, case, vault, &instance_id, &role_arn).await;
    let image = artefact_id(&point_arn, REGION, "image", "ami").unwrap_or_else(|| {
        panic!("case {case:?}: the recovery point must be an EC2 image, got {point_arn:?}")
    });
    // The configuration the backup captured, handed back to the restore as a client hands it back.
    let metadata = backup_ok(
        &router,
        case,
        REGION,
        "GET",
        &format!(
            "/backup-vaults/{vault}/recovery-points/{}/restore-metadata",
            form_encode(&point_arn)
        ),
        None,
    )
    .await;
    let captured = metadata["RestoreMetadata"].clone();

    let started = backup_ok(
        &router,
        case,
        REGION,
        "PUT",
        "/restore-jobs",
        Some(json!({
            "RecoveryPointArn": &point_arn,
            "IamRoleArn": &role_arn,
            "Metadata": captured,
            "CopySourceTagsToRestoredResource": true,
        })),
    )
    .await;
    let settled = await_restore_completed(
        &router,
        case,
        REGION,
        &member(case, &started, "/RestoreJobId"),
    )
    .await;
    let created_arn = member(case, &settled, "/CreatedResourceArn");
    let restored_instance = owned_resource_id(&created_arn, REGION, "instance", "i")
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the restore must launch an instance named \
                 arn:aws:ec2:{REGION}:{ACCOUNT}:instance/i-<8-17 hex>, got {created_arn:?}"
            )
        });
    assert_ne!(
        restored_instance, instance_id,
        "case {case:?}: a restore launches an instance of its own, got the source's id back"
    );

    // It came up from the backup's image, carries the tags the backup includes, and carries NO
    // user data: an AMI holds the image of the volumes, not the data the launch supplied.
    await_instance_running(&router, case, REGION, &restored_instance).await;
    let described = reported_instance(&router, case, &restored_instance).await;
    assert_eq!(
        elements(&described, "imageId").first().map(String::as_str),
        Some(image.as_str()),
        "case {case:?}: the restored instance must run the backup's image {image}, got {described}"
    );
    let carried = ec2_tags(&described);
    let expected: BTreeMap<String, String> = [(SOURCE_TAG.0.to_string(), SOURCE_TAG.1.to_string())]
        .into_iter()
        .collect();
    assert_eq!(
        carried, expected,
        "case {case:?}: expected the restored instance to carry the backup's tags {expected:?}, \
         got {described}"
    );
    let restored_user_data = reported_user_data(&router, case, &restored_instance).await;
    assert_eq!(
        restored_user_data, "",
        "case {case:?}: a restore carries none of the source's user data, got \
         {restored_user_data:?}"
    );

    // AND THE SOURCE IS STILL RUNNING, beside it, with its own user data.
    let source_read = reported_instance(&router, case, &instance_id).await;
    assert_eq!(
        block_of(&source_read, "instanceState").map(|state| element(state, "name")),
        Some(INSTANCE_RUNNING.to_string()),
        "case {case:?}: the source instance must still be running, got {source_read}"
    );
    let source_user_data = reported_user_data(&router, case, &instance_id).await;
    assert_eq!(
        source_user_data, SOURCE_USER_DATA,
        "case {case:?}: the source instance keeps its own user data, got {source_user_data:?}"
    );
}
