// SPDX-License-Identifier: CC0-1.0

//! The snapshot-export ESTATE a CloudFormation stack deploys, and the export it exists to run.
//!
//! RULE: **a stack that declares the resources a snapshot export needs — a destination bucket,
//! an IAM role the export principal may assume, a KMS key and a DB instance — reaches a
//! TERMINAL status with every declared output resolved, and each resource it reports created is
//! one the service that OWNS it holds and reports READY, so the work that follows the deploy is
//! reachable: a manual snapshot of that instance leaves `creating` for `available` carrying its
//! own ARN, and `StartExportTask` against it is DECIDED on the call — a destination the object
//! store holds no bucket under is refused with the modelled `InvalidS3BucketFault` (HTTP 400)
//! and records no task at all, while the same export to the bucket the stack created is
//! accepted at a non-terminal status and reaches a terminal one that is not `FAILED`.** No step
//! of that chain may leave a client polling: a stack, a snapshot or a task that never settles
//! gives a caller nothing to branch on.
//!
//! Only a cross-service suite can pin this: the chain is served by five services over ONE
//! engine, exactly as `core/router/src/lib.rs` mounts them — CloudFormation deploys the estate
//! and publishes its outputs, Amazon S3 owns the destination bucket, IAM the export role, AWS
//! KMS the key the exported data is encrypted under, and Amazon RDS the DB instance, its
//! snapshot and the export task.
//!
//! The rows differ along what the rule generalises over: WHICH destination the export names, and
//! what the OBJECT STORE holds under that name when the call is made — two well-formed names of
//! different form and length the store holds nothing under, the bucket the stack itself created,
//! which is the control that must be accepted, and a bucket the stack created and the client then
//! DELETED, which is refused again: the verdict follows what the service that owns buckets holds
//! at the instant of the call, not what the stack once created and not what the export role is
//! granted on, since the role this estate declares is granted on that destination too. Each
//! refusal asserts the sentence the fault carries, built here from the name the REQUEST named
//! rather than from any one run's value.
//!
//! Every wait is on the CONDITION the next step needs. The two waits a CLIENT of this chain also
//! makes — the snapshot's and the export task's — are looked at the way that client looks at
//! them: on an interval of its own, and only as many times as the rule allows
//! ([`READ_INTERVAL`], [`READS_ALLOWED`]), because each step of this chain is carried to its
//! settled state by the CLOCK rather than by its reader and so costs a polling client ONE
//! interval, whatever that interval is. That bound is what a chain of polled steps spends a
//! client's whole budget on, so this suite states it rather than leaving it to a poll of
//! milliseconds no client makes. (The STACK's own read bound is already stated by
//! [`crate::cloudformation_rds_stack_settles_without_being_read`], so the deploy here is the
//! shared one.)

use std::time::Duration;

use bytes::Bytes;
use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

// The assembled emulator, the Amazon RDS wire and the "it was served" reader this crate already
// writes once for its RDS export suites, reused rather than copied.
use crate::cfn_custom_resource_rds_export_settles::{
    emulator, params, rds, served, TERMINAL_EXPORT_STATUSES,
};
// The deploy that asserts its own acceptance and polls for a status no longer in flight, and the
// Region and account every call here is made in.
use crate::cloudformation_completed_stack_output_values::{
    authorization, completed_stack, dispatch, Answered, ACCOUNT, REGION,
};
use crate::query_wire::{element, opt_element, outputs_of, unescape};

/// How far apart the reads a CLIENT of this chain makes are, and how many reads of ONE step the
/// rule allows it.
///
/// This is the bound the suite states tightly; every other deadline it waits on is generous. The
/// first read has to find a step that has just been started still running, and the NEXT one has
/// to find it settled, so two is the whole allowance. The interval is an order of magnitude wider
/// than any span this emulator puts between the statuses of this chain, so what the count
/// measures is whether a step is carried by the clock — not how fast the host is.
const READ_INTERVAL: Duration = Duration::from_secs(5);
const READS_ALLOWED: usize = 2;

/// The stack the estate is deployed as.
const STACK: &str = "rds-export-estate";

/// The bucket the stack creates, which is the destination the control export writes to.
const GOOD_BUCKET: &str = "rds-export-estate-destination";

/// A SECOND bucket the stack creates, which the export role is granted on exactly as it is on
/// [`GOOD_BUCKET`] and which no export below writes to: the row that takes it OUT of the object
/// store again reads the destination verdict for a name the stack really created.
const SPARE_BUCKET: &str = "rds-export-estate-spare-destination";

