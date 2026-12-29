// SPDX-License-Identifier: CC0-1.0

//! The Amazon RDS snapshot-export ESTATE whose every name comes from a template PARAMETER.
//!
//! RULE under test: **a resource is created with the value its declaration RESOLVES to, so a
//! template that reads its names from its own `Parameters` deploys the same estate an inlined one
//! does — whether the value came from the request, from the parameter's `Default`, or through
//! `Fn::Sub` rather than `Ref`, and whether or not the parameter is `NoEcho` — and the work that
//! follows the deploy is reachable: the manual snapshot of the declared instance settles and
//! `StartExportTask` is decided ON THE CALL.**
//!
//! Why it matters: every client that deploys a database estate by template parameterises it —
//! that is what a parameter is for — so a name that reaches the owning service unresolved, or a
//! `NoEcho` value masked on its way to the resource rather than only in what the stack reports,
//! leaves the deployment waiting for a resource nobody created and every call behind it (the
//! snapshot, the export, the refusal a missing destination earns) unreachable.
//!
//! The rows differ along what the rule generalises over: HOW each declaration reaches its
//! parameter — supplied by the request and read with `Ref`, taken from the parameter's own
//! `Default`, and interpolated with `Fn::Sub` — with the master password a `NoEcho` parameter in
//! every row, since that is the one value the stack must not report and must still create the
//! instance with.
//!
//! Every wait here is on the CONDITION the next step needs, looked at again until it holds or a
//! deadline far beyond this emulator's own spans passes, so a loaded host cannot decide an
//! outcome.

use std::time::{Duration, Instant};

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, member, reported_failures, router_with_engine, xml_text, xml_texts, xml_unescape,
};
use crate::stack_lifecycle::{rds, REGION};
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The `Capabilities` a create whose template names an IAM role under a name of its own has to
/// acknowledge, both of the pair a client driving such a template sends.
const IAM: &str = "CAPABILITY_IAM";
const NAMED_IAM: &str = "CAPABILITY_NAMED_IAM";

/// The master user every declared instance is created with, and the password the `NoEcho`
/// parameter carries — test credentials, and the only place in this suite they appear.
const MASTER_USER: &str = "paramadmin";
const MASTER_PASSWORD: &str = "param-Secret-99";

/// `DBSnapshot$Status` — the value a snapshot carries while it is still being taken, and the one
/// it settles on.
const SNAPSHOT_CREATING: &str = "creating";
const SNAPSHOT_AVAILABLE: &str = "available";

/// `ExportTask$Status` — the statuses an accepted export carries while it is still on its way, and
/// the terminal one an export that did not do its work carries. The values AWS documents for this
/// member are `CANCELED`, `CANCELING`, `COMPLETE`, `FAILED`, `IN_PROGRESS` and `STARTING`
/// (`smithy_query(query="shape",shape="ExportTask")`, member `Status`).
const RUNNING_EXPORT_STATUSES: [&str; 3] = ["STARTING", "IN_PROGRESS", "CANCELING"];
const EXPORT_FAILED: &str = "FAILED";

/// What Amazon RDS answers for an export whose destination it cannot find: the `httpError` of the
/// `InvalidS3BucketFault` `StartExportTask` models, and the `awsQueryError` code that fault
/// carries (`smithy_query(query="operation",operation="StartExportTask")`).
const INVALID_BUCKET_STATUS: u16 = 400;
const INVALID_BUCKET_CODE: &str = "InvalidS3BucketFault";

/// How long a wait on a condition is given, and how often it looks again. The deadline is far
/// beyond every span this emulator gives these transitions, so a loaded host cannot decide an
/// outcome; what a caller asserts is the condition, never the time it took.
const CONDITION_DEADLINE: Duration = Duration::from_secs(60);
const CONDITION_POLL: Duration = Duration::from_millis(50);

