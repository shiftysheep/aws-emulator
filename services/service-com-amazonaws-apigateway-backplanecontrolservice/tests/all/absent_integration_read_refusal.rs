// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the sentence a READ of a method's integration — or of one of that
//! integration's responses — is refused with when no integration stands at the addressed
//! verb.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The emulator, the request builder, the
//! `CreateRestApi` / `CreateResource` / `PutMethod` / `PutIntegration` /
//! `PutIntegrationResponse` helpers and the refusal assertion are this crate's existing
//! harness, reused from `rest_api_lifecycle`, `method_integration`, `integration_response`
//! and `base_path_mapping`.
//!
//! THE RULE UNDER TEST: a `NotFoundException` names the FIRST LINK of the
//! `.../methods/{httpMethod}/integration[/responses/{statusCode}]` address that does not
//! resolve, so a caller reads off the sentence which record it has to create. A verb the
//! resource holds no method under is reported as the METHOD — by the read of the integration
//! and of one of its responses exactly as by the calls whose own target IS the method —
//! because the method is the link that is missing; a method that STANDS with an empty slot is
//! reported as the INTEGRATION; and once the integration stands, a `statusCode` it holds no
//! response under is reported as the status code.
//!
//! The rows span what the rule generalises over: the way the address comes to be
//! unresolvable (the method never created, the method created and removed, the integration
//! never created, the integration created and removed, a verb addressed in another letter
//! case), whether the resource carries another method or none at all, the verb the address
//! carries, and the status code the integration-response read is keyed by.

use serde_json::json;

use crate::base_path_mapping::assert_refusal;
use crate::integration_response::{get_integration_response, put_integration_response};
use crate::method_integration::{
    delete_integration, get_integration, get_method, put_integration, put_method,
    resource_with_a_method,
};
use crate::rest_api_lifecycle::{create_api, create_resource, string_member, Answer, Gateway};

/// The sentence a call addressed BELOW a method that stands earns when that method's
/// integration slot is empty, spelled out here rather than imported from the crate so a change
/// of wording is caught rather than followed. Source: API Gateway's recorded refusal of
/// `GetIntegration` on a method whose integration was never created or was cleared.
const NO_SUCH_INTEGRATION: &str = "Invalid Integration identifier specified";

/// The sentence every call addressed at or THROUGH a method the resource holds none of earns;
/// see [`NO_SUCH_INTEGRATION`]. Source: API Gateway's recorded refusals of `PutIntegration` on
/// a resource with no method under the addressed verb and of `GetIntegration` for a verb no
/// method was materialised under.
const NO_SUCH_METHOD: &str = "Invalid Method identifier specified";

/// The sentence a `statusCode` naming no response of a STANDING integration earns; see
/// [`NO_SUCH_INTEGRATION`]. Source: API Gateway's recorded refusal of
/// `GetIntegrationResponse` for a status code the integration holds no response under.
const NO_SUCH_RESPONSE_CODE: &str = "Invalid Response status code specified";

/// The modelled failure every row is answered with.
const NOT_FOUND: (u16, &str) = (404, "NotFoundException");

/// The status code the integrations below carry a response under.
const STORED_CODE: &str = "200";

/// `DeleteMethod` for `verb` on `resource` of `api`.
async fn delete_method(gateway: &Gateway, api: &str, resource: &str, verb: &str) -> Answer {
    gateway
        .call(
            "DELETE",
            &format!("/restapis/{api}/resources/{resource}/methods/{verb}"),
            None,
        )
        .await
}

/// A resource of `api` under `root` whose `verb` method carries a MOCK integration with one
/// integration response under [`STORED_CODE`], answering its resource id.
async fn wired_resource(gateway: &Gateway, api: &str, root: &str, part: &str, verb: &str) -> String {
    let resource = resource_with_a_method(gateway, api, root, part, verb, json!({})).await;
    let created = put_integration(gateway, api, &resource, verb, json!({ "type": "MOCK" })).await;
    assert_eq!(
        created.status, 201,
        "case PutIntegration({part}/{verb}): expected 201, got {} with {:?}",
        created.status, created.body
    );
    let response =
        put_integration_response(gateway, api, &resource, verb, STORED_CODE, json!({})).await;
    assert_eq!(
        response.status, 201,
        "case PutIntegrationResponse({part}/{verb}/{STORED_CODE}): expected 201, got {} with {:?}",
        response.status, response.body
    );
    resource
}

