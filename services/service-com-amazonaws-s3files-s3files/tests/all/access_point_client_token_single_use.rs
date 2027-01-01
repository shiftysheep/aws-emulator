// SPDX-License-Identifier: CC0-1.0

//! `CreateAccessPoint`'s client token is single-use, end to end over HTTP.
//!
//! The rule under test, the same one `creation_token_single_use` states for the other
//! create of this service: a `clientToken` is CONSUMED by the create that succeeds under
//! it, so every later create of that resource carrying the same token — whatever else the
//! request says — is refused with the modelled `ConflictException` (409) naming the
//! resource that already holds the token, and nothing is created. The token becomes free
//! again only when the resource holding it is gone.
//!
//! The rows span what the rule generalises over: the token's length (both `@length(1, 64)`
//! bounds and in between) and character content (`^(.+)$` accepts anything non-empty), and
//! how much of the REST of the repeat differs from the create that consumed the token —
//! identical, a different `posixUser`, or a different `posixUser`, `rootDirectory` and tag
//! set. None of that changes the answer: the token alone decides.
//!
//! The suite reuses `file_system_lifecycle`'s harness, so every case goes through the same
//! `MultiServiceRouter` the emulator boots, including the restJson1 error envelope and its
//! `x-amzn-errortype` header.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::file_system_lifecycle::{
    call, create_access_point, created_file_system_id, new_router, Answer,
};

/// The `resourceType` a conflict over an access point reports, stated here as the literal
/// the service has to answer rather than read back out of the implementation's own constant.
const RESOURCE_TYPE: &str = "AccessPoint";

/// A token at `ClientToken`'s `@length` maximum of 64 characters
/// (`smithy_query(query="shape", shape="ClientToken")` — `@length(1, 64)`, `@pattern ^(.+)$`).
fn longest_token() -> String {
    "t".repeat(64)
}

/// The members every first create in this suite carries, so each repeat can be compared
/// against a record that holds more than the required members.
fn base_members() -> Value {
    json!({
        "posixUser": { "uid": 1001, "gid": 1001 },
        "rootDirectory": { "path": "/retry-safe" },
        "tags": [{ "key": "Name", "value": "retry-safe" }],
    })
}

/// The table the rule is asserted over: the token the first create consumes, and the members
/// the repeat carrying it again differs by.
fn reuse_table() -> Vec<(&'static str, String, Value)> {
    vec![
        (
            "a one-character token, repeated with identical members",
            // `ClientToken` is @length(1, 64): one character is the minimum.
            "x".to_string(),
            json!({}),
        ),
        (
            "an ordinary token, repeated with a different posixUser",
            "ap-token-two".to_string(),
            json!({ "posixUser": { "uid": 2002, "gid": 2002 } }),
        ),
        (
            "a 64-character token, repeated with every optional member different",
            longest_token(),
            json!({
                "posixUser": { "uid": 0, "gid": 0, "secondaryGids": [7, 8] },
                "rootDirectory": {
                    "path": "/elsewhere",
                    "creationPermissions": { "ownerUid": 42, "ownerGid": 43, "permissions": "0755" },
                },
                "tags": [{ "key": "Name", "value": "other" }],
            }),
        ),
        (
            "a token of spaces and punctuation",
            // `^(.+)$` constrains nothing but emptiness.
            "token with spaces, / and : ".to_string(),
            json!({ "rootDirectory": { "path": "/punctuated" } }),
        ),
        (
            "a token that looks like an access point id",
            "fsap-0123456789abcdef0".to_string(),
            json!({}),
        ),
        (
            "a non-ASCII token",
            "jeton-éùà-☃".to_string(),
            json!({ "posixUser": { "uid": 65534, "gid": 65534 } }),
        ),
    ]
}

/// A `CreateAccessPoint` body: the base members under `token`, with `extra`'s members
/// overriding.
fn create_body(token: &str, extra: &Value) -> Value {
    let mut body = base_members();
    body["clientToken"] = json!(token);
    if let Some(members) = extra.as_object() {
        for (key, value) in members {
            body[key] = value.clone();
        }
    }
    body
}

