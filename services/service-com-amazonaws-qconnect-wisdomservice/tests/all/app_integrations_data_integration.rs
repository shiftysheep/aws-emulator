// SPDX-License-Identifier: CC0-1.0

//! The Amazon AppIntegrations DATA INTEGRATION a knowledge base's `appIntegrations` source
//! names, as the suites of this crate put one in place.
//!
//! A `sourceConfiguration.appIntegrations.appIntegrationArn` is a reference to a resource
//! Amazon AppIntegrations OWNS, and `CreateKnowledgeBase` resolves it there before it
//! stores one, so a suite whose knowledge bases have a source makes that source exist in
//! the store that service serves from:
//!
//! * a suite whose SUBJECT is that resolution mounts AppIntegrations on the same engine and
//!   creates the integration through its own `CreateDataIntegration` ([`mount`], [`create`],
//!   [`delete`]);
//! * a suite that only needs an EXTERNAL knowledge base to exist in order to test something
//!   else puts one record in that service's store ([`seed`]) — plumbing, so that the
//!   fixture a case is built on is not itself a request under test.
//!
//! Plumbing only — every assertion lives in the suite that makes it.

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_appintegrations_amazonappintegrationservice as appintegrations;
use smithy_server_runtime::MultiServiceRouter;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::SystemTime;

/// The routing key Amazon AppIntegrations answers under: its signing name, which is also
/// the ARN namespace its resources carry.
const APP_INTEGRATIONS_ROUTE_KEY: &str = "app-integrations";

/// The id the DataIntegration [`seed`] puts in place is held under: a lowercase hyphenated
/// UUID, the form that service's `Id` carries
/// (`smithy_query(query="operation",operation="CreateDataIntegration")`: `Id` targets
/// `UUID`).
pub(crate) const SEEDED_DATA_INTEGRATION_ID: &str = "11111111-2222-3333-4444-555555555555";

/// The ARN of the DataIntegration [`seed`] puts in place, in `region`.
pub(crate) fn seeded_arn(region: &str) -> String {
    appintegrations::state::data_integration_arn(region, SEEDED_DATA_INTEGRATION_ID)
}

/// Put one DataIntegration in the Amazon AppIntegrations store `engine` carries, as that
/// service's own create would have left it, and answer its ARN.
pub(crate) fn seed(engine: &engine::InMemoryEngine, region: &str) -> String {
    let arn = seeded_arn(region);
    let state = appintegrations::state::service_state(engine)
        .expect("the shared engine carries the AppIntegrations store");
    let now = SystemTime::now();
    state.lock().data_integrations.insert(
        SEEDED_DATA_INTEGRATION_ID.to_string(),
        appintegrations::state::DataIntegrationRecord {
            id: SEEDED_DATA_INTEGRATION_ID.to_string(),
            arn: arn.clone(),
            name: "kb-source".to_string(),
            description: None,
            kms_key: format!(
                "arn:aws:kms:{region}:{account}:key/22222222-3333-4444-5555-666666666666",
                account = engine::EMULATOR_ACCOUNT_ID
            ),
            integration_type: appintegrations::state::INTEGRATION_TYPE_IMPORT.to_string(),
            source_uri: None,
            schedule_configuration: None,
            file_configuration: None,
            object_configuration: None,
            tags: BTreeMap::new(),
            client_token: None,
            created_time: now,
            last_modified_time: now,
        },
    );
    arn
}

/// Mount Amazon AppIntegrations beside the service under test, on the SAME engine, so the
/// store the knowledge-base create resolves a source against is the store that service's
/// own operations write.
pub(crate) fn mount(router: &mut MultiServiceRouter, engine: &Arc<engine::InMemoryEngine>) {
    router.register_service(appintegrations::EmulatedService::new(Arc::clone(engine)));
}

/// Create one DataIntegration named `name` through Amazon AppIntegrations' own
/// `CreateDataIntegration`, answering the ARN that service minted for it.
///
/// `KmsKey` is `@required` on that operation; no KMS is mounted beside these suites, so
/// that service's key lookup is answered by nothing and the create stands — which is its
/// own documented behaviour, not something this helper arranges.
pub(crate) async fn create(router: &MultiServiceRouter, region: &str, name: &str) -> String {
    let body = json!({
        "Name": name,
        "KmsKey": format!("arn:aws:kms:{region}:{account}:key/22222222-3333-4444-5555-666666666666",
            account = engine::EMULATOR_ACCOUNT_ID),
    });
    let (status, body) = send(router, "POST", "/dataIntegrations", region, Some(body)).await;
    assert_eq!(
        status, 200,
        "case {name:?}: CreateDataIntegration must succeed so a case has a real source, got \
         {status} with {body}"
    );
    body["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name:?}: CreateDataIntegration reports the ARN: {body}"))
        .to_string()
}

/// Delete the DataIntegration `identifier` names through that same API, so a case can show
/// what a reference to a resource that service NO LONGER holds is answered with.
pub(crate) async fn delete(router: &MultiServiceRouter, region: &str, identifier: &str) {
    // A `@httpLabel` carries ONE path segment, so the `:` and `/` inside an ARN travel as
    // `%3A` and `%2F` or the request addresses a different route.
    let encoded = identifier
        .replace('%', "%25")
        .replace(':', "%3A")
        .replace('/', "%2F");
    let (status, body) = send(
        router,
        "DELETE",
        &format!("/dataIntegrations/{encoded}"),
        region,
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {identifier:?}: DeleteDataIntegration must succeed so the reference really \
         dangles, got {status} with {body}"
    );
}

/// One request to Amazon AppIntegrations, signed for `region`, answered as `(status,
/// body)`.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    region: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let authorization = format!(
        "AWS4-HMAC-SHA256 \
         Credential=AKIDEXAMPLE/20260101/{region}/{APP_INTEGRATIONS_ROUTE_KEY}/aws4_request, \
         SignedHeaders=host, Signature=not-verified-in-this-suite"
    );
    let builder = http::Request::builder()
        .method(method)
        .uri(uri)
        .header(
            "host",
            format!("{APP_INTEGRATIONS_ROUTE_KEY}.{region}.amazonaws.com"),
        )
        .header("authorization", authorization);
    let request = match &body {
        Some(value) => builder
            .header("content-type", "application/json")
            .body(Bytes::from(
                serde_json::to_vec(value).expect("serialize body"),
            ))
            .expect("build request"),
        None => builder.body(Bytes::new()).expect("build request"),
    };
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, body)
}
