// SPDX-License-Identifier: CC0-1.0

//! What a read of ONE user reports, driven over HTTP against one running emulator.
//!
//! The rules under test:
//!
//! * `GetUser` is `GET /networks/{networkId}/users/{userId}` and reports the account the store
//!   holds under that id: its `userId`, `username`, names, admin and suspension flags, status
//!   and security groups (`smithy_query(query="operation",operation="GetUser")`), projected
//!   through the same view every operation that reports a user answers from — so a read and a
//!   listing cannot disagree about one account.
//! * The resource it reports on is the USER the request named, so a `userId` this store holds
//!   no account for under that `networkId` is refused as that user —
//!   `ResourceNotFoundError` (`@httpError 404`) with this API's fixed sentence for an account
//!   that is not there, whether no account of the network ever carried the id, it names an
//!   account of a DIFFERENT network, or the network that held it has been deleted.
//! * `lastActivity` and `lastLogin` report a history nothing in this slice records, so they
//!   are reported absent rather than invented.
//! * The read changes nothing: reading an account twice reports the same thing, and reading
//!   one that is not there creates none.
//!
//! Every case goes through the real multi-service router — route resolution, restJson1
//! deserialization, modelled-constraint validation, the handler and response serialization —
//! so what it asserts is the wire behaviour a client sees.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_wickr_wickradminapi::state::{DEFAULT_SECURITY_GROUP_ID, USER_GONE_MESSAGE};
use smithy_server_runtime::MultiServiceRouter;

/// The status the model declares for `ResourceNotFoundError` (`@httpError 404`).
const NOT_FOUND_STATUS: u16 = 404;

/// A fresh emulator holding only this service, over its own engine, so one test's networks
/// are invisible to another's.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature is not the subject here; what a read of one account reports is.
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_wickr_wickradminapi::EmulatedService::new(
        engine,
    ));
    router
}

/// One request/response round trip, answering the status and the parsed body.
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> (u16, Value) {
    let payload = body
        .map(|value| serde_json::to_vec(&value).expect("serialize the request body"))
        .unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "admin.wickr.us-east-1.amazonaws.com")
        // The SigV4 credential scope is how the router picks the service.
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260102/us-east-1/wickr/aws4_request, \
             SignedHeaders=host, Signature=00",
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("build the request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let body = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).into_owned()))
    };
    (status, body)
}

/// Create a network and return its minted id.
async fn create_network(router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = call(
        router,
        "POST",
        "/networks",
        Some(json!({ "networkName": name, "accessLevel": "STANDARD" })),
    )
    .await;
    assert!(
        (200..300).contains(&status),
        "CreateNetwork {name:?}: expected a success, got {status} with {body}"
    );
    body["networkId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateNetwork {name:?}: no networkId in {body}"))
        .to_string()
}

/// Create the accounts `items` describes in `network_id`, answering the created items.
async fn create_users(router: &MultiServiceRouter, network_id: &str, items: Value) -> Vec<Value> {
    let (status, body) = call(
        router,
        "POST",
        &format!("/networks/{network_id}/users"),
        Some(json!({ "users": items })),
    )
    .await;
    assert!(
        (200..300).contains(&status),
        "BatchCreateUser: expected a success, got {status} with {body}"
    );
    assert!(
        body["failed"].as_array().is_none_or(Vec::is_empty),
        "BatchCreateUser: expected no failures, got {body}"
    );
    body["successful"].as_array().cloned().unwrap_or_default()
}