/// How a row's declarations reach the names their parameters hold.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reached {
    /// The request supplies every `ParameterValue`, and each declaration reads it with `Ref`.
    Supplied,
    /// The request supplies none of them, so each parameter's own `Default` is what the
    /// declarations resolve to.
    Defaulted,
    /// The request supplies them, and each declaration interpolates the parameter with `Fn::Sub`
    /// instead of referencing it.
    Interpolated,
}

/// One row: how the estate's names reach it.
struct Row {
    case: &'static str,
    /// The label this row's resource names are built from — letters and digits only, since a DB
    /// instance identifier "must begin with a letter; must contain only ASCII letters, digits, and
    /// hyphens; and must not end with a hyphen or contain two consecutive hyphens".
    label: &'static str,
    reached: Reached,
}

const ROWS: &[Row] = &[
    Row {
        case: "names the request supplied, read with Ref",
        label: "supplied",
        reached: Reached::Supplied,
    },
    Row {
        case: "names taken from each parameter's own Default",
        label: "defaulted",
        reached: Reached::Defaulted,
    },
    Row {
        case: "names the request supplied, interpolated with Fn::Sub",
        label: "interpolated",
        reached: Reached::Interpolated,
    },
];

/// The names one row's estate is deployed under, each derived from that row's own stack so every
/// row deploys an estate of its own.
struct Names {
    stack: String,
    bucket: String,
    role: String,
    instance: String,
    snapshot: String,
    export: String,
    absent_bucket: String,
}

impl Names {
    fn of(label: &str) -> Self {
        let stack = format!("param-estate-{label}");
        Self {
            bucket: format!("{stack}-destination"),
            role: format!("{stack}-role"),
            instance: format!("{stack}-instance"),
            snapshot: format!("{stack}-snapshot"),
            export: format!("{stack}-export"),
            absent_bucket: format!("{stack}-nowhere"),
            stack,
        }
    }
}

/// How a declaration reads the parameter `name`: by reference, or interpolated into a string.
fn parameter(reached: Reached, name: &str) -> serde_json::Value {
    if reached == Reached::Interpolated {
        json!({ "Fn::Sub": format!("${{{name}}}") })
    } else {
        json!({ "Ref": name })
    }
}

/// The whole estate, with every name a parameter of the template: the destination bucket, the key
/// the export is encrypted under, the role the export runs as, and the DB instance whose snapshot
/// is exported.
fn template(row: &Row, names: &Names) -> String {
    let reached = row.reached;
    // The `Default` each parameter carries is the row's own name, so a row that supplies no value
    // deploys the same estate a row that supplies one does.
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Parameters": {
            "RoleName": {"Type": "String", "Default": names.role},
            "GoodBucketName": {"Type": "String", "Default": names.bucket},
            "DbInstanceId": {"Type": "String", "Default": names.instance},
            "MasterUserPassword": {
                "Type": "String",
                "NoEcho": true,
                "Default": MASTER_PASSWORD,
            },
        },
        "Resources": {
            "GoodBucket": {
                "Type": "AWS::S3::Bucket",
                "Properties": {"BucketName": parameter(reached, "GoodBucketName")},
            },
            "ExportKey": {
                "Type": "AWS::KMS::Key",
                "Properties": {
                    "Description": "the export's own key",
                    "KeyPolicy": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Sid": "Default",
                            "Effect": "Allow",
                            "Principal": {"AWS": {"Fn::Sub": "arn:aws:iam::${AWS::AccountId}:root"}},
                            "Action": "kms:*",
                            "Resource": "*",
                        }],
                    },
                },
            },
            "ExportRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": parameter(reached, "RoleName"),
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Service": "export.rds.amazonaws.com"},
                            "Action": "sts:AssumeRole",
                        }],
                    },
                    "Policies": [{
                        "PolicyName": "export-to-s3",
                        "PolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [
                                {
                                    "Effect": "Allow",
                                    "Action": [
                                        "s3:PutObject*",
                                        "s3:GetObject*",
                                        "s3:ListBucket",
                                        "s3:DeleteObject*",
                                        "s3:GetBucketLocation",
                                    ],
                                    "Resource": [
                                        {"Fn::GetAtt": ["GoodBucket", "Arn"]},
                                        {"Fn::Sub": "${GoodBucket.Arn}/*"},
                                    ],
                                },
                                {
                                    "Effect": "Allow",
                                    "Action": ["kms:CreateGrant", "kms:DescribeKey"],
                                    "Resource": {"Fn::GetAtt": ["ExportKey", "Arn"]},
                                },
                            ],
                        },
                    }],
                },
            },
            "DbInstance": {
                "Type": "AWS::RDS::DBInstance",
                "Properties": {
                    "DBInstanceIdentifier": parameter(reached, "DbInstanceId"),
                    "Engine": "postgres",
                    "DBInstanceClass": "db.t3.micro",
                    "AllocatedStorage": "20",
                    "MasterUsername": MASTER_USER,
                    "MasterUserPassword": parameter(reached, "MasterUserPassword"),
                    "BackupRetentionPeriod": 0,
                    "PubliclyAccessible": false,
                },
            },
        },
        "Outputs": {
            "ExportRoleArn": {"Value": {"Fn::GetAtt": ["ExportRole", "Arn"]}},
            "ExportKmsKeyArn": {"Value": {"Fn::GetAtt": ["ExportKey", "Arn"]}},
            "GoodBucketName": {"Value": {"Ref": "GoodBucket"}},
            "DbInstanceId": {"Value": {"Ref": "DbInstance"}},
        },
    })
    .to_string()
}

