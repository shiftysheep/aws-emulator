// SPDX-License-Identifier: CC0-1.0

//! The Amazon RDS snapshot-export estate declared through template PARAMETERS, deployed both ways
//! a client deploys a template.
//!
//! RULE under test: **a stack whose template declares an `AWS::RDS::DBInstance` beside the bucket,
//! the key and the export role a snapshot export needs reaches a TERMINAL status and publishes its
//! Outputs however the deployment was STARTED and however its values were SUPPLIED — directly by
//! `CreateStack` or by an executed change set, with the names and the master password supplied as
//! parameters rather than written into the template — and the DB instance it publishes is one
//! Amazon RDS really holds under that identifier.**
//!
//! Why it matters: a client that deploys a database by template supplies the resource names and
//! the credentials it does not want in the document as parameters, and reaches the deployment
//! either way its tooling does — `CreateStack` for a plain create, a change set for a reviewed
//! one. A deployment that settles only for one of those shapes leaves the other polling
//! `DescribeStacks` until its own budget runs out, with every dependent value (the role ARN, the
//! key ARN, the bucket name, the DB identifier) unreachable and the work that follows the deploy
//! never reached.
//!
//! The rows differ along what the rule generalises over: HOW the deployment is started — the
//! create that deploys at once, and the change set a client reviews and then executes.
//!
//! The chain that follows the deploy — the manual snapshot and `StartExportTask`'s decision on
//! the call — is `rds_s3_export_estate_stack`'s, which spans it over the shapes of the
//! declaration; what this suite adds is the two ways the deployment is started and the parameters
//! the values arrive as.
//!
//! Every wait here is on the CONDITION the next step needs, looked at again until it holds or a
//! deadline far beyond this emulator's own spans passes.

use std::time::{Duration, Instant};

use serde_json::json;

use crate::harness::{create_stack, member, router, settled_stack, xml_text, xml_texts, REGION};
// The ONE reading of a settled stack's outputs this target already writes, reused rather than
// copied.
use crate::replaced_resource_minted_identity::outputs_of;
use crate::stack_lifecycle::{call_in, rds, xml_blocks};

/// The `Capabilities` a create whose template names an IAM role under a name of its own has to
/// acknowledge ("if you have IAM resources with custom names, you must specify
/// CAPABILITY_NAMED_IAM"), beside the acknowledgement a template that creates IAM resources at all
/// asks for.
const IAM: &str = "CAPABILITY_IAM";
const NAMED_IAM: &str = "CAPABILITY_NAMED_IAM";

/// The master user every declared instance is created with, and its password — test credentials,
/// and the only place in this suite they appear. The password is what the `NoEcho` parameter
/// carries, so it is never written into the template.
const MASTER_USER: &str = "postgres";
const MASTER_PASSWORD: &str = "Parameterised-Secret-99";

/// What a stack reports for a parameter whose declaration says `NoEcho`: "CloudFormation returns
/// the parameter value masked as asterisks (*****) for any calls that describe the stack".
const MASKED: &str = "****";

/// `Stack$StackStatus` and `ChangeSet$Status` — the statuses a create that finished its work
/// carries, and the ones a change set carries while it is still being made.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const CHANGE_SET_PENDING: [&str; 2] = ["CREATE_PENDING", "CREATE_IN_PROGRESS"];

/// `DBInstance$DBInstanceStatus` — the status Amazon RDS serves a DB instance in.
const INSTANCE_AVAILABLE: &str = "available";

/// How long a wait on a condition is given, and how often it looks again: the deadline is far
/// beyond every span this emulator gives these transitions, so a loaded host cannot decide an
/// outcome.
const CONDITION_DEADLINE: Duration = Duration::from_secs(60);
const CONDITION_POLL: Duration = Duration::from_millis(50);

/// How the row's deployment is started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StartedBy {
    /// `CreateStack`, which deploys at once.
    Create,
    /// `CreateChangeSet(ChangeSetType=CREATE)` reviewed and then `ExecuteChangeSet`.
    ChangeSet,
}

