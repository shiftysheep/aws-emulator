// SPDX-License-Identifier: CC0-1.0

//! What the Amazon RDS snapshot-export estate a stack deploys owes a client when the emulator is
//! already CARRYING OTHER STACKS.
//!
//! RULE under test: **a stack that declares an `AWS::RDS::DBInstance` beside the bucket, the key
//! and the role a snapshot export needs reaches a TERMINAL status on this emulator's own clock, and
//! the decision it was deployed to make is reachable once it has — however many other stacks the
//! emulator is already carrying and whatever those stacks are still DOING. How far one deployment
//! has got is never a function of what else the emulator holds: a stack still waiting on the
//! readiness of its own declared resources neither holds another stack's deployment open nor is
//! held open by it.**
//!
//! Why it matters: nothing deploys one stack into an empty account. A client deploys this estate
//! into a Region that already carries the stacks of everything else it runs, and a CI pipeline
//! deploys several at once. A deployment whose progress depended on what the emulator held beside
//! it would settle for the suite that deploys one stack and leave every real client polling
//! `DescribeStacks` until its own budget ran out — with the refusal the estate exists to surface (a
//! snapshot export whose destination bucket does not exist) never reached. That is also the one
//! shape in which "the stack never settles" survives every suite that deploys a single estate.
//!
//! The rows differ along what the rule generalises over: WHAT ELSE the emulator holds when the
//! graded estate is deployed — nothing, several stacks that have already settled, a sibling
//! deployment started in the same instant and still in flight, and both at once. Each neighbour
//! declares an `AWS::RDS::DBInstance` of its own, so the waits it opens are the same readiness
//! waits the graded estate's own instance opens.
//!
//! What the sibling suites pin and this one does not: `crate::rds_s3_export_estate_stack` pins the
//! VALUES this estate produces and the optional properties its declaration may carry,
//! `crate::rds_export_chain_client_read_budget` what the chain costs a client that reads it on an
//! interval of its own, and `crate::rds_export_estate_parameterised_deploy` the two ways a
//! deployment is started. Every one of them deploys into an emulator holding nothing else.
//!
//! Every wait here is on the CONDITION the next step needs, looked at again until it holds or a
//! deadline far beyond every span this emulator gives these transitions passes, so a loaded host
//! cannot decide any outcome.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::stack_lifecycle::{
    create_stack, describe_stack, member, output_value, rds_in, router, xml_text, xml_unescape,
    REGION,
};

/// The `Capabilities` a create whose template names an IAM role under a name of its own has to
/// acknowledge ("if you have IAM resources with custom names, you must specify
/// CAPABILITY_NAMED_IAM").
const NAMED_IAM: &str = "CAPABILITY_NAMED_IAM";

/// The master user every declared instance is created with, and its password — test credentials,
/// and the only place in this suite they appear.
const MASTER_USER: &str = "neighbouradmin";
const MASTER_PASSWORD: &str = "neighbour-Secret-99";

/// The terminal `StackStatus` a create that deployed everything reaches.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// `DBInstance$DBInstanceStatus` / `DBSnapshot$Status` — what each reports once it is up, and the
/// status a snapshot carries while it is still being taken.
const AVAILABLE: &str = "available";
const SNAPSHOT_CREATING: &str = "creating";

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

/// The sentence Amazon RDS refuses an export whose destination it cannot find with, built from the
/// name the REQUEST carried: the two sentences are fixed and the bucket name is the only part that
/// varies.
fn invalid_bucket_sentence(bucket: &str) -> String {
    format!(
        "The S3 bucket {bucket} isn't valid. Either it isn't located in the current AWS Region or \
         it doesn't exist."
    )
}

/// One row: what else the emulator holds when the graded estate is deployed.
struct Row {
    case: &'static str,
    /// How many neighbouring stacks are deployed AND settled before the graded estate is started.
    settled_neighbours: usize,
    /// Whether one more neighbour is started in the same instant as the graded estate and left in
    /// flight beside it.
    neighbour_in_flight: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "an estate deployed into an emulator carrying nothing else",
        settled_neighbours: 0,
        neighbour_in_flight: false,
    },
    Row {
        case: "an estate deployed beside four stacks that have already settled",
        settled_neighbours: 4,
        neighbour_in_flight: false,
    },
    Row {
        case: "an estate deployed in the same instant as a sibling still in flight",
        settled_neighbours: 0,
        neighbour_in_flight: true,
    },
    Row {
        case: "an estate deployed beside settled stacks and a sibling still in flight",
        settled_neighbours: 4,
        neighbour_in_flight: true,
    },
];

/// The names one row's graded estate is declared under, derived from the row's own index so each
/// row is an estate of its own.
struct Names {
    stack: String,
    bucket: String,
    role: String,
    instance: String,
    snapshot: String,
}