#[tokio::test]
async fn a_read_below_an_unresolvable_address_names_the_first_link_that_is_missing() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "absent-integration-read").await;

    // One resource per way the integration comes to be absent, each addressed by its own
    // verb so no row rests on another's records.
    //
    // A resource that never carried a method at all.
    let orphan = string_member(
        &create_resource(&gateway, &api, &root, "orphan").await,
        "id",
        "orphan",
    );
    // A resource carrying ANOTHER method, addressed by a verb it holds no method under.
    let other_verb = resource_with_a_method(&gateway, &api, &root, "other-verb", "GET", json!({})).await;
    // A method stood up with its integration and then REMOVED, which takes the integration
    // with it.
    let removed = wired_resource(&gateway, &api, &root, "removed", "GET").await;
    let gone = delete_method(&gateway, &api, &removed, "GET").await;
    assert_eq!(
        gone.status, 204,
        "case DeleteMethod(removed/GET): expected the modelled 204, got {} with {:?}",
        gone.status, gone.body
    );
    // A method standing with an empty slot: one that never carried an integration ...
    let bare = resource_with_a_method(&gateway, &api, &root, "bare", "POST", json!({})).await;
    // ... and one whose integration was cleared by `DeleteIntegration`.
    let cleared = wired_resource(&gateway, &api, &root, "cleared", "ANY").await;
    let dropped = delete_integration(&gateway, &api, &cleared, "ANY").await;
    assert_eq!(
        dropped.status, 204,
        "case DeleteIntegration(cleared/ANY): expected the modelled 204, got {} with {:?}",
        dropped.status, dropped.body
    );
    // A method that stands under the catalog spelling of its verb, addressed in another
    // letter case — a spelling that names no method of the resource.
    let spelling = wired_resource(&gateway, &api, &root, "spelling", "DELETE").await;

    // (the condition, the resource, the verb, the link of the address that is missing)
    let conditions: Vec<(&str, &str, &str, &str)> = vec![
        (
            "a resource that carries no method at all",
            orphan.as_str(),
            "GET",
            NO_SUCH_METHOD,
        ),
        (
            "a verb the resource holds no method under, carrying another",
            other_verb.as_str(),
            "DELETE",
            NO_SUCH_METHOD,
        ),
        (
            "a method removed with the integration it carried",
            removed.as_str(),
            "GET",
            NO_SUCH_METHOD,
        ),
        (
            "a method that never carried an integration",
            bare.as_str(),
            "POST",
            NO_SUCH_INTEGRATION,
        ),
        (
            "a method whose integration was deleted",
            cleared.as_str(),
            "ANY",
            NO_SUCH_INTEGRATION,
        ),
        (
            "a standing method addressed in another letter case",
            spelling.as_str(),
            "delete",
            NO_SUCH_METHOD,
        ),
    ];

    for (condition, resource, verb, expected) in &conditions {
        // The integration's own read ...
        let case = format!("GetIntegration on {condition}");
        let answer = get_integration(&gateway, &api, resource, verb).await;
        assert_refusal(&answer, NOT_FOUND, expected, &case);

        // ... and the read of one of its responses, over a code a standing integration of
        // this API does hold a response under and one it does not: neither code is reached
        // while the address above it does not resolve, so both report the same link.
        for code in [STORED_CODE, "404"] {
            let case = format!("GetIntegrationResponse({code}) on {condition}");
            let answer = get_integration_response(&gateway, &api, resource, verb, code).await;
            assert_refusal(&answer, NOT_FOUND, expected, &case);
        }
    }
}

