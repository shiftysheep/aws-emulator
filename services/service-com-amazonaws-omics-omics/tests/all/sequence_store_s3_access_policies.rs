// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the access policy a store's S3 access point carries:
//! `GetS3AccessPolicy`, `PutS3AccessPolicy` and `DeleteS3AccessPolicy`.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is
//! what a signed AWS SDK request observes. The HTTP harness is the one
//! `private_workflow_runs` owns, and the store helpers are `sequence_stores`'.
//!
//! The rules under test:
//!
//! * a store's S3 access point carries an access policy from the moment the store exists,
//!   so a read of the announced access point answers the document that access point
//!   carries, the store it fronts and that store's type;
//! * a put REPLACES the document that access point carries, whatever it carried before, so
//!   a read after a put answers exactly the document that put carried and the instant it
//!   replaced it at;
//! * a delete REMOVES it, so a read of that access point afterwards is the modelled 404
//!   until a later put attaches one again; the delete is idempotent, as its model declares;
//! * each access point carries its own policy, and an access point no store of this Region
//!   announces resolves to nothing at all;
//! * a policy document is JSON, which the member's `@mediaType("application/json")`
//!   requires of it: a put carrying anything else is the modelled 400.
//!
//! The documents here are policies a caller can perfectly well put — the assertions are
//! about what the service does with one, never about a recorded document.

use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::private_workflow_runs::{
    assert_absent, assert_members, assert_timestamp, call, emulator, error_code,
};
use crate::sequence_stores::{create_store, created_store_id, get_store};

/// The `StoreType` an access point that fronts a sequence store reports.
/// Source: `smithy_query(query="shape",shape="StoreType")` -> REFERENCE_STORE |
/// SEQUENCE_STORE.
const SEQUENCE_STORE_TYPE: &str = "SEQUENCE_STORE";

/// The error code every one of the three operations models for a resource it does not
/// hold, and the status that error declares (`@httpError(404)`).
const NOT_FOUND: (&str, u16) = ("ResourceNotFoundException", 404);

/// The error code and status a request outside a constraint is refused with
/// (`@httpError(400)`).
const VALIDATION: (&str, u16) = ("ValidationException", 400);

/// The published upper bound of the modelled `S3AccessPolicy` length (1..100000).
/// Source: the `s3AccessPolicy` member of `PutS3AccessPolicyRequest`.
const POLICY_LENGTH_BOUND: usize = 100_000;

/// Percent-encode an ARN the way an AWS SDK encodes a non-greedy `@httpLabel`.
fn encode(value: &str) -> String {
    utf8_percent_encode(value, NON_ALPHANUMERIC).to_string()
}

/// `GET /s3accesspolicy/{s3AccessPointArn}`.
async fn get_policy(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("/s3accesspolicy/{}", encode(arn)),
        None,
    )
    .await
}

/// `PUT /s3accesspolicy/{s3AccessPointArn}`.
async fn put_policy(router: &MultiServiceRouter, arn: &str, document: &str) -> (u16, Value) {
    call(
        router,
        "PUT",
        &format!("/s3accesspolicy/{}", encode(arn)),
        Some(&json!({ "s3AccessPolicy": document })),
    )
    .await
}

/// `DELETE /s3accesspolicy/{s3AccessPointArn}`.
async fn delete_policy(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    call(
        router,
        "DELETE",
        &format!("/s3accesspolicy/{}", encode(arn)),
        None,
    )
    .await
}

/// Create a store for `case` and answer its id and the S3 access point ARN it announces.
async fn store_with_access_point(
    router: &MultiServiceRouter,
    case: &str,
    request: &Value,
) -> (String, String) {
    let mut body = request.as_object().cloned().unwrap_or_default();
    body.insert("name".to_string(), Value::String(case.to_string()));
    let (status, created) = create_store(router, &Value::Object(body)).await;
    let id = created_store_id(case, status, &created);
    let arn = created
        .get("s3Access")
        .and_then(|access| access.get("s3AccessPointArn"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the store's access point ARN, got {created:?}")
        })
        .to_string();
    (id, arn)
}

/// Assert a failed call is `expected`: that error code at that status.
fn assert_error(case: &str, via: &str, expected: (&str, u16), status: u16, body: &Value) {
    let (code, http_status) = expected;
    assert_eq!(
        (status, error_code(body).as_str()),
        (http_status, code),
        "case {case:?} via {via}: expected {http_status} {code}, got {status} with {body:?}"
    );
}

