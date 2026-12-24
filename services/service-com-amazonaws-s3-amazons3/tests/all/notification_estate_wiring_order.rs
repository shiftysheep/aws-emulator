// SPDX-License-Identifier: CC0-1.0

//! The ORDER a client puts an event-driven pipeline's estate in place in, and whether that order
//! decides anything.
//!
//! RULE: a bucket publishes an object event to the Lambda function its recorded notification
//! configuration names whenever the key passes EVERY rule of that configuration's key-name
//! `Filter` and the function's own resource policy admits the publication — so the delivery is
//! decided by what is RECORDED and by the grant that is in force, and not by the order the client
//! created the bucket, the function and the grant in, nor by whether the client waited for the
//! function's provisioning window to close before recording the configuration.
//!
//! Every other notification suite of this crate wires its estate in ONE order — the execution
//! role, the function, the function reaching `Active`, the grant, the bucket, then the
//! configuration — and varies what happens afterwards:
//! [`crate::notification_lambda_handler_run`] (which owns the emulator, the deployment package
//! and the converting handler this suite drives) varies the KEY written,
//! [`crate::notification_covers_writes_after_it_is_recorded`] WHEN the write was made,
//! [`crate::notification_probe_rounds_convert_each_admitted_write`] how many rounds of writes
//! follow, and [`crate::notification_pipeline_dismantling`] which part is taken away again. None
//! of them can tell an emulator that delivers whatever order the estate was wired in from one
//! that only delivers for the single sequence they all share — the sequence a client wiring a
//! bucket it already had, or one that never polls `GetFunction` at all, does not walk.
//!
//! The rows differ along what the rule generalises over: whether the BUCKET existed before the
//! function, and whether the client WAITED for the function's provisioning window to close before
//! recording the configuration and writing. Each row carries its own bucket, function and
//! execution role, so no row's delivery can stand in for another's, and each row reads its
//! excluded key's absence only after its own admitted key has been converted — so an absence is
//! the delivery Amazon S3 did not make and never one it has not made yet. Nothing here asserts a
//! SPAN: every wait is on a CONDITION with a generous deadline.
//!
//! Amazon S3, Lambda, IAM and the token service are mounted on ONE engine, exactly as
//! `core/router/src/lib.rs` mounts them, so the bucket this suite reads is the bucket the handler
//! wrote.

use std::time::Instant;

use base64::Engine as _;
use serde_json::{json, Value};

use crate::notification_lambda_handler_run::{
    converted_document, converted_key, lambda_configuration, package, Emulator, BUDGET,
    CONVERTING_HANDLER, CSV_BODY, FUNCTIONS_URI, HANDLER, INVOKE_ACTION, LOOK, REGION,
    S3_PRINCIPAL,
};

/// The event class every configuration here names: the whole-type wildcard that stands for every
/// way an object is created (`smithy_query(query="shape",shape="Event")`), so the key-name filter
/// is the only thing that can exclude a write.
const OBJECT_CREATED: &str = "s3:ObjectCreated:*";

/// The key every row writes that the configuration's filter admits, and the one that differs from
/// its `suffix` rule only in the case of the characters that rule spells — which no rule admits,
/// however readily the handler itself would have taken it.
const ADMITTED_KEY: &str = "raw/orders.csv";
const EXCLUDED_KEY: &str = "raw/orders-late.CSV";

/// One row: the order this row's client wires its estate in.
struct Row {
    case: &'static str,
    /// Which suffix this row's own bucket, function and role are named by.
    id: &'static str,
    /// Whether the bucket is created BEFORE the function is, rather than after it.
    bucket_first: bool,
    /// Whether the client polls `GetFunction` until the function reports `Active` before it
    /// records the configuration and writes.
    awaits_active: bool,
}

/// The table: the orders a client really wires such an estate in.
const ROWS: [Row; 3] = [
    Row {
        case: "the function created first, its provisioning window waited out",
        id: "function-first",
        bucket_first: false,
        awaits_active: true,
    },
    Row {
        case: "a bucket the client already had, the function created into it",
        id: "bucket-first",
        bucket_first: true,
        awaits_active: true,
    },
    Row {
        case: "the configuration recorded without waiting for the provisioning window",
        id: "no-wait",
        bucket_first: false,
        awaits_active: false,
    },
];

/// The execution role this row's function runs as: trusted by the Lambda service principal, and
/// allowed the two object actions the handler makes on this row's own bucket.
async fn given_role(emulator: &Emulator, case: &str, role: &str, bucket: &str) {
    emulator
        .query(
            case,
            "iam",
            "CreateRole",
            &[
                ("RoleName", role.to_string()),
                (
                    "AssumeRolePolicyDocument",
                    json!({
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Service": "lambda.amazonaws.com"},
                            "Action": "sts:AssumeRole",
                        }],
                    })
                    .to_string(),
                ),
            ],
        )
        .await;
    emulator
        .query(
            case,
            "iam",
            "PutRolePolicy",
            &[
                ("RoleName", role.to_string()),
                ("PolicyName", "convert".to_string()),
                (
                    "PolicyDocument",
                    json!({
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Action": ["s3:GetObject", "s3:PutObject"],
                            "Resource": format!("arn:aws:s3:::{bucket}/*"),
                        }],
                    })
                    .to_string(),
                ),
            ],
        )
        .await;
}

