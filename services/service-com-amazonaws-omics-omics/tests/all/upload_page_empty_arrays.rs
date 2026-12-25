// SPDX-License-Identifier: CC0-1.0

//! What the two listings of a MULTIPART READ SET UPLOAD answer for a page that produced no
//! item, end to end over the wire this service speaks.
//!
//! RULE: whether an empty page states the item member its `@paginated` trait binds with null or
//! as the EMPTY ARRAY is a property of the OPERATION; `ListMultipartReadSetUploads` and
//! `ListReadSetUploadParts` are operations that carry it as the empty array, so every empty page
//! of either one carries its member as `[]` — whatever emptied the page — and a client paging
//! them reads a page of no items rather than a member that is not there.
//!
//! The rows differ along what the rule generalises over: WHICH of the two listings answers,
//! WHICH member it reports its page in (`uploads`, `parts`), and WHY the page is empty (nothing
//! was ever held, the only record was removed by an abort or a completion, the selector names a
//! part source nothing was uploaded to, a part source whose part was refused, or a filter
//! narrowed the page to nothing). The other end of the rule — a page that DID produce items
//! carries them, and the member goes back to `[]` once the last record is gone — and its SCOPE —
//! another listing of the same plane is untouched — are asserted beside it.

use serde_json::{json, Value};

use crate::multipart_read_set_uploads::{
    create_store, create_upload, created_upload_id, emulator_holding_its_engine, list_uploads,
};
use crate::abort_multipart_read_set_upload::abort_upload;
use crate::read_set_upload_parts::{
    complete_upload, list_parts, list_read_sets, parts_list, upload_all, upload_part,
};

/// The two values of the modelled `ReadSetPartSource`, the selector `ListReadSetUploadParts`
/// requires.
/// Source: `smithy_query(query="shape", shape="ReadSetPartSource")` -> SOURCE1 | SOURCE2.
const SOURCE1: &str = "SOURCE1";
const SOURCE2: &str = "SOURCE2";

/// One FASTQ read, enough for a part a store accepts and an upload that completes.
const ONE_READ: &[u8] = b"@one\nACGT\n+\nIIII\n";

/// An instant no part uploaded by this suite can have been created after, so the
/// `createdAfter` bound naming it narrows a part source that DOES hold a part to nothing.
/// Source: the `createdAfter` member of `ReadSetUploadPartListFilter`
/// (`smithy_query(query="shape", shape="ReadSetUploadPartListFilter")`), a `date-time`.
const AFTER_EVERY_PART: &str = "2100-01-01T00:00:00Z";

/// A source format with no second source file, so a `SOURCE2` part of it is refused and that
/// part source holds nothing.
/// Source: the `sourceFileType` member of `CreateMultipartReadSetUploadRequest` (`FileType`).
const SINGLE_FILE_FORMAT: &str = "UBAM";

/// The request body an upload of `name` is initiated with.
fn upload_request(name: &str, source_file_type: &str) -> Value {
    json!({
        "name": name,
        "sourceFileType": source_file_type,
        "subjectId": "subject-empty-pages",
        "sampleId": "sample-empty-pages",
    })
}

/// Assert the 200 listing in `body` states `member` as the empty array.
fn assert_empty_array(case: &str, member: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from the listing, got {status} with {body:?}"
    );
    assert_eq!(
        body.get(member),
        Some(&json!([])),
        "case {case:?}: a page that produced no item states {member} as an empty array, got \
         {body:?}"
    );
}

/// The items of a 200 listing that DID produce some, after asserting the status.
fn page_items(case: &str, member: &str, status: u16, body: &Value) -> Vec<Value> {
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from the listing, got {status} with {body:?}"
    );
    body.get(member)
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!("case {case:?}: a page that produced items states {member}, got {body:?}")
        })
        .clone()
}

