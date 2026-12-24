// SPDX-License-Identifier: CC0-1.0

//! What a call on an object version's OBJECT LOCK does when the address resolves to a DELETE
//! MARKER.
//!
//! The rule under test: **the version an Object Lock subresource call addresses is the one
//! its `versionId` names, or the key's CURRENT version when it names none — so a call behind
//! a delete marker resolves to that marker and is refused for the METHOD, not answered as a
//! key that holds nothing.** "A `DELETE` request without a version ID creates a delete
//! marker", which then IS the current version of the key (Amazon S3 User Guide, *Working with
//! delete markers*), and a delete marker is no object: it carries no retention and no legal
//! hold to report or to place. The refusal is the 405 `MethodNotAllowed` every object-level
//! call addressed at a marker answers — with the `<Method>` the request used and the
//! `<ResourceType>` it was refused against, and the two headers that name the marker it
//! resolved to, since the document carries no member for either.
//!
//! The rows span what the rule generalises over: the four operations of the Object Lock plane
//! (`GetObjectRetention` / `PutObjectRetention` and `GetObjectLegalHold` /
//! `PutObjectLegalHold`, so a read and a write of each half), how the request addresses the
//! version (by the marker's own version id, and by naming none at all), and the shape of the
//! key (a flat name and one under a prefix).
//!
//! The negative control is the version BEHIND the marker: addressed by its own id, each of the
//! same calls is served, so what earns the 405 is the marker the address resolved to rather
//! than the key.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the
//! wire behaviour.

use service_com_amazonaws_s3_amazons3::state::{
    methods_allowed_on, DELETE_MARKER_RESOURCE_TYPE, GOVERNANCE_RETENTION_MODE,
    LEGAL_HOLD_OFF_STATUS, METHOD_NOT_ALLOWED_CODE, METHOD_NOT_ALLOWED_MESSAGE,
    METHOD_NOT_ALLOWED_STATUS,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, Answer};
use super::object_and_tagging_roundtrip::{put_object, text};
use super::object_legal_hold::lock_enabled_bucket;
use super::object_retention::{now_seconds, retention_payload, ONE_HOUR};
use super::object_versioning::delete_object;

/// The bytes of the object version a marker is laid over.
const BODY: &[u8] = b"a-locked-version-behind-a-marker";

/// One call of the Object Lock plane: the operation, the method it is bound to (which is what
/// its `MethodNotAllowed` document reports), the subresource selector and the document it
/// carries.
struct Call {
    operation: &'static str,
    method: &'static str,
    subresource: &'static str,
    body: String,
}

/// The four calls of the plane, each as the model binds it
/// (`smithy_query(query="digest")` reports the method and the URI of each).
fn calls() -> Vec<Call> {
    vec![
        Call {
            operation: "GetObjectRetention",
            method: "GET",
            subresource: "retention",
            body: String::new(),
        },
        Call {
            operation: "PutObjectRetention",
            method: "PUT",
            subresource: "retention",
            body: retention_payload(
                Some(GOVERNANCE_RETENTION_MODE),
                Some(now_seconds() + ONE_HOUR),
            ),
        },
        Call {
            operation: "GetObjectLegalHold",
            method: "GET",
            subresource: "legal-hold",
            body: String::new(),
        },
        Call {
            operation: "PutObjectLegalHold",
            method: "PUT",
            subresource: "legal-hold",
            body: format!(
                "<LegalHold xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
                 <Status>{LEGAL_HOLD_OFF_STATUS}</Status></LegalHold>"
            ),
        },
    ]
}

/// The call `call` addressed to `key`, with `query` after the subresource selector.
async fn lock_call(
    router: &MultiServiceRouter,
    bucket_name: &str,
    key: &str,
    call: &Call,
    query: &str,
) -> Answer {
    send(
        router,
        call.method,
        &format!("/{bucket_name}/{key}?{}{query}", call.subresource),
        &[],
        &call.body,
    )
    .await
}