/// Policy documents a caller can put, spanning the forms the member admits: an empty
/// object, a one-statement policy, a multi-statement policy, one carrying non-ASCII text,
/// one with deeply nested conditions, and one sized near the published length bound.
fn policy_documents() -> Vec<(&'static str, String)> {
    vec![
        ("an empty policy object", "{}".to_string()),
        (
            "a one-statement read policy",
            json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": { "AWS": "arn:aws:iam::000000000000:root" },
                    "Action": "s3:GetObject",
                }],
            })
            .to_string(),
        ),
        (
            "a two-statement policy with a condition",
            json!({
                "Version": "2012-10-17",
                "Statement": [
                    {
                        "Sid": "AllowOwnerRead",
                        "Effect": "Allow",
                        "Principal": { "AWS": "arn:aws:iam::000000000000:root" },
                        "Action": ["s3:GetObject", "s3:ListBucket"],
                        "Condition": { "Bool": { "aws:SecureTransport": "true" } },
                    },
                    {
                        "Sid": "DenyEveryoneElse",
                        "Effect": "Deny",
                        "NotPrincipal": { "AWS": "arn:aws:iam::000000000000:root" },
                        "Action": "s3:*",
                    },
                ],
            })
            .to_string(),
        ),
        (
            "a policy carrying non-ASCII text",
            json!({
                "Version": "2012-10-17",
                "Statement": [{ "Sid": "lectüre", "Effect": "Deny", "Action": "s3:*" }],
            })
            .to_string(),
        ),
        (
            // Near the published bound, so the largest document a caller may put is
            // stored and read back whole rather than truncated.
            "a policy near the published length bound",
            json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Deny",
                    "Action": "s3:*",
                    "Sid": "s".repeat(POLICY_LENGTH_BOUND - 1_000),
                }],
            })
            .to_string(),
        ),
    ]
}

/// A store's access point carries a policy from the moment the store exists: the read
/// answers that document, the store it fronts and its type, and reports no update instant
/// for a policy no put has replaced yet.
#[tokio::test]
async fn a_created_store_announces_an_access_point_that_already_carries_a_policy() {
    let router = emulator();
    // The rule generalises over what the create carried: every store is fronted by an
    // access point with a policy, whatever was configured on it.
    let creates = [
        ("only the required name", json!({})),
        (
            "a store configured with access logging",
            json!({ "s3AccessConfig": { "accessLogLocation": "s3://omics-emulator-logs/a/" } }),
        ),
        (
            "a store configured with every other member",
            json!({
                "description": "a store with a policy",
                "eTagAlgorithmFamily": "SHA256up",
                "fallbackLocation": "s3://omics-emulator-fallback/failed/",
                "propagatedSetLevelTags": ["project"],
            }),
        ),
    ];

    for (case, request) in creates {
        let (id, arn) = store_with_access_point(&router, case, &request).await;

        let (status, policy) = get_policy(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetS3AccessPolicy, got {policy:?}"
        );
        assert_members(
            case,
            "GetS3AccessPolicy",
            &json!({
                "s3AccessPointArn": arn,
                "storeId": id,
                "storeType": SEQUENCE_STORE_TYPE,
            }),
            &policy,
        );
        // Nothing has replaced the document the store was created with, so there is no
        // update instant to report for it.
        assert_absent(case, &["updateTime"], &policy);

        let document = policy
            .get("s3AccessPolicy")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: expected an s3AccessPolicy, got {policy:?}"));
        let parsed: Value = serde_json::from_str(document).unwrap_or_else(|error| {
            panic!("case {case:?}: expected a JSON policy document, got {document:?}: {error}")
        });
        assert!(
            parsed.is_object(),
            "case {case:?}: expected a JSON policy object, got {parsed:?}"
        );
        assert!(
            document.contains(&arn),
            "case {case:?}: expected the policy to name the access point {arn:?}, got \
             {document:?}"
        );
        assert!(
            document.len() <= POLICY_LENGTH_BOUND,
            "case {case:?}: expected a document inside the modelled length, got {} characters",
            document.len()
        );

        // A read changes nothing a later caller sees: a second read answers the same
        // document, and the store itself is untouched.
        let (status, again) = get_policy(&router, &arn).await;
        assert_eq!(
            (status, &again),
            (200, &policy),
            "case {case:?}: expected a second read to answer the same policy"
        );
        let (status, read_store) = get_store(&router, &id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetSequenceStore, got {read_store:?}"
        );
    }
}

