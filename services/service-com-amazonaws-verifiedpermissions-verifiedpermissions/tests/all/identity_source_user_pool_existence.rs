// SPDX-License-Identifier: CC0-1.0

//! Whether the Amazon Cognito user pool an identity source points at EXISTS, and
//! whether the app clients it names are clients OF that pool.
//!
//! The rule under test, one sentence: a write that stores a reference to a
//! resource another service owns resolves that reference against the state of the
//! service that owns it, and refuses a reference that resolves to no resource —
//! so `CreateIdentitySource` and `UpdateIdentitySource` accept a `userPoolArn`
//! only while the user-pool service really holds a pool with that id, and each
//! `clientIds` entry only while that pool really holds an app client with that
//! id, and otherwise answer the modelled 400 `ValidationException`.
//!
//! Every pool a row references is created (and, for one row, deleted) through the
//! Amazon Cognito user-pool service mounted on the same engine, so nothing here
//! invents a pool id or an app client id: an accepted row names an id that
//! service minted, and a refused row names one no pool or no app client carries.
//!
//! Every assertion goes over the wire through the shared [`super::harness`].

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, cognito, error_code, fault_message, field_list, ok, router, store_with_validation_off,
    user_pool, user_pool_arn, SIGNING_REGION,
};
use crate::identity_source_refusal_pointers::POOL_ARN_IN_CONFIGURATION;
// The suite that owns this test crate's app-client seeding.
use crate::is_authorized_with_token::app_client;

/// The entity type every row names, so no row is refused for an absent
/// `principalEntityType` instead of the pool reference it is about.
const PRINCIPAL_ENTITY_TYPE: &str = "MyCorp::User";

/// `CreateIdentitySourceInput`'s provider member.
const CONFIGURATION: &str = "/configuration";

/// `UpdateIdentitySourceInput`'s provider member.
const UPDATE_CONFIGURATION: &str = "/updateConfiguration";

/// A Cognito provider description naming `arn`, which is the only thing a row
/// varies.
fn cognito_provider(arn: &str) -> Value {
    json!({ "cognitoUserPoolConfiguration": { "userPoolArn": arn } })
}

/// Delete a user pool through the service that owns it, so a later reference to
/// it resolves to nothing.
async fn delete_user_pool(router: &MultiServiceRouter, pool: &str) {
    cognito(router, "DeleteUserPool", &json!({ "UserPoolId": pool })).await;
}

/// The issuer a Cognito-backed identity source reports, in the form the model
/// documents for `CognitoUserPoolConfigurationDetail$issuer`:
/// `https://cognito-idp.<region>.amazonaws.com/<user-pool-id>`.
fn pool_issuer(pool: &str) -> String {
    format!("https://cognito-idp.{SIGNING_REGION}.amazonaws.com/{pool}")
}

/// `pool` with its last character changed, inside the pool id's modelled
/// alphabet: a value one character off an id that really exists.
fn one_character_off(pool: &str) -> String {
    let mut characters: Vec<char> = pool.chars().collect();
    let last = characters.len() - 1;
    characters[last] = if characters[last] == 'a' { 'b' } else { 'a' };
    characters.into_iter().collect()
}

/// The `userPoolArn` an identity source reports.
fn stored_pool_arn(source: &Value) -> Option<&str> {
    source["configuration"]["cognitoUserPoolConfiguration"]["userPoolArn"].as_str()
}