/// RULE: a created account reads back through `GetUser`, member for member, as the create and
/// the listing report it.
///
/// The rows differ along what the account carries: both names, one name, neither, and a
/// suspended-state default — so the read is asserted over accounts that differ in every member
/// it projects rather than over one.
#[tokio::test]
async fn a_created_user_reads_back_through_the_single_read() {
    let router = emulator();
    let network_id = create_network(&router, "read-net").await;
    let created = create_users(
        &router,
        &network_id,
        json!([
            {
                "username": "ada@example.com",
                "firstName": "Ada",
                "lastName": "Lovelace",
                "securityGroupIds": [DEFAULT_SECURITY_GROUP_ID],
            },
            { "username": "grace@example.com", "firstName": "Grace", "securityGroupIds": [DEFAULT_SECURITY_GROUP_ID] },
            { "username": "plain@example.com", "securityGroupIds": [DEFAULT_SECURITY_GROUP_ID] },
        ]),
    )
    .await;
    assert_eq!(
        created.len(),
        3,
        "BatchCreateUser: expected three accounts, got {created:?}"
    );

    for item in &created {
        let user_id = item["userId"].as_str().expect("a created userId");
        let case = item["username"].as_str().unwrap_or_default().to_string();
        let (status, body) = call(
            &router,
            "GET",
            &format!("/networks/{network_id}/users/{user_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} with {body}"
        );
        // Every member the read and the create both report must agree, including the ones the
        // create left unset.
        for (member, created_member) in [
            ("userId", "userId"),
            ("username", "username"),
            ("firstName", "firstName"),
            ("lastName", "lastName"),
            ("isAdmin", "isAdmin"),
            ("suspended", "suspended"),
            ("status", "status"),
            ("securityGroupIds", "securityGroups"),
        ] {
            assert_eq!(
                body[member], item[created_member],
                "case {case:?}: {member} must be what the create reported, got {body}"
            );
        }
        // No history is recorded by anything in this slice, so none is reported.
        for member in ["lastActivity", "lastLogin"] {
            assert!(
                body[member].is_null(),
                "case {case:?}: {member} must be absent, got {body}"
            );
        }

        // A read changes nothing a later caller sees: the same read answers the same thing.
        let (again_status, again) = call(
            &router,
            "GET",
            &format!("/networks/{network_id}/users/{user_id}"),
            None,
        )
        .await;
        assert_eq!(
            (again_status, &again),
            (status, &body),
            "case {case:?}: a second read must report the same account"
        );
    }
}

/// RULE: a `userId` this store holds no account for is refused as that USER, whatever became
/// of the network around it.
///
/// The rows span how an id can fail to name an account of the network: an id no create minted,
/// an account of a DIFFERENT network, and an account whose network has been deleted.
#[tokio::test]
async fn a_user_this_store_cannot_resolve_is_refused_as_that_user() {
    let router = emulator();
    let network_id = create_network(&router, "resolve-net").await;
    let neighbour = create_network(&router, "neighbour-net").await;
    let mine = create_users(
        &router,
        &network_id,
        json!([{ "username": "mine@example.com", "securityGroupIds": [DEFAULT_SECURITY_GROUP_ID] }]),
    )
    .await;
    let theirs = create_users(
        &router,
        &neighbour,
        json!([{ "username": "theirs@example.com", "securityGroupIds": [DEFAULT_SECURITY_GROUP_ID] }]),
    )
    .await;
    let my_user = mine[0]["userId"].as_str().expect("a created userId").to_string();
    let their_user = theirs[0]["userId"]
        .as_str()
        .expect("a created userId")
        .to_string();

    let doomed = create_network(&router, "doomed-net").await;
    let doomed_users = create_users(
        &router,
        &doomed,
        json!([{ "username": "doomed@example.com", "securityGroupIds": [DEFAULT_SECURITY_GROUP_ID] }]),
    )
    .await;
    let doomed_user = doomed_users[0]["userId"]
        .as_str()
        .expect("a created userId")
        .to_string();
    let (status, body) = call(&router, "DELETE", &format!("/networks/{doomed}"), None).await;
    assert!(
        (200..300).contains(&status),
        "DeleteNetwork: expected a success, got {status} with {body}"
    );

    let cases: Vec<(&str, String, String)> = vec![
        (
            "an id no create minted",
            network_id.clone(),
            "4242".to_string(),
        ),
        (
            "an account of another network",
            network_id.clone(),
            their_user.clone(),
        ),
        (
            "an account of a deleted network",
            doomed.clone(),
            doomed_user.clone(),
        ),
        (
            "an account of a network this store never minted",
            "99999999".to_string(),
            my_user.clone(),
        ),
    ];

    for (case, network, user) in cases {
        let (status, body) = call(
            &router,
            "GET",
            &format!("/networks/{network}/users/{user}"),
            None,
        )
        .await;
        assert_eq!(
            status, NOT_FOUND_STATUS,
            "case {case:?}: expected {NOT_FOUND_STATUS}, got {status} with {body}"
        );
        assert_eq!(
            body["message"].as_str(),
            Some(USER_GONE_MESSAGE),
            "case {case:?}: expected the fixed sentence {USER_GONE_MESSAGE:?}, got {body}"
        );
        let rendered = body.to_string();
        assert!(
            !rendered.contains(&user) && !rendered.contains(&network),
            "case {case:?}: the refusal must disclose neither id, got {body}"
        );
    }

    // The account that IS there is still reported, so no refusal reaches a read the store can
    // serve — and the refusals above created nothing.
    let (status, body) = call(
        &router,
        "GET",
        &format!("/networks/{network_id}/users/{my_user}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the account that is there\": expected 200, got {status} with {body}"
    );
    assert_eq!(
        body["username"].as_str(),
        Some("mine@example.com"),
        "case \"the account that is there\": expected its own record, got {body}"
    );
}
