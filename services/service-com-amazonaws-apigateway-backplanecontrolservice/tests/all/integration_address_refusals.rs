// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH identifier a call addressed at a method's integration
//! reports as unresolvable.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The emulator, the request builder, the
//! `CreateRestApi`/`CreateResource`/`PutMethod`/`PutIntegration` helpers and the refusal
//! assertion are this crate's existing harness, reused from `rest_api_lifecycle`,
//! `method_integration` and `base_path_mapping`.
//!
//! The RULE under test: the `NotFoundException` names the FIRST LINK of the address that does
//! not resolve. A verb the resource holds no method under is reported as the method
//! ("Invalid Method identifier specified") by every call carrying that verb — the integration's
//! own read, patch and delete, every call on one of its integration responses, and the calls
//! whose own target IS the method — and a method that STANDS with an empty integration slot is
//! reported as the integration ("Invalid Integration identifier specified").
//!
//! The rows span every operation whose URI carries the verb below the integration — the
//! integration's own read, patch and delete, and all four calls on an integration
//! RESPONSE — rather than the one recorded call, and each is sent against both conditions.
//! The sibling `integration_address_resolution` suite tables the rest of that address: the
//! status code a response is keyed by, the resource half, and what the delete does with a
//! method that carries no integration.

use serde_json::{json, Value};

use crate::base_path_mapping::assert_refusal;
use crate::method_integration::{put_integration, resource_with_a_method};
use crate::rest_api_lifecycle::{create_api, Gateway};

/// The sentence a call addressed at or THROUGH a method the resource holds none of earns,
/// written out here rather than imported from the crate so a change of wording is
/// caught rather than followed. Source: API Gateway's recorded refusals of a
/// `PutIntegration` whose verb names no method of the addressed resource, and of
/// `GetIntegration` for a method that was never materialised.
const NO_SUCH_METHOD: &str = "Invalid Method identifier specified";

/// The sentence a call addressed below a method that STANDS earns when that method's
/// integration slot is empty; see [`NO_SUCH_METHOD`]. Source: API Gateway's recorded refusal
/// of `GetIntegration` on a method whose integration had been deleted.
const NO_SUCH_INTEGRATION: &str = "Invalid Integration identifier specified";

/// The modelled failure both conditions are answered with.
const NOT_FOUND: (u16, &str) = (404, "NotFoundException");

/// One row: the operation, its HTTP method, the part of the URI below the method's verb,
/// and the request body it carries.
///
/// `pub(crate)` so a sibling suite tables the same calls from one list.
pub(crate) type AddressedCall<'a> = (&'a str, &'a str, &'a str, Option<Value>);

/// Every call that needs the integration record to BE THERE: the integration's own read
/// and patch, and all four calls on one of its integration responses.
///
/// `pub(crate)` because the sibling suites that sweep the same set of calls over other
/// conditions — a method removed with its integration, an imported API's addresses — table
/// one list rather than a copy each.
pub(crate) fn calls_needing_the_integration() -> Vec<AddressedCall<'static>> {
    vec![
        ("GetIntegration", "GET", "/integration", None),
        (
            "UpdateIntegration",
            "PATCH",
            "/integration",
            Some(json!({ "patchOperations": [] })),
        ),
        (
            "GetIntegrationResponse",
            "GET",
            "/integration/responses/200",
            None,
        ),
        (
            "PutIntegrationResponse",
            "PUT",
            "/integration/responses/200",
            Some(json!({})),
        ),
        (
            "UpdateIntegrationResponse",
            "PATCH",
            "/integration/responses/200",
            Some(json!({ "patchOperations": [] })),
        ),
        (
            "DeleteIntegrationResponse",
            "DELETE",
            "/integration/responses/200",
            None,
        ),
    ]
}

