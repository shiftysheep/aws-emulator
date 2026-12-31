// SPDX-License-Identifier: CC0-1.0

//! The S3-trigger estate a stack deploys when the grant that admits Amazon S3 names the
//! invoking bucket through an INTRINSIC rather than a literal ARN.
//!
//! RULE: CloudFormation resolves every intrinsic a resource property carries — a `Ref` to a
//! template `Parameter` or to a pseudo parameter, an `Fn::Sub` with or without a variable map,
//! an `Fn::Join`, an `Fn::GetAtt` on a sibling resource — to the value it denotes BEFORE it
//! calls the service that owns the resource, so the record that service holds carries the
//! resolved value and nothing of the expression; a declaration whose properties all resolve is
//! created, so the stack reaches `CREATE_COMPLETE` and publishes its `Outputs`, and a stack
//! only unwinds to `ROLLBACK_COMPLETE` when an owning service really refuses a create.
//!
//! The rows differ along what the rule generalises over: HOW the bucket ARN that narrows the
//! invoke grant is spelled (an `Fn::Sub` over the `AWS::Partition` pseudo parameter and a
//! parameter, an `Fn::Sub` carrying its own variable map, an `Fn::Join` over a `Ref` to that
//! same pseudo parameter, and an ARN the template spells out), whether the function's inline
//! `Code.ZipFile` arrives through a template `Parameter` or is spelled in the template, which
//! runtime the function declares, how many suffix-filtered `LambdaConfigurations` the bucket
//! declares, and whether its `PublicAccessBlockConfiguration` blocks everything or only part.
//! Every spelling denotes the same ARN, so every row must leave the same grant behind.
//!
//! What each row asserts is the whole estate a deploying client observes: the stack settles
//! `CREATE_COMPLETE`, the `Outputs` carry the names it supplied and the ARNs AWS publishes for
//! them, AWS Lambda holds the grant with the RESOLVED source ARN and source account as the
//! conditions of the function's own resource policy, Amazon S3 holds one notification
//! configuration per declared suffix naming that function, and Amazon DynamoDB holds the
//! declared table with the key schema and throughput it was declared with.
//!
//! Every expected value is computed from what the row declares — the partition the emulator's
//! ARNs belong to and the ARN forms AWS publishes for a bucket, a function and a table — never
//! read back out of the answer under test. The one wait is on the stack reaching a settled
//! status, looked at again until it does or a deadline far beyond this emulator's own spans
//! passes, so a loaded host cannot decide any outcome.

use serde_json::{json, Value};

use crate::dynamodb_table_resources::describe_table;
use crate::notification_estate_in_the_stacks_region::{
    function_arn, installed_lambda_configurations, lambda_in, reported_rule_name, Installed,
    INVOKE_ACTION, S3_PRINCIPAL,
};
use crate::stack_lifecycle::{
    acknowledging_iam, create_stack, member, output_value, router, settled_stack, xml_text,
    ACCOUNT_ID, REGION,
};
use crate::stack_resource_provisioning::s3;
use service_com_amazonaws_cloudformation_cloudformation::state::template::PARTITION;
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The logical ids the estate declares.
const TABLE_ID: &str = "LabelsTable";
const ROLE_ID: &str = "HandlerRole";
const FUNCTION_ID: &str = "Handler";
const PERMISSION_ID: &str = "InvokePermission";
const BUCKET_ID: &str = "ImageBucket";

/// The event class every declared configuration is notified about, and the key filter rule
/// name the template spells (`FilterRuleName`'s own lowercase spelling).
const OBJECT_CREATED: &str = "s3:ObjectCreated:*";
const DECLARED_RULE_NAME: &str = "suffix";

/// The attribute the declared table is keyed on, and the throughput it declares.
const KEY_ATTRIBUTE: &str = "image_name";
const READ_CAPACITY: u64 = 5;
const WRITE_CAPACITY: u64 = 5;

/// How long one invocation of the handler is given, as the function's own `Timeout`.
const FUNCTION_TIMEOUT: u64 = 60;

/// The inline handler source the estate ships, which a row supplies either through the
/// `HandlerSource` parameter or spelled in the template itself.
const HANDLER_SOURCE: &str = "exports.handler = async (event) => ({ ok: true });\n";