/// The export role the stack creates.
const EXPORT_ROLE: &str = "rds-export-estate-role";

/// The DB instance the stack creates, whose snapshot every export below reads.
const INSTANCE: &str = "rds-export-estate-instance";

/// The manual snapshot of [`INSTANCE`] the exports read.
const SNAPSHOT: &str = "rds-export-estate-snapshot";

/// The master user the declared DB instance is created with, and its password — test
/// credentials, and the only place in this suite they appear.
const MASTER_USER: &str = "estateadmin";
pub(crate) const MASTER_PASSWORD: &str = "estate-Secret-99";

/// `ExportTask$Status` — the status an accepted export is reported at before it is running.
const STARTING: &str = "STARTING";

/// The statuses an export that has been accepted can be reported at while it is still running,
/// which is what the start call itself may answer: a client that polls one of these is polling
/// a task that is on its way.
const RUNNING_EXPORT_STATUSES: [&str; 2] = [STARTING, "IN_PROGRESS"];

/// `ExportTask$Status` — the terminal status an export that did not finish its work carries.
const FAILED: &str = "FAILED";

/// One row: the destination an export names, and what the service must answer for it.
struct Row {
    case: &'static str,
    /// The export task's own identifier, so each row is a task of its own.
    task: &'static str,
    /// The destination bucket, as the request names it.
    bucket: &'static str,
    /// Whether the object store HOLDS a bucket of that name — the stack's own destination.
    held: bool,
    /// Whether `KmsKeyId` names the stack's key by its bare key ID rather than by its ARN: "the
    /// Amazon Web Services KMS key identifier is the key ARN, key ID, alias ARN, or alias name
    /// for the KMS key" (`StartExportTask$KmsKeyId`), so ONE key has more than one spelling and
    /// the destination's verdict is about the destination rather than about how the request
    /// spelled the key.
    key_by_id: bool,
    /// Whether the row takes the destination OUT of the object store before the export names it:
    /// a bucket the stack really created, and that the export role really is granted on, which
    /// the service that owns buckets no longer holds when the call is made.
    deleted_first: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a destination the object store holds nothing under",
        task: "rds-export-estate-absent",
        bucket: "rds-export-estate-no-such-bucket",
        held: false,
        key_by_id: false,
        deleted_first: false,
    },
    Row {
        // Another absent destination, of a different form and length: the refusal is about the
        // destination not being there, not about one particular name.
        case: "a second absent destination, named differently",
        task: "rds-export-estate-absent-two",
        bucket: "exports.elsewhere-99",
        held: false,
        key_by_id: false,
        deleted_first: false,
    },
    Row {
        // The same refusal with the key spelled the other way the model admits: a key that
        // resolves is no fault of the export, so the destination is still what the answer is
        // about.
        case: "an absent destination, with the key named by its key ID",
        task: "rds-export-estate-absent-by-key-id",
        bucket: "rds-export-estate-nor-this-one",
        held: false,
        key_by_id: true,
        deleted_first: false,
    },
    Row {
        case: "the destination the stack itself created",
        task: "rds-export-estate-held",
        bucket: GOOD_BUCKET,
        held: true,
        key_by_id: false,
        deleted_first: false,
    },
    Row {
        case: "the destination the stack created, with the key named by its key ID",
        task: "rds-export-estate-held-by-key-id",
        bucket: GOOD_BUCKET,
        held: true,
        key_by_id: true,
        deleted_first: false,
    },
    Row {
        // The destination the stack created and the client then took away: the export role is
        // granted on it exactly as it is on the control above, so what the refusal is about is
        // the object store's holdings at the instant of the call.
        case: "a destination the stack created and the client deleted",
        task: "rds-export-estate-deleted",
        bucket: SPARE_BUCKET,
        held: false,
        key_by_id: false,
        deleted_first: true,
    },
];

/// One request on Amazon S3's REST surface, path-style: the object store is asked about its own
/// holdings through the service that OWNS them.
async fn s3(router: &MultiServiceRouter, method: &str, path: &str) -> Answered {
    dispatch(
        router,
        method,
        &format!("s3.{REGION}.amazonaws.com"),
        path,
        &[("authorization", &authorization("s3"))],
        Bytes::new(),
    )
    .await
}

