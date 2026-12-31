// SPDX-License-Identifier: CC0-1.0

//! The Amazon RDS snapshot-export estate whose scalar properties are written in each JSON FORM a
//! template writes a scalar in.
//!
//! RULE under test: **a scalar property of a declared resource is the VALUE it states, not the
//! JSON form it is written in — a whole number written as a number and the same number quoted as
//! text are one declaration, and so are a flag written as `false` and as `"false"` — so a stack
//! carrying either form reaches `CREATE_COMPLETE`, publishes the same outputs, and the owning
//! service holds the resource configured with the same values.**
//!
//! Why it matters: the form a template writes a scalar in is decided by the tool that wrote it,
//! not by the author: the CloudFormation reference types
//! `AWS::RDS::DBInstance$AllocatedStorage` as a String, which hand-written JSON, a converted
//! YAML document and an SDK-built template each spell differently (`20`, `"20"`), and a flag
//! arrives quoted whenever it travelled through a template parameter. A deployment that settles
//! for one spelling and fails — or hangs — for another leaves a client polling `DescribeStacks`
//! for a stack that will never publish the role ARN, the key ARN, the bucket name and the DB
//! identifier the calls after the deploy need, and the spelling is the last thing that client
//! would suspect.
//!
//! What the sibling suites pin and this one does not:
//! [`crate::rds_export_estate_declaration_forms`] spans the SHAPE of the declaration (parameters,
//! policies, aliases, an authored template) and [`crate::rds_export_chain_client_read_budget`]
//! what the chain costs a client that polls it, both with every scalar written as text; the
//! `StartExportTask` decisions that follow the deploy are
//! [`crate::rds_s3_export_estate_stack`]'s. None of them varies the JSON form of the values
//! themselves, which is what this suite spans — and a client that writes its storage size as a
//! number is the one this emulator was reported never to settle a stack for, so the deployment
//! is held to completing for that spelling as it does for the quoted one.
//!
//! Every wait here is on the CONDITION the next step needs, looked at again until it holds or a
//! deadline far beyond every span this emulator gives these transitions passes.

use serde_json::{json, Value};

use crate::harness::{create_stack, member, router, settled_stack, xml_text, REGION};
use crate::replaced_resource_minted_identity::outputs_of;
use crate::stack_lifecycle::{call_in, rds, xml_blocks};

/// The `Capabilities` a template that creates IAM resources acknowledges, and the one it
/// acknowledges for naming them itself ("if you have IAM resources with custom names, you must
/// specify CAPABILITY_NAMED_IAM").
const IAM: &str = "CAPABILITY_IAM";
const NAMED_IAM: &str = "CAPABILITY_NAMED_IAM";

/// The master user every declared instance is created with, and its password — test credentials,
/// and the only place in this suite they appear.
const MASTER_USER: &str = "formsadmin";
const MASTER_PASSWORD: &str = "Forms-Secret-99";

/// `Stack$StackStatus` — the status a create that finished its work carries.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// `DBInstance$DBInstanceStatus` — the status Amazon RDS serves a DB instance in.
const INSTANCE_AVAILABLE: &str = "available";

/// The values every row declares, whatever form it writes them in: the storage size the
/// reference types as a String, the retention a backup-free instance asks for, and the two flags
/// such an instance is declared with.
const ALLOCATED_STORAGE: i64 = 20;
const BACKUP_RETENTION: i64 = 0;
const PUBLICLY_ACCESSIBLE: bool = false;
const MULTI_AZ: bool = false;

/// Which JSON form a row writes the instance's scalar properties in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    /// Every scalar as a JSON scalar: a number as a number, a flag as a boolean.
    JsonScalars,
    /// Every scalar quoted as text, which is the form a value that travelled through a
    /// parameter — or a converted document — arrives in.
    Text,
    /// The mixture a half-converted template carries: the size as a number, the retention and
    /// the flags as text.
    Mixed,
}

impl Form {
    /// The storage size as this form writes it.
    fn storage(self) -> Value {
        match self {
            Self::Text => json!(ALLOCATED_STORAGE.to_string()),
            Self::JsonScalars | Self::Mixed => json!(ALLOCATED_STORAGE),
        }
    }

    /// The backup retention as this form writes it.
    fn retention(self) -> Value {
        match self {
            Self::JsonScalars => json!(BACKUP_RETENTION),
            Self::Text | Self::Mixed => json!(BACKUP_RETENTION.to_string()),
        }
    }