/// Assert `answer` is the refusal an Object Lock call addressed at the marker whose version is
/// `marker_version` must be.
fn assert_refused_for_the_method(
    answer: &Answer,
    case: &str,
    call: &Call,
    marker_version: &str,
) {
    let operation = call.operation;
    assert_eq!(
        answer.status, METHOD_NOT_ALLOWED_STATUS,
        "case {case:?} on {operation}: expected HTTP {METHOD_NOT_ALLOWED_STATUS}, got {} with \
         body {:?}",
        answer.status,
        text(answer)
    );
    assert_eq!(
        answer.error_code(),
        METHOD_NOT_ALLOWED_CODE,
        "case {case:?} on {operation}: expected the code {METHOD_NOT_ALLOWED_CODE:?}, got {:?}",
        answer.error_code()
    );
    assert_eq!(
        answer.error_message(),
        METHOD_NOT_ALLOWED_MESSAGE,
        "case {case:?} on {operation}: expected the published sentence, got {:?}",
        answer.error_message()
    );
    assert_eq!(
        answer.element("Method").as_deref(),
        Some(call.method),
        "case {case:?} on {operation}: the refusal must name the method it refused, got {:?}",
        answer.element("Method")
    );
    assert_eq!(
        answer.element("ResourceType").as_deref(),
        Some(DELETE_MARKER_RESOURCE_TYPE),
        "case {case:?} on {operation}: the refusal must name the resource type it refused \
         against, got {:?}",
        answer.element("ResourceType")
    );
    assert_eq!(
        answer.header("x-amz-delete-marker").as_deref(),
        Some("true"),
        "case {case:?} on {operation}: the refusal must flag the delete marker, got {:?}",
        answer.header("x-amz-delete-marker")
    );
    assert_eq!(
        answer.header("x-amz-version-id").as_deref(),
        Some(marker_version),
        "case {case:?} on {operation}: the refusal must name the marker's version \
         {marker_version:?}, got {:?}",
        answer.header("x-amz-version-id")
    );
    assert_eq!(
        answer.header("allow").as_deref(),
        methods_allowed_on(DELETE_MARKER_RESOURCE_TYPE),
        "case {case:?} on {operation}: expected the Allow header {:?}, got {:?}",
        methods_allowed_on(DELETE_MARKER_RESOURCE_TYPE),
        answer.header("allow")
    );
}

/// The version id a write minted for `key`, and the version id of the delete marker a
/// version-less delete then laid over it.
async fn version_and_marker_over_it(
    router: &MultiServiceRouter,
    bucket_name: &str,
    key: &str,
) -> (String, String) {
    let written = put_object(router, bucket_name, key, BODY, &[]).await;
    assert_eq!(
        written.status,
        200,
        "the object {key:?} the marker hides must be written first, got {} with body {:?}",
        written.status,
        text(&written)
    );
    let data_version = written
        .header("x-amz-version-id")
        .expect("a write to a versioning-enabled bucket must report the version it minted");
    let deleted = delete_object(router, bucket_name, key, "").await;
    assert_eq!(
        deleted.status,
        204,
        "the delete of {key:?} must lay a marker, got {} with body {:?}",
        deleted.status,
        text(&deleted)
    );
    let marker_version = deleted
        .header("x-amz-version-id")
        .expect("the delete must report the version id of the marker it laid");
    (data_version, marker_version)
}

/// RULE: every Object Lock call behind a delete marker is the marker's 405, whether it names
/// the marker's version id or no version at all.
#[tokio::test]
async fn an_object_lock_call_behind_a_delete_marker_is_refused_for_the_method() {
    let router = router();
    let bucket_name = "object-lock-behind-a-marker";
    // Object Lock, so the four calls are served on this bucket at all — and it brings the
    // versioning state a delete marker needs with it.
    lock_enabled_bucket(&router, bucket_name).await;

    for key in ["marked.bin", "deep/marked.bin"] {
        let (_, marker_version) = version_and_marker_over_it(&router, bucket_name, key).await;
        // (how the request addresses the version, the case name)
        let addressed: [(String, String); 2] = [
            (String::new(), format!("{key} addressed with no version")),
            (
                format!("&versionId={marker_version}"),
                format!("{key} addressed by the marker's version id"),
            ),
        ];
        for (query, case) in addressed {
            for call in calls() {
                let answer = lock_call(&router, bucket_name, key, &call, &query).await;
                assert_refused_for_the_method(&answer, &case, &call, &marker_version);
            }
        }
    }
}

/// RULE (the negative control): the OBJECT version behind the marker is still addressable by
/// its own id, so none of the same calls is the marker's refusal.
#[tokio::test]
async fn the_locked_version_behind_the_marker_is_still_addressable() {
    let router = router();
    let bucket_name = "object-lock-behind-a-marker-control";
    lock_enabled_bucket(&router, bucket_name).await;
    let key = "still-there.bin";
    let (data_version, marker_version) =
        version_and_marker_over_it(&router, bucket_name, key).await;
    assert_ne!(
        data_version, marker_version,
        "the marker must be a version of its own, got {data_version:?} for both"
    );

    let query = format!("&versionId={data_version}");
    for call in calls() {
        let answer = lock_call(&router, bucket_name, key, &call, &query).await;
        assert_ne!(
            answer.status,
            METHOD_NOT_ALLOWED_STATUS,
            "case {:?}: a call on the stored object version is not the marker's refusal, got \
             {} with body {:?}",
            call.operation,
            answer.status,
            text(&answer)
        );
        assert_eq!(
            answer.header("x-amz-delete-marker"),
            None,
            "case {:?}: an answer about a stored object version reports no delete marker, got \
             {:?}",
            call.operation,
            answer.header("x-amz-delete-marker")
        );
    }
}
