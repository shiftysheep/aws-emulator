// SPDX-License-Identifier: CC0-1.0

//! A client token is spent on ONE request: what every create of this service does with one
//! presented again.
//!
//! `clientToken` is `@idempotencyToken` — "the unique token which the server uses to recognize
//! retries of the same request" — so the token identifies a REQUEST and not merely a resource:
//!
//! * presented again with the SAME parameters it is the retry it exists for, and the create
//!   answers with the resource the first call made and makes no second one;
//! * presented with ANY other parameter it is a retry of nothing — a payload edited inside a
//!   retry loop, a template rendered twice under one token — so the create is refused with the
//!   modelled `ValidationException` (HTTP 400) and the first call's resource stands;
//! * the refusal is about the TOKEN and not about the body, so the very same changed request
//!   under a fresh token is created.
//!
//! The rows span the creates of this service that take a token — parentless and parented, and
//! differing along each kind of member a request carries (a name, a number, an enum value, a
//! list, a map) — because the rule is about the token's record and not about any one operation
//! or member.

use serde_json::{json, Value};

use crate::farm_queue_job::{error_code, string_at, Emulator};

/// The modelled error a create refuses a token already spent on another request with
/// (`smithy_query(query="operation", operation="CreateStorageProfile")`: `ValidationException`,
/// `httpError` 400).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The sentence Amazon Web Services answers a client that spent one token on two different
/// requests: fixed text, with the operation the token was spent on and the token itself read
/// from the request's `X-Amz-Client-Token` header.
fn client_token_reused_message(operation: &str, client_token: &str) -> String {
    format!(
        "Request of {operation} with client token {client_token} is not valid. Either specify \
         the request with the original parameters or use a different client token."
    )
}

/// One create under test: where it is sent, what it is called, which member of the answer names
/// the resource it made, and the two bodies that differ.
struct Row {
    case: &'static str,
    operation: &'static str,
    path: String,
    id_member: &'static str,
    first: Value,
    changed: Value,
}