/// The access points `file_system_id` holds, in the order the listing reports them.
async fn listed_access_point_ids(router: &MultiServiceRouter, file_system_id: &str) -> Vec<String> {
    let listed = call(
        router,
        "GET",
        &format!("/access-points?fileSystemId={file_system_id}"),
        None,
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "expected 200 from ListAccessPoints, got {} / {:?}",
        listed.status, listed.body
    );
    listed
        .field("accessPoints")
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| item["accessPointId"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The modelled 409 for a client token already held by `owner`.
fn assert_token_conflict(case: &str, answer: &Answer, owner: &str) {
    assert_eq!(
        answer.status, 409,
        "case {case:?}: expected the modelled 409, got {} / {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_type, "ConflictException",
        "case {case:?}: expected the modelled ConflictException on the wire, got {:?} / {:?}",
        answer.error_type, answer.body
    );
    assert_eq!(
        answer.text("errorCode"),
        "ConflictException",
        "case {case:?}: errorCode is @required on ConflictException, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.text("resourceId"),
        owner,
        "case {case:?}: resourceId must name the access point holding the token, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.text("resourceType"),
        RESOURCE_TYPE,
        "case {case:?}: resourceType must name the conflicting resource's type, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.text("message"),
        format!("Access Point '{owner}' already exists with this clientToken."),
        "case {case:?}: the message names the access point that holds the token, got {:?}",
        answer.body
    );
    assert!(
        answer.field("accessPointId").is_null(),
        "case {case:?}: a refused create answers no access point, got {:?}",
        answer.body
    );
}

/// The rule: a consumed client token refuses every later create carrying it, and creates
/// nothing.
#[tokio::test]
async fn a_consumed_client_token_refuses_every_later_create() {
    let router = new_router();

    for (index, (case, token, extra)) in reuse_table().iter().enumerate() {
        // One file system per row, so what the row's parent holds is exactly what the row
        // created.
        let file_system_id = created_file_system_id(
            &router,
            &format!("arn:aws:s3:::s3files-ap-token-{index}"),
            Some(&format!("ap-token-parent-{index}")),
        )
        .await;

        let created =
            create_access_point(&router, &file_system_id, create_body(token, &json!({}))).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the first create under the token must be accepted, got {} / {:?}",
            created.status, created.body
        );
        let owner = created.text("accessPointId");

        // The repeat the row describes, and then an EXACT repeat of the accepted create: the
        // token is not an idempotent replay key, so both are refused the same way.
        for (variant, body) in [
            ("the row's repeat", create_body(token, extra)),
            ("an exact repeat", create_body(token, &json!({}))),
        ] {
            let refused = create_access_point(&router, &file_system_id, body).await;
            assert_token_conflict(&format!("{case} ({variant})"), &refused, &owner);
            assert_eq!(
                listed_access_point_ids(&router, &file_system_id).await,
                vec![owner.clone()],
                "case {case:?} ({variant}): a refused create must persist nothing, so the file \
                 system still holds only {owner}"
            );
        }

        // The access point the token holds is still exactly the one the first create
        // answered, readable and unchanged by the refusals.
        let read = call(&router, "GET", &format!("/access-points/{owner}"), None).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the owning access point must still be readable, got {} / {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.field("posixUser"),
            &base_members()["posixUser"],
            "case {case:?}: the owning access point keeps the identity the first create \
             stored, got {:?}",
            read.body
        );
        assert_eq!(
            read.text("clientToken"),
            token.as_str(),
            "case {case:?}: the owning access point reports the token it consumed, got {:?}",
            read.body
        );

        // The control: the same request under a token no create has consumed is accepted and
        // is its own access point.
        let fresh = create_access_point(
            &router,
            &file_system_id,
            // A token of its own, short enough that every row's control stays inside
            // `ClientToken`'s own `@length` maximum.
            create_body(&format!("ap-token-fresh-{index}"), &json!({})),
        )
        .await;
        assert_eq!(
            fresh.status, 200,
            "case {case:?}: a token no create has consumed must be accepted, got {} / {:?}",
            fresh.status, fresh.body
        );
        assert_ne!(
            fresh.text("accessPointId"),
            owner,
            "case {case:?}: a distinct token must mint a distinct access point"
        );
        assert_eq!(
            listed_access_point_ids(&router, &file_system_id).await.len(),
            2,
            "case {case:?}: the two accepted creates are the two access points the file \
             system holds"
        );
    }
}

/// A token names a conflict only while the access point holding it exists: once that access
/// point is deleted the token is free, and a create carrying it is accepted again.
#[tokio::test]
async fn a_client_token_is_free_again_once_its_access_point_is_gone() {
    let router = new_router();
    let file_system_id = created_file_system_id(
        &router,
        "arn:aws:s3:::s3files-ap-token-released",
        Some("ap-token-released"),
    )
    .await;

    for (case, token) in [
        ("a short token", "released-1".to_string()),
        ("a 64-character token", longest_token()),
    ] {
        let first =
            create_access_point(&router, &file_system_id, create_body(&token, &json!({}))).await;
        assert_eq!(
            first.status, 200,
            "case {case:?}: the first create must be accepted, got {} / {:?}",
            first.status, first.body
        );
        let owner = first.text("accessPointId");

        let refused =
            create_access_point(&router, &file_system_id, create_body(&token, &json!({}))).await;
        assert_token_conflict(
            &format!("{case} (while the access point is held)"),
            &refused,
            &owner,
        );

        let deleted = call(&router, "DELETE", &format!("/access-points/{owner}"), None).await;
        assert_eq!(
            deleted.status, 204,
            "case {case:?}: expected DeleteAccessPoint to succeed, got {} / {:?}",
            deleted.status, deleted.body
        );

        let reused =
            create_access_point(&router, &file_system_id, create_body(&token, &json!({}))).await;
        assert_eq!(
            reused.status, 200,
            "case {case:?}: a token whose access point is gone must be accepted again, got {} / {:?}",
            reused.status, reused.body
        );
        assert_ne!(
            reused.text("accessPointId"),
            owner,
            "case {case:?}: the accepted create must mint a new access point, not revive the \
             deleted one"
        );
        // Leave the parent childless for the next row.
        let cleaned = call(
            &router,
            "DELETE",
            &format!("/access-points/{}", reused.text("accessPointId")),
            None,
        )
        .await;
        assert_eq!(
            cleaned.status, 204,
            "case {case:?}: expected the cleanup delete to succeed, got {} / {:?}",
            cleaned.status, cleaned.body
        );
    }
}