struct Row {
    case: &'static str,
    started_by: StartedBy,
    stack: &'static str,
    bucket: &'static str,
    role: &'static str,
    instance: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "an estate deployed by CreateStack",
        started_by: StartedBy::Create,
        stack: "parameterised-export-create",
        bucket: "parameterised-export-create-destination",
        role: "parameterised-export-create-role",
        instance: "parameterised-export-create-instance",
    },
    Row {
        case: "an estate deployed by an executed change set",
        started_by: StartedBy::ChangeSet,
        stack: "parameterised-export-change-set",
        bucket: "parameterised-export-change-set-destination",
        role: "parameterised-export-change-set-role",
        instance: "parameterised-export-change-set-instance",
    },
];

/// The template every row deploys: the four resources an export needs, each value the deployment
/// is given arriving as a parameter, and the outputs a deploying client reads what it created
/// from.
///
/// The key's policy names the export role as the principal allowed the two operations the caller
/// of an export "must be authorized to run" on the key (`StartExportTask$KmsKeyId`), and the
/// role's policy names the bucket this stack creates, so the three levels have to be resolved in
/// order before the instance at the end of them is created.
fn template() -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Parameters": {
            "RoleName": {"Type": "String"},
            "GoodBucketName": {"Type": "String"},
            "DbInstanceId": {"Type": "String"},
            "MasterUserPassword": {"Type": "String", "NoEcho": true},
        },
        "Resources": {
            "GoodBucket": {
                "Type": "AWS::S3::Bucket",
                "DeletionPolicy": "Delete",
                "Properties": {"BucketName": {"Ref": "GoodBucketName"}},
            },
            "ExportRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": {"Ref": "RoleName"},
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
                                    {"Fn::GetAtt": ["GoodBucket", "Arn"]},
                                    {"Fn::Sub": "${GoodBucket.Arn}/*"},
                                ],
                            }],
                        },
                    }],
                },
            },
            "ExportKmsKey": {
                "Type": "AWS::KMS::Key",
                "DeletionPolicy": "Delete",
                "Properties": {
                    "Description": "the export's own key",
                    "KeyPolicy": {
                        "Version": "2012-10-17",
                        "Statement": [
                            {
                                "Sid": "Default",
                                "Effect": "Allow",
                                "Principal": {
                                    "AWS": {"Fn::Sub": "arn:aws:iam::${AWS::AccountId}:root"},
                                },
                                "Action": "kms:*",
                                "Resource": "*",
                            },
                            {
                                "Sid": "Export",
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
                "DeletionPolicy": "Delete",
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
            "DbInstanceId": {"Value": {"Ref": "DbInstance"}},
        },
    })
    .to_string()
}

/// The request members every row supplies: the capabilities a template that names an IAM role
/// acknowledges, and the four parameters the declaration reads its values from.
fn supplied(row: &Row) -> Vec<(String, String)> {
    vec![
        member("Capabilities.member.1", IAM),
        member("Capabilities.member.2", NAMED_IAM),
        member("Parameters.member.1.ParameterKey", "RoleName"),
        member("Parameters.member.1.ParameterValue", row.role),
        member("Parameters.member.2.ParameterKey", "GoodBucketName"),
        member("Parameters.member.2.ParameterValue", row.bucket),
        member("Parameters.member.3.ParameterKey", "DbInstanceId"),
        member("Parameters.member.3.ParameterValue", row.instance),
        member("Parameters.member.4.ParameterKey", "MasterUserPassword"),
        member("Parameters.member.4.ParameterValue", MASTER_PASSWORD),
    ]
}

/// The `(LogicalResourceId, ResourceStatus, ResourceStatusReason)` triples the stack reports, for
/// a failure that has to name the resource that did not come up and why.
async fn resource_statuses(
    router: &smithy_server_runtime::MultiServiceRouter,
    stack: &str,
) -> Vec<(String, String, String)> {
    let (_, body) = call_in(
        router,
        REGION,
        "DescribeStackResources",
        &[member("StackName", stack)],
    )
    .await;
    xml_blocks(&body, "member")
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

/// Start the row's deployment, answered when the deployment is under way: a create is under way
/// when it is accepted, a change set when the plan it answers has been made and executed.
async fn start_deployment(router: &smithy_server_runtime::MultiServiceRouter, row: &Row) {
    let case = row.case;
    match row.started_by {
        StartedBy::Create => {
            let (code, body) = create_stack(router, row.stack, &template(), &supplied(row)).await;
            assert_eq!(
                code, 200,
                "case {case:?}: CreateStack must be accepted, got {code} {body}"
            );
        }
        StartedBy::ChangeSet => {
            let change_set = format!("{}-plan", row.stack);
            let mut members = vec![
                member("StackName", row.stack),
                member("ChangeSetName", &change_set),
                member("ChangeSetType", "CREATE"),
                member("TemplateBody", &template()),
            ];
            members.extend(supplied(row));
            let (code, body) = call_in(router, REGION, "CreateChangeSet", &members).await;
            assert_eq!(
                code, 200,
                "case {case:?}: CreateChangeSet must be accepted, got {code} {body}"
            );

            // The plan is made asynchronously, and only a plan that has been made can be
            // executed, so the wait is on THAT condition.
            let giving_up_at = Instant::now() + CONDITION_DEADLINE;
            loop {
                let (code, body) = call_in(
                    router,
                    REGION,
                    "DescribeChangeSet",
                    &[
                        member("StackName", row.stack),
                        member("ChangeSetName", &change_set),
                    ],
                )
                .await;
                assert_eq!(
                    code, 200,
                    "case {case:?}: DescribeChangeSet must be served, got {code} {body}"
                );
                let reported = xml_text(&body, "Status").unwrap_or_default();
                if reported == CREATE_COMPLETE {
                    break;
                }
                assert!(
                    CHANGE_SET_PENDING.contains(&reported.as_str()),
                    "case {case:?}: expected the plan to be made, got {reported:?} in {body}"
                );
                assert!(
                    Instant::now() < giving_up_at,
                    "case {case:?}: expected the plan to be made, last read {reported:?}"
                );
                tokio::time::sleep(CONDITION_POLL).await;
            }

            let (code, body) = call_in(
                router,
                REGION,
                "ExecuteChangeSet",
                &[
                    member("StackName", row.stack),
                    member("ChangeSetName", &change_set),
                ],
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?}: ExecuteChangeSet must be accepted, got {code} {body}"
            );
        }
    }
}

#[tokio::test]
async fn a_parameterised_export_estate_settles_however_its_deployment_is_started() {
    for row in ROWS {
        let case = row.case;
        let router = router();
        start_deployment(&router, row).await;

        // ---- the deployment reaches a terminal status ----
        let described = settled_stack(case, &router, REGION, row.stack).await;
        let reported = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            reported,
            CREATE_COMPLETE,
            "case {case:?}: expected the estate to deploy, got {reported:?} with resources {:?}",
            resource_statuses(&router, row.stack).await
        );

        // ---- publishing the identities a deploying client reads ----
        let outputs = outputs_of(case, &described);
        for (key, expected) in [
            ("GoodBucketName", row.bucket),
            ("DbInstanceId", row.instance),
        ] {
            let published = outputs.get(key).cloned().unwrap_or_default();
            assert_eq!(
                published, expected,
                "case {case:?}: expected the stack to publish {key} as {expected:?}, got \
                 {outputs:?}"
            );
        }
        let role_arn = outputs.get("ExportRoleArn").cloned().unwrap_or_default();
        assert!(
            role_arn.ends_with(&format!(":role/{}", row.role)),
            "case {case:?}: expected the stack to publish the role ARN IAM minted for {:?}, got \
             {role_arn:?}",
            row.role
        );
        let key_arn = outputs.get("ExportKmsKeyArn").cloned().unwrap_or_default();
        assert!(
            key_arn.contains(":key/"),
            "case {case:?}: expected the stack to publish the key ARN AWS KMS minted, got \
             {key_arn:?}"
        );

        // ---- the password it was given is not reported back ----
        let supplied_values = xml_texts(&described, "ParameterValue");
        assert!(
            supplied_values.contains(&MASKED.to_string())
                && !supplied_values.contains(&MASTER_PASSWORD.to_string()),
            "case {case:?}: expected the NoEcho parameter to be reported masked, got \
             {supplied_values:?}"
        );

        // ---- and the DB instance it published is one Amazon RDS really holds ----
        let (code, read) = rds(
            &router,
            "DescribeDBInstances",
            &[("DBInstanceIdentifier", row.instance)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected Amazon RDS to hold the declared instance, got {code} {read}"
        );
        let status = xml_text(&read, "DBInstanceStatus").unwrap_or_default();
        assert_eq!(
            status, INSTANCE_AVAILABLE,
            "case {case:?}: expected the deployed instance to be served, got {status:?} in {read}"
        );
    }
}