#[tokio::test]
async fn a_client_token_spent_on_another_request_is_refused_by_every_create() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Client token farm").await;
    let queue_id = emulator.queue(&farm_id, "Client token queue").await;

    let locations = |path: &str| {
        json!([{ "name": "Plates", "path": path, "type": "SHARED" }])
    };
    // An Open Job Description environment template, which is what `CreateQueueEnvironment`
    // carries (`environment-2023-09` describes ONE environment, under the `environment` key).
    let environment_template = json!({
        "specificationVersion": "environment-2023-09",
        "environment": {"name": "Tokened", "variables": {"SEAT": "1"}},
    })
    .to_string();
    let rows = vec![
        Row {
            case: "CreateFarm with another display name",
            operation: "CreateFarm",
            path: "/2023-10-12/farms".to_string(),
            id_member: "farmId",
            first: json!({"displayName": "Token farm"}),
            changed: json!({"displayName": "Token farm-b"}),
        },
        Row {
            case: "CreateFarm with another tag value",
            operation: "CreateFarm",
            path: "/2023-10-12/farms".to_string(),
            id_member: "farmId",
            first: json!({"displayName": "Tagged farm", "tags": {"team": "lighting"}}),
            changed: json!({"displayName": "Tagged farm", "tags": {"team": "grip"}}),
        },
        Row {
            case: "CreateStorageProfile with another display name",
            operation: "CreateStorageProfile",
            path: format!("/2023-10-12/farms/{farm_id}/storage-profiles"),
            id_member: "storageProfileId",
            first: json!({
                "displayName": "Plates",
                "osFamily": "LINUX",
                "fileSystemLocations": locations("/mnt/plates"),
            }),
            changed: json!({
                "displayName": "Plates-b",
                "osFamily": "LINUX",
                "fileSystemLocations": locations("/mnt/plates"),
            }),
        },
        Row {
            case: "CreateStorageProfile with another osFamily",
            operation: "CreateStorageProfile",
            path: format!("/2023-10-12/farms/{farm_id}/storage-profiles"),
            id_member: "storageProfileId",
            first: json!({"displayName": "Renders", "osFamily": "LINUX"}),
            changed: json!({"displayName": "Renders", "osFamily": "WINDOWS"}),
        },
        Row {
            case: "CreateStorageProfile with another file system location",
            operation: "CreateStorageProfile",
            path: format!("/2023-10-12/farms/{farm_id}/storage-profiles"),
            id_member: "storageProfileId",
            first: json!({
                "displayName": "Caches",
                "osFamily": "MACOS",
                "fileSystemLocations": locations("/mnt/plates"),
            }),
            changed: json!({
                "displayName": "Caches",
                "osFamily": "MACOS",
                "fileSystemLocations": locations("/mnt/cups"),
            }),
        },
        Row {
            case: "CreateQueue with another description",
            operation: "CreateQueue",
            path: format!("/2023-10-12/farms/{farm_id}/queues"),
            id_member: "queueId",
            first: json!({"displayName": "Token queue", "description": "first"}),
            changed: json!({"displayName": "Token queue", "description": "second"}),
        },
        Row {
            case: "CreateLimit with another maxCount",
            operation: "CreateLimit",
            path: format!("/2023-10-12/farms/{farm_id}/limits"),
            id_member: "limitId",
            first: json!({
                "displayName": "Token limit",
                "amountRequirementName": "amount.maya",
                "maxCount": 4,
            }),
            changed: json!({
                "displayName": "Token limit",
                "amountRequirementName": "amount.maya",
                "maxCount": 5,
            }),
        },
        Row {
            case: "CreateQueueEnvironment with another priority",
            operation: "CreateQueueEnvironment",
            path: format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/environments"),
            id_member: "queueEnvironmentId",
            first: json!({
                "priority": 1,
                "templateType": "JSON",
                "template": environment_template,
            }),
            changed: json!({
                "priority": 2,
                "templateType": "JSON",
                "template": environment_template,
            }),
        },
        Row {
            case: "CreateLicenseEndpoint with another subnet list",
            operation: "CreateLicenseEndpoint",
            path: "/2023-10-12/license-endpoints".to_string(),
            id_member: "licenseEndpointId",
            first: json!({
                "vpcId": "vpc-0123456789abcdef0",
                "subnetIds": ["subnet-0123456789abcdef0"],
                "securityGroupIds": ["sg-0123456789abcdef0"],
            }),
            changed: json!({
                "vpcId": "vpc-0123456789abcdef0",
                "subnetIds": ["subnet-0123456789abcdef0", "subnet-0123456789abcdef1"],
                "securityGroupIds": ["sg-0123456789abcdef0"],
            }),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let token = format!("client-token-{index:02}");

        let (status, created) = emulator
            .call("POST", &row.path, Some(row.first.clone()), Some(&token))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to answer 200, got {status} with {created}"
        );
        let resource_id = string_at(&created, row.id_member);

        // The retry the token exists for: the same request answers with the same resource.
        let (status, retried) = emulator
            .call("POST", &row.path, Some(row.first.clone()), Some(&token))
            .await;
        assert_eq!(
            (status, string_at(&retried, row.id_member)),
            (200, resource_id.clone()),
            "case {case:?}: expected the retry to answer with {resource_id:?}, got {status} \
             with {retried}"
        );

        // The same token on a different request is no retry at all.
        let (status, refused) = emulator
            .call("POST", &row.path, Some(row.changed.clone()), Some(&token))
            .await;
        assert_eq!(
            (status, error_code(&refused)),
            (400, VALIDATION_EXCEPTION.to_string()),
            "case {case:?}: expected the reuse to be refused 400 {VALIDATION_EXCEPTION}, got \
             {status} with {refused}"
        );
        assert_eq!(
            string_at(&refused, "message"),
            client_token_reused_message(row.operation, &token),
            "case {case:?}: expected the wording of a reused client token, got {refused}"
        );

        // The refusal left the first call's record and resource exactly as they were.
        let (status, again) = emulator
            .call("POST", &row.path, Some(row.first.clone()), Some(&token))
            .await;
        assert_eq!(
            (status, string_at(&again, row.id_member)),
            (200, resource_id.clone()),
            "case {case:?}: expected the original request to still answer with \
             {resource_id:?}, got {status} with {again}"
        );

        // The refusal is about the TOKEN: the very same changed request under a fresh token is
        // created, and it is a different resource.
        let fresh = format!("{token}-fresh");
        let (status, elsewhere) = emulator
            .call("POST", &row.path, Some(row.changed.clone()), Some(&fresh))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the changed request under a fresh token to answer 200, \
             got {status} with {elsewhere}"
        );
        assert_ne!(
            string_at(&elsewhere, row.id_member),
            resource_id,
            "case {case:?}: expected a second resource, got {resource_id:?} twice"
        );
    }
}

#[tokio::test]
async fn a_create_that_presents_no_client_token_is_never_a_retry() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("Untokened farm").await;
    let path = format!("/2023-10-12/farms/{farm_id}/storage-profiles");
    let body = json!({"displayName": "Untokened", "osFamily": "LINUX"});

    // Two creates carrying no token at all are two creates: nothing claims either is a retry of
    // the other, whatever they carry.
    let mut minted: Vec<String> = Vec::new();
    for attempt in 0..2 {
        let (status, created) = emulator.post(&path, body.clone()).await;
        assert_eq!(
            status, 200,
            "attempt {attempt}: expected the create to answer 200, got {status} with {created}"
        );
        minted.push(string_at(&created, "storageProfileId"));
    }
    assert_ne!(
        minted[0], minted[1],
        "expected two untokened creates to make two profiles, got {:?} twice",
        minted[0]
    );

    // And a listing reports both, so neither create was answered with the other's resource.
    let (status, listed) = emulator.get(&path).await;
    let ids: Vec<String> = listed
        .get("storageProfiles")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected a storageProfiles list in {listed}"))
        .iter()
        .map(|summary| string_at(summary, "storageProfileId"))
        .collect();
    assert_eq!(
        status, 200,
        "expected ListStorageProfiles to answer 200, got {status} with {listed}"
    );
    for id in &minted {
        assert!(
            ids.contains(id),
            "expected the listing to report {id:?}, got {listed}"
        );
    }
}