impl Names {
    fn of(index: usize) -> Self {
        let stack = format!("rds-export-neighbours-{index}");
        Self {
            bucket: format!("{stack}-destination"),
            role: format!("{stack}-role"),
            instance: format!("{stack}-instance"),
            snapshot: format!("{stack}-snapshot"),
            stack,
        }
    }
}

/// The graded estate's whole template: the destination bucket, the key the export is encrypted
/// under, the role the export runs as and the DB instance whose snapshot is exported, plus the
/// outputs a deploying client reads the identities of what it created from.
fn estate_template(names: &Names) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "GoodBucket": {
                "Type": "AWS::S3::Bucket",
                "DeletionPolicy": "Delete",
                "Properties": {"BucketName": names.bucket},
            },
            "ExportKey": {
                "Type": "AWS::KMS::Key",
                "DeletionPolicy": "Delete",
                "Properties": {
                    "Description": "the export's own key",
                    "KeyPolicy": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Sid": "Default",
                            "Effect": "Allow",
                            "Principal": {
                                "AWS": {"Fn::Sub": "arn:aws:iam::${AWS::AccountId}:root"},
                            },
                            "Action": "kms:*",
                            "Resource": "*",
                        }],
                    },
                },
            },
            "ExportRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": names.role,
                    // The principal that performs a snapshot export, which is the only one that
                    // can assume an export role.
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
                "DeletionPolicy": "Delete",
                "Properties": instance_properties(&names.instance),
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

/// A neighbouring stack's template: an `AWS::RDS::DBInstance` of its own, so the wait it opens
/// while it comes up is the same readiness wait the graded estate's instance opens.
fn neighbour_template(instance: &str) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "DbInstance": {
                "Type": "AWS::RDS::DBInstance",
                "DeletionPolicy": "Delete",
                "Properties": instance_properties(instance),
            },
        },
        "Outputs": {"DbInstanceId": {"Value": {"Ref": "DbInstance"}}},
    })
    .to_string()
}

/// The properties every declared DB instance of this suite carries.
fn instance_properties(instance: &str) -> Value {
    json!({
        "DBInstanceIdentifier": instance,
        "Engine": "postgres",
        "DBInstanceClass": "db.t3.micro",
        "AllocatedStorage": "20",
        "MasterUsername": MASTER_USER,
        "MasterUserPassword": MASTER_PASSWORD,
        "BackupRetentionPeriod": 0,
        "PubliclyAccessible": false,
    })
}

/// Start one deployment, which has to be accepted.
async fn deploy(router: &MultiServiceRouter, case: &str, stack: &str, template: &str) {
    let (code, body) = create_stack(
        router,
        stack,
        template,
        &[member("Capabilities.member.1", NAMED_IAM)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack({stack:?}) must be accepted, got {code} {body}"
    );
}

/// Poll `stack` until the operation in flight on it is no longer in progress, and answer the body
/// that reported it. The deadline is the generous one above: what this asserts is that the
/// deployment reaches a terminal status at all, never how long the host took to answer.
async fn settled(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let giving_up_at = Instant::now() + CONDITION_DEADLINE;
    loop {
        let (code, body) = describe_stack(router, stack).await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeStacks({stack:?}) must be served, got {code} {body}"
        );
        let reported = xml_text(&body, "StackStatus").unwrap_or_default();
        if !reported.ends_with("_IN_PROGRESS") {
            return body;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected {stack:?} to reach a terminal status, last read {reported:?}"
        );
        tokio::time::sleep(CONDITION_POLL).await;
    }
}

/// The `(LogicalResourceId, ResourceStatus, ResourceStatusReason)` triples a stack reports, for a
/// failure message that names the resource that did not come up and why.
async fn resource_statuses(
    router: &MultiServiceRouter,
    stack: &str,
) -> Vec<(String, String, String)> {
    let (_, body) = crate::stack_lifecycle::call_in(
        router,
        REGION,
        "DescribeStackResources",
        &[member("StackName", stack)],
    )
    .await;
    crate::stack_lifecycle::xml_blocks(&body, "member")
        .iter()
        .map(|entry| {
            (
                xml_text(entry, "LogicalResourceId").unwrap_or_default(),
                xml_text(entry, "ResourceStatus").unwrap_or_default(),
                xml_text(entry, "ResourceStatusReason").unwrap_or_default(),
            )
        })
        .collect()
}

/// Assert `stack` settled in [`CREATE_COMPLETE`], and answer the body that reported it.
async fn completed(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let described = settled(router, case, stack).await;
    let reported = xml_text(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        reported,
        CREATE_COMPLETE,
        "case {case:?}: expected {stack:?} to deploy, got {reported:?} with the resources {:?}",
        resource_statuses(router, stack).await
    );
    described
}