#[tokio::test]
async fn a_verb_the_resource_holds_no_method_under_reports_the_method() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "integration-address-no-method").await;
    // The resource carries a GET method, so the rows address a verb of the catalog that
    // was never put on it: the resource resolves and no integration stands at the address.
    let resource =
        resource_with_a_method(&gateway, &api, &root, "pets", "GET", json!({})).await;
    let created = put_integration(&gateway, &api, &resource, "GET", json!({ "type": "MOCK" })).await;
    assert_eq!(
        created.status, 201,
        "case PutIntegration(GET): expected 201, got {} with {:?}",
        created.status, created.body
    );

    // Rows also differ in the unresolvable verb, so the refusal is shown to be the
    // identifier's and not one verb's.
    for verb in ["POST", "DELETE", "ANY"] {
        for (operation, method, suffix, body) in calls_needing_the_integration() {
            let case = format!("{operation} on the {verb} method, which was never created");
            let answer = gateway
                .call(
                    method,
                    &format!("/restapis/{api}/resources/{resource}/methods/{verb}{suffix}"),
                    body,
                )
                .await;
            assert_refusal(&answer, NOT_FOUND, NO_SUCH_METHOD, &case);
        }

        // The two calls that WRITE the method's integration slot report the same record, the
        // one every call carrying that verb has to find: the method itself.
        let case = format!("PutIntegration on the {verb} method, which was never created");
        let answer = put_integration(&gateway, &api, &resource, verb, json!({ "type": "MOCK" })).await;
        assert_refusal(&answer, NOT_FOUND, NO_SUCH_METHOD, &case);
        let case = format!("DeleteIntegration on the {verb} method, which was never created");
        let answer = gateway
            .call(
                "DELETE",
                &format!("/restapis/{api}/resources/{resource}/methods/{verb}/integration"),
                None,
            )
            .await;
        assert_refusal(&answer, NOT_FOUND, NO_SUCH_METHOD, &case);
    }
}

#[tokio::test]
async fn a_method_that_carries_no_integration_reports_the_integration() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "integration-address-no-integration").await;

    // Rows differ in the verb the method was created under, and each gets its own
    // resource so no row's expectation rests on another's integration.
    for verb in ["GET", "POST", "ANY"] {
        let resource = resource_with_a_method(
            &gateway,
            &api,
            &root,
            &format!("pets-{verb}"),
            verb,
            json!({}),
        )
        .await;
        for (operation, method, suffix, body) in calls_needing_the_integration() {
            let case = format!("{operation} on the {verb} method, which carries no integration");
            let answer = gateway
                .call(
                    method,
                    &format!("/restapis/{api}/resources/{resource}/methods/{verb}{suffix}"),
                    body,
                )
                .await;
            assert_refusal(&answer, NOT_FOUND, NO_SUCH_INTEGRATION, &case);
        }

        // The integration is the ONE record that slot of the method holds, so a method
        // that already carries none is in the state `DeleteIntegration` asks for.
        let cleared = gateway
            .call(
                "DELETE",
                &format!("/restapis/{api}/resources/{resource}/methods/{verb}/integration"),
                None,
            )
            .await;
        assert_eq!(
            cleared.status, 204,
            "case DeleteIntegration on the {verb} method, which carries no integration: \
             expected the modelled 204, got {} with {:?}",
            cleared.status, cleared.body
        );

        // And the call that creates the integration is served: the method it attaches one
        // to is exactly the record the rows above found no integration under.
        let created =
            put_integration(&gateway, &api, &resource, verb, json!({ "type": "MOCK" })).await;
        assert_eq!(
            created.status, 201,
            "case PutIntegration({verb}): expected 201 on a method with no integration, got {} with {:?}",
            created.status, created.body
        );
    }
}

#[tokio::test]
async fn each_call_reports_the_first_link_of_the_address_that_is_missing() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "integration-address-contrast").await;
    let resource =
        resource_with_a_method(&gateway, &api, &root, "pets", "GET", json!({})).await;

    let absent_method = gateway
        .call(
            "GET",
            &format!("/restapis/{api}/resources/{resource}/methods/POST/integration"),
            None,
        )
        .await;
    let no_integration = gateway
        .call(
            "GET",
            &format!("/restapis/{api}/resources/{resource}/methods/GET/integration"),
            None,
        )
        .await;

    assert_refusal(
        &absent_method,
        NOT_FOUND,
        NO_SUCH_METHOD,
        "GetIntegration on a method that does not exist",
    );
    assert_refusal(
        &no_integration,
        NOT_FOUND,
        NO_SUCH_INTEGRATION,
        "GetIntegration on a method with no integration",
    );
    assert_ne!(
        absent_method.body["message"], no_integration.body["message"],
        "case the two links of one address: expected a sentence each from the read, got {:?} \
         for both",
        absent_method.body["message"]
    );

    // The call that WRITES the slot says the same thing about the same verb: what the two
    // sentences tell a client apart is WHICH record it has to create — `PutMethod` for the
    // method, `PutIntegration` for the empty slot — not which call it made.
    let attached = put_integration(&gateway, &api, &resource, "POST", json!({ "type": "MOCK" })).await;
    assert_refusal(
        &attached,
        NOT_FOUND,
        NO_SUCH_METHOD,
        "PutIntegration on a method that does not exist",
    );
    assert_eq!(
        attached.body["message"], absent_method.body["message"],
        "case the absent method over both classes of call: expected one sentence, got {:?} \
         and {:?}",
        attached.body["message"], absent_method.body["message"]
    );
}