/// How a row spells the bucket ARN that narrows the invoke grant. Every form denotes the same
/// ARN — `arn:<partition>:s3:::<bucket>`, the ARN AWS publishes for a bucket.
enum SourceArn {
    /// `{"Fn::Sub": "arn:${AWS::Partition}:s3:::${BucketName}"}`, the form a reference template
    /// writes: a pseudo parameter and a template parameter in one substitution.
    SubOverPseudoParameter,
    /// `{"Fn::Sub": [<template>, <variables>]}`, the two-element form, whose variable map binds
    /// the pseudo parameter and the parameter to names of its own.
    SubWithVariableMap,
    /// `{"Fn::Join": ["", [...]]}` over a `Ref` to the same pseudo parameter.
    JoinOverRefToPartition,
    /// The ARN spelled out in the template, with no intrinsic at all.
    Spelled,
}

impl SourceArn {
    /// The declaration this spelling becomes in the template. `bucket` is used by the
    /// `Spelled` arm alone — every other arm leaves the bucket to the intrinsic, which is
    /// what each of those rows is about.
    fn declaration(&self, bucket: &str) -> Value {
        match self {
            Self::SubOverPseudoParameter => {
                json!({ "Fn::Sub": "arn:${AWS::Partition}:s3:::${BucketName}" })
            }
            Self::SubWithVariableMap => json!({
                "Fn::Sub": [
                    "arn:${Partition}:s3:::${Bucket}",
                    {
                        "Partition": { "Ref": "AWS::Partition" },
                        "Bucket": { "Ref": "BucketName" },
                    },
                ],
            }),
            Self::JoinOverRefToPartition => json!({
                "Fn::Join": ["", ["arn:", { "Ref": "AWS::Partition" }, ":s3:::", { "Ref": "BucketName" }]],
            }),
            Self::Spelled => json!(bucket_arn(bucket)),
        }
    }
}

/// The ARN AWS publishes for a bucket: `arn:<partition>:s3:::<name>`, which is what
/// `AWS::S3::Bucket`'s `Arn` attribute returns and what every row's grant must narrow to.
fn bucket_arn(bucket: &str) -> String {
    format!("arn:{PARTITION}:s3:::{bucket}")
}

/// The ARN AWS publishes for a table: `arn:<partition>:dynamodb:<region>:<account>:table/<name>`.
fn table_arn(table: &str) -> String {
    format!("arn:{PARTITION}:dynamodb:{REGION}:{ACCOUNT_ID}:table/{table}")
}

/// One row of the table.
struct Row {
    case: &'static str,
    stack: &'static str,
    bucket: &'static str,
    table: &'static str,
    function: &'static str,
    runtime: &'static str,
    /// One declared `LambdaConfigurations` entry per suffix.
    suffixes: &'static [&'static str],
    source_arn: SourceArn,
    /// Whether the function's inline source arrives through the `HandlerSource` parameter
    /// rather than spelled in the template.
    source_through_parameter: bool,
    /// Whether the bucket blocks every form of public access, or only part of it.
    blocks_all_public_access: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "Fn::Sub over the partition pseudo parameter, inline source through a parameter",
        stack: "trigger-grant-sub-pseudo",
        bucket: "trigger-grant-sub-pseudo-images",
        table: "trigger-grant-sub-pseudo-labels",
        function: "trigger-grant-sub-pseudo-labeller",
        runtime: "nodejs20.x",
        suffixes: &[".jpg", ".jpeg", ".png"],
        source_arn: SourceArn::SubOverPseudoParameter,
        source_through_parameter: true,
        blocks_all_public_access: true,
    },
    Row {
        case: "Fn::Sub carrying its own variable map",
        stack: "trigger-grant-sub-variables",
        bucket: "trigger-grant-sub-variables-images",
        table: "trigger-grant-sub-variables-labels",
        function: "trigger-grant-sub-variables-labeller",
        runtime: "nodejs22.x",
        suffixes: &[".jpg", ".png"],
        source_arn: SourceArn::SubWithVariableMap,
        source_through_parameter: true,
        blocks_all_public_access: false,
    },
    Row {
        case: "Fn::Join over a Ref to the partition, inline source spelled in the template",
        stack: "trigger-grant-join",
        bucket: "trigger-grant-join-images",
        table: "trigger-grant-join-labels",
        function: "trigger-grant-join-labeller",
        runtime: "python3.12",
        suffixes: &[".tif"],
        source_arn: SourceArn::JoinOverRefToPartition,
        source_through_parameter: false,
        blocks_all_public_access: true,
    },
    Row {
        case: "the ARN spelled out, with no intrinsic at all",
        stack: "trigger-grant-spelled",
        bucket: "trigger-grant-spelled-images",
        table: "trigger-grant-spelled-labels",
        function: "trigger-grant-spelled-labeller",
        runtime: "nodejs20.x",
        suffixes: &[".jpeg", ".png"],
        source_arn: SourceArn::Spelled,
        source_through_parameter: false,
        blocks_all_public_access: false,
    },
];