#[tokio::test]
async fn every_empty_page_of_an_upload_listing_states_an_empty_array() {
    let (router, _engine) = emulator_holding_its_engine();
    let store = create_store(&router, "the empty-page store").await;

    // Nothing was ever held: the store carries no upload in progress at all.
    let (status, body) = list_uploads(&router, &store, "", None).await;
    assert_empty_array("a store holding no upload", "uploads", status, &body);

    // The only upload is ABORTED — the documented way to observe that the abort took effect.
    let (status, created) = create_upload(
        &router,
        &store,
        &upload_request("the aborted upload", "FASTQ"),
    )
    .await;
    let aborted = created_upload_id("the aborted upload", status, &created);
    let (status, body) = abort_upload(&router, &store, &aborted).await;
    assert_eq!(
        status, 200,
        "case \"the aborted upload\": expected 200 from AbortMultipartReadSetUpload, got {status} \
         with {body:?}"
    );
    let (status, body) = list_uploads(&router, &store, "", None).await;
    assert_empty_array("the store's only upload aborted", "uploads", status, &body);

    // The only upload is COMPLETED: an upload that formed a read set is no longer in progress
    // either, so the same listing is empty again.
    let (status, created) = create_upload(
        &router,
        &store,
        &upload_request("the completed upload", "FASTQ"),
    )
    .await;
    let completed = created_upload_id("the completed upload", status, &created);
    let uploaded = upload_all(
        &router,
        "the completed upload",
        &store,
        &completed,
        &[(SOURCE1, 1, ONE_READ.to_vec())],
    )
    .await;
    let (status, body) = complete_upload(&router, &store, &completed, &parts_list(&uploaded)).await;
    assert_eq!(
        status, 200,
        "case \"the completed upload\": expected 200 from CompleteMultipartReadSetUpload, got \
         {status} with {body:?}"
    );
    let (status, body) = list_uploads(&router, &store, "", None).await;
    assert_empty_array("the store's only upload completed", "uploads", status, &body);
}

#[tokio::test]
async fn every_empty_part_page_of_an_upload_states_an_empty_array() {
    let (router, _engine) = emulator_holding_its_engine();
    let store = create_store(&router, "the empty-part-page store").await;

    // An upload nothing has been uploaded to at all: both part sources produce a page of
    // nothing.
    let (status, created) = create_upload(
        &router,
        &store,
        &upload_request("an upload holding no part", "FASTQ"),
    )
    .await;
    let empty_upload = created_upload_id("an upload holding no part", status, &created);
    for part_source in [SOURCE1, SOURCE2] {
        let case = format!("the {part_source} of an upload holding no part");
        let (status, body) = list_parts(
            &router,
            &store,
            &empty_upload,
            "",
            &json!({ "partSource": part_source }),
        )
        .await;
        assert_empty_array(&case, "parts", status, &body);
    }

    // One part was uploaded to the FIRST source: the SECOND source of the same upload still
    // holds nothing, so what the member carries follows the PAGE and not the upload.
    let uploaded = upload_all(
        &router,
        "a first-source part",
        &store,
        &empty_upload,
        &[(SOURCE1, 1, ONE_READ.to_vec())],
    )
    .await;
    let (status, body) = list_parts(
        &router,
        &store,
        &empty_upload,
        "",
        &json!({ "partSource": SOURCE2 }),
    )
    .await;
    assert_empty_array(
        "the second source of an upload whose part went to the first",
        "parts",
        status,
        &body,
    );

    // The same part source, now narrowed by an instant bound no part falls after.
    let (status, body) = list_parts(
        &router,
        &store,
        &empty_upload,
        "",
        &json!({ "partSource": SOURCE1, "filter": { "createdAfter": AFTER_EVERY_PART } }),
    )
    .await;
    assert_empty_array(
        "a part source narrowed by a bound no part falls after",
        "parts",
        status,
        &body,
    );
    assert_eq!(
        uploaded.len(),
        1,
        "case \"a first-source part\": the part uploaded above is the one the bound filtered out"
    );

    // A part source a REFUSED part stored nothing for: the second source of an upload whose
    // format has none — the listing is how a caller verifies the refusal stored nothing.
    let (status, created) = create_upload(
        &router,
        &store,
        &upload_request("a single-file upload", SINGLE_FILE_FORMAT),
    )
    .await;
    let single_file = created_upload_id("a single-file upload", status, &created);
    let (status, body) = upload_part(&router, &store, &single_file, SOURCE2, 1, ONE_READ).await;
    assert_eq!(
        status, 400,
        "case \"a refused second-source part\": a {SINGLE_FILE_FORMAT} upload has no second \
         source, got {status} with {body:?}"
    );
    let (status, body) = list_parts(
        &router,
        &store,
        &single_file,
        "",
        &json!({ "partSource": SOURCE2 }),
    )
    .await;
    assert_empty_array(
        "the second source whose part was refused",
        "parts",
        status,
        &body,
    );
}