/// The `CreateStack` members a row sends: the template, both capabilities a named-IAM estate is
/// acknowledged with, and the `ParameterValue`s the row supplies (none, for the defaulted row).
fn create_members(row: &Row, names: &Names) -> Vec<(String, String)> {
    let mut members = vec![
        member("StackName", &names.stack),
        member("TemplateBody", &template(row, names)),
        member("Capabilities.member.1", IAM),
        member("Capabilities.member.2", NAMED_IAM),
    ];
    if row.reached != Reached::Defaulted {
        for (index, (key, value)) in [
            ("RoleName", names.role.as_str()),
            ("GoodBucketName", names.bucket.as_str()),
            ("DbInstanceId", names.instance.as_str()),
            ("MasterUserPassword", MASTER_PASSWORD),
        ]
        .iter()
        .enumerate()
        {
            let at = index + 1;
            members.push(member(&format!("Parameters.member.{at}.ParameterKey"), key));
            members.push(member(
                &format!("Parameters.member.{at}.ParameterValue"),
                value,
            ));
        }
    }
    members
}

/// The stack's outputs, keyed by `OutputKey`.
fn outputs_of(case: &str, described: &str) -> std::collections::BTreeMap<String, String> {
    let keys = xml_texts(described, "OutputKey");
    let values = xml_texts(described, "OutputValue");
    assert_eq!(
        keys.len(),
        values.len(),
        "case {case:?}: expected one OutputValue per OutputKey {keys:?}, got {values:?}"
    );
    keys.into_iter().zip(values).collect()
}

/// Poll `stack` until it reports a status no operation is in flight in, and answer the body that
/// reported it.
async fn settled_stack(case: &str, router: &MultiServiceRouter, stack: &str) -> String {
    let giving_up_at = Instant::now() + CONDITION_DEADLINE;
    loop {
        let (code, body) = call(router, "DescribeStacks", &[member("StackName", stack)]).await;
        if code != 200 {
            // A completed deletion is a stack this service no longer reports at all, which is the
            // one answer other than a settled status that ends the wait.
            return body;
        }
        let reported = xml_text(&body, "StackStatus").unwrap_or_default();
        if !reported.is_empty() && !reported.ends_with("_IN_PROGRESS") {
            return body;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected {stack} to settle, last read {code} with {reported:?}"
        );
        tokio::time::sleep(CONDITION_POLL).await;
    }
}

