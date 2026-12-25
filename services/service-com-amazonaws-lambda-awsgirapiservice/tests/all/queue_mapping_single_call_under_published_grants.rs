// SPDX-License-Identifier: CC0-1.0

//! What ONE batch of an Amazon SQS event source mapping becomes: a SINGLE call of the mapped
//! function, under an execution role whose permissions come entirely from the managed policies
//! AWS publishes.
//!
//! The RULE pinned here: **`CreateEventSourceMapping` "creates a mapping between an event source
//! and an Lambda function. Lambda reads items from the event source and invokes the function",
//! and `BatchSize` is "the maximum number of records in each batch that Lambda pulls from your
//! stream or queue and sends to your function. Lambda passes all of the records in the batch to
//! the function in a single call" — so while a mapping reports `Enabled`, every message waiting
//! on its queue reaches its function inside ONE invocation of at most `BatchSize` records, each
//! record of that batch carrying that invocation's own request id, and the invocation's own
//! downstream effects really happen; the permissions those effects need are the ones the
//! documents attached to the execution role state, an AWS-published managed policy as much as an
//! inline one.**
//!
//! What this adds to the suites beside it, named so the delta is checkable:
//! [`crate::queue_mapping_gate_over_its_reported_objects`] drives the same wiring — whose
//! harness this suite SHARES rather than copies — and asserts WHICH bodies a mapping has its
//! handler report as its `Enabled` setting is turned off and on, under a least-privilege INLINE
//! role; [`crate::queue_mapping_withheld_backlog_first_receipt`] reads the receipt count a
//! withheld message is handed over under; and
//! [`crate::sqs_event_source_poller_is_the_mappings_own`] bounds the records of one relayed
//! envelope by `BatchSize` under a role granted by one attachment beside an inline document. Two
//! things are reached only here: WHICH INVOCATION each record of a batch belongs to — the
//! handler writes the id of its own call into every report, so a batch split across two calls, or
//! a record delivered under no call of its own, fails here — and a consumer whose grants are
//! ATTACHED PUBLISHED POLICIES ALONE, with no inline document at all, which is how a client that
//! writes no policy of its own grants one.
//!
//! The rows differ along what the rule generalises over: how many records one batch may hold
//! (`BatchSize` of one, of two and of a ceiling above what is waiting), how many messages are
//! waiting when the mapping starts polling, and WHICH published policy carries the queue reads
//! (the execution-role policy for a queue-triggered function, and the service's full-access
//! policy).
//!
//! Every wait is on a CONDITION with a generous deadline, so a loaded host delays a row instead
//! of weakening it. The suite RUNS a handler, so it takes this target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mapping_role_access::{
    given_role_with, BASIC_EXECUTION_POLICY, QUEUE_EXECUTION_POLICY, QUEUE_FULL_ACCESS_POLICY,
};
use crate::event_source_mappings::{
    await_function_active, call, create_queue, given_enabled_mapping, send_message, LOOK_AGAIN,
    RUNNING_HANDLER, RUNNING_RUNTIME,
};
use crate::queue_mapping_gate_over_its_reported_objects::{
    awaited_drain, emulator, reported_keys, BUDGET,
};
use crate::s3_package_source::{s3_ok, s3_request};

/// Where `CreateFunction` is bound (`POST /2015-03-31/functions`).
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The policy AWS publishes for writing objects, whose operative document allows the `s3:*`
/// family on every resource — the grant the handler's own report needs. Source: the AWS Managed
/// Policy Reference entry for `AmazonS3FullAccess`, which is the document this emulator's IAM
/// carries for the ARN.
const OBJECT_WRITER_POLICY: &str = "arn:aws:iam::aws:policy/AmazonS3FullAccess";

/// The environment variable the handler reads the bucket it reports into from, interpolated into
/// the handler's own source so the name the suite sets and the name it reads cannot drift apart.
const REPORT_BUCKET: &str = "REPORT_BUCKET";

/// The function's own `Timeout`, in seconds, under the queue's default `VisibilityTimeout` of 30:
/// Lambda takes a queue mapping only while the queue hides a message for at least as long as the
/// function may run.
const FUNCTION_TIMEOUT: i64 = 10;

/// The handler every row runs: for each record of the batch it was handed it writes ONE object
/// carrying the id of the call it is running in (`context.aws_request_id`), how many records that
/// call was handed, and the record's own body — so which records travelled together in one call
/// is read off what the handler itself wrote.
///
/// The key is the shared `reports/` prefix every suite over this wiring lists, with the call's id
/// and the record's `messageId` under it, so one call's reports are one group.
fn reporting_handler() -> String {
    format!(
        r#"
import json
import os

import boto3


def lambda_handler(event, context):
    client = boto3.client("s3")
    bucket = os.environ["{REPORT_BUCKET}"]
    records = event["Records"]
    if not records:
        raise ValueError("a batch was handed over holding no record")
    for record in records:
        client.put_object(
            Bucket=bucket,
            Key="reports/" + context.aws_request_id + "-" + record["messageId"],
            Body=json.dumps(
                {{
                    "request": context.aws_request_id,
                    "count": len(records),
                    "body": record["body"],
                }}
            ).encode("utf-8"),
        )
    return {{"request": context.aws_request_id, "count": len(records)}}
"#
    )
}