/// A put replaces the document the access point carries, and the read answers exactly the
/// document that put carried, with the instant it replaced it at.
#[tokio::test]
async fn a_put_policy_is_read_back_exactly_and_replaces_what_was_there() {
    let router = emulator();
    for (case, document) in policy_documents() {
        let (id, arn) = store_with_access_point(&router, case, &json!({})).await;

        let (status, put) = put_policy(&router, &arn, &document).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from PutS3AccessPolicy, got {put:?}"
        );
        assert_members(
            case,
            "PutS3AccessPolicy",
            &json!({
                "s3AccessPointArn": arn,
                "storeId": id,
                "storeType": SEQUENCE_STORE_TYPE,
            }),
            &put,
        );

        let (status, read) = get_policy(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetS3AccessPolicy, got {read:?}"
        );
        assert_members(
            case,
            "GetS3AccessPolicy",
            &json!({
                "s3AccessPointArn": arn,
                "storeId": id,
                "storeType": SEQUENCE_STORE_TYPE,
                "s3AccessPolicy": document,
            }),
            &read,
        );
        // A put is what updates the policy, so the read now reports when it was replaced.
        assert_timestamp(case, "updateTime", &read);

        // A second put replaces the first: one access point carries one policy.
        let replacement = json!({ "Version": "2012-10-17", "Statement": [] }).to_string();
        let (status, put) = put_policy(&router, &arn, &replacement).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from the replacing put, got {put:?}"
        );
        let (status, read) = get_policy(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetS3AccessPolicy, got {read:?}"
        );
        assert_members(
            case,
            "GetS3AccessPolicy after the replacing put",
            &json!({ "s3AccessPolicy": replacement }),
            &read,
        );
    }
}

/// A delete removes the policy: the read afterwards is the modelled 404, a second delete
/// still answers, and a later put attaches one again.
#[tokio::test]
async fn a_deleted_policy_is_gone_and_a_later_put_restores_it() {
    let router = emulator();
    // The rule holds whatever the access point was carrying when the delete landed.
    let rows = [
        ("the document the store was created with", None),
        (
            "a document a put attached",
            Some(json!({ "Version": "2012-10-17", "Statement": [] }).to_string()),
        ),
    ];

    for (case, put_first) in rows {
        let (_, arn) = store_with_access_point(&router, case, &json!({})).await;
        if let Some(document) = &put_first {
            let (status, body) = put_policy(&router, &arn, document).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from the first put, got {body:?}"
            );
        }

        let (status, deleted) = delete_policy(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from DeleteS3AccessPolicy, got {deleted:?}"
        );

        let (status, read) = get_policy(&router, &arn).await;
        assert_error(case, "GetS3AccessPolicy", NOT_FOUND, status, &read);

        // The delete is idempotent: an access point carrying no policy has nothing left to
        // remove and the second delete answers all the same.
        let (status, deleted) = delete_policy(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from the second DeleteS3AccessPolicy, got {deleted:?}"
        );

        // A put attaches one again, and the read answers it.
        let restored = json!({
            "Version": "2012-10-17",
            "Statement": [{ "Effect": "Allow", "Action": "s3:GetObject" }],
        })
        .to_string();
        let (status, body) = put_policy(&router, &arn, &restored).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from the restoring put, got {body:?}"
        );
        let (status, read) = get_policy(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 after the restoring put, got {read:?}"
        );
        assert_members(
            case,
            "GetS3AccessPolicy after the restoring put",
            &json!({ "s3AccessPolicy": restored }),
            &read,
        );
    }
}