    /// A flag as this form writes it.
    fn flag(self, value: bool) -> Value {
        match self {
            Self::JsonScalars => json!(value),
            Self::Text | Self::Mixed => json!(value.to_string()),
        }
    }
}

struct Row {
    case: &'static str,
    form: Form,
    stack: &'static str,
    bucket: &'static str,
    role: &'static str,
    instance: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "every scalar written as a JSON scalar",
        form: Form::JsonScalars,
        stack: "scalar-form-json",
        bucket: "scalar-form-json-destination",
        role: "scalar-form-json-role",
        instance: "scalar-form-json-instance",
    },
    Row {
        case: "every scalar quoted as text",
        form: Form::Text,
        stack: "scalar-form-text",
        bucket: "scalar-form-text-destination",
        role: "scalar-form-text-role",
        instance: "scalar-form-text-instance",
    },
    Row {
        case: "the size as a number beside quoted flags",
        form: Form::Mixed,
        stack: "scalar-form-mixed",
        bucket: "scalar-form-mixed-destination",
        role: "scalar-form-mixed-role",
        instance: "scalar-form-mixed-instance",
    },
];

/// The row's template: the four resources an Amazon RDS snapshot export needs — the destination
/// bucket, the export role, the key the exported data is encrypted under and the DB instance —
/// with the instance's scalars written in the row's own form.
fn template(row: &Row) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "GoodBucket": {
                "Type": "AWS::S3::Bucket",
                "DeletionPolicy": "Delete",
                "Properties": {"BucketName": row.bucket},
            },
            "ExportRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": row.role,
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
                    // The actions "to allow the transfer of files from Amazon RDS or Amazon
                    // Aurora to an S3 bucket" (`StartExportTask$IamRoleArn`), on the bucket this
                    // stack creates and the objects in it.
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
                    // The account's own root, and the two operations the caller of an export
                    // "must be authorized to run" on the key (`StartExportTask$KmsKeyId`)
                    // granted to the export role itself.
                    "KeyPolicy": {
                        "Version": "2012-10-17",
                        "Statement": [
                            {
                                "Effect": "Allow",
                                "Principal": {
                                    "AWS": {"Fn::Sub": "arn:aws:iam::${AWS::AccountId}:root"},
                                },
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
                "DeletionPolicy": "Delete",
                "Properties": {
                    "DBInstanceIdentifier": row.instance,
                    "Engine": "postgres",
                    "DBInstanceClass": "db.t3.micro",
                    "AllocatedStorage": row.form.storage(),
                    "MasterUsername": MASTER_USER,
                    "MasterUserPassword": MASTER_PASSWORD,
                    "BackupRetentionPeriod": row.form.retention(),
                    "PubliclyAccessible": row.form.flag(PUBLICLY_ACCESSIBLE),
                    "MultiAZ": row.form.flag(MULTI_AZ),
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

#[tokio::test]
async fn an_export_estate_deploys_in_every_json_form_of_its_scalars() {
    for row in ROWS {
        let case = row.case;
        let router = router();

        let (code, created) = create_stack(
            &router,
            row.stack,
            &template(row),
            &[
                member("Capabilities.member.1", IAM),
                member("Capabilities.member.2", NAMED_IAM),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must be accepted, got {code} {created}"
        );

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
            "case {case:?}: expected the role ARN IAM minted for {:?}, got {role_arn:?}",
            row.role
        );
        let key_arn = outputs.get("ExportKmsKeyArn").cloned().unwrap_or_default();
        assert!(
            key_arn.contains(":key/"),
            "case {case:?}: expected the key ARN AWS KMS minted, got {key_arn:?}"
        );

        // ---- and Amazon RDS holds the instance configured with the values declared, whatever
        //      form they were written in ----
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
        for (member_name, expected) in [
            ("DBInstanceStatus", INSTANCE_AVAILABLE.to_string()),
            ("AllocatedStorage", ALLOCATED_STORAGE.to_string()),
            ("BackupRetentionPeriod", BACKUP_RETENTION.to_string()),
            ("PubliclyAccessible", PUBLICLY_ACCESSIBLE.to_string()),
            ("MultiAZ", MULTI_AZ.to_string()),
        ] {
            let found = xml_text(&read, member_name).unwrap_or_default();
            assert_eq!(
                found, expected,
                "case {case:?}: expected Amazon RDS to report {member_name} as {expected:?}, got \
                 {found:?} in {read}"
            );
        }
    }
}