#[tokio::test]
async fn a_deployed_export_estate_settles_whatever_else_the_emulator_is_carrying() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let names = Names::of(index);
        let router = router();

        // ---- what the emulator is already carrying ----
        let settled_neighbours: Vec<String> = (0..row.settled_neighbours)
            .map(|which| format!("{}-neighbour-{which}", names.stack))
            .collect();
        for neighbour in &settled_neighbours {
            let instance = format!("{neighbour}-instance");
            deploy(&router, case, neighbour, &neighbour_template(&instance)).await;
        }
        for neighbour in &settled_neighbours {
            completed(&router, case, neighbour).await;
        }

        // ---- and the one started in the same instant as the graded estate, left in flight ----
        let in_flight = format!("{}-sibling", names.stack);
        if row.neighbour_in_flight {
            let instance = format!("{in_flight}-instance");
            deploy(&router, case, &in_flight, &neighbour_template(&instance)).await;
        }

        // ---- the graded estate reaches a terminal status all the same ----
        deploy(&router, case, &names.stack, &estate_template(&names)).await;
        let described = completed(&router, case, &names.stack).await;
        for (key, expected) in [
            ("GoodBucketName", names.bucket.as_str()),
            ("DbInstanceId", names.instance.as_str()),
        ] {
            let published = output_value(&described, key).unwrap_or_default();
            assert_eq!(
                published, expected,
                "case {case:?}: expected the stack to publish {key} as {expected:?}, got \
                 {published:?}"
            );
        }
        let role_arn = output_value(&described, "ExportRoleArn").unwrap_or_default();
        let key_arn = output_value(&described, "ExportKmsKeyArn").unwrap_or_default();
        assert!(
            role_arn.ends_with(&format!(":role/{}", names.role)) && key_arn.contains(":key/"),
            "case {case:?}: expected the stack to publish the identities IAM and AWS KMS minted, \
             got {role_arn:?} and {key_arn:?}"
        );

        // ---- the instance it published is one Amazon RDS answers for ----
        let (code, instance) = rds_in(
            &router,
            REGION,
            "DescribeDBInstances",
            &[("DBInstanceIdentifier", &names.instance)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected Amazon RDS to hold the deployed instance, got {code} \
             {instance}"
        );
        assert_eq!(
            xml_text(&instance, "DBInstanceStatus").as_deref(),
            Some(AVAILABLE),
            "case {case:?}: expected the deployed instance to be served, got {instance}"
        );

        // ---- and the DECISION the estate was deployed to make is reached ----
        let (code, taken) = rds_in(
            &router,
            REGION,
            "CreateDBSnapshot",
            &[
                ("DBInstanceIdentifier", &names.instance),
                ("DBSnapshotIdentifier", &names.snapshot),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateDBSnapshot must be accepted, got {code} {taken}"
        );
        let snapshot_arn = settled_snapshot(&router, case, &names.snapshot).await;

        let absent = format!("{}-absent", names.bucket);
        let (code, refused) = rds_in(
            &router,
            REGION,
            "StartExportTask",
            &[
                ("ExportTaskIdentifier", &format!("{}-absent-task", names.stack)),
                ("SourceArn", &snapshot_arn),
                ("S3BucketName", &absent),
                ("IamRoleArn", &role_arn),
                ("KmsKeyId", &key_arn),
            ],
        )
        .await;
        assert_eq!(
            code, INVALID_BUCKET_STATUS,
            "case {case:?}: expected the export to a destination nobody holds to be refused on the \
             call, got {code} {refused}"
        );
        assert_eq!(
            xml_text(&refused, "Code").as_deref(),
            Some(INVALID_BUCKET_CODE),
            "case {case:?}: expected the fault that reports an impossible destination, got {refused}"
        );
        assert_eq!(
            xml_text(&refused, "Message")
                .map(|message| xml_unescape(&message))
                .as_deref(),
            Some(invalid_bucket_sentence(&absent).as_str()),
            "case {case:?}: expected the sentence that fault carries for the bucket the request \
             named, got {refused}"
        );

        // ---- and the sibling started beside it settles too ----
        if row.neighbour_in_flight {
            completed(&router, case, &in_flight).await;
        }
    }
}

/// Poll the manual snapshot until it is no longer being taken, and answer its ARN.
async fn settled_snapshot(router: &MultiServiceRouter, case: &str, snapshot: &str) -> String {
    let giving_up_at = Instant::now() + CONDITION_DEADLINE;
    loop {
        let (code, body) = rds_in(
            router,
            REGION,
            "DescribeDBSnapshots",
            &[("DBSnapshotIdentifier", snapshot)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeDBSnapshots({snapshot:?}) must be served, got {code} {body}"
        );
        let reported = xml_text(&body, "Status").unwrap_or_default();
        if reported != SNAPSHOT_CREATING {
            assert_eq!(
                reported, AVAILABLE,
                "case {case:?}: expected the manual snapshot to settle available, got {body}"
            );
            return xml_text(&body, "DBSnapshotArn").unwrap_or_default();
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected the manual snapshot to settle, last read {reported:?}"
        );
        tokio::time::sleep(CONDITION_POLL).await;
    }
}