/// Take `bucket` out of the object store, and confirm the service that owns it no longer holds
/// it.
///
/// `DeleteBucket` "deletes the S3 bucket" and answers 204 for one it emptied of nothing, and a
/// `HeadBucket` naming a bucket that is not there answers 404 — which is the state of the object
/// store the export that follows is decided against.
async fn delete_bucket(router: &MultiServiceRouter, case: &str, bucket: &str) {
    let deleted = s3(router, "DELETE", &format!("/{bucket}")).await;
    assert_eq!(
        deleted.status,
        204,
        "case {case:?}: DeleteBucket({bucket:?}) must leave the object store holding nothing \
         under it, got HTTP {} with {}",
        deleted.status,
        deleted.text()
    );
    let read = s3(router, "HEAD", &format!("/{bucket}")).await;
    assert_eq!(
        read.status,
        404,
        "case {case:?}: expected Amazon S3 to report {bucket:?} gone once it was deleted, got \
         HTTP {}",
        read.status
    );
}

/// Read the Amazon RDS `action` the way a CLIENT with an interval of its own reads it: once
/// straight away, then again every [`READ_INTERVAL`] until `tag` leaves the statuses the step is
/// still `running` at — for at most [`READS_ALLOWED`] reads, which is the bound under test.
///
/// Answers the last body read and how many reads it cost, so the caller states what it expected
/// of the step in terms of the status itself.
async fn polled_until(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    call_params: &[(&str, String)],
    tag: &str,
    running: &[&str],
) -> (String, usize) {
    let mut reads = 0usize;
    loop {
        let body = served(case, rds(router, action, call_params).await);
        reads += 1;
        if !running.contains(&element(&body, tag).as_str()) || reads >= READS_ALLOWED {
            return (body, reads);
        }
        tokio::time::sleep(READ_INTERVAL).await;
    }
}

/// The sentence Amazon RDS refuses an export whose destination it cannot find with, built from
/// the name the REQUEST carried: the two sentences are fixed and the bucket name is the only
/// part that varies.
///
/// `pub(crate)` because the fault's WORDING is a requirement, and a second copy of it in this
/// target is a second place a wording fix has to reach: the sibling suite that asserts the same
/// refusal against the STARTED binary —
/// [`crate::cfn_rds_export_estate_on_a_started_emulator`] — builds the sentence from here.
pub(crate) fn invalid_bucket_sentence(bucket: &str) -> String {
    format!(
        "The S3 bucket {bucket} isn't valid. Either it isn't located in the current AWS Region \
         or it doesn't exist."
    )
}

/// The estate's template: the resources an export needs, and the outputs a deploy reads the
/// identities of what it created from.
///
/// Also what `crate::cfn_rds_export_estate_on_a_started_emulator` deploys: that suite differs
/// from this one along the EMULATOR the estate is deployed through — the built binary, in its
/// own process, with request authentication on — so the declaration itself is this one, shared
/// rather than copied.
pub(crate) fn template() -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Parameters": {
            "RoleName": {"Type": "String"},
            "GoodBucketName": {"Type": "String"},
            "SpareBucketName": {"Type": "String"},
            "DbInstanceId": {"Type": "String"},
            "MasterUserPassword": {"Type": "String", "NoEcho": true},
        },
        "Resources": {
            "GoodBucket": {
                "Type": "AWS::S3::Bucket",
                "Properties": {"BucketName": {"Ref": "GoodBucketName"}},
            },
            "SpareBucket": {
                "Type": "AWS::S3::Bucket",
                "Properties": {"BucketName": {"Ref": "SpareBucketName"}},
            },
            "ExportRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": {"Ref": "RoleName"},
                    // The principal that performs a snapshot export, which is the only one
                    // that can assume an export role.
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Service": "export.rds.amazonaws.com"},
                            "Action": "sts:AssumeRole",
                        }],
                    },
                    // The actions "to allow the transfer of files from Amazon RDS or Amazon
                    // Aurora to an S3 bucket" (`StartExportTask$IamRoleArn`), on the buckets
                    // this stack creates and the objects in them — BOTH of them, so a
                    // destination of this estate that the object store no longer holds is one
                    // the role is granted on.
                    "Policies": [{
                        "PolicyName": "export-to-s3",
                        "PolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [{
                                "Effect": "Allow",
                                "Action": [
                                    "s3:PutObject*",
                                    "s3:GetObject*",
                                    "s3:ListBucket",
                                    "s3:DeleteObject*",
                                    "s3:GetBucketLocation",
                                ],
                                "Resource": [
                                    {"Fn::Sub": "arn:aws:s3:::${GoodBucketName}"},
                                    {"Fn::Sub": "arn:aws:s3:::${GoodBucketName}/*"},
                                    {"Fn::Sub": "arn:aws:s3:::${SpareBucketName}"},
                                    {"Fn::Sub": "arn:aws:s3:::${SpareBucketName}/*"},
                                ],
                            }],
                        },
                    }],
                },
            },
            "ExportKmsKey": {
                "Type": "AWS::KMS::Key",
                "Properties": {
                    "Description": "the export's own key",
                    // The account's own root, and the two operations the caller of an export
                    // "must be authorized to run" on the key (`StartExportTask$KmsKeyId`)
                    // granted to the export role itself.
                    "KeyPolicy": {
                        "Version": "2012-10-17",
                        "Statement": [
                            {
                                "Effect": "Allow",
                                "Principal": {"AWS": format!("arn:aws:iam::{ACCOUNT}:root")},
                                "Action": "kms:*",
                                "Resource": "*",
                            },
                            {
                                "Effect": "Allow",
                                "Principal": {"AWS": {"Fn::GetAtt": ["ExportRole", "Arn"]}},
                                "Action": ["kms:CreateGrant", "kms:DescribeKey"],
                                "Resource": "*",
                            },
                        ],
                    },
                },
            },
            "DbInstance": {
                "Type": "AWS::RDS::DBInstance",
                "Properties": {
                    "DBInstanceIdentifier": {"Ref": "DbInstanceId"},
                    "Engine": "postgres",
                    "DBInstanceClass": "db.t3.micro",
                    "AllocatedStorage": "20",
                    "MasterUsername": MASTER_USER,
                    "MasterUserPassword": {"Ref": "MasterUserPassword"},
                    "BackupRetentionPeriod": 0,
                    "PubliclyAccessible": false,
                },
            },
        },
        "Outputs": {
            "ExportRoleArn": {"Value": {"Fn::GetAtt": ["ExportRole", "Arn"]}},
            "ExportKmsKeyArn": {"Value": {"Fn::GetAtt": ["ExportKmsKey", "Arn"]}},
            "GoodBucketName": {"Value": {"Ref": "GoodBucket"}},
            "SpareBucketName": {"Value": {"Ref": "SpareBucket"}},
            "DbInstanceId": {"Value": {"Ref": "DbInstance"}},
        },
    })
    .to_string()
}

