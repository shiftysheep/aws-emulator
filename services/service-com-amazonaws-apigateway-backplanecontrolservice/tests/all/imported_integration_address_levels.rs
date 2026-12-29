// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH link of an integration's address an IMPORTED API reports as
//! unresolvable — the shape a client meets after provisioning an API from an OpenAPI
//! document, where the methods and integrations it then reads back were created by the
//! import rather than by `PutMethod` / `PutIntegration`.
//!
//! Every case drives the real wire path — `POST /restapis?mode=import` and the integration
//! reads below it, as `restJson1` HTTP requests through the multi-service router into the
//! mounted service — so what is asserted is what a client sees, not what a handler returns.
//! The emulator, the import helper, the resource lookup, the per-call table and the refusal
//! assertion are this crate's existing harness, reused from `rest_api_create_from_import`,
//! `rest_api_import_integrations`, `integration_address_refusals`, `method_integration` and
//! `base_path_mapping`.
//!
//! THE RULE UNDER TEST: a `NotFoundException` names THE RECORD THE CALL ITSELF HAD TO FIND. A
//! call addressed at a method's integration, or at one of that integration's responses, needs
//! the INTEGRATION, so it is refused with the integration whenever none stands — a verb the
//! imported document left the resource no method under and a method the document DID declare
//! with no integration extension alike. The METHOD is what the calls needing the method itself
//! report, because it is the record a client has to create before an integration can be
//! attached.
//!
//! TWO RECORDINGS DISAGREE about the rows where the method is ABSENT, and this suite follows
//! the behavioral one; see [`NO_SUCH_METHOD`] for both citations and
//! `issues/things-that-do-not-work/20261226T000000Z-apigateway-getintegration-404-wording-on-an-imported-api-conflicts.md`
//! for the open question and what would settle it.
//!
//! The rows span what the rule generalises over: the condition that leaves no integration
//! standing (a resource the document left with no method at all, a verb the document does
//! not declare on a resource that carries another, a method declared with no integration
//! extension), the resource the address lands on (the root, a greedy proxy route, a plain
//! path), the verb it is addressed by, and every operation whose URI carries the verb below
//! the integration.

use serde_json::json;

use crate::base_path_mapping::assert_refusal;
use crate::integration_address_refusals::calls_needing_the_integration;
use crate::method_integration::{
    get_integration, get_method, put_integration, resource_with_a_method,
};
use crate::rest_api_create_from_import::import_created;
use crate::rest_api_import_integrations::resource_at;
use crate::rest_api_lifecycle::{create_api, string_member, Gateway};

/// The sentence a call that needs the METHOD earns when the verb names none of the resource,
/// spelled out here rather than imported from the crate so a change of wording is
/// caught rather than followed. Source: API Gateway's recorded refusal of a
/// `PutIntegration` addressed at a verb no method of the resource stands under.
///
/// A SECOND RECORDING NAMES THIS SENTENCE for a call that needs the integration, and the rows
/// below do not follow it: corpus `simparity-wire-aws-v1`, fixture
/// `apigateway-import-rest-api-greedy-proxy-any-method-extension`, step `task#3` — a
/// `GetIntegration` for a method that import did not materialise, answered
/// `Invalid Method identifier specified`. The behavioral corpus records the opposite sentence
/// for the same condition on a hand-built API (`simparity-behavioral-aws-v1`, checks
/// `apigateway.delete-method-removes-integration`,
/// `apigateway.put-integration-without-method-not-found` and
/// `apigateway.get-integration-response-not-found-vs-badrequest`: `GetIntegration` /
/// `GetIntegrationResponse` on a method never created or removed by `DeleteMethod`, answered
/// `Invalid Integration identifier specified`, while `PutIntegration` on the same method-less
/// resource keeps this sentence). No condition reconciles the two that the service could be
/// keying on — how an API was provisioned is not one — so the rows follow the behavioral
/// corpus, which records both conditions of the pair and the contrast between the two classes
/// of call. That leaves the wire fixture's step diverging again, recorded as the open issue
/// named in this module's header.
const NO_SUCH_METHOD: &str = "Invalid Method identifier specified";

