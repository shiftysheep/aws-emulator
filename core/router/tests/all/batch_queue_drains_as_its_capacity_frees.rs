// SPDX-License-Identifier: CC0-1.0

//! The CloudWatch Logs WIRE the assembled-emulator Batch suites of this directory share — and
//! the husk of the suite that first carried it.
//!
//! What the suite held — **`ComputeResource$maxvCpus` as a CONCURRENCY bound: the reservations
//! of the jobs placed on one environment never exceed it, a job whose reservation does not fit
//! waits unplaced in `RUNNABLE` with no attempt and no stream of its own, and it is placed once
//! a job holding capacity reaches a terminal status and gives that capacity back, so the
//! maximum SERIALISES the jobs rather than refusing any of them** — is driven over a SUPERSET of
//! its rows by two suites that remain:
//!
//! * `services/service-com-amazonaws-batch-awsbatchv20160810/tests/all/fractional_vcpu_reservations_fill_the_published_maximum.rs`,
//!   with `tests/all/wide_array_drains_under_its_capacity_cap.rs` driving its widest rows: they
//!   submit every job up front (this suite's own shape), vary the published maximum, what one
//!   job reserves of it (a quarter, a half and a whole vCPU) and how many jobs contend, and
//!   assert the bound off the jobs' OWN recorded windows — the deepest overlap equals what the
//!   maximum holds, and at least one job started only once another had stopped — on a fixture
//!   that mounts Batch, Amazon ECS, Amazon EC2, CloudWatch Logs and IAM over one engine;
//! * [`crate::batch_capacity_frees_when_its_holder_goes_terminal`], which keeps the hand-off on
//!   the ASSEMBLED router and varies what it generalises over further: when the held job
//!   arrives, what takes the holder terminal (its own program ending, and a `TerminateJob` that
//!   ends it while it runs), and what one job reserves of the maximum — reading the same
//!   orderings off `JobDetail$startedAt`/`stoppedAt` and off the log events' own timestamps.
//!
//! So nothing it asserted is unasserted now. What is kept here is the one thing other suites of
//! this directory reach for: [`logs`], the signed CloudWatch Logs call
//! [`crate::batch_running_window_follows_its_commanded_duration`] makes through it.
//!
//! Why the suite is a husk rather than gone: this crate's one integration-test target links
//! every service crate and every router suite, and the merge gate refuses a fix while that
//! binary's code reaches further than the x86-64 link limit — a binary that does not link
//! blocks every release. A second driving of a rule the crate that OWNS it already drives, over
//! the same services and with more rows, is where that reach is bought most cheaply, exactly
//! the trade the sibling husks of this directory record. The file itself stays only because the
//! fixer tool set that wrote it can write a file but not remove one; the next change able to
//! delete a path should fold [`logs`] into [`crate::logs_and_cloudwatch_wire`] and delete it.

use bytes::Bytes;
use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::batch_job_dependency_gate::REGION;

/// A SigV4 credential scope naming CloudWatch Logs, which is what routes the call below. The key
/// id and signature are not credentials: this harness runs with request authentication off.
fn logs_authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/logs/aws4_request, \
         SignedHeaders=host, Signature=0000"
    )
}

/// One CloudWatch Logs call, which must answer 200.
pub(crate) async fn logs(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("logs.{REGION}.amazonaws.com"))
        .header("authorization", logs_authorization())
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("Logs_20140328.{operation}"))
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed: Value = serde_json::from_slice(&payload)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&payload).into_owned()));
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CloudWatch Logs {operation}, got {status} with \
         {parsed}"
    );
    parsed
}