#[tokio::test]
async fn a_deployed_export_estate_settles_and_its_snapshot_export_is_decided_on_the_call() {
    let case = "the deployed export estate";
    let router = emulator();

    // ---- the estate: the stack settles at CREATE_COMPLETE and publishes what it created ----
    let described = completed_stack(
        &router,
        case,
        STACK,
        &template(),
        &[
            ("RoleName", EXPORT_ROLE),
            ("GoodBucketName", GOOD_BUCKET),
            ("SpareBucketName", SPARE_BUCKET),
            ("DbInstanceId", INSTANCE),
            ("MasterUserPassword", MASTER_PASSWORD),
        ],
    )
    .await;
    let outputs = outputs_of(&described);
    for (key, expected) in [
        (
            "ExportRoleArn",
            format!("arn:aws:iam::{ACCOUNT}:role/{EXPORT_ROLE}"),
        ),
        ("GoodBucketName", GOOD_BUCKET.to_string()),
        ("SpareBucketName", SPARE_BUCKET.to_string()),
        ("DbInstanceId", INSTANCE.to_string()),
    ] {
        assert_eq!(
            outputs.get(key).map(String::as_str),
            Some(expected.as_str()),
            "case {case:?}: expected the stack to publish {key} as {expected:?}, got \
             {outputs:?} in {described}"
        );
    }
    let key_arn = outputs
        .get("ExportKmsKeyArn")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the stack publishes its key, got {outputs:?}"));
    assert!(
        key_arn.starts_with(&format!("arn:aws:kms:{REGION}:{ACCOUNT}:key/")),
        "case {case:?}: expected the key ARN AWS KMS minted, got {key_arn:?}"
    );
    let role_arn = outputs.get("ExportRoleArn").cloned().unwrap_or_default();
    // The key's own ID, as the ARN AWS KMS minted names it: the second spelling of ONE key, taken
    // from what the stack published rather than from any one run's value.
    let key_id = key_arn
        .split_once(":key/")
        .map(|(_, id)| id.to_string())
        .unwrap_or_default();

    // ---- the DB instance the stack reports created is READY in the service that owns it ----
    let instance = served(
        case,
        rds(
            &router,
            "DescribeDBInstances",
            &params!["DBInstanceIdentifier" => INSTANCE],
        )
        .await,
    );
    assert_eq!(
        element(&instance, "DBInstanceStatus"),
        "available",
        "case {case:?}: expected Amazon RDS to report the deployed instance available once the \
         stack reports it created, got {instance}"
    );

    // ---- the manual snapshot the exports read leaves `creating` for `available`, inside the one
    // interval a client that polls it spends ----
    served(
        case,
        rds(
            &router,
            "CreateDBSnapshot",
            &params![
                "DBInstanceIdentifier" => INSTANCE,
                "DBSnapshotIdentifier" => SNAPSHOT,
            ],
        )
        .await,
    );
    let (snapshot, snapshot_reads) = polled_until(
        &router,
        case,
        "DescribeDBSnapshots",
        &params!["DBSnapshotIdentifier" => SNAPSHOT],
        "Status",
        &["creating"],
    )
    .await;
    assert_eq!(
        element(&snapshot, "Status"),
        "available",
        "case {case:?}: expected the manual snapshot to report available within {READS_ALLOWED} \
         reads of a client that polls it, got it after {snapshot_reads} in {snapshot}"
    );
    let snapshot_arn = element(&snapshot, "DBSnapshotArn");
    assert_eq!(
        snapshot_arn,
        format!("arn:aws:rds:{REGION}:{ACCOUNT}:snapshot:{SNAPSHOT}"),
        "case {case:?}: expected the snapshot's own ARN, got {snapshot}"
    );
    assert_eq!(
        element(&snapshot, "SnapshotType"),
        "manual",
        "case {case:?}: a snapshot a client took is a manual one, got {snapshot}"
    );

    // ---- the exports: each destination decided on the call ----
    for row in ROWS {
        let Row { case, task, .. } = row;
        // The row whose destination the stack created and the client then took away: the object
        // store holds nothing under that name by the time the export names it.
        if row.deleted_first {
            delete_bucket(&router, case, row.bucket).await;
        }
        // ONE key, spelled either way the model admits.
        let key = if row.key_by_id { &key_id } else { &key_arn };
        let answered = rds(
            &router,
            "StartExportTask",
            &params![
                "ExportTaskIdentifier" => task,
                "SourceArn" => snapshot_arn,
                "S3BucketName" => row.bucket,
                "IamRoleArn" => role_arn,
                "KmsKeyId" => key,
            ],
        )
        .await;
        let body = answered.text();
        if !row.held {
            assert_eq!(
                answered.status, 400,
                "case {case:?}: expected the export to a destination nobody holds to be refused \
                 with HTTP 400, got {} with {body}",
                answered.status
            );
            assert_eq!(
                opt_element(&body, "Code").unwrap_or_default(),
                "InvalidS3BucketFault",
                "case {case:?}: expected the fault that reports a destination this export \
                 cannot be run to, got {body}"
            );
            assert_eq!(
                unescape(&opt_element(&body, "Message").unwrap_or_default()),
                invalid_bucket_sentence(row.bucket),
                "case {case:?}: expected the sentence that fault carries for the bucket the \
                 request named, got {body}"
            );
            // The refused call created NOTHING: a client that reads the identifier it tried
            // finds no task under it.
            let read = served(
                case,
                rds(
                    &router,
                    "DescribeExportTasks",
                    &params!["ExportTaskIdentifier" => task],
                )
                .await,
            );
            assert!(
                opt_element(&read, "ExportTaskIdentifier").is_none(),
                "case {case:?}: a refused export must record no task, got {read}"
            );
            continue;
        }

        let body = served(case, answered);
        let accepted = element(&body, "Status");
        assert!(
            RUNNING_EXPORT_STATUSES.contains(&accepted.as_str()),
            "case {case:?}: expected the accepted export to be reported running, got \
             {accepted:?} in {body}"
        );
        assert_eq!(
            element(&body, "S3Bucket"),
            row.bucket,
            "case {case:?}: the task reports the destination the request named, got {body}"
        );
        // And it SETTLES, inside the one interval a client that polls it spends: the status
        // leaves the running ones for a terminal one, and that one is not the failure.
        let (settled, task_reads) = polled_until(
            &router,
            case,
            "DescribeExportTasks",
            &params!["ExportTaskIdentifier" => task],
            "Status",
            &RUNNING_EXPORT_STATUSES,
        )
        .await;
        let status = element(&settled, "Status");
        assert!(
            TERMINAL_EXPORT_STATUSES.contains(&status.as_str()),
            "case {case:?}: expected the accepted export to report a terminal status within \
             {READS_ALLOWED} reads of a client that polls it, got {status:?} after {task_reads} \
             in {settled}"
        );
        assert_ne!(
            status, FAILED,
            "case {case:?}: an export to the bucket the stack created, under the role and key \
             it created, must not fail; it reported {settled}"
        );
    }
}