/// The sentence a call that needs the INTEGRATION earns when none stands at the address; see
/// [`NO_SUCH_METHOD`]. Source: API Gateway's recorded refusals of `GetIntegration` on a method
/// whose integration had been deleted and on a resource carrying no method under the
/// addressed verb.
const NO_SUCH_INTEGRATION: &str = "Invalid Integration identifier specified";

/// The modelled failure every row is answered with.
const NOT_FOUND: (u16, &str) = (404, "NotFoundException");

/// A document declaring a greedy proxy route with an `ANY` method carrying an integration,
/// and a plain path whose operation declares NO integration extension — the two states an
/// import leaves a method in.
fn definition() -> String {
    json!({
        "openapi": "3.0.1",
        "info": { "title": "greedy-proxy-address" },
        "paths": {
            "/{proxy+}": {
                "x-amazon-apigateway-any-method": {
                    "responses": { "200": { "description": "ok" } },
                    "x-amazon-apigateway-integration": {
                        "type": "http_proxy",
                        "httpMethod": "any",
                        "uri": "https://backend.example.com/{proxy}"
                    }
                }
            },
            "/pets": {
                "get": { "responses": { "200": { "description": "ok" } } }
            }
        }
    })
    .to_string()
}

#[tokio::test]
async fn an_imported_api_reports_the_record_each_call_had_to_find() {
    let case = "an imported greedy proxy document";
    let gateway = Gateway::new();
    let created = import_created(&gateway, case, &definition()).await;
    let api = string_member(&created, "id", case);

    // What the import left behind: the greedy route's ANY method carries the declared
    // integration, so the address below it RESOLVES — the refusals below are about the
    // addresses it did not create, not about an import that created nothing.
    let proxy = resource_at(&gateway, &api, "/{proxy+}", case).await;
    let wired = get_integration(&gateway, &api, &proxy, "ANY").await;
    assert_eq!(
        wired.status, 200,
        "case {case}: GetIntegration for the imported ANY method expected 200, got {} with {:?}",
        wired.status, wired.body
    );
    assert_eq!(
        wired.body["type"].as_str(),
        Some("HTTP_PROXY"),
        "case {case}: expected the declared integration type, got {:?}",
        wired.body["type"]
    );

    // The method the document declared with no integration extension stands: its own read
    // is served, so the integration is the only link of its address that is unresolvable.
    let pets = resource_at(&gateway, &api, "/pets", case).await;
    let standing = get_method(&gateway, &api, &pets, "GET").await;
    assert_eq!(
        standing.status, 200,
        "case {case}: GetMethod for the imported GET method expected 200, got {} with {:?}",
        standing.status, standing.body
    );

    // The root resource an import of a greedy route leaves with no method at all, so every
    // verb addressed on it names no method.
    let root = resource_at(&gateway, &api, "/", case).await;

    // One row per address that carries no standing integration: the resource it lands on,
    // the verb it carries and the record a call needing the integration could not produce.
    //
    // The four rows whose METHOD is absent are the ones the wire fixture cited on
    // [`NO_SUCH_METHOD`] records the other sentence for; they follow the behavioral corpus,
    // for the reason given there.
    let rows: Vec<(&str, &str, &str, &str)> = vec![
        (
            "the root resource, which the greedy route left with no method",
            root.as_str(),
            "ANY",
            NO_SUCH_INTEGRATION,
        ),
        (
            "the root resource addressed by a verb of the catalog",
            root.as_str(),
            "GET",
            NO_SUCH_INTEGRATION,
        ),
        (
            "a verb the greedy route does not declare on its own resource",
            proxy.as_str(),
            "POST",
            NO_SUCH_INTEGRATION,
        ),
        (
            "a verb no operation of the document declares on the plain path",
            pets.as_str(),
            "DELETE",
            NO_SUCH_INTEGRATION,
        ),
        (
            "the imported method that declares no integration extension",
            pets.as_str(),
            "GET",
            NO_SUCH_INTEGRATION,
        ),
    ];

    for (condition, resource, verb, message) in &rows {
        // Every operation that reaches for the integration states the SAME sentence for one
        // condition: what it reports is the record it needed and could not produce, not what
        // the URI addresses under it.
        for (operation, http_method, suffix, body) in calls_needing_the_integration() {
            let case = format!("{operation} on {condition}");
            let answer = gateway
                .call(
                    http_method,
                    &format!("/restapis/{api}/resources/{resource}/methods/{verb}{suffix}"),
                    body,
                )
                .await;
            assert_refusal(&answer, NOT_FOUND, message, &case);
        }
    }

    // The calls whose own target IS the method report the METHOD for the same address: what
    // the two sentences tell a client apart is which record the call it made had to find.
    assert_refusal(
        &put_integration(&gateway, &api, &root, "ANY", json!({ "type": "MOCK" })).await,
        NOT_FOUND,
        NO_SUCH_METHOD,
        "PutIntegration on the root resource the greedy route left with no method",
    );
    assert_refusal(
        &get_method(&gateway, &api, &root, "ANY").await,
        NOT_FOUND,
        NO_SUCH_METHOD,
        "GetMethod on the root resource the greedy route left with no method",
    );
}

