// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the DEPLOYMENT BOUNDARY around the records a deployed method names
//! BY ID: its `RequestValidator` and the `Model` that validator checks a payload against.
//!
//! Every case drives the real wire path — an unsigned request to the api's own invoke host,
//! with the control plane driven through the same emulator ([`Gateway`]) — so what is
//! asserted is what a client of a published invoke URL sees. The emulator, the model, the
//! validator, the `MOCK` route and the invoke are this crate's existing harness, reused from
//! `rest_api_lifecycle`, `execute_api_data_plane` and `stage_request_validation`.
//!
//! The RULE under test: a stage serves the SNAPSHOT its deployment captured — "a Deployment
//! resource is a snapshot of your REST API configuration" (`Deployment`) — and that snapshot
//! holds the records the deployed method names by id, not only the method itself. A
//! control-plane edit to one of those records therefore leaves a serving stage answering
//! exactly as it did, and reaches it only once the api is deployed again.
//!
//! The rows differ along WHICH record of the snapshot the edit touches and along the KIND of
//! edit: a validator the method's reference was cleared off and then deleted, a validator
//! patched to stop checking the body, and a model whose schema is replaced by one that admits
//! the payload. Each is a change that would open the route, so each row proves the boundary by
//! the same observation: refused before the redeploy, served after it.

use serde_json::{json, Value};

use crate::delete_request_validator::deleted_validator;
use crate::execute_api_data_plane::{
    integration_response, method_response, put_integration, put_method,
};
use crate::patch_updates::{op, patch, replace};
use crate::rest_api_lifecycle::{create_api, resource_under, Gateway};
use crate::stage_request_validation::{
    create_model, create_validator, deploy, invoke, order_schema, GOOD_BODY, JSON, STAGE,
};

/// The model name the method maps [`JSON`] to.
const MODEL: &str = "Order";

/// The path part the route under test sits on.
const ROUTE: &str = "orders";

/// A payload the deployed schema does NOT admit: `qty` is below the minimum
/// [`order_schema`] declares for it.
const BAD_BODY: &str = r#"{"id":"a1","qty":0}"#;

/// The body the `MOCK` integration answers a served call with, so a served call is told from a
/// refused one by its body alone.
const SERVED_BODY: &str = r#"{"queued":true}"#;

/// The sentence the `BAD_REQUEST_BODY` gateway response carries, as every refusal of a payload
/// the method's validator does not admit states it.
const BODY_REFUSAL: &str = "Invalid request body";

/// What a row's control-plane edit touches, applied once the stage is already serving.
#[derive(Debug, Clone, Copy)]
enum Edit {
    /// The method's reference is cleared and the `RequestValidator` it named is DELETED, so
    /// the live api holds no such record at all.
    DeleteTheValidator,
    /// The `RequestValidator` is patched to stop checking the body.
    StopCheckingTheBody,
    /// The `Model`'s `schema` is replaced by one that admits any object.
    WidenTheModelSchema,
}

/// One row: the edit it applies, and the api name it stands its own api up under.
struct Row {
    case: &'static str,
    api_name: &'static str,
    edit: Edit,
}

/// The table every case runs over: one row per record of the snapshot an edit can touch.
const ROWS: &[Row] = &[
    Row {
        case: "the validator the deployed method named is deleted",
        api_name: "snapshot-validator-deleted",
        edit: Edit::DeleteTheValidator,
    },
    Row {
        case: "the validator is patched to stop checking the body",
        api_name: "snapshot-validator-patched",
        edit: Edit::StopCheckingTheBody,
    },
    Row {
        case: "the model's schema is replaced by one that admits the payload",
        api_name: "snapshot-model-widened",
        edit: Edit::WidenTheModelSchema,
    },
];

