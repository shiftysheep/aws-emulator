// SPDX-License-Identifier: CC0-1.0

//! The ceiling on an archive uploaded INLINE, and the refusal for one past it.
//!
//! RULE: "`AccountLimit$CodeSizeZipped`: The maximum size of a deployment package when it's
//! uploaded directly to Lambda" is the ceiling on the archive a request carries inline —
//! `FunctionCode$ZipFile` on a create, `UpdateFunctionCodeRequest$ZipFile` on an update and
//! `LayerVersionContentInput$ZipFile` on a layer publish are all uploaded directly — so an
//! archive AT that limit is accepted and one byte past it is refused on its SIZE: HTTP 413
//! under the error code AWS's answer names on the wire (`RequestEntityTooLargeException`, the
//! wire code of the modelled `RequestTooLargeException`, `@error("client")` with
//! `@httpError(413)`), stating that limit and nothing of the request — `Zipped size must be
//! smaller than <limit> bytes` — with nothing created, nothing replaced and no version
//! minted.
//!
//! The ceiling on the ARCHIVE is not the quota on the REQUEST that carries it: an archive
//! travels inline as base64, so a request carrying one at the limit is larger than the limit,
//! and an operation whose own published request quota is below that figure refuses such a
//! request on the request's size first, in that quota's own sentence
//! (`inline_archive_request_quota.rs` is the reading of those quotas). `CreateFunction` is
//! such an operation, which is why the acceptance half of the rule is asserted on the two
//! writes whose published quota admits an archive at the limit.
//!
//! The cases differ along what the rule generalises over: WHICH write carries the archive
//! (each of the three) and the size of that archive, at the published limit and one byte past
//! it. That limit is tens of megabytes, so each case drives as few such uploads as the rule
//! needs; the boundary either side of it is asserted row by row where the sentence is stated
//! (`crate::state::direct_upload_size_refusal`'s own test).

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    json_call, make_activation_due, package_bytes, router_on, zip_file, Answer, ROLE,
};

/// The error code AWS's answer to a request past a size ceiling names on the wire.
const TOO_LARGE_CODE: &str = "RequestEntityTooLargeException";

/// The limit the refusal states: `GetAccountSettings` reports this figure as
/// `AccountLimit$CodeSizeZipped`, and the test writes it out rather than importing it, so a
/// wrong value in the emulator fails a case.
const CODE_SIZE_ZIPPED: usize = 52_428_800;

/// The sentence an archive past the limit is refused with.
const REFUSAL: &str = "Zipped size must be smaller than 52428800 bytes";

/// An inline archive of `length` bytes, carried the way the harness carries any blob member
/// (`zip_file`, base64 as restJson1 spells one in a JSON body). The rule is about the SIZE of
/// the archive, so the bytes carry nothing else.
fn inline_archive(length: usize) -> Value {
    zip_file(&vec![0u8; length])
}

/// Assert that `answer` is the archive-size refusal, naming `case`.
fn assert_refused(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 413,
        "case {case:?}: expected HTTP 413, got {} {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    assert_eq!(
        answer.error_code(),
        TOO_LARGE_CODE,
        "case {case:?}: expected {TOO_LARGE_CODE}, got {}",
        answer.error_code()
    );
    assert_eq!(
        answer.string("Message").as_deref(),
        Some(REFUSAL),
        "case {case:?}: expected {REFUSAL:?}, got {}",
        String::from_utf8_lossy(&answer.body)
    );
}

/// `GetFunction` on `name`.
async fn read_function(router: &MultiServiceRouter, name: &str) -> Answer {
    let uri = format!("/2015-03-31/functions/{name}");
    json_call(router, "GET", &uri, &Value::Null).await
}

/// Create one `python3.12` function holding `archive` inline.
async fn create(router: &MultiServiceRouter, name: &str, archive: Value) -> Answer {
    json_call(
        router,
        "POST",
        "/2015-03-31/functions",
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Code": { "ZipFile": archive },
        }),
    )
    .await
}