/// The rule is the CALL's, not the provenance of the records it walks: an API provisioned
/// from a document and one built with `CreateResource` / `PutMethod` / `PutIntegration` answer
/// the same sentence for the same condition.
///
/// The rows differ along what that generalises over: how the API was made (imported, built by
/// hand), the way the address comes to carry no integration (no method at all, a verb no
/// operation declares, a method that stands with an empty slot), and the verb it is addressed
/// by (the `ANY` catch-all and a verb of the catalog).
#[tokio::test]
async fn one_unreadable_integration_is_named_the_same_way_however_the_api_was_built() {
    let case = "the two ways an API is provisioned";
    let gateway = Gateway::new();

    // The IMPORTED API: the greedy route's resource carries ANY, the plain path's method
    // stands with no integration, and the root carries no method at all.
    let created = import_created(&gateway, case, &definition()).await;
    let imported = string_member(&created, "id", case);
    let imported_root = resource_at(&gateway, &imported, "/", case).await;
    let imported_pets = resource_at(&gateway, &imported, "/pets", case).await;

    // The HAND-BUILT API: one resource whose GET method stands with an empty slot, so the
    // same two conditions are reachable on it.
    let (built, built_root) = create_api(&gateway, "built-address-levels").await;
    let built_pets =
        resource_with_a_method(&gateway, &built, &built_root, "pets", "GET", json!({})).await;

    // (case, the api, the resource, the verb, the record the read could not produce)
    //
    // The rows whose METHOD is absent are the ones the wire fixture cited on
    // [`NO_SUCH_METHOD`] records the other sentence for; they follow the behavioral corpus,
    // for the reason given there.
    let rows: Vec<(&str, &str, &str, &str, &str)> = vec![
        (
            "an imported API, a resource with no method",
            imported.as_str(),
            imported_root.as_str(),
            "ANY",
            NO_SUCH_INTEGRATION,
        ),
        (
            "an imported API, a verb the document declares no operation for",
            imported.as_str(),
            imported_pets.as_str(),
            "POST",
            NO_SUCH_INTEGRATION,
        ),
        (
            "an imported API, a standing method with an empty slot",
            imported.as_str(),
            imported_pets.as_str(),
            "GET",
            NO_SUCH_INTEGRATION,
        ),
        (
            "a hand-built API, a resource with no method under the verb",
            built.as_str(),
            built_root.as_str(),
            "ANY",
            NO_SUCH_INTEGRATION,
        ),
        (
            "a hand-built API, a verb no PutMethod created",
            built.as_str(),
            built_pets.as_str(),
            "POST",
            NO_SUCH_INTEGRATION,
        ),
        (
            "a hand-built API, a standing method with an empty slot",
            built.as_str(),
            built_pets.as_str(),
            "GET",
            NO_SUCH_INTEGRATION,
        ),
    ];

    for (condition, api, resource, verb, message) in &rows {
        let case = format!("GetIntegration on {condition}");
        let answer = gateway
            .call(
                "GET",
                &format!("/restapis/{api}/resources/{resource}/methods/{verb}/integration"),
                None,
            )
            .await;
        assert_refusal(&answer, NOT_FOUND, message, &case);
    }
}
