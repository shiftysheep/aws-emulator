// SPDX-License-Identifier: CC0-1.0

//! What a sequence store's JOB listings carry in their item member when the page they answer
//! produced no item, end to end over the wire this service speaks.
//!
//! RULE: a listing of this service's storage plane always STATES the member its `@paginated`
//! trait binds as its `items`, and a page that produced no item states it with NULL rather than
//! with an empty array: the body carries the member, and its value says the call reports no
//! collection there instead of a collection of zero elements. `src/service/collection_members.rs`
//! applies the rule, `tests/all/collection_member_presence.rs` pins it across every listing of
//! this API at once, and the listings whose own convention IS the empty array are pinned by
//! `tests/all/upload_page_empty_arrays.rs` and `tests/all/workflow_plane_page_items.rs`. This
//! suite pins it where a page of nothing is what a JOB listing of a sequence store answers,
//! which is the form a client paging a store with no job in flight reads.
//!
//! WHY NULL AND NOT AN ABSENT MEMBER, for a later reader tempted to "fix" this to omission: the
//! recorded answers these two listings were last read against carry the member. Leaving it off
//! the body instead — which an SDK reads identically, since an absent optional list and a null
//! one both deserialize to nothing — was tried and diverges from the recording at the body ROOT,
//! for both recorded answers (the activation-job and the import-job listing of a store with no
//! such job). The member is part of what this API sends; only its value says the page produced
//! nothing.
//!
//! The rows differ along what the rule generalises over: WHICH job listing of one sequence
//! store answers (activation, import and export jobs — the three job families the storage plane
//! serves for a store), WHY the page produced nothing (the store holds no job of that kind at
//! all, or a filter narrowed the page to nothing while the store DOES hold one, or the page
//! belongs to another store), and the other end of the rule — a page that produced a job
//! carries it in that very member.
//!
//! What it reads that `collection_member_presence` does not: that suite asserts the FORM of the
//! item member across every listing of this API at once, from an emulator and the stores it
//! holds nothing in. Here the WHOLE body of such a page is asserted — these responses model the
//! item member and `nextToken` and nothing else, so a last page of nothing is that member alone
//! — and the page is emptied by a FILTER while the store holds a job, which is what says the
//! member's form follows the page a call produced rather than the collection the store holds.

use serde_json::{json, Value};

use crate::private_workflow_runs::{call, emulator, page_of};
use crate::read_set_data_reads::form_read_set;
use crate::read_set_imports::{
    create_store as create_store_for_imports, emulator_with_bucket, stage, start_import, BUCKET,
    ROLE_ARN,
};
use crate::sequence_stores::{create_store, created_store_id};

/// One FASTQ read: enough for the read set an activation job names, and for a staged source
/// file an import job reads.
const ONE_READ: &[u8] = b"@one\nACGT\n+\nIIII\n";

/// The key the staged source file of the import below lives under.
const SOURCE_KEY: &str = "job-page-members/first.fastq";

/// An instant no job this suite starts can have been created after, so a `createdAfter` bound
/// naming it narrows a store that DOES hold a job down to a page of nothing.
/// Source: the `createdAfter` member of `ActivateReadSetFilter` and of `ImportReadSetFilter`
/// (`smithy_query(query="shape", shape="ActivateReadSetFilter,ImportReadSetFilter")`), a
/// `date-time`.
const AFTER_EVERY_JOB: &str = "2100-01-01T00:00:00Z";

/// A modelled job status no job this suite starts ever reaches: a job is cancelled only by a
/// cancel, which none of these rows issues.
/// Source: `smithy_query(query="shape", shape="ReadSetActivationJobStatus")` -> SUBMITTED |
/// IN_PROGRESS | CANCELLING | CANCELLED | FAILED | COMPLETED | COMPLETED_WITH_FAILURES.
const UNREACHED_STATUS: &str = "CANCELLED";