/// Stand up an api whose single `POST /orders` method validates its body against [`MODEL`],
/// answered by a `MOCK` integration, and deploy it to [`STAGE`].
///
/// Answers `(api id, resource id, validator id)`.
async fn deployed_route(gateway: &Gateway, api_name: &str) -> (String, String, String) {
    let (api, root) = create_api(gateway, api_name).await;
    create_model(gateway, &api, MODEL, order_schema()).await;
    let validator = create_validator(gateway, &api, "bodyonly", true, false).await;
    let resource = resource_under(gateway, &api, &root, ROUTE).await;
    put_method(
        gateway,
        &api,
        &resource,
        "POST",
        json!({
            "authorizationType": "NONE",
            "requestModels": { JSON: MODEL },
            "requestValidatorId": validator,
        }),
    )
    .await;
    put_integration(
        gateway,
        &api,
        &resource,
        "POST",
        json!({
            "type": "MOCK",
            "requestTemplates": { JSON: r#"{"statusCode": 200}"# },
        }),
    )
    .await;
    method_response(gateway, &api, &resource, "POST", "200", json!({})).await;
    integration_response(
        gateway,
        &api,
        &resource,
        "POST",
        "200",
        json!({ "responseTemplates": { JSON: SERVED_BODY } }),
    )
    .await;
    deploy(gateway, &api).await;
    (api, resource, validator)
}

/// POST `body` to the deployed route of `api` and answer `(status, message-or-body)`.
async fn post(gateway: &Gateway, api: &str, body: &str) -> (u16, String) {
    let answered = invoke(
        gateway,
        api,
        "POST",
        &format!("/{STAGE}/{ROUTE}"),
        &[("content-type", JSON)],
        body,
    )
    .await;
    let reported = answered.message();
    (answered.status, reported)
}

/// Apply the row's edit through the control plane, asserting each call was accepted.
async fn apply(gateway: &Gateway, row: &Row, api: &str, resource: &str, validator: &str) {
    let case = row.case;
    match row.edit {
        Edit::DeleteTheValidator => {
            // A validator a method still names cannot be deleted, so the reference is
            // cleared first: the DEPLOYED method keeps naming it either way.
            let detached = patch(
                gateway,
                &format!("/restapis/{api}/resources/{resource}/methods/POST"),
                vec![op("remove", "/requestValidatorId", None)],
            )
            .await;
            assert_eq!(
                detached.status, 200,
                "case {case} / UpdateMethod: expected 200, got {} with {:?}",
                detached.status, detached.body
            );
            deleted_validator(gateway, api, validator, case).await;
        }
        Edit::StopCheckingTheBody => {
            let patched = patch(
                gateway,
                &format!("/restapis/{api}/requestvalidators/{validator}"),
                vec![replace("/validateRequestBody", "false")],
            )
            .await;
            assert_eq!(
                patched.status, 200,
                "case {case} / UpdateRequestValidator: expected 200, got {} with {:?}",
                patched.status, patched.body
            );
        }
        Edit::WidenTheModelSchema => {
            let widened: Value = json!({
                "$schema": "http://json-schema.org/draft-04/schema#",
                "title": MODEL,
                "type": "object",
            });
            let patched = patch(
                gateway,
                &format!("/restapis/{api}/models/{MODEL}"),
                vec![replace("/schema", &widened.to_string())],
            )
            .await;
            assert_eq!(
                patched.status, 200,
                "case {case} / UpdateModel: expected 200, got {} with {:?}",
                patched.status, patched.body
            );
        }
    }
}

#[tokio::test]
async fn an_edit_to_a_record_the_deployed_method_names_reaches_the_stage_only_on_a_redeploy() {
    for row in ROWS {
        let case = row.case;
        let gateway = Gateway::new();
        let (api, resource, validator) = deployed_route(&gateway, row.api_name).await;

        // The control: the deployed validator refuses the payload its model does not admit,
        // and serves the one it does.
        assert_eq!(
            post(&gateway, &api, BAD_BODY).await,
            (400, BODY_REFUSAL.to_string()),
            "case {case} / before the edit: expected the deployed refusal"
        );
        assert_eq!(
            post(&gateway, &api, GOOD_BODY).await,
            (200, SERVED_BODY.to_string()),
            "case {case} / before the edit: expected the integration's own body"
        );

        apply(&gateway, row, &api, &resource, &validator).await;

        // The edit is live on the api and NOT on the stage: the deployment the stage points
        // at still holds the records the method named, so the same payload is refused the
        // same way.
        assert_eq!(
            post(&gateway, &api, BAD_BODY).await,
            (400, BODY_REFUSAL.to_string()),
            "case {case} / after the edit, before the redeploy: expected the stage to keep \
             serving its deployment's snapshot"
        );

        // ... and reaches the stage once the api is deployed again, which is what makes the
        // rows above a boundary rather than a check that never ran.
        deploy(&gateway, &api).await;
        assert_eq!(
            post(&gateway, &api, BAD_BODY).await,
            (200, SERVED_BODY.to_string()),
            "case {case} / after the redeploy: expected the edited configuration to serve"
        );
    }
}
