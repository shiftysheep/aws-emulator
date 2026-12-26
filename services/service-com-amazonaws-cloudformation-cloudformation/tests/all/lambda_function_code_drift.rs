// SPDX-License-Identifier: CC0-1.0

//! What a DRIFT read of an `AWS::Lambda::Function` reports for its `Code`, end to end over the
//! awsQuery wire with CloudFormation, AWS Lambda, IAM, the token service and Amazon S3 on one
//! engine.
//!
//! RULE under test: **a member a resource type's schema marks WRITE-ONLY is one no read of the
//! resource answers, so it is no part of either side of a drift comparison: the member is
//! projected out of the expected property document and out of the actual one, and the property
//! that carried it — a property the type HAS — is reported as the document of its readable
//! members, which for `Code`, every member of which is write-only, is the EMPTY one.** A
//! deployment the function's own service still holds is therefore `IN_SYNC` with `Code` reported
//! as `{}` on both sides, however the declaration stated its deployment package — and it stays
//! `IN_SYNC` when the object behind that package is deleted, because nothing of the package is
//! part of what a drift read compares.
//!
//! A projection that left the declared members in the expected document would report the drift
//! consumer values AWS never reports for them, and one that dropped the property altogether
//! would hide a property of the type.
//!
//! The rows differ along what the rule generalises over: HOW the declaration states the
//! deployment package (an object location, an object location carrying a version, and the source
//! text a template states inline), and whether the object behind that package is still in the
//! store when the drift read runs.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, router_with_engine, settled_stack, xml_text, REGION,
};
use crate::lambda_backed_custom_resources::given_role;
use crate::stack_resource_provisioning::s3;
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_drift_status, status};

/// The logical id every template below declares its function under.
const FUNCTION: &str = "Worker";

/// The key the deployment package is staged under, the way a toolkit stages one.
const CODE_KEY: &str = "assets/worker.zip";

/// The entry that package holds, which is the one file the declared handler resolves.
const CODE_ENTRY: &str = "index.py";

/// The source text the row that declares its code INLINE states.
const INLINE_SOURCE: &str = "def handler(event, context):\n    return {}\n";

/// One row: the name its resources are created under, and the `Code` document its declaration
/// states.
struct CodeRow {
    case: &'static str,
    stack: &'static str,
    staging: &'static str,
    role: &'static str,
    function: &'static str,
    /// The `Code` the declaration carries, built once the staging bucket's name is known.
    code: fn(&str) -> Value,
    /// Whether the row stages an object for that code at all.
    stages_an_object: bool,
}

const CODE_ROWS: &[CodeRow] = &[
    CodeRow {
        case: "a deployment package named as an object of a bucket",
        stack: "lambda-code-drift-object",
        staging: "lambda-code-drift-object-staging",
        role: "lambda-code-drift-object-role",
        function: "lambda-code-drift-object-worker",
        code: |staging| json!({"S3Bucket": staging, "S3Key": CODE_KEY}),
        stages_an_object: true,
    },
    CodeRow {
        case: "a deployment package named as one version of that object",
        stack: "lambda-code-drift-versioned",
        staging: "lambda-code-drift-versioned-staging",
        role: "lambda-code-drift-versioned-role",
        function: "lambda-code-drift-versioned-worker",
        code: |staging| {
            json!({"S3Bucket": staging, "S3Key": CODE_KEY, "S3ObjectVersion": "null"})
        },
        stages_an_object: true,
    },
    CodeRow {
        case: "a deployment package stated as the source text of the template itself",
        stack: "lambda-code-drift-inline",
        staging: "lambda-code-drift-inline-staging",
        role: "lambda-code-drift-inline-role",
        function: "lambda-code-drift-inline-worker",
        code: |_staging| json!({"ZipFile": INLINE_SOURCE}),
        stages_an_object: false,
    },
];

/// The template one row deploys.
fn template(role_arn: &str, row: &CodeRow) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            FUNCTION: {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "FunctionName": row.function,
                    "Runtime": "python3.12",
                    "Handler": "index.handler",
                    "Role": role_arn,
                    "MemorySize": 512,
                    "Timeout": 30,
                    "Code": (row.code)(row.staging),
                },
            },
        },
    })
    .to_string()
}

