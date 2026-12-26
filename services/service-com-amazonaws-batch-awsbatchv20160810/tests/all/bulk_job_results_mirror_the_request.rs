// SPDX-License-Identifier: CC0-1.0

//! How many results a BULK job call answers, held against how many entries its request sent.
//!
//! RULE under test: **a bulk job operation reports one result per ELEMENT of its `jobs`
//! list — "Batch reports the result for each job individually in the response"
//! (`CancelJobs`, `TerminateJobs`, `TerminateServiceJobs`) — so `successful` and `errors`
//! together carry exactly as many entries as the request sent, in request order, and an
//! identifier the request repeats is reported once per occurrence on whichever list it
//! belongs to.** That parity is what lets a caller correlate a bulk result to its own
//! request by position or by count; collapsing repeats would leave it unable to tell a job
//! that was processed from one that was never reported.
//!
//! The shape rule the per-entry `errors` list reports is the suite beside this one's
//! (`bulk_job_entry_identifiers`, `bulk_job_identifier_pattern_bounds`); what is asserted
//! here is the COUNT and the ORDER of the entries, over a table whose rows differ in how
//! often an identifier repeats (twice, three times, a whole list of one id), WHERE the
//! repeats sit (adjacent, separated, interleaved), whether the repeated entry is one this
//! service can address or one outside its identifier pattern, and how long the list is —
//! up to the documented maximum one request may carry.
//!
//! Every entry below is well formed but names nothing ("Jobs that can't be found are
//! treated as successfully processed") or is outside the identifier pattern, so no row
//! depends on a job existing: what the rows isolate is the reporting rule itself.

use serde_json::{json, Value};

use service_com_amazonaws_batch_awsbatchv20160810::state;

use crate::job_lifecycle::Batch;

/// The routes under test, those whose response reports a per-entry `errors` list
/// (`smithy_query(query="digest")`: each operation's `http.uri`).
const PER_ENTRY_ROUTES: &[&str] = &["/v1/canceljobs", "/v1/terminatejobs"];

/// The bulk route of the service-job plane, whose response reports `successful` only
/// (`TerminateServiceJobs`).
const SERVICE_JOB_ROUTE: &str = "/v1/terminateservicejobs";

/// The `code` a malformed job identifier is reported under, as the model documents it
/// (`smithy_query(query="doc", shape="CancelJobsErrorDetail", member="code")`:
/// "ValidationException - A job identifier in the request is malformed or isn't valid").
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// AWS's sentence for an identifier outside Batch's resource-name pattern: the fixed text
/// with the identifier echoed from the request as its only variable part.
fn unsupported_name_sentence(identifier: &str) -> String {
    format!("Provided name {identifier} is not supported pattern[a-zA-Z_0-9-]{{1,128}}")
}

