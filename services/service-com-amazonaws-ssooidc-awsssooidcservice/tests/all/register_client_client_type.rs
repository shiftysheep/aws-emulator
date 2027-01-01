// SPDX-License-Identifier: CC0-1.0

//! `RegisterClient`'s `clientType`, end to end over the wire.
//!
//! RULE: `clientType` names a CLIENT CLASS — "the service supports only public as a client
//! type. Anything other than public will be rejected by the service"
//! (`smithy_query(query="doc",shape="com.amazonaws.ssooidc#RegisterClientRequest",member="clientType")`,
//! whose target `ClientType` is an unconstrained string) — and a name is resolved without
//! regard to its case, so every spelling of `public` registers a client of its own, with a
//! `clientId`/`clientSecret` pair the token endpoint then authenticates as far as grant
//! lookup. Any value naming another class, an empty one included, is the client metadata
//! this service cannot register: `InvalidClientMetadataException` with the fixed text of
//! that class.
//!
//! The rows span what the rule generalises over: the case of each character of the name
//! (lower, upper, title and mixed), and, for the refusals, a value that is another class,
//! one that merely contains the name, one that is a prefix of it and the empty value.
//!
//! Every case drives the service through the router the production emulator serves,
//! using the harness the device-flow suite beside this file builds.

use std::collections::HashSet;

use serde_json::json;

use service_com_amazonaws_ssooidc_awsssooidcservice as ssooidc;
use ssooidc::state::{
    DESCRIPTION_INVALID_CLIENT_TYPE, DESCRIPTION_INVALID_DEVICE_CODE, GRANT_TYPE_DEVICE_CODE,
};

use crate::device_authorization_flow::{assert_failure, text, Emulator};

/// RULE (above): every spelling of the one supported client type registers a distinct,
/// usable client.
#[tokio::test]
async fn register_client_resolves_the_client_type_without_regard_to_case() {
    let emulator = Emulator::new();

    // The spellings of the one name the service supports, differing only in case.
    let spellings = ["public", "PUBLIC", "Public", "pUbLiC"];

    let mut minted: HashSet<String> = HashSet::new();
    for (index, client_type) in spellings.iter().enumerate() {
        let case = format!("clientType {client_type:?}");
        let (status, registered) = emulator
            .register_client(&json!({
                "clientName": format!("case-{index}"),
                "clientType": client_type,
            }))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the registration to be accepted, got {status} with \
             {registered}"
        );
        let client_id = text(&registered, "clientId");
        let client_secret = text(&registered, "clientSecret");
        assert!(
            minted.insert(client_id.clone()),
            "case {case:?}: the clientId {client_id} was handed out twice"
        );
        assert!(
            minted.insert(client_secret.clone()),
            "case {case:?}: the clientSecret was handed out twice"
        );

        // The pair is usable: the token endpoint authenticates it and answers from grant
        // lookup, which is the one refusal every unredeemable device code gets.
        let (status, refused) = emulator
            .create_token(&json!({
                "clientId": client_id,
                "clientSecret": client_secret,
                "grantType": GRANT_TYPE_DEVICE_CODE,
                "deviceCode": "a-device-code-nothing-issued",
            }))
            .await;
        assert_failure(
            &case,
            status,
            &refused,
            400,
            "InvalidGrantException",
            "invalid_grant",
        );
        assert_eq!(
            refused["error_description"].as_str(),
            Some(DESCRIPTION_INVALID_DEVICE_CODE),
            "case {case:?}: the registered pair must reach device-code lookup, got {refused}"
        );
    }

    // Every spelling registered a client, and the registry holds one record per spelling.
    assert_eq!(
        emulator.state().lock().clients.len(),
        spellings.len(),
        "case \"the registry\": expected one registration per spelling"
    );
}

/// RULE (above): a `clientType` naming any other client class is refused as the client
/// metadata it is.
#[tokio::test]
async fn register_client_refuses_a_client_type_naming_another_class() {
    let emulator = Emulator::new();

    // Values outside the one supported name: another OAuth client class, a value that
    // merely contains the name, a prefix of it, and the empty value.
    let rows = [
        "confidential",
        "native",
        "public-application",
        "publicly",
        "not-public",
        "pub",
        "",
    ];

    for client_type in rows {
        let case = format!("clientType {client_type:?}");
        let (status, refused) = emulator
            .register_client(&json!({"clientName": "demo", "clientType": client_type}))
            .await;
        assert_failure(
            &case,
            status,
            &refused,
            400,
            "InvalidClientMetadataException",
            "invalid_client_metadata",
        );
        assert_eq!(
            refused["error_description"].as_str(),
            Some(DESCRIPTION_INVALID_CLIENT_TYPE),
            "case {case:?}: expected the fixed text of that class, got {refused}"
        );
    }

    assert!(
        emulator.state().lock().clients.is_empty(),
        "case \"the registry\": a refused registration must mint nothing"
    );
}