/// RULE: a `userPoolArn` is accepted exactly while the user-pool service holds a
/// pool with the id it names — by either writer of an identity source — and a
/// reference that resolves to no pool is the modelled 400 `ValidationException`
/// addressing the member the refused operation declares, with the pool id the
/// request named in its reason.
///
/// The rows differ along WHY the id does or does not name a pool: one the service
/// just minted, a second one minted beside it, an id nothing ever created, an id
/// one character off a live one, an id whose pool was created and then DELETED
/// (so the check reads live state rather than admitting anything well formed),
/// and a one-character suffix. Every row is sent to BOTH writers.
#[tokio::test]
async fn a_user_pool_reference_resolves_against_the_pools_that_exist() {
    let router = router();
    // A store each for the two writers: a policy store holds ONE identity source
    // (the published quota), so a create row needs a store that is not the one
    // holding the source the update rows aim at.
    let create_store = store_with_validation_off(&router).await;
    let store_id = store_with_validation_off(&router).await;

    let live = user_pool(&router, "existence-live-pool").await;
    let second = user_pool(&router, "existence-second-pool").await;
    let deleted = user_pool(&router, "existence-deleted-pool").await;
    delete_user_pool(&router, &deleted).await;

    // (case, the pool id the row's ARN names, whether a pool carries it)
    let rows: Vec<(&str, String, bool)> = vec![
        ("a pool the service just minted", live.clone(), true),
        ("a second pool minted beside it", second.clone(), true),
        (
            "a pool id nothing ever created",
            format!("{SIGNING_REGION}_nevercreated"),
            false,
        ),
        (
            "an id one character off a live pool's",
            one_character_off(&live),
            false,
        ),
        (
            "a pool that was created and then deleted",
            deleted.clone(),
            false,
        ),
        (
            "a one-character pool id suffix",
            format!("{SIGNING_REGION}_0"),
            false,
        ),
    ];

    // One live identity source for the update rows to aim at, so an update is
    // refused for the pool it names and not for a source that does not exist.
    let live_arn = user_pool_arn(SIGNING_REGION, &live);
    let target = ok(
        &router,
        "CreateIdentitySource",
        &json!({
            "policyStoreId": store_id,
            "principalEntityType": PRINCIPAL_ENTITY_TYPE,
            "configuration": cognito_provider(&live_arn),
        }),
    )
    .await["identitySourceId"]
        .as_str()
        .expect("identitySourceId is required on the CreateIdentitySource response")
        .to_string();
    // What the update rows' source reports as the walk goes on: an accepted update
    // replaces it, a refused one must leave it exactly as it was.
    let mut target_pool = live.clone();

    for (case, pool, exists) in &rows {
        let arn = user_pool_arn(SIGNING_REGION, pool);
        for (operation, root) in [
            ("CreateIdentitySource", CONFIGURATION),
            ("UpdateIdentitySource", UPDATE_CONFIGURATION),
        ] {
            let request = if operation == "CreateIdentitySource" {
                json!({
                    "policyStoreId": create_store,
                    "principalEntityType": PRINCIPAL_ENTITY_TYPE,
                    "configuration": cognito_provider(&arn),
                })
            } else {
                json!({
                    "policyStoreId": store_id,
                    "identitySourceId": target,
                    "principalEntityType": PRINCIPAL_ENTITY_TYPE,
                    "updateConfiguration": cognito_provider(&arn),
                })
            };
            let (status, response) = call(&router, operation, &request).await;

            if *exists {
                assert_eq!(
                    status, 200,
                    "case {case:?} on {operation}: expected HTTP 200 for {arn}, got {status} \
                     {response}"
                );
                let (source_store, source_id) = if operation == "CreateIdentitySource" {
                    (
                        create_store.clone(),
                        response["identitySourceId"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string(),
                    )
                } else {
                    target_pool = pool.clone();
                    (store_id.clone(), target.clone())
                };
                // The reference is only accepted if it was stored: read it back.
                let got = ok(
                    &router,
                    "GetIdentitySource",
                    &json!({ "policyStoreId": source_store, "identitySourceId": source_id }),
                )
                .await;
                assert_eq!(
                    stored_pool_arn(&got),
                    Some(arn.as_str()),
                    "case {case:?} on {operation}: expected the stored userPoolArn {arn}, got \
                     {got}"
                );
                assert_eq!(
                    got["configuration"]["cognitoUserPoolConfiguration"]["issuer"],
                    json!(pool_issuer(pool)),
                    "case {case:?} on {operation}: expected the issuer of {pool}, got {got}"
                );
                if operation == "CreateIdentitySource" {
                    // The create store has room for the next accepted row again.
                    ok(
                        &router,
                        "DeleteIdentitySource",
                        &json!({
                            "policyStoreId": create_store,
                            "identitySourceId": source_id,
                        }),
                    )
                    .await;
                }
            } else {
                assert_eq!(
                    status, 400,
                    "case {case:?} on {operation}: expected HTTP 400 for {arn}, got {status} \
                     {response}"
                );
                assert_eq!(
                    error_code(&response),
                    "ValidationException",
                    "case {case:?} on {operation}: expected a ValidationException, got {response}"
                );
                let expected_path = format!("{root}{POOL_ARN_IN_CONFIGURATION}");
                assert_eq!(
                    response["fieldList"][0]["path"],
                    json!(expected_path),
                    "case {case:?} on {operation}: expected the refusal to address \
                     {expected_path:?}, got {response}"
                );
                let reason = response["fieldList"][0]["message"]
                    .as_str()
                    .unwrap_or_default();
                assert!(
                    reason.contains(pool.as_str()),
                    "case {case:?} on {operation}: expected the reason to name the pool {pool}, \
                     got {reason:?}"
                );
            }

            // Whatever the answer, the source the update rows aim at reports the
            // pool that was last stored for it: a refused write changes nothing.
            let aimed_at = ok(
                &router,
                "GetIdentitySource",
                &json!({ "policyStoreId": store_id, "identitySourceId": target }),
            )
            .await;
            let expected_arn = user_pool_arn(SIGNING_REGION, &target_pool);
            assert_eq!(
                stored_pool_arn(&aimed_at),
                Some(expected_arn.as_str()),
                "case {case:?} on {operation}: expected the source to still carry \
                 {expected_arn}, got {aimed_at}"
            );

            // A refused create minted nothing, and an accepted one was deleted
            // again above, so the create store is left holding none.
            let listed = ok(
                &router,
                "ListIdentitySources",
                &json!({ "policyStoreId": create_store }),
            )
            .await;
            assert_eq!(
                listed["identitySources"].as_array().map(Vec::len),
                Some(0),
                "case {case:?} on {operation}: expected the create store to hold no identity \
                 sources, got {listed}"
            );
        }
    }
}

/// A Cognito provider description naming `arn` and the client ids `clients`,
/// which is what the client-id rows vary. `None` carries no `clientIds` member at
/// all.
fn cognito_provider_with_clients(arn: &str, clients: Option<&[String]>) -> Value {
    let mut provider = json!({ "cognitoUserPoolConfiguration": { "userPoolArn": arn } });
    if let Some(clients) = clients {
        provider["cognitoUserPoolConfiguration"]["clientIds"] = json!(clients);
    }
    provider
}

/// The `clientIds` an identity source reports, as the read serves them.
fn stored_client_ids(source: &Value) -> Vec<String> {
    source["configuration"]["cognitoUserPoolConfiguration"]["clientIds"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|id| id.as_str().unwrap_or_default().to_string())
        .collect()
}

/// One client-id list a writer may carry, and whether the pool the write names
/// holds an app client for every id in it.
struct ClientIdRow {
    case: &'static str,
    /// The `clientIds` member the write carries; `None` carries none at all.
    client_ids: Option<Vec<String>>,
    /// The id the write must be refused about — `None` when the write is served.
    unassociated: Option<String>,
}

/// Delete one app client through the service that OWNS app clients, so a later
/// reference to it resolves to nothing.
async fn delete_app_client(router: &MultiServiceRouter, pool: &str, client: &str) {
    cognito(
        router,
        "DeleteUserPoolClient",
        &json!({ "UserPoolId": pool, "ClientId": client }),
    )
    .await;
}

/// RULE: each `clientIds` entry of a Cognito configuration is resolved against the
/// APP CLIENTS of the pool that configuration names — by either writer of an
/// identity source — and an id that pool holds no app client for is the modelled
/// 400 `ValidationException`, stating the sentence the service words an
/// unassociated client id with and naming no member, with nothing written behind
/// it.
///
/// The rows differ along what the list holds and why each id does or does not name
/// an app client of the pool: no member at all, the empty list, one and then every
/// client the pool holds, a client of ANOTHER pool, an id nothing ever minted, a
/// live client followed by an unknown one (so the first unresolved id in request
/// order is what the answer names), a client that was created and then DELETED (so
/// the check reads live state), and ids at both ends of `ClientId`'s own modelled
/// length — one character and 255 — which the boundary validator admits and only
/// this resolution refuses. Every row is sent to BOTH writers.
#[tokio::test]
async fn a_client_id_resolves_against_the_app_clients_of_the_pool_it_names() {
    let router = router();
    // A store each for the two writers, for the reason the suite above states: a
    // policy store holds ONE identity source.
    let create_store = store_with_validation_off(&router).await;
    let store_id = store_with_validation_off(&router).await;

    let pool = user_pool(&router, "clients-pool").await;
    let arn = user_pool_arn(SIGNING_REGION, &pool);
    let other_pool = user_pool(&router, "clients-other-pool").await;
    let first = app_client(&router, &pool, "clients-first").await;
    let second = app_client(&router, &pool, "clients-second").await;
    let elsewhere = app_client(&router, &other_pool, "clients-elsewhere").await;
    let deleted = app_client(&router, &pool, "clients-deleted").await;
    delete_app_client(&router, &pool, &deleted).await;
    // An id no `CreateUserPoolClient` ever minted, inside `ClientId`'s modelled
    // `^.*$`.
    let never_minted = "a1b2c3d4e5f6g7h8i9j0kalbmc".to_string();

    let rows: Vec<ClientIdRow> = vec![
        ClientIdRow {
            case: "no clientIds member at all",
            client_ids: None,
            unassociated: None,
        },
        ClientIdRow {
            case: "an empty client-id list",
            client_ids: Some(Vec::new()),
            unassociated: None,
        },
        ClientIdRow {
            case: "one app client of the pool",
            client_ids: Some(vec![first.clone()]),
            unassociated: None,
        },
        ClientIdRow {
            case: "every app client of the pool",
            client_ids: Some(vec![first.clone(), second.clone()]),
            unassociated: None,
        },
        ClientIdRow {
            case: "an app client of another pool",
            client_ids: Some(vec![elsewhere.clone()]),
            unassociated: Some(elsewhere.clone()),
        },
        ClientIdRow {
            case: "an id no app client was ever minted with",
            client_ids: Some(vec![never_minted.clone()]),
            unassociated: Some(never_minted.clone()),
        },
        ClientIdRow {
            case: "a live app client followed by an unknown one",
            client_ids: Some(vec![first.clone(), never_minted.clone()]),
            unassociated: Some(never_minted.clone()),
        },
        ClientIdRow {
            case: "an app client that was created and then deleted",
            client_ids: Some(vec![deleted.clone()]),
            unassociated: Some(deleted.clone()),
        },
        ClientIdRow {
            // `ClientId` is @length 1..255 (smithy_query(query="shape",
            // shape="ClientId")), so a 255-character id is a legal member value
            // and reaches this resolution.
            case: "an id of the modelled maximum length",
            client_ids: Some(vec!["c".repeat(255)]),
            unassociated: Some("c".repeat(255)),
        },
        ClientIdRow {
            case: "an id of the modelled minimum length",
            client_ids: Some(vec!["c".to_string()]),
            unassociated: Some("c".to_string()),
        },
    ];

    // One live identity source for the update rows to aim at, carrying a client
    // id of its own, so a refused update can be shown to have left it alone.
    let target = ok(
        &router,
        "CreateIdentitySource",
        &json!({
            "policyStoreId": store_id,
            "principalEntityType": PRINCIPAL_ENTITY_TYPE,
            "configuration": cognito_provider_with_clients(&arn, Some(std::slice::from_ref(&first))),
        }),
    )
    .await["identitySourceId"]
        .as_str()
        .expect("identitySourceId is required on the CreateIdentitySource response")
        .to_string();
    // What the update rows' source reports as the walk goes on, and how many
    // sources the store holds: an accepted write changes these, a refused one
    // must not.
    let mut target_clients = vec![first.clone()];

    for row in &rows {
        let case = row.case;
        let configuration = cognito_provider_with_clients(&arn, row.client_ids.as_deref());
        for (operation, request) in [
            (
                "CreateIdentitySource",
                json!({
                    "policyStoreId": create_store,
                    "principalEntityType": PRINCIPAL_ENTITY_TYPE,
                    "configuration": configuration,
                }),
            ),
            (
                "UpdateIdentitySource",
                json!({
                    "policyStoreId": store_id,
                    "identitySourceId": target,
                    "principalEntityType": PRINCIPAL_ENTITY_TYPE,
                    "updateConfiguration": configuration,
                }),
            ),
        ] {
            let (status, response) = call(&router, operation, &request).await;
            let expected_stored = row.client_ids.clone().unwrap_or_default();

            match &row.unassociated {
                None => {
                    assert_eq!(
                        status, 200,
                        "case {case:?} on {operation}: expected HTTP 200, got {status} {response}"
                    );
                    let (source_store, source_id) = if operation == "CreateIdentitySource" {
                        (
                            create_store.clone(),
                            response["identitySourceId"]
                                .as_str()
                                .unwrap_or_default()
                                .to_string(),
                        )
                    } else {
                        target_clients = expected_stored.clone();
                        (store_id.clone(), target.clone())
                    };
                    // The ids are only accepted if they were stored: read them back.
                    let got = ok(
                        &router,
                        "GetIdentitySource",
                        &json!({ "policyStoreId": source_store, "identitySourceId": source_id }),
                    )
                    .await;
                    assert_eq!(
                        stored_client_ids(&got),
                        expected_stored,
                        "case {case:?} on {operation}: expected the stored clientIds \
                         {expected_stored:?}, got {got}"
                    );
                    if operation == "CreateIdentitySource" {
                        // The create store has room for the next accepted row again.
                        ok(
                            &router,
                            "DeleteIdentitySource",
                            &json!({
                                "policyStoreId": create_store,
                                "identitySourceId": source_id,
                            }),
                        )
                        .await;
                    }
                }
                Some(unassociated) => {
                    assert_eq!(
                        status, 400,
                        "case {case:?} on {operation}: expected HTTP 400, got {status} {response}"
                    );
                    assert_eq!(
                        error_code(&response),
                        "ValidationException",
                        "case {case:?} on {operation}: expected a ValidationException, got \
                         {response}"
                    );
                    let expected_message =
                        format!("ClientId: {unassociated} is not associated with UserPool Id: {pool}");
                    assert_eq!(
                        fault_message(&response),
                        expected_message,
                        "case {case:?} on {operation}: expected the message \
                         {expected_message:?}, got {response}"
                    );
                    assert!(
                        field_list(&response).is_empty(),
                        "case {case:?} on {operation}: this refusal names no member, got {:?}",
                        field_list(&response)
                    );
                }
            }

            // Whatever the answer, the source the update rows aim at reports the
            // client ids that were last stored for it: a refused write changes
            // nothing.
            let aimed_at = ok(
                &router,
                "GetIdentitySource",
                &json!({ "policyStoreId": store_id, "identitySourceId": target }),
            )
            .await;
            assert_eq!(
                stored_client_ids(&aimed_at),
                target_clients,
                "case {case:?} on {operation}: expected the source to still carry \
                 {target_clients:?}, got {aimed_at}"
            );

            // A refused create minted nothing, and an accepted one was deleted
            // again above, so the create store is left holding none.
            let listed = ok(
                &router,
                "ListIdentitySources",
                &json!({ "policyStoreId": create_store }),
            )
            .await;
            assert_eq!(
                listed["identitySources"].as_array().map(Vec::len),
                Some(0),
                "case {case:?} on {operation}: expected the create store to hold no identity \
                 sources, got {listed}"
            );
        }
    }
}