/// A deployment package AT the limit is accepted and stored whole, and one byte past it is
/// refused `413` with nothing replaced — asserted on `UpdateFunctionCode`, whose own
/// published request quota admits a request carrying an archive of that size.
#[tokio::test]
async fn a_code_update_takes_a_package_at_the_limit_and_refuses_one_byte_past_it() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let created = create(&router, "at-the-limit", zip_file(&package_bytes(64))).await;
    assert_eq!(
        created.status, 201,
        "CreateFunction must succeed, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(&engine);

    let accepted = json_call(
        &router,
        "PUT",
        "/2015-03-31/functions/at-the-limit/code",
        &json!({ "ZipFile": inline_archive(CODE_SIZE_ZIPPED) }),
    )
    .await;
    assert_eq!(
        accepted.status, 200,
        "case \"exactly the limit\": expected HTTP 200 from UpdateFunctionCode, got {} {}",
        accepted.status,
        String::from_utf8_lossy(&accepted.body)
    );
    let stored = accepted.json()["CodeSize"].as_i64();
    assert_eq!(
        stored,
        i64::try_from(CODE_SIZE_ZIPPED).ok(),
        "case \"exactly the limit\": expected the package to be stored whole, got CodeSize \
         {stored:?}"
    );

    let refused = json_call(
        &router,
        "PUT",
        "/2015-03-31/functions/at-the-limit/code",
        &json!({ "ZipFile": inline_archive(CODE_SIZE_ZIPPED + 1) }),
    )
    .await;
    assert_refused("one byte past the limit, on UpdateFunctionCode", &refused);

    let kept = read_function(&router, "at-the-limit").await;
    let held = kept.json()["Configuration"]["CodeSize"].as_i64();
    assert_eq!(
        held,
        i64::try_from(CODE_SIZE_ZIPPED).ok(),
        "case \"one byte past the limit, on UpdateFunctionCode\": the refused update must \
         have left the stored package, got CodeSize {held:?}"
    );
}

/// A layer archive is uploaded directly too, so it is held to the same limit: one AT the
/// limit mints a version holding the whole archive, and one byte past it is refused `413`
/// with no second version minted.
#[tokio::test]
async fn a_layer_publish_takes_an_archive_at_the_limit_and_refuses_one_byte_past_it() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    let published = json_call(
        &router,
        "POST",
        "/2018-10-31/layers/sized/versions",
        &json!({ "Content": { "ZipFile": inline_archive(CODE_SIZE_ZIPPED) } }),
    )
    .await;
    assert_eq!(
        published.status, 201,
        "case \"exactly the limit\": expected HTTP 201 from PublishLayerVersion, got {} {}",
        published.status,
        String::from_utf8_lossy(&published.body)
    );
    let stored = published.json()["Content"]["CodeSize"].as_i64();
    assert_eq!(
        stored,
        i64::try_from(CODE_SIZE_ZIPPED).ok(),
        "case \"exactly the limit\": expected the archive to be stored whole, got CodeSize \
         {stored:?}"
    );

    let refused = json_call(
        &router,
        "POST",
        "/2018-10-31/layers/sized/versions",
        &json!({ "Content": { "ZipFile": inline_archive(CODE_SIZE_ZIPPED + 1) } }),
    )
    .await;
    assert_refused("one byte past the limit, on PublishLayerVersion", &refused);

    let listed = json_call(
        &router,
        "GET",
        "/2018-10-31/layers/sized/versions",
        &Value::Null,
    )
    .await;
    let versions = listed.json()["LayerVersions"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default();
    assert_eq!(
        versions, 1,
        "case \"one byte past the limit, on PublishLayerVersion\": the refused publish must \
         have minted no second version, got {} {}",
        listed.status,
        String::from_utf8_lossy(&listed.body)
    );
}

/// A create carrying an archive at the limit is larger than the quota AWS publishes for
/// `CreateFunction`'s own request, so it is refused on the REQUEST's size — in that quota's
/// sentence, naming the quota and the operation — before the archive is read as a package at
/// all, and nothing is created.
#[tokio::test]
async fn a_create_carrying_an_archive_at_the_limit_passes_its_own_request_quota() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    let refused = create(
        &router,
        "past-the-request-quota",
        inline_archive(CODE_SIZE_ZIPPED),
    )
    .await;
    assert_eq!(
        refused.status, 413,
        "case \"an archive at the limit, on CreateFunction\": expected HTTP 413, got {} {}",
        refused.status,
        String::from_utf8_lossy(&refused.body)
    );
    assert_eq!(
        refused.error_code(),
        TOO_LARGE_CODE,
        "case \"an archive at the limit, on CreateFunction\": expected {TOO_LARGE_CODE}, got {}",
        refused.error_code()
    );
    let expected = "Request must be smaller than 69905067 bytes for the CreateFunction operation";
    assert_eq!(
        refused.string("Message").as_deref(),
        Some(expected),
        "case \"an archive at the limit, on CreateFunction\": expected {expected:?}, got {}",
        String::from_utf8_lossy(&refused.body)
    );

    let read = read_function(&router, "past-the-request-quota").await;
    assert_eq!(
        read.status, 404,
        "case \"an archive at the limit, on CreateFunction\": the refused create must have \
         made no function, got {} {}",
        read.status,
        String::from_utf8_lossy(&read.body)
    );
}