/// A bucket, created through Amazon S3's own wire before any stack names it.
async fn given_bucket(router: &MultiServiceRouter, case: &str, bucket: &str) {
    let created = s3(router, "PUT", &format!("/{bucket}"), b"").await;
    assert!(
        (200..300).contains(&created.status),
        "case {case:?}: expected the bucket {bucket:?} to be created, got {} with {}",
        created.status,
        created.body
    );
}

/// `DetectStackResourceDrift` for the function of one stack, answering the whole record.
async fn detect(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let (status, body) = call(
        router,
        "DetectStackResourceDrift",
        &[
            member("StackName", stack),
            member("LogicalResourceId", FUNCTION),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DetectStackResourceDrift, got {status} with {body}"
    );
    body
}

/// The `Code` block of each property document the record carries, as the JSON each document
/// spells — `None` for a document the record does not carry the member of at all, which is what
/// distinguishes an omitted property from an empty one.
fn reported_code(case: &str, record: &str) -> (Option<Value>, Option<Value>) {
    let read = |member_name: &str| -> Option<Value> {
        let text = xml_text(record, member_name)?;
        let document: Value = serde_json::from_str(&text).unwrap_or_else(|error| {
            panic!("case {case:?}: expected {member_name} to be a JSON document, got {text:?}: {error}")
        });
        Some(document.get("Code").cloned().unwrap_or(Value::Null))
    };
    (read("ExpectedProperties"), read("ActualProperties"))
}

/// Every row: the drift read reports the function in sync, with the write-only deployment
/// package reported as the empty document on both sides — before and after the object behind it
/// is deleted.
#[tokio::test]
async fn a_functions_write_only_code_is_empty_in_both_property_documents() {
    for row in CODE_ROWS {
        let case = row.case;
        let (router, _engine) = router_with_engine();
        given_bucket(&router, case, row.staging).await;
        if row.stages_an_object {
            let stored = s3(
                &router,
                "PUT",
                &format!("/{}/{CODE_KEY}", row.staging),
                &crate::hotswapped_function_code::package(CODE_ENTRY, INLINE_SOURCE),
            )
            .await;
            assert!(
                (200..300).contains(&stored.status),
                "case {case:?}: expected the package to be staged, got {} with {}",
                stored.status,
                stored.body
            );
        }
        let role_arn = given_role(&router, case, row.role).await;

        let (code, answered) =
            create_stack(&router, row.stack, &template(&role_arn, row), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected CreateStack to be accepted, got {code} with {answered}"
        );
        let described = settled_stack(case, &router, REGION, row.stack).await;
        assert_eq!(
            xml_text(&described, "StackStatus").unwrap_or_default(),
            status::CREATE_COMPLETE,
            "case {case:?}: expected the stack to complete, got {described}"
        );

        // The drift read: the function is in sync, and the deployment package is the empty
        // document on each side rather than the members the declaration stated or no member at
        // all.
        let record = detect(&router, case, row.stack).await;
        assert_eq!(
            xml_text(&record, "StackResourceDriftStatus").unwrap_or_default(),
            resource_drift_status::IN_SYNC,
            "case {case:?}: expected the function to be reported in sync, got {record}"
        );
        let (expected, actual) = reported_code(case, &record);
        assert_eq!(
            (expected.clone(), actual.clone()),
            (Some(json!({})), Some(json!({}))),
            "case {case:?}: expected an empty Code block in both property documents, got \
             expected={expected:?} actual={actual:?} ({record})"
        );

        // ... and the same after the object the package names is gone from the store: nothing of
        // a write-only property is part of what a drift read compares, so its disappearance is
        // no difference.
        if row.stages_an_object {
            let deleted = s3(
                &router,
                "DELETE",
                &format!("/{}/{CODE_KEY}", row.staging),
                b"",
            )
            .await;
            assert!(
                (200..300).contains(&deleted.status),
                "case {case:?}: expected the staged package to be deleted, got {} with {}",
                deleted.status,
                deleted.body
            );
            let again = detect(&router, case, row.stack).await;
            assert_eq!(
                xml_text(&again, "StackResourceDriftStatus").unwrap_or_default(),
                resource_drift_status::IN_SYNC,
                "case {case:?}: expected the function to still be in sync, got {again}"
            );
            let (expected, actual) = reported_code(case, &again);
            assert_eq!(
                (expected.clone(), actual.clone()),
                (Some(json!({})), Some(json!({}))),
                "case {case:?}: expected an empty Code block after the object was deleted, got \
                 expected={expected:?} actual={actual:?} ({again})"
            );
        }
    }
}