/// The estate one row deploys: the five resources of an S3-trigger architecture, each reached
/// in a service of its own, with the bucket declared LAST through `DependsOn` so the grant
/// Amazon S3 validates the configuration against is in force by the time it is applied.
fn estate_template(row: &Row) -> String {
    let configurations: Vec<Value> = row
        .suffixes
        .iter()
        .map(|suffix| {
            json!({
                "Event": OBJECT_CREATED,
                "Function": { "Fn::GetAtt": [FUNCTION_ID, "Arn"] },
                "Filter": { "S3Key": { "Rules": [
                    { "Name": DECLARED_RULE_NAME, "Value": suffix },
                ] } },
            })
        })
        .collect();
    let inline_source: Value = if row.source_through_parameter {
        json!({ "Ref": "HandlerSource" })
    } else {
        json!(HANDLER_SOURCE)
    };
    let public_access: Value = if row.blocks_all_public_access {
        json!({
            "BlockPublicAcls": true,
            "BlockPublicPolicy": true,
            "IgnorePublicAcls": true,
            "RestrictPublicBuckets": true,
        })
    } else {
        json!({ "BlockPublicAcls": true, "IgnorePublicAcls": true })
    };

    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Parameters": {
            "BucketName": { "Type": "String" },
            "TableName": { "Type": "String" },
            "FunctionName": { "Type": "String" },
            "HandlerSource": { "Type": "String" },
        },
        "Resources": {
            TABLE_ID: {
                "Type": "AWS::DynamoDB::Table",
                "Properties": {
                    "TableName": { "Ref": "TableName" },
                    "AttributeDefinitions": [
                        { "AttributeName": KEY_ATTRIBUTE, "AttributeType": "S" },
                    ],
                    "KeySchema": [
                        { "AttributeName": KEY_ATTRIBUTE, "KeyType": "HASH" },
                    ],
                    "ProvisionedThroughput": {
                        "ReadCapacityUnits": READ_CAPACITY,
                        "WriteCapacityUnits": WRITE_CAPACITY,
                    },
                },
            },
            ROLE_ID: {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": { "Service": "lambda.amazonaws.com" },
                            "Action": "sts:AssumeRole",
                        }],
                    },
                    "Policies": [{
                        "PolicyName": "record-the-object",
                        "PolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [{
                                "Effect": "Allow",
                                "Action": ["dynamodb:PutItem", "s3:GetObject"],
                                "Resource": "*",
                            }],
                        },
                    }],
                },
            },
            FUNCTION_ID: {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "FunctionName": { "Ref": "FunctionName" },
                    "Runtime": row.runtime,
                    "Handler": "index.handler",
                    "Role": { "Fn::GetAtt": [ROLE_ID, "Arn"] },
                    "Timeout": FUNCTION_TIMEOUT,
                    "Environment": {
                        "Variables": {
                            "BUCKET_NAME": { "Ref": "BucketName" },
                            "TABLE_NAME": { "Ref": "TableName" },
                        },
                    },
                    "Code": { "ZipFile": inline_source },
                },
            },
            PERMISSION_ID: {
                "Type": "AWS::Lambda::Permission",
                "Properties": {
                    "FunctionName": { "Fn::GetAtt": [FUNCTION_ID, "Arn"] },
                    "Action": INVOKE_ACTION,
                    "Principal": S3_PRINCIPAL,
                    "SourceAccount": { "Ref": "AWS::AccountId" },
                    "SourceArn": row.source_arn.declaration(row.bucket),
                },
            },
            BUCKET_ID: {
                "Type": "AWS::S3::Bucket",
                "DependsOn": [PERMISSION_ID],
                "Properties": {
                    "BucketName": { "Ref": "BucketName" },
                    "PublicAccessBlockConfiguration": public_access,
                    "NotificationConfiguration": {
                        "LambdaConfigurations": configurations,
                    },
                },
            },
        },
        "Outputs": {
            "BucketName": { "Value": { "Ref": BUCKET_ID } },
            "BucketArn": { "Value": { "Fn::GetAtt": [BUCKET_ID, "Arn"] } },
            "TableName": { "Value": { "Ref": TABLE_ID } },
            "FunctionName": { "Value": { "Ref": FUNCTION_ID } },
            "FunctionArn": { "Value": { "Fn::GetAtt": [FUNCTION_ID, "Arn"] } },
        },
    })
    .to_string()
}

