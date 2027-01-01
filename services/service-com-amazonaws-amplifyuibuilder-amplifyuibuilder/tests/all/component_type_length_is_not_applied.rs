// SPDX-License-Identifier: CC0-1.0

//! Read-after-write over the component collection: what `ListComponents` reports for a
//! component whose `componentType` sits outside the `@length` that shape publishes.
//!
//! The RULE under test is one case of the rule the sibling suite
//! [`super::unapplied_value_bounds`] states for every `@length` and `@range` bound of a value
//! a request carries — such a value is admitted and served — narrowed to the one observable
//! this collection has: `ListComponentsResponse$entities` is `@required` and carries one
//! `ComponentSummary` per component the app environment holds, and that summary's
//! `componentType` is `@required` too
//! (`smithy_query(query="shape",shape="ComponentSummary,ComponentType")`), so every component
//! the service accepted a create for is one row of the listing, carrying the type it was
//! created with — or, after an update, the type that update wrote.
//!
//! What it pins that the sibling suite does not: the CONTENT of the summary rather than its
//! presence, the rows at and either side of BOTH published bounds, and the same rule over a
//! component UPDATE, whose `componentType` is the other member that targets the same shape.
//!
//! Each suite in this crate carries its own request harness, so this one does too.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The bounds the model publishes for `ComponentType`: `@length(min: 1, max: 255)`
/// (`smithy_query(query="shape",shape="ComponentType")`). Spelled out here rather than taken
/// from the crate, so a wrong bound in the implementation fails.
const LENGTH_MIN: usize = 1;
const LENGTH_MAX: usize = 255;

/// A SigV4 credential scope naming this service: it is what routes a request here.
const SIGNED_FOR_AMPLIFYUIBUILDER: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/amplifyuibuilder/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The app and backend environment every case addresses.
const APP_ID: &str = "d1234abcd";
const ENVIRONMENT: &str = "staging";

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The component id the answer carries, or the empty string: every component write and
    /// read binds the `Component` as the whole body.
    fn id(&self) -> String {
        self.body["id"].as_str().unwrap_or_default().to_string()
    }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "amplifyuibuilder.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_AMPLIFYUIBUILDER);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

fn components_uri() -> String {
    format!("/app/{APP_ID}/environment/{ENVIRONMENT}/components")
}

async fn create(router: &MultiServiceRouter, data: Value) -> Answer {
    call(router, "POST", &components_uri(), Some(data)).await
}

async fn get(router: &MultiServiceRouter, id: &str) -> Answer {
    let uri = format!("{}/{id}", components_uri());
    call(router, "GET", &uri, None).await
}

async fn update(router: &MultiServiceRouter, id: &str, patch: Value) -> Answer {
    let uri = format!("{}/{id}", components_uri());
    call(router, "PATCH", &uri, Some(patch)).await
}

async fn list(router: &MultiServiceRouter) -> Answer {
    call(router, "GET", &components_uri(), None).await
}

/// The six members `CreateComponentData` requires, with `name` and `componentType` the
/// case's own.
fn create_data(name: &str, component_type: &str) -> Value {
    json!({
        "name": name,
        "componentType": component_type,
        "properties": {},
        "variants": [],
        "overrides": {},
        "bindingProperties": {},
    })
}

/// The summary the listing reports for the component named `name`, or `None` when it reports
/// no such component at all.
///
/// The summary is handed back WHOLE rather than read down to one member here, so a case can
/// tell an absent summary from a summary missing the `@required` member it is about: reading
/// the member inside this function would report both as nothing.
fn listed_summary(answer: &Answer, name: &str) -> Option<Value> {
    answer.body["entities"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "ListComponents must return an entities list, got {:?}",
                answer.body
            )
        })
        .iter()
        .find(|summary| summary["name"].as_str() == Some(name))
        .cloned()
}