/// Create this row's function out of the shared converting handler.
async fn given_function(emulator: &Emulator, case: &str, function: &str, role_arn: &str) {
    let created = emulator
        .lambda(
            "POST",
            FUNCTIONS_URI,
            serde_json::to_vec(&json!({
                "FunctionName": function,
                "Role": role_arn,
                "Runtime": "python3.12",
                "Handler": HANDLER,
                "Timeout": 30,
                "Code": {
                    "ZipFile": base64::engine::general_purpose::STANDARD
                        .encode(package(CONVERTING_HANDLER)),
                },
            }))
            .expect("the create body serializes"),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: CreateFunction must succeed, got {} with {}",
        created.status, created.body
    );
}

/// Wait until `function` reports the `State` an invocation is served in ("the function is ready to
/// be invoked", `FunctionConfiguration$State`), by LOOKING rather than by sleeping a span of this
/// suite's own choosing.
async fn awaited_active(emulator: &Emulator, case: &str, function: &str) {
    let deadline = Instant::now() + BUDGET;
    loop {
        let read = emulator
            .lambda("GET", &format!("{FUNCTIONS_URI}/{function}"), Vec::new())
            .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetFunction must succeed, got {} with {}",
            read.status, read.body
        );
        let reported: Value = serde_json::from_str(&read.body).unwrap_or(Value::Null);
        let state = reported["Configuration"]["State"].as_str().unwrap_or("");
        if state == "Active" {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the function never reached Active, last reported {state:?}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// The grant Amazon S3 reads before it records a configuration naming this function: "in the case
/// of Lambda destinations, Amazon S3 verifies that the Lambda function permissions grant Amazon S3
/// permission to invoke the function from the Amazon S3 bucket"
/// (`PutBucketNotificationConfiguration`'s own documentation).
async fn given_grant(emulator: &Emulator, case: &str, function: &str, bucket: &str) {
    let granted = emulator
        .lambda(
            "POST",
            &format!("{FUNCTIONS_URI}/{function}/policy"),
            serde_json::to_vec(&json!({
                "StatementId": "s3-invoke",
                "Action": INVOKE_ACTION,
                "Principal": S3_PRINCIPAL,
                "SourceArn": format!("arn:aws:s3:::{bucket}"),
            }))
            .expect("the permission body serializes"),
        )
        .await;
    assert_eq!(
        granted.status, 201,
        "case {case:?}: AddPermission must succeed, got {} with {}",
        granted.status, granted.body
    );
}

/// The document the handler wrote at `key`, looked for until [`BUDGET`] is up, or `None` for a key
/// nothing was ever written to.
async fn converted_within(emulator: &Emulator, bucket: &str, key: &str) -> Option<String> {
    let deadline = Instant::now() + BUDGET;
    loop {
        let answer = emulator.s3("GET", &format!("/{bucket}/{key}"), &[]).await;
        if answer.status == 200 {
            return Some(answer.body);
        }
        if Instant::now() >= deadline {
            return None;
        }
        tokio::time::sleep(LOOK).await;
    }
}

/// RULE: the delivery is decided by the recorded configuration and the grant in force, not by the
/// order the estate was wired in, and not by whether the client waited out the function's
/// provisioning window.
#[tokio::test]
async fn an_armed_notification_delivers_whatever_order_its_estate_was_wired_in() {
    let emulator = Emulator::new();
    let account = engine::emulator_account_id();

    for row in &ROWS {
        let case = row.case;
        let bucket = format!("wiring-order-{}", row.id);
        let function = format!("wiring-order-{}-converter", row.id);
        let role = format!("wiring-order-{}-role", row.id);
        let function_arn = format!("arn:aws:lambda:{REGION}:{account}:function:{function}");
        let role_arn = format!("arn:aws:iam::{account}:role/{role}");

        if row.bucket_first {
            emulator
                .s3_ok(case, "PUT", &format!("/{bucket}"), &[])
                .await;
        }
        given_role(&emulator, case, &role, &bucket).await;
        given_function(&emulator, case, &function, &role_arn).await;
        if row.awaits_active {
            awaited_active(&emulator, case, &function).await;
        }
        given_grant(&emulator, case, &function, &bucket).await;
        if !row.bucket_first {
            emulator
                .s3_ok(case, "PUT", &format!("/{bucket}"), &[])
                .await;
        }
        emulator
            .s3_ok(
                case,
                "PUT",
                &format!("/{bucket}?notification"),
                lambda_configuration(&function_arn, OBJECT_CREATED).as_bytes(),
            )
            .await;

        // The excluded key FIRST, so the admitted key's conversion is a barrier that covers it:
        // an absence read after that barrier is the delivery Amazon S3 did not make.
        for key in [EXCLUDED_KEY, ADMITTED_KEY] {
            emulator
                .s3_ok(
                    case,
                    "PUT",
                    &format!("/{bucket}/{key}"),
                    CSV_BODY.as_bytes(),
                )
                .await;
        }

        let target = converted_key(ADMITTED_KEY);
        let served = converted_within(&emulator, &bucket, &target)
            .await
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the configuration admits {ADMITTED_KEY:?}, so the function \
                     must have converted it into {target:?}, and nothing was ever written there"
                )
            });
        let document: Value = serde_json::from_str(&served).unwrap_or_else(|error| {
            panic!(
                "case {case:?}: expected the handler's converted document, got {error} for \
                 {served:?}"
            )
        });
        assert_eq!(
            document,
            converted_document(),
            "case {case:?}: expected the CSV converted row for row, got {document}"
        );

        let excluded = converted_key(EXCLUDED_KEY);
        let answer = emulator
            .s3("GET", &format!("/{bucket}/{excluded}"), &[])
            .await;
        assert_eq!(
            answer.status, 404,
            "case {case:?}: no rule of the filter admits {EXCLUDED_KEY:?}, so nothing may be \
             written to {excluded:?}; the read answered {} with {}",
            answer.status, answer.body
        );
    }
}