/// Every job listing one sequence store serves: the row's name, the path segment it is bound
/// to under `/sequencestore/{sequenceStoreId}`, and the member it reports its page in.
/// Source: `smithy_query(query="operation", operation="ListReadSetActivationJobs,
/// ListReadSetImportJobs,ListReadSetExportJobs")` — the `POST` http binding of each and the
/// `@paginated` `items` member it reports its page in.
const JOB_LISTINGS: &[(&str, &str, &str)] = &[
    (
        "ListReadSetActivationJobs",
        "activationjobs",
        "activationJobs",
    ),
    ("ListReadSetImportJobs", "importjobs", "importJobs"),
    ("ListReadSetExportJobs", "exportjobs", "exportJobs"),
];

/// Assert the 200 body of a listing STATES `member` and states it with null — the member is on
/// the wire, carrying nothing, rather than carrying an empty array or being left off the body.
fn assert_page_of_nothing(case: &str, member: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from the listing, got {status} with {body:?}"
    );
    let reported = body
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: expected a JSON object, got {body:?}"));
    assert!(
        reported.contains_key(member),
        "case {case:?}: every page states its {member} member, got {body:?}"
    );
    assert_eq!(
        reported.get(member),
        Some(&Value::Null),
        "case {case:?}: a page that produced no item states {member} with null, got {body:?}"
    );
}

/// The `id` of every item a 200 listing carried in `member`, in the order it carried them.
///
/// The page is read with this crate's one reader of a listing page
/// (`private_workflow_runs::page_of`) rather than a second copy of it; what the body of a page
/// of NOTHING carries is asserted by [`assert_page_of_nothing`], which that reader does not
/// judge.
fn item_ids(case: &str, member: &str, status: u16, body: &Value) -> Vec<String> {
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from the listing, got {status} with {body:?}"
    );
    page_of(case, member, body)
        .iter()
        .map(|item| {
            item.get("id")
                .and_then(Value::as_str)
                .unwrap_or("<no id>")
                .to_string()
        })
        .collect()
}

#[tokio::test]
async fn a_store_holding_no_job_states_every_job_listings_item_member_with_null() {
    let router = emulator();
    let (status, body) = create_store(&router, &json!({ "name": "a store holding no job" })).await;
    let store = created_store_id("a store holding no job", status, &body);

    for (listing, segment, member) in JOB_LISTINGS {
        let (status, body) = call(
            &router,
            "POST",
            &format!("/sequencestore/{store}/{segment}"),
            Some(&json!({})),
        )
        .await;
        assert_page_of_nothing(listing, member, status, &body);
        // Each of these listings models exactly two members, the item list and `nextToken`
        // (`smithy_query(query="shape", shape="ListReadSetActivationJobsResponse,
        // ListReadSetImportJobsResponse")`), and a last page carries no token, so the item
        // member stated with null is the whole of what a page of nothing answers.
        assert_eq!(
            body,
            json!({ *member: Value::Null }),
            "case {listing:?}: a last page of nothing states its item member and nothing else, \
             got {body:?}"
        );
    }
}