/// The component types the cases submit: both ends of the published bound, the values just
/// inside and just outside each end, and one far outside.
///
/// Each is paired with the name the component is created under — an upper-case initial,
/// which is what every name this service declares a generated component under needs.
fn type_cases() -> Vec<(&'static str, &'static str, String)> {
    vec![
        (
            "the empty string, one character under the published minimum",
            "TypedEmpty",
            String::new(),
        ),
        (
            "a type at the published minimum",
            "TypedShortest",
            "V".repeat(LENGTH_MIN),
        ),
        (
            "a type at the published maximum",
            "TypedLongest",
            "T".repeat(LENGTH_MAX),
        ),
        (
            "a type one character over the published maximum",
            "TypedOver",
            "T".repeat(LENGTH_MAX + 1),
        ),
        (
            "a type far over the published maximum",
            "TypedFarOver",
            "T".repeat(LENGTH_MAX * 4),
        ),
    ]
}

/// The listing of an app environment carries one summary per component the service accepted a
/// create for, each stating the type that create carried — whichever side of the published
/// bound that type sits on.
#[tokio::test]
async fn every_accepted_component_is_listed_with_the_type_it_was_created_with() {
    let router = emulator();

    for (case, name, component_type) in type_cases() {
        let created = create(&router, create_data(name, &component_type)).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the create must be served, got {} with {:?}",
            created.status, created.body
        );
        assert_eq!(
            created.body["componentType"],
            json!(component_type),
            "case {case:?}: the created component must carry the submitted type, got {:?}",
            created.body["componentType"]
        );

        let id = created.id();
        assert!(
            !id.is_empty(),
            "case {case:?}: the create must mint a component id, got {:?}",
            created.body
        );

        let read = get(&router, &id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the created component must read back, got {} with {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.body, created.body,
            "case {case:?}: the read must report the record the create stored, got {:?}",
            read.body
        );
    }

    // The observable this issue is about: read-after-write over the whole collection. Every
    // component the service accepted a create for is one row of the listing, carrying the
    // type it was created with.
    let listed = list(&router).await;
    assert_eq!(
        listed.status, 200,
        "the listing must be served, got {} with {:?}",
        listed.status, listed.body
    );
    for (case, name, component_type) in type_cases() {
        let summary = listed_summary(&listed, name).unwrap_or_else(|| {
            panic!(
                "case {case:?}: the listing must carry one summary for {name:?}, got {:?}",
                listed.body["entities"]
            )
        });
        assert_eq!(
            summary["componentType"].as_str(),
            Some(component_type.as_str()),
            "case {case:?}: the summary of {name:?} must state the type it was created with, \
             got {summary:?}"
        );
    }
}

/// The same holds for the other member that targets that shape: an update writes the type it
/// submitted, and the read and the listing both report it.
#[tokio::test]
async fn an_updated_component_type_is_read_back_and_listed() {
    let router = emulator();
    let created = create(&router, create_data("Updated", "View")).await;
    assert_eq!(
        created.status, 200,
        "the component under test must be created, got {} with {:?}",
        created.status, created.body
    );
    let id = created.id();

    for (case, _, component_type) in type_cases() {
        let updated = update(&router, &id, json!({"componentType": component_type})).await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: the update must be served, got {} with {:?}",
            updated.status, updated.body
        );
        assert_eq!(
            updated.body["componentType"],
            json!(component_type),
            "case {case:?}: the updated component must carry the submitted type, got {:?}",
            updated.body["componentType"]
        );

        let read = get(&router, &id).await;
        assert_eq!(
            read.body["componentType"],
            json!(component_type),
            "case {case:?}: the read must report the type the update wrote, got {:?}",
            read.body["componentType"]
        );

        let listed = list(&router).await;
        let summary = listed_summary(&listed, "Updated").unwrap_or_else(|| {
            panic!(
                "case {case:?}: the listing must still carry the component's summary, got {:?}",
                listed.body["entities"]
            )
        });
        assert_eq!(
            summary["componentType"].as_str(),
            Some(component_type.as_str()),
            "case {case:?}: the summary must state the type the update wrote, got {summary:?}"
        );
    }
}