/// One statement of a function's resource policy, as the conditions a notification grant
/// narrows it with.
#[derive(Debug, PartialEq, Eq)]
struct Grant {
    principal: String,
    action: String,
    /// `AWS:SourceArn`, compared as an ARN (`ArnLike`).
    source_arn: Option<String>,
    /// `AWS:SourceAccount`, compared for equality (`StringEquals`).
    source_account: Option<String>,
}

/// Every statement AWS Lambda holds in the function's resource policy, in document order.
fn grants(answered: &Value) -> Vec<Grant> {
    let document: Value = answered
        .get("Policy")
        .and_then(Value::as_str)
        .and_then(|policy| serde_json::from_str(policy).ok())
        .unwrap_or(Value::Null);
    document
        .get("Statement")
        .and_then(Value::as_array)
        .map(|statements| {
            statements
                .iter()
                .map(|statement| Grant {
                    principal: statement
                        .pointer("/Principal/Service")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    action: statement
                        .get("Action")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    source_arn: statement
                        .pointer("/Condition/ArnLike/AWS:SourceArn")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    source_account: statement
                        .pointer("/Condition/StringEquals/AWS:SourceAccount")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The `(AttributeName, KeyType)` pairs of a table's key schema, and the
/// `(AttributeName, AttributeType)` pairs of its attribute definitions.
fn declared_pairs(table: &Value, list: &str, second: &str) -> Vec<(String, String)> {
    table
        .get(list)
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .map(|entry| {
                    (
                        entry
                            .get("AttributeName")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        entry
                            .get(second)
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn a_trigger_estate_resolves_its_grants_source_arn_however_the_template_spells_it() {
    for row in ROWS {
        let Row {
            case,
            stack,
            bucket,
            table,
            function,
            suffixes,
            ..
        } = row;
        // One router — and so one store — per row: a bucket's NAME is global to the object
        // store, and every row deploys an estate of its own.
        let router = router();
        let arn = function_arn(REGION, function);

        let (code, body) = create_stack(
            &router,
            stack,
            &estate_template(row),
            &acknowledging_iam(&[
                member("Parameters.member.1.ParameterKey", "BucketName"),
                member("Parameters.member.1.ParameterValue", bucket),
                member("Parameters.member.2.ParameterKey", "TableName"),
                member("Parameters.member.2.ParameterValue", table),
                member("Parameters.member.3.ParameterKey", "FunctionName"),
                member("Parameters.member.3.ParameterValue", function),
                member("Parameters.member.4.ParameterKey", "HandlerSource"),
                member("Parameters.member.4.ParameterValue", HANDLER_SOURCE),
            ]),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must be accepted, got {code} {body}"
        );

        // The stack settles created, never unwound: every property of every declared resource
        // resolved to a value its owning service accepted.
        let settled = settled_stack(&router, case, stack).await;
        let settled_status = xml_text(&settled, "StackStatus").unwrap_or_default();
        if settled_status != status::CREATE_COMPLETE {
            let failures = crate::harness::reported_failures(&router, REGION, stack).await;
            panic!(
                "case {case:?}: the estate must reach {}, got {settled_status:?}; the stack \
                 recorded {failures:?}",
                status::CREATE_COMPLETE
            );
        }

        // The handles a deploying client reads its estate from, each computed from what the row
        // declared rather than from the answer.
        for (key, wanted) in [
            ("BucketName", (*bucket).to_string()),
            ("BucketArn", bucket_arn(bucket)),
            ("TableName", (*table).to_string()),
            ("FunctionName", (*function).to_string()),
            ("FunctionArn", arn.clone()),
        ] {
            let published = output_value(&settled, key).unwrap_or_default();
            assert_eq!(
                published, wanted,
                "case {case:?}: output {key} must be {wanted:?}, got {published:?}"
            );
        }

        // AWS Lambda holds the grant the estate declared, narrowed by the RESOLVED bucket ARN
        // and the resolved account — whichever way the template spelled them.
        let (policy_code, policy) = lambda_in(
            &router,
            REGION,
            &format!("/2015-03-31/functions/{function}/policy"),
        )
        .await;
        assert_eq!(
            policy_code, 200,
            "case {case:?}: AWS Lambda must report {function}'s policy, got {policy_code} {policy}"
        );
        let held = grants(&policy);
        let expected = vec![Grant {
            principal: S3_PRINCIPAL.to_string(),
            action: INVOKE_ACTION.to_string(),
            source_arn: Some(bucket_arn(bucket)),
            source_account: Some(ACCOUNT_ID.to_string()),
        }];
        assert_eq!(
            held, expected,
            "case {case:?}: the function's policy must carry the resolved grant, got {held:?} in \
             {policy}"
        );

        // Amazon S3 holds one notification configuration per declared suffix, each naming the
        // function the same template declared.
        let notification = s3(&router, "GET", &format!("/{bucket}?notification"), b"").await;
        assert_eq!(
            notification.status, 200,
            "case {case:?}: GetBucketNotificationConfiguration must answer 200, got {} {}",
            notification.status, notification.body
        );
        let reported = installed_lambda_configurations(&notification.body);
        let wanted: Vec<Installed> = suffixes
            .iter()
            .map(|suffix| Installed {
                destination: arn.clone(),
                events: vec![OBJECT_CREATED.to_string()],
                rules: vec![(
                    reported_rule_name(DECLARED_RULE_NAME),
                    (*suffix).to_string(),
                )],
            })
            .collect();
        assert_eq!(
            reported, wanted,
            "case {case:?}: the bucket must carry the declared notifications, got {reported:?} in \
             {}",
            notification.body
        );

        // Amazon DynamoDB holds the declared table, with the key schema and the throughput the
        // template declared.
        let described = describe_table(&router, table)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: Amazon DynamoDB must hold {table}"));
        assert_eq!(
            described.get("TableArn").and_then(Value::as_str),
            Some(table_arn(table).as_str()),
            "case {case:?}: the table must be reported as {:?}, got {described}",
            table_arn(table)
        );
        assert_eq!(
            declared_pairs(&described, "KeySchema", "KeyType"),
            vec![(KEY_ATTRIBUTE.to_string(), "HASH".to_string())],
            "case {case:?}: the table must be keyed on {KEY_ATTRIBUTE}, got {described}"
        );
        assert_eq!(
            declared_pairs(&described, "AttributeDefinitions", "AttributeType"),
            vec![(KEY_ATTRIBUTE.to_string(), "S".to_string())],
            "case {case:?}: the key attribute must be declared a string, got {described}"
        );
        assert_eq!(
            (
                described
                    .pointer("/ProvisionedThroughput/ReadCapacityUnits")
                    .and_then(Value::as_u64),
                described
                    .pointer("/ProvisionedThroughput/WriteCapacityUnits")
                    .and_then(Value::as_u64),
            ),
            (Some(READ_CAPACITY), Some(WRITE_CAPACITY)),
            "case {case:?}: the table must carry the declared throughput, got {described}"
        );
    }
}