/// The sentence `InvalidS3BucketFault` carries for the destination the request named — the fixed
/// text of the class with the bucket name read off the request.
fn invalid_bucket_sentence(bucket: &str) -> String {
    format!(
        "The S3 bucket {bucket} isn't valid. Either it isn't located in the current AWS Region or \
         it doesn't exist."
    )
}

/// RULE: a parameterised template deploys the estate its parameters resolve to, and the snapshot
/// export behind that estate is then decided on the call.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_parameterised_estate_deploys_the_names_its_parameters_resolve_to() {
    for row in ROWS {
        let case = row.case;
        let names = Names::of(row.label);
        let (router, _engine) = router_with_engine();

        let (code, created) = call(&router, "CreateStack", &create_members(row, &names)).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );

        let described = settled_stack(case, &router, &names.stack).await;
        let reached = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            reached,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the deploy to complete, got {reached:?} with the failures {:?}",
            reported_failures(&router, REGION, &names.stack).await
        );

        // ---- the stack publishes the identities the owning services minted for the parameters'
        // own names, and NOT the NoEcho value ----
        let outputs = outputs_of(case, &described);
        assert_eq!(
            outputs.get("GoodBucketName").map(String::as_str),
            Some(names.bucket.as_str()),
            "case {case:?}: expected the destination to carry the parameter's name, got {outputs:?}"
        );
        assert_eq!(
            outputs.get("DbInstanceId").map(String::as_str),
            Some(names.instance.as_str()),
            "case {case:?}: expected the instance to carry the parameter's name, got {outputs:?}"
        );
        let role_arn = outputs.get("ExportRoleArn").cloned().unwrap_or_default();
        assert!(
            role_arn.ends_with(&format!(":role/{}", names.role)),
            "case {case:?}: expected the role to be named by its parameter, got {role_arn:?}"
        );
        let key_arn = outputs.get("ExportKmsKeyArn").cloned().unwrap_or_default();
        assert!(
            key_arn.contains(":key/"),
            "case {case:?}: expected the key the export encrypts under, got {key_arn:?}"
        );
        assert!(
            !described.contains(MASTER_PASSWORD),
            "case {case:?}: a NoEcho parameter's value must not be reported, got {described}"
        );

        // ---- the instance the stack reports created is available in Amazon RDS, under the name
        // the parameter resolved to ----
        let (code, instance) = rds(
            &router,
            "DescribeDBInstances",
            &[("DBInstanceIdentifier", &names.instance)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected Amazon RDS to hold the deployed instance, got {code} {instance}"
        );
        assert_eq!(
            xml_text(&instance, "DBInstanceStatus").as_deref(),
            Some(SNAPSHOT_AVAILABLE),
            "case {case:?}: expected the deployed instance to be available once the stack reports \
             it created, got {instance}"
        );
        assert_eq!(
            xml_text(&instance, "MasterUsername").as_deref(),
            Some(MASTER_USER),
            "case {case:?}: expected the instance to carry the declared master user, got {instance}"
        );

        // ---- the manual snapshot the export reads settles ----
        let (code, taken) = rds(
            &router,
            "CreateDBSnapshot",
            &[
                ("DBInstanceIdentifier", &names.instance),
                ("DBSnapshotIdentifier", &names.snapshot),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateDBSnapshot must answer 200, got {code} {taken}"
        );
        let giving_up_at = Instant::now() + CONDITION_DEADLINE;
        let snapshot_arn = loop {
            let (code, body) = rds(
                &router,
                "DescribeDBSnapshots",
                &[("DBSnapshotIdentifier", &names.snapshot)],
            )
            .await;
            let reported = xml_text(&body, "Status").unwrap_or_default();
            if code == 200 && reported == SNAPSHOT_AVAILABLE {
                break xml_text(&body, "DBSnapshotArn").unwrap_or_default();
            }
            assert!(
                code == 200 && reported == SNAPSHOT_CREATING,
                "case {case:?}: expected the snapshot to be taken, got {code} with {body}"
            );
            assert!(
                Instant::now() < giving_up_at,
                "case {case:?}: expected the snapshot to settle at {SNAPSHOT_AVAILABLE:?}, last \
                 read {reported:?}"
            );
            tokio::time::sleep(CONDITION_POLL).await;
        };
        assert!(
            !snapshot_arn.is_empty(),
            "case {case:?}: expected the settled snapshot to report its ARN"
        );

        // ---- and the export is decided ON THE CALL: refused for a destination the object store
        // holds no bucket under, recording no task, and accepted for the one the stack created ----
        let (code, refused) = rds(
            &router,
            "StartExportTask",
            &[
                ("ExportTaskIdentifier", &names.export),
                ("SourceArn", &snapshot_arn),
                ("S3BucketName", &names.absent_bucket),
                ("IamRoleArn", &role_arn),
                ("KmsKeyId", &key_arn),
            ],
        )
        .await;
        assert_eq!(
            code, INVALID_BUCKET_STATUS,
            "case {case:?}: expected an export to a destination nobody holds to be refused, got \
             {code} {refused}"
        );
        assert_eq!(
            xml_text(&refused, "Code").as_deref(),
            Some(INVALID_BUCKET_CODE),
            "case {case:?}: expected the fault that reports an impossible destination, got {refused}"
        );
        assert_eq!(
            xml_text(&refused, "Message")
                .map(|message| xml_unescape(&message))
                .unwrap_or_default(),
            invalid_bucket_sentence(&names.absent_bucket),
            "case {case:?}: expected the sentence that fault carries for the bucket the request \
             named, got {refused}"
        );
        let (code, read) = rds(
            &router,
            "DescribeExportTasks",
            &[("ExportTaskIdentifier", &names.export)],
        )
        .await;
        assert!(
            code != 200 || !read.contains("<ExportTaskIdentifier>"),
            "case {case:?}: expected a refused export to record no task, got {code} with {read}"
        );

        let (code, accepted) = rds(
            &router,
            "StartExportTask",
            &[
                ("ExportTaskIdentifier", &names.export),
                ("SourceArn", &snapshot_arn),
                ("S3BucketName", &names.bucket),
                ("IamRoleArn", &role_arn),
                ("KmsKeyId", &key_arn),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the export to the bucket the stack created to be accepted, \
             got {code} {accepted}"
        );
        let started = xml_text(&accepted, "Status").unwrap_or_default();
        assert!(
            RUNNING_EXPORT_STATUSES.contains(&started.as_str()),
            "case {case:?}: expected the accepted export to be on its way, got {started:?} in \
             {accepted}"
        );
        let giving_up_at = Instant::now() + CONDITION_DEADLINE;
        loop {
            let (code, body) = rds(
                &router,
                "DescribeExportTasks",
                &[("ExportTaskIdentifier", &names.export)],
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?}: DescribeExportTasks must be served for an accepted export, got \
                 {code} {body}"
            );
            let reported = xml_text(&body, "Status").unwrap_or_default();
            assert_ne!(
                reported, EXPORT_FAILED,
                "case {case:?}: the export to the stack's own bucket must not fail, got {body}"
            );
            if !RUNNING_EXPORT_STATUSES.contains(&reported.as_str()) {
                break;
            }
            assert!(
                Instant::now() < giving_up_at,
                "case {case:?}: expected the accepted export to leave its running statuses, last \
                 read {reported:?}"
            );
            tokio::time::sleep(CONDITION_POLL).await;
        }

        // ---- and the estate can be TORN DOWN again: the delete reaches a terminal status ----
        let (code, deleted) = call(
            &router,
            "DeleteStack",
            &[member("StackName", &names.stack)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DeleteStack must be accepted, got {code} {deleted}"
        );
        let torn_down = settled_stack(case, &router, &names.stack).await;
        let reached = xml_text(&torn_down, "StackStatus").unwrap_or_default();
        assert!(
            reached.is_empty() || reached.starts_with("DELETE_"),
            "case {case:?}: expected the teardown to reach a terminal status, got {reached:?}"
        );
    }
}