#[tokio::test]
async fn a_page_that_produced_items_carries_them_until_the_last_record_is_gone() {
    let (router, _engine) = emulator_holding_its_engine();
    let store = create_store(&router, "the round-trip store").await;
    let (status, created) = create_upload(
        &router,
        &store,
        &upload_request("the one upload", "FASTQ"),
    )
    .await;
    let upload = created_upload_id("the one upload", status, &created);
    upload_all(
        &router,
        "the one upload",
        &store,
        &upload,
        &[(SOURCE1, 1, ONE_READ.to_vec())],
    )
    .await;

    // Both listings report what they hold: one upload in progress, one part under its first
    // source.
    let (status, body) = list_uploads(&router, &store, "", None).await;
    let uploads = page_items("the store holding one upload", "uploads", status, &body);
    assert_eq!(
        uploads.len(),
        1,
        "case \"the store holding one upload\": expected the one upload listed, got {body:?}"
    );
    let (status, body) = list_parts(
        &router,
        &store,
        &upload,
        "",
        &json!({ "partSource": SOURCE1 }),
    )
    .await;
    let parts = page_items("the upload holding one part", "parts", status, &body);
    assert_eq!(
        parts.len(),
        1,
        "case \"the upload holding one part\": expected the one part listed, got {body:?}"
    );

    // The upload is aborted: its record is gone, so both listings answer the empty array the
    // rule states, and the part listing of an upload that no longer exists is a refusal rather
    // than a page (the listing reads through the upload).
    let (status, body) = abort_upload(&router, &store, &upload).await;
    assert_eq!(
        status, 200,
        "case \"the one upload\": expected 200 from AbortMultipartReadSetUpload, got {status} \
         with {body:?}"
    );
    let (status, body) = list_uploads(&router, &store, "", None).await;
    assert_empty_array("the store after its last upload is gone", "uploads", status, &body);
}

#[tokio::test]
async fn another_listing_of_the_same_plane_still_states_its_item_member_with_nothing() {
    // The SCOPE of the rule: it is the operation's own, so the storage plane's other listings
    // keep this API's other convention — this is not a blanket "always emit []" rule.
    let (router, _engine) = emulator_holding_its_engine();
    let store = create_store(&router, "the scope store").await;
    let (status, body) = list_read_sets(&router, &store, "", None).await;
    assert_eq!(
        status, 200,
        "case \"ListReadSets over a store holding none\": expected 200, got {status} with {body:?}"
    );
    assert_eq!(
        body.get("readSets"),
        Some(&Value::Null),
        "case \"ListReadSets over a store holding none\": expected the member stated with \
         nothing, got {body:?}"
    );

    // And the upload listing answering in the same store still carries its empty array, so the
    // two conventions hold side by side rather than one replacing the other.
    let (status, body) = list_uploads(&router, &store, "", None).await;
    assert_empty_array(
        "ListMultipartReadSetUploads beside ListReadSets",
        "uploads",
        status,
        &body,
    );
}