/// One report object the handler left: the call it was written in, how many records that call was
/// handed, and the body of the record it accounts for.
#[derive(Clone, Debug)]
struct Report {
    request: String,
    count: usize,
    body: String,
}

/// Create the function `name`, running as `role_arn`, out of a real .zip deployment package
/// holding [`reporting_handler`], and wait until it reports `Active`.
async fn given_reporting_function(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    role_arn: &str,
    bucket: &str,
) {
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": name,
            "Role": role_arn,
            "Runtime": RUNNING_RUNTIME,
            "Handler": RUNNING_HANDLER,
            "Timeout": FUNCTION_TIMEOUT,
            "Environment": { "Variables": { REPORT_BUCKET: bucket } },
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(crate::synchronous_invoke_run::package(&reporting_handler())),
            },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: expected CreateFunction {name:?} to answer 201, got {} {}",
        created.status,
        created.text()
    );
    await_function_active(router, case, name).await;
}

/// Every report the bucket holds, read through Amazon S3's own `ListObjectsV2` and `GetObject` so
/// what is counted is what the handler really wrote.
async fn reports(router: &MultiServiceRouter, case: &str, bucket: &str) -> Vec<Report> {
    let mut held = Vec::new();
    for key in reported_keys(router, case, bucket).await {
        let answer = s3_request(router, "GET", &format!("/{bucket}/{key}"), &[]).await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: expected GetObject {key:?} to answer 200, got {} {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        let text = String::from_utf8_lossy(&answer.body).to_string();
        let report: Value = serde_json::from_str(&text).unwrap_or_else(|error| {
            panic!("case {case:?}: {key:?} is not a report: {text} ({error})")
        });
        let request = report["request"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: the report {key:?} names no invocation: {report}")
            })
            .to_string();
        let count = report["count"].as_u64().unwrap_or_else(|| {
            panic!("case {case:?}: the report {key:?} carries no record count: {report}")
        });
        let body = report["body"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the report {key:?} carries no body: {report}"))
            .to_string();
        held.push(Report {
            request,
            count: usize::try_from(count).unwrap_or(usize::MAX),
            body,
        });
    }
    held
}

/// The reports grouped by the call they were written in: one group is one invocation of the
/// function.
fn per_invocation(held: &[Report]) -> BTreeMap<String, Vec<Report>> {
    let mut grouped: BTreeMap<String, Vec<Report>> = BTreeMap::new();
    for report in held {
        grouped
            .entry(report.request.clone())
            .or_default()
            .push(report.clone());
    }
    grouped
}

/// Whether every group of `grouped` is COMPLETE: as many reports as the call they belong to said
/// it was handed records. A call writes its reports one at a time, so a reading taken while one is
/// mid-batch is a partial group rather than a divergence — this is what a row waits for before it
/// judges the groups.
fn every_group_is_whole(grouped: &BTreeMap<String, Vec<Report>>) -> bool {
    grouped
        .values()
        .all(|group| group.iter().all(|report| report.count == group.len()))
}

/// Which bodies the reports account for.
fn reported_bodies(held: &[Report]) -> BTreeSet<String> {
    held.iter().map(|report| report.body.clone()).collect()
}

/// Read the bucket until every body in `wanted` is accounted for and every call's group is whole,
/// answering the reports it then holds.
async fn awaited_reports(
    router: &MultiServiceRouter,
    case: &str,
    bucket: &str,
    wanted: &[&str],
) -> Vec<Report> {
    let deadline = Instant::now() + BUDGET;
    loop {
        let held = reports(router, case, bucket).await;
        let bodies = reported_bodies(&held);
        if wanted.iter().all(|body| bodies.contains(*body))
            && every_group_is_whole(&per_invocation(&held))
        {
            return held;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the polling mapping to hand its function {wanted:?} in whole \
             batches, the bucket holds {held:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// One row: what the mapping reads its queue in, how many messages are waiting for it, and which
/// published policies the execution role's grants come from.
struct Row {
    case: &'static str,
    /// How many records one invocation may be handed (`BatchSize`).
    batch_size: i64,
    /// The bodies sent while the mapping polls.
    sent: &'static [&'static str],
    /// The managed policies attached to the execution role, which are its ONLY grants.
    attached: &'static [&'static str],
}

/// RULE: while a queue mapping reports `Enabled`, every waiting message reaches its function
/// inside one invocation of at most `BatchSize` records whose records all carry that invocation's
/// own request id, and the invocation's own effects really happen under grants the role holds
/// through attached published policies alone.
#[tokio::test]
async fn one_batch_of_a_polling_mapping_is_one_call_of_its_function() {
    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    let rows = [
        // One record per call: as many calls as there are messages, each handed exactly one.
        Row {
            case: "one record per batch, three waiting",
            batch_size: 1,
            sent: &["published-grants-a", "published-grants-b", "published-grants-c"],
            attached: &[
                BASIC_EXECUTION_POLICY,
                QUEUE_EXECUTION_POLICY,
                OBJECT_WRITER_POLICY,
            ],
        },
        // A ceiling above what is waiting: whatever a pass gathers travels in one call.
        Row {
            case: "a batch ceiling above what is waiting, granted through the full-access policy",
            batch_size: 10,
            sent: &["published-grants-wide-1", "published-grants-wide-2"],
            attached: &[
                BASIC_EXECUTION_POLICY,
                QUEUE_FULL_ACCESS_POLICY,
                OBJECT_WRITER_POLICY,
            ],
        },
        // A ceiling BELOW what is waiting, and no log-writing grant beside the reads: the
        // backlog is handed over in calls of at most two records each.
        Row {
            case: "a batch ceiling below what is waiting",
            batch_size: 2,
            sent: &[
                "published-grants-split-1",
                "published-grants-split-2",
                "published-grants-split-3",
            ],
            attached: &[QUEUE_EXECUTION_POLICY, OBJECT_WRITER_POLICY],
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let router = emulator();
        let bucket = format!("mapping-single-call-reports-{index}");
        s3_ok(&router, case, "PUT", &format!("/{bucket}"), &[]).await;
        let (source_url, source_arn) = create_queue(
            &router,
            case,
            &format!("mapping-single-call-source-{index}"),
            &json!({}),
        )
        .await;
        // The role's ONLY documents are the published policies the row attaches: no inline
        // statement at all, so a delivery or a report that needed one would not happen here.
        let role = given_role_with(
            &router,
            case,
            &format!("mapping-single-call-role-{index}"),
            None,
            row.attached,
        )
        .await;
        let function = format!("mapping-single-call-reporter-{index}");
        given_reporting_function(&router, case, &function, &role, &bucket).await;

        let uuid = given_enabled_mapping(
            &router,
            case,
            &json!({
                "FunctionName": function,
                "EventSourceArn": source_arn,
                "BatchSize": row.batch_size,
                "Enabled": true,
            }),
        )
        .await;
        assert!(
            !uuid.is_empty(),
            "case {case:?}: the created mapping must report a UUID"
        );

        for body in row.sent {
            send_message(&router, case, &source_url, body, None).await;
        }

        let held = awaited_reports(&router, case, &bucket, row.sent).await;

        // Every message reached the handler, whose own write into Amazon S3 is what a client
        // reads — so the attached documents carried both the poller's reads and the report.
        let bodies = reported_bodies(&held);
        assert!(
            row.sent.iter().all(|body| bodies.contains(*body)),
            "case {case:?}: expected every message sent to be reported by the handler, the bucket \
             accounts for {bodies:?}"
        );
        // And nothing outside what was sent was ever reported.
        let expected: BTreeSet<String> = row.sent.iter().map(|body| (*body).to_string()).collect();
        assert_eq!(
            bodies, expected,
            "case {case:?}: expected the reports to account for exactly the messages that were \
             sent, the bucket accounts for {bodies:?}"
        );

        let grouped = per_invocation(&held);
        let batch_size = usize::try_from(row.batch_size).unwrap_or(usize::MAX);
        for (request, group) in &grouped {
            // One call was handed the whole of its batch at once: it reported as many records as
            // it left reports for.
            assert!(
                group.iter().all(|report| report.count == group.len()),
                "case {case:?}: the records of one batch travel in a single call, so the call \
                 {request:?} must report the {} record(s) it left reports for, got {group:?}",
                group.len()
            );
            // No call was handed more records than the mapping reads in.
            assert!(
                group.len() <= batch_size,
                "case {case:?}: one batch holds at most the mapping's BatchSize of {batch_size} \
                 record(s), and the call {request:?} was handed {}: {group:?}",
                group.len()
            );
            // A message is one record of one call: a call never accounts for a body twice.
            let within: BTreeSet<String> =
                group.iter().map(|report| report.body.clone()).collect();
            assert_eq!(
                within.len(),
                group.len(),
                "case {case:?}: the call {request:?} must account for each of its records once, \
                 got {group:?}"
            );
        }
        // A batch this mapping could not hold needed a call of its own: the backlog cannot have
        // been handed over in fewer calls than its ceiling allows.
        let fewest = row.sent.len().div_ceil(batch_size);
        assert!(
            grouped.len() >= fewest,
            "case {case:?}: {} message(s) read {batch_size} at a time take at least {fewest} \
             call(s) of the function, and the reports name {}: {grouped:?}",
            row.sent.len(),
            grouped.len()
        );

        // The mapping deleted what its invocations processed, so the queue drains.
        awaited_drain(&router, case, &source_url).await;
    }
}