#[tokio::test]
async fn every_call_through_a_missing_method_reports_the_method() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "absent-integration-contrast").await;
    // A resource carrying a GET method with no integration, so the same resource serves the
    // address whose method stands and the one whose method does not.
    let resource = resource_with_a_method(&gateway, &api, &root, "pets", "GET", json!({})).await;

    // For a verb no method stands under, the missing link is the METHOD, so every call —
    // the read that reaches THROUGH the method for its integration as much as the method's
    // own read, the call that attaches an integration and the one that clears that slot —
    // reports the method.
    let method_addressed: Vec<(&str, Answer)> = vec![
        (
            "GetIntegration on a verb the resource holds no method under",
            get_integration(&gateway, &api, &resource, "POST").await,
        ),
        (
            "GetMethod on a verb the resource holds no method under",
            get_method(&gateway, &api, &resource, "POST").await,
        ),
        (
            "PutIntegration on a verb the resource holds no method under",
            put_integration(&gateway, &api, &resource, "POST", json!({ "type": "MOCK" })).await,
        ),
        (
            "DeleteIntegration on a verb the resource holds no method under",
            delete_integration(&gateway, &api, &resource, "POST").await,
        ),
    ];
    for (case, answer) in &method_addressed {
        assert_refusal(answer, NOT_FOUND, NO_SUCH_METHOD, case);
    }
    // The method that STANDS with an empty slot is the distinction a client branches on: the
    // same read now names the integration, the record it has to create.
    assert_refusal(
        &get_integration(&gateway, &api, &resource, "GET").await,
        NOT_FOUND,
        NO_SUCH_INTEGRATION,
        "GetIntegration on a standing method with an empty slot",
    );

    // And the method that DOES stand is served by the same three calls, so the refusals
    // above are about the record each call needs and not about the verb.
    put_method(&gateway, &api, &resource, "POST").await;
    let attached =
        put_integration(&gateway, &api, &resource, "POST", json!({ "type": "MOCK" })).await;
    assert_eq!(
        attached.status, 201,
        "case PutIntegration once the POST method stands: expected 201, got {} with {:?}",
        attached.status, attached.body
    );
}

#[tokio::test]
async fn a_standing_integration_reports_the_status_code_the_caller_named() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "standing-integration-codes").await;
    let resource = wired_resource(&gateway, &api, &root, "pets", "GET").await;

    // The stored code resolves, which is what makes the rows below about the code and not
    // about the integration.
    let stored = get_integration_response(&gateway, &api, &resource, "GET", STORED_CODE).await;
    assert_eq!(
        stored.status, 200,
        "case GetIntegrationResponse({STORED_CODE}): expected 200, got {} with {:?}",
        stored.status, stored.body
    );
    // Rows differ in the code, over the classes a modelled `statusCode` takes (success,
    // redirection, client error, server error): with the integration standing, the caller's
    // own key is what the refusal reports.
    for code in ["201", "302", "404", "500"] {
        let case = format!("GetIntegrationResponse({code}) on a standing integration");
        assert_refusal(
            &get_integration_response(&gateway, &api, &resource, "GET", code).await,
            NOT_FOUND,
            NO_SUCH_RESPONSE_CODE,
            &case,
        );
    }

    // Clear the integration and the SAME codes report the integration instead: what the
    // read reports is the first record it has to find that is not there.
    let dropped = delete_integration(&gateway, &api, &resource, "GET").await;
    assert_eq!(
        dropped.status, 204,
        "case DeleteIntegration(pets/GET): expected the modelled 204, got {} with {:?}",
        dropped.status, dropped.body
    );
    for code in [STORED_CODE, "201", "302", "404", "500"] {
        let case = format!("GetIntegrationResponse({code}) once the integration is cleared");
        assert_refusal(
            &get_integration_response(&gateway, &api, &resource, "GET", code).await,
            NOT_FOUND,
            NO_SUCH_INTEGRATION,
            &case,
        );
    }
}