/// Whether the published pattern `[a-zA-Z_0-9-]{1,128}` admits `identifier`, which is what
/// decides WHICH list the entry is reported on.
fn is_addressable(identifier: &str) -> bool {
    !identifier.is_empty()
        && identifier.len() <= 128
        && identifier
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// One row: the `jobs` list to send, described by what it varies.
struct Row {
    label: &'static str,
    jobs: Vec<String>,
}

/// A well-formed job id of the form this service mints, numbered so a row can name several.
fn minted(index: usize) -> String {
    format!("7ac7a43e-0000-4000-8000-00000000{index:04}")
}

/// The table: rows differ in how often an entry repeats, where the repeats sit, whether the
/// repeated entry is addressable or malformed, and how long the list is.
fn rows() -> Vec<Row> {
    let one = minted(1);
    let two = minted(2);
    let three = minted(3);
    let malformed = "has/a/slash".to_string();
    let spaced = "has a space".to_string();
    vec![
        Row {
            label: "one entry, named once",
            jobs: vec![one.clone()],
        },
        Row {
            label: "the same addressable id twice, adjacent",
            jobs: vec![one.clone(), one.clone()],
        },
        Row {
            label: "the same addressable id twice, separated by another",
            jobs: vec![one.clone(), two.clone(), one.clone()],
        },
        Row {
            label: "the same addressable id three times",
            jobs: vec![one.clone(), one.clone(), one.clone()],
        },
        Row {
            label: "two ids interleaved, each named twice",
            jobs: vec![one.clone(), two.clone(), one.clone(), two.clone()],
        },
        Row {
            label: "a malformed id repeated beside an addressable one repeated",
            jobs: vec![
                malformed.clone(),
                one.clone(),
                malformed.clone(),
                one.clone(),
            ],
        },
        Row {
            label: "two malformed ids, each repeated, and one addressable id",
            jobs: vec![
                malformed.clone(),
                spaced.clone(),
                one.clone(),
                spaced.clone(),
                malformed.clone(),
            ],
        },
        Row {
            label: "nothing but one malformed id, three times",
            jobs: vec![spaced.clone(), spaced.clone(), spaced.clone()],
        },
        Row {
            label: "three distinct ids, none repeated",
            jobs: vec![one.clone(), two.clone(), three.clone()],
        },
        Row {
            // The documented per-request maximum (`state::limits::MAX_BULK_JOBS`), filled
            // with one id repeated: the longest list a request may carry still answers one
            // result per element.
            label: "the documented maximum, all one id",
            jobs: vec![one.clone(); state::limits::MAX_BULK_JOBS],
        },
        Row {
            // The same bound, alternating an addressable id and a malformed one, so both
            // lists are long at once.
            label: "the documented maximum, alternating addressable and malformed",
            jobs: (0..state::limits::MAX_BULK_JOBS)
                .map(|index| {
                    if index % 2 == 0 {
                        one.clone()
                    } else {
                        malformed.clone()
                    }
                })
                .collect(),
        },
    ]
}

/// The `successful` list a row expects: its addressable entries, in request order, one per
/// element.
fn expected_successful(row: &Row) -> Vec<String> {
    row.jobs
        .iter()
        .filter(|job| is_addressable(job))
        .cloned()
        .collect()
}

/// The `errors` list a row expects: one `ValidationException` detail per non-addressable
/// element, in request order.
fn expected_errors(row: &Row) -> Vec<Value> {
    row.jobs
        .iter()
        .filter(|job| !is_addressable(job))
        .map(|job| {
            json!({
                "job": job,
                "code": VALIDATION_EXCEPTION,
                "message": unsupported_name_sentence(job),
            })
        })
        .collect()
}

/// RULE: each per-entry bulk job route answers one result per element of `jobs` — the two
/// lists together as long as the request, in request order, with a repeated identifier
/// reported once per occurrence.
#[tokio::test]
async fn a_bulk_job_call_answers_one_result_per_request_element() {
    let batch = Batch::new();
    for route in PER_ENTRY_ROUTES {
        for row in rows() {
            let case = format!("{route}: {}", row.label);
            let (status, answered) = batch
                .call(
                    route,
                    json!({"jobs": &row.jobs, "reason": "reconcile the results"}),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case}: the result is reported per job, so the call answers 200, got \
                 {status} {answered}"
            );

            let successful = expected_successful(&row);
            let errors = expected_errors(&row);
            assert_eq!(
                answered["successful"],
                json!(successful),
                "case {case}: expected successful {successful:?}, got {answered}"
            );
            assert_eq!(
                answered["errors"],
                json!(errors),
                "case {case}: expected errors {errors:?}, got {answered}"
            );

            // The parity itself, stated as the count a caller reconciles against.
            let reported = answered["successful"]
                .as_array()
                .map_or(0, Vec::len)
                + answered["errors"].as_array().map_or(0, Vec::len);
            assert_eq!(
                reported,
                row.jobs.len(),
                "case {case}: expected {} results for {} request elements, got {reported} \
                 ({answered})",
                row.jobs.len(),
                row.jobs.len()
            );
        }
    }
}

/// RULE (the same rule on the service-job plane): `TerminateServiceJobs` answers one
/// `successful` entry per element of its `jobs` list — every id it names is "treated as
/// successfully processed", so the list it answers is the request's own, repeats included.
///
/// Only the rows whose every entry is an identifier this service can address are sent here:
/// what a service-job identifier outside the pattern earns is not this rule, and the plane's
/// own suites own it.
#[tokio::test]
async fn a_bulk_service_job_termination_answers_one_result_per_request_element() {
    let batch = Batch::new();
    for row in rows()
        .into_iter()
        .filter(|row| row.jobs.iter().all(|job| is_addressable(job)))
    {
        let case = format!("{SERVICE_JOB_ROUTE}: {}", row.label);
        let (status, answered) = batch
            .call(
                SERVICE_JOB_ROUTE,
                json!({"jobs": &row.jobs, "reason": "reconcile the results"}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case}: the result is reported per service job, so the call answers 200, \
             got {status} {answered}"
        );
        assert_eq!(
            answered["successful"],
            json!(row.jobs),
            "case {case}: expected one entry per request element, got {answered}"
        );
        assert_eq!(
            answered["errors"],
            json!([] as [Value; 0]),
            "case {case}: no id this service could address failed, got {answered}"
        );
    }
}