#[tokio::test]
async fn an_activation_job_listing_follows_its_page_and_not_the_store() {
    let router = emulator();
    let (status, body) = create_store(&router, &json!({ "name": "a store holding a job" })).await;
    let store = created_store_id("a store holding a job", status, &body);
    let read_set = form_read_set(
        &router,
        "the read set the job activates",
        &store,
        &[("SOURCE1", 1, ONE_READ.to_vec())],
    )
    .await;
    let (status, started) = call(
        &router,
        "POST",
        &format!("/sequencestore/{store}/activationjob"),
        Some(&json!({ "sources": [{ "readSetId": read_set }] })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the started activation job\": expected HTTP 200 from \
         StartReadSetActivationJob, got {status} with {started:?}"
    );
    let job = started
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!("case \"the started activation job\": the start reported no id, got {started:?}")
        })
        .to_string();

    // The page that DOES produce the job carries it in the very member a page of nothing states
    // with null, so the two forms are told apart by the page and not by the operation.
    let (status, body) = call(
        &router,
        "POST",
        &format!("/sequencestore/{store}/activationjobs"),
        Some(&json!({})),
    )
    .await;
    assert_eq!(
        item_ids(
            "the store's one activation job",
            "activationJobs",
            status,
            &body
        ),
        vec![job.clone()],
        "case \"the store's one activation job\": expected the started job listed, got {body:?}"
    );

    // (the row, the filter that narrows the page to nothing) — one per member of
    // `ActivateReadSetFilter` that cannot match the job the store holds.
    let narrowed: &[(&str, Value)] = &[
        (
            "narrowed by an instant bound no job falls inside",
            json!({ "createdAfter": AFTER_EVERY_JOB }),
        ),
        (
            "narrowed by a status no job reached",
            json!({ "status": UNREACHED_STATUS }),
        ),
    ];
    for (case, filter) in narrowed {
        let (status, body) = call(
            &router,
            "POST",
            &format!("/sequencestore/{store}/activationjobs"),
            Some(&json!({ "filter": filter })),
        )
        .await;
        assert_page_of_nothing(case, "activationJobs", status, &body);
    }

    // And the unfiltered listing still produces the job afterwards: what the member carries
    // follows the page a call produced, and reading a page changed nothing.
    let (status, body) = call(
        &router,
        "POST",
        &format!("/sequencestore/{store}/activationjobs"),
        Some(&json!({})),
    )
    .await;
    assert_eq!(
        item_ids(
            "the store's one activation job, read again",
            "activationJobs",
            status,
            &body
        ),
        vec![job],
        "case \"the store's one activation job, read again\": expected the started job listed, \
         got {body:?}"
    );
}

#[tokio::test]
async fn an_import_job_listing_follows_its_page_and_not_the_store() {
    // A read set import READS its source out of the object store that holds it, so this row is
    // driven on the harness `read_set_imports` owns: this service beside Amazon S3 on one
    // engine, with the source staged through S3's own `PutObject`.
    let emulator = emulator_with_bucket().await;
    stage(&emulator, SOURCE_KEY, ONE_READ).await;
    let store = create_store_for_imports(&emulator, "a store holding an import job").await;
    let (status, started) = start_import(
        &emulator,
        &store,
        &json!({
            "roleArn": ROLE_ARN,
            "sources": [{
                "sourceFiles": { "source1": format!("s3://{BUCKET}/{SOURCE_KEY}") },
                "sourceFileType": "FASTQ",
                "subjectId": "subject-job-page-members",
                "sampleId": "sample-job-page-members",
                "name": "read-set-job-page-members",
            }],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the started import job\": expected HTTP 200 from StartReadSetImportJob, got \
         {status} with {started:?}"
    );
    let job = started
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!("case \"the started import job\": the start reported no id, got {started:?}")
        })
        .to_string();

    let (status, body) = emulator
        .call(
            "POST",
            &format!("/sequencestore/{store}/importjobs"),
            Some(&json!({})),
        )
        .await;
    assert_eq!(
        item_ids("the store's one import job", "importJobs", status, &body),
        vec![job],
        "case \"the store's one import job\": expected the started job listed, got {body:?}"
    );

    // The same store, with the page narrowed to nothing: the member is stated with null again.
    let (status, body) = emulator
        .call(
            "POST",
            &format!("/sequencestore/{store}/importjobs"),
            Some(&json!({ "filter": { "createdAfter": AFTER_EVERY_JOB } })),
        )
        .await;
    assert_page_of_nothing(
        "an import listing narrowed by an instant bound no job falls inside",
        "importJobs",
        status,
        &body,
    );

    // A store of the same emulator holding no import job at all states the member with null
    // too, so one store's page never reports another's jobs.
    let other = create_store_for_imports(&emulator, "a store holding no import job").await;
    let (status, body) = emulator
        .call(
            "POST",
            &format!("/sequencestore/{other}/importjobs"),
            Some(&json!({})),
        )
        .await;
    assert_page_of_nothing(
        "an import listing of a store holding no job",
        "importJobs",
        status,
        &body,
    );
}