/// Each access point carries its own policy: a put on one store's access point leaves
/// every other store's exactly where it was, and deleting a store takes its access point
/// with it.
#[tokio::test]
async fn a_policy_belongs_to_the_one_access_point_it_was_put_on() {
    let router = emulator();
    let (first_id, first) = store_with_access_point(&router, "the first store", &json!({})).await;
    let (_, second) = store_with_access_point(&router, "the second store", &json!({})).await;
    assert_ne!(
        first, second,
        "expected each store to announce its own access point"
    );

    let (_, untouched) = get_policy(&router, &second).await;
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{ "Sid": "OnlyTheFirstStore", "Effect": "Deny", "Action": "s3:*" }],
    })
    .to_string();
    let (status, body) = put_policy(&router, &first, &document).await;
    assert_eq!(
        status, 200,
        "expected 200 from PutS3AccessPolicy, got {body:?}"
    );

    let (status, second_read) = get_policy(&router, &second).await;
    assert_eq!(
        (status, &second_read),
        (200, &untouched),
        "expected the other store's policy to be exactly where it was"
    );

    // The policy lives on the store it belongs to, so a deleted store announces no access
    // point and its policy resolves to nothing.
    let (status, body) = call(
        &router,
        "DELETE",
        &format!("/sequencestore/{first_id}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "expected 200 from DeleteSequenceStore, got {body:?}"
    );
    let (status, read) = get_policy(&router, &first).await;
    assert_error(
        "a deleted store's access point",
        "GetS3AccessPolicy",
        NOT_FOUND,
        status,
        &read,
    );
    // The surviving store is untouched by that delete.
    let (status, second_read) = get_policy(&router, &second).await;
    assert_eq!(
        (status, &second_read),
        (200, &untouched),
        "expected the surviving store to keep its policy"
    );
}

/// An access point no store of this Region announces resolves to nothing, whatever the ARN
/// looks like, and a document that is not JSON is not a policy.
#[tokio::test]
async fn an_unknown_access_point_and_a_non_json_document_are_refused() {
    let router = emulator();
    let (_, held) = store_with_access_point(&router, "the held store", &json!({})).await;

    // ARNs the modelled `S3AccessPointArn` pattern admits, none of them a store's.
    // Source: the `s3AccessPointArn` member of `GetS3AccessPolicyRequest`
    // (^arn:[^:]*:s3:[^:]*:[^:]*:accesspoint/.*$).
    let extends_a_held_one = format!("{held}0");
    let unknown: [(&str, &str); 5] = [
        (
            "an access point of another account",
            "arn:aws:s3:us-west-2:111111111111:accesspoint/000000000000-1000000000",
        ),
        (
            "an access point of another region",
            "arn:aws:s3:eu-west-1:000000000000:accesspoint/000000000000-1000000000",
        ),
        (
            "an access point name no store minted",
            "arn:aws:s3:us-west-2:000000000000:accesspoint/not-a-store",
        ),
        (
            "an access point in another partition",
            "arn:aws-cn:s3:cn-north-1:000000000000:accesspoint/000000000000-1000000000",
        ),
        (
            "an access point name extending a held one",
            &extends_a_held_one,
        ),
    ];
    for (case, arn) in unknown {
        let (status, read) = get_policy(&router, arn).await;
        assert_error(case, "GetS3AccessPolicy", NOT_FOUND, status, &read);
        let (status, put) = put_policy(&router, arn, "{}").await;
        assert_error(case, "PutS3AccessPolicy", NOT_FOUND, status, &put);
        let (status, deleted) = delete_policy(&router, arn).await;
        assert_error(case, "DeleteS3AccessPolicy", NOT_FOUND, status, &deleted);
    }

    // The document the access point carries is untouched by a refused put.
    let (_, before) = get_policy(&router, &held).await;
    // A policy document is JSON: anything else is refused rather than stored.
    let not_policies = [
        ("a JSON array", "[]"),
        ("a JSON string", "\"not a policy\""),
        ("a JSON number", "7"),
        ("prose", "allow everything"),
        ("a truncated object", "{\"Version\":"),
    ];
    for (case, document) in not_policies {
        let (status, put) = put_policy(&router, &held, document).await;
        assert_error(case, "PutS3AccessPolicy", VALIDATION, status, &put);
        let (status, read) = get_policy(&router, &held).await;
        assert_eq!(
            (status, &read),
            (200, &before),
            "case {case:?}: expected the refused put to store nothing"
        );
    }

    // The empty document is outside the modelled length (1..100000), which the walk
    // refuses before the handler sees it — the same 400, from the constraint itself.
    let (status, put) = put_policy(&router, &held, "").await;
    assert_error("an empty document", "PutS3AccessPolicy", VALIDATION, status, &put);
}
