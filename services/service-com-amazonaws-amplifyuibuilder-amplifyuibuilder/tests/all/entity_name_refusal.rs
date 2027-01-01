// SPDX-License-Identifier: CC0-1.0

//! How this service refuses an ENTITY whose name a create or an update submits EMPTY.
//!
//! The RULE under test: a component, a form and a theme are the entities of this control
//! plane — the model names them so itself, reporting them under `entities` and bounding a
//! page with `ListEntityLimit` — and each is named by the `name` member of the payload its
//! create or update carries. An entity name submitted empty is refused by the service's own
//! entity rule, HTTP 400 with the message exactly `Entity name cannot be empty` and nothing
//! of the request in it, rather than by the generic minimum-length constraint document the
//! model's `@length` 1..255 on `ComponentName` / `FormName` / `ThemeName` would earn.
//!
//! The rows span what the rule generalises over: the ENTITY kind, whether the name arrived
//! on a create or on an update, and — for the boundary — the other ways a name can fail,
//! each of which keeps the constraint document this service answers every invalid input
//! value with.
//!
//! Each suite in this crate carries its own request harness, so this one does too.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service: it is what routes a request here.
const SIGNED_FOR_AMPLIFYUIBUILDER: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/amplifyuibuilder/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The app and backend environment every case addresses. `AppId` is `@length(min: 1,
/// max: 20)` with pattern `^d[a-z0-9]+$` (`smithy_query(query="shape",shape="AppId")`).
const APP_ID: &str = "d1234abcd";
const ENVIRONMENT: &str = "staging";

/// The sentence the entity rule states, in full.
const EMPTY_ENTITY_NAME: &str = "Entity name cannot be empty";

/// The published maximum length of an entity name: `ComponentName`, `FormName` and
/// `ThemeName` are each `@length(min: 1, max: 255)`
/// (`smithy_query(query="shape",shape="ComponentName,FormName,ThemeName")`).
const NAME_MAX_LENGTH: usize = 255;

/// The response header restJson1 resolves an error shape from.
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status, the JSON body and the error-type header.
struct Answer {
    status: u16,
    body: Value,
    error_type_header: Option<String>,
}

impl Answer {
    fn id(&self) -> String {
        self.body["id"].as_str().unwrap_or_default().to_string()
    }

    fn message(&self) -> &str {
        ["message", "Message"]
            .iter()
            .find_map(|member| self.body[*member].as_str())
            .unwrap_or_default()
    }

    fn names_an_error_type(&self) -> bool {
        self.error_type_header.is_some()
            || ["__type", "code", "Code"]
                .iter()
                .any(|member| self.body[*member].is_string())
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
    let error_type_header = response
        .headers()
        .get(ERROR_TYPE_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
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
    Answer {
        status,
        body,
        error_type_header,
    }
}

/// The entity kinds of this control plane, by the collection element of their REST URIs.
const KINDS: [&str; 3] = ["components", "forms", "themes"];

fn collection_uri(collection: &str) -> String {
    format!("/app/{APP_ID}/environment/{ENVIRONMENT}/{collection}")
}

/// The smallest create payload each kind's data shape admits, under `name`: every other
/// member below is `@required`.
fn create_data(collection: &str, name: &str) -> Value {
    match collection {
        "components" => json!({
            "name": name,
            "componentType": "View",
            "properties": {},
            "variants": [],
            "overrides": {},
            "bindingProperties": {},
        }),
        "forms" => json!({
            "name": name,
            "formActionType": "create",
            "dataType": {"dataSourceType": "DataStore", "dataTypeName": "Post"},
            "fields": {},
            "style": {},
            "sectionalElements": {},
            "schemaVersion": "1.0",
        }),
        _ => json!({"name": name, "values": []}),
    }
}

/// The update payload each kind's data shape admits, carrying its `@required` members and
/// the name the case supplies.
fn update_data(collection: &str, name: &str) -> Value {
    match collection {
        "themes" => json!({"name": name, "values": []}),
        _ => json!({ "name": name }),
    }
}

/// RULE: an entity name submitted EMPTY is refused with the entity rule's own sentence, on
/// every entity kind and on both the create and the update that carry one.
#[tokio::test]
async fn an_empty_entity_name_is_refused_with_the_entity_rule() {
    let router = emulator();

    for collection in KINDS {
        // The create of the entity whose update the second half of the row patches: its
        // name is one character, the published minimum, so the row is about the EMPTY name
        // and not about the member.
        let created = call(
            &router,
            "POST",
            &collection_uri(collection),
            Some(create_data(collection, "N")),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {collection:?}: a name at the published minimum must be accepted, got {} \
             with {:?}",
            created.status, created.body
        );
        let id = created.id();

        // (case, method, uri, the payload whose name is empty)
        let refusals: [(String, &str, String, Value); 2] = [
            (
                format!("a {collection} create"),
                "POST",
                collection_uri(collection),
                create_data(collection, ""),
            ),
            (
                format!("a {collection} update"),
                "PATCH",
                format!("{}/{id}", collection_uri(collection)),
                update_data(collection, ""),
            ),
        ];

        for (case, method, uri, payload) in refusals {
            let answer = call(&router, method, &uri, Some(payload)).await;
            assert_eq!(
                answer.status, 400,
                "case {case:?}: an empty entity name must be refused with HTTP 400, got {} \
                 with {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.message(),
                EMPTY_ENTITY_NAME,
                "case {case:?}: expected {EMPTY_ENTITY_NAME:?}, got {:?}",
                answer.body
            );
            assert!(
                answer.body["errors"].is_null(),
                "case {case:?}: the entity rule states no rejection envelope, got {:?}",
                answer.body
            );
            assert!(
                !answer.names_an_error_type(),
                "case {case:?}: the refusal must name no error type, got header {:?} and body \
                 {:?}",
                answer.error_type_header,
                answer.body
            );
        }

        // Neither refusal changed anything: the entity still carries the name it was
        // created with.
        let read = call(
            &router,
            "GET",
            &format!("{}/{id}", collection_uri(collection)),
            None,
        )
        .await;
        assert_eq!(
            read.body["name"],
            json!("N"),
            "case {collection:?}: a refused name must change nothing, got {:?}",
            read.body
        );
    }
}

/// The boundary: an entity name left out of the payload altogether keeps the constraint
/// document this service answers an invalid input value with, naming the member and the
/// requirement — while a name merely PAST the published maximum is served, because this
/// endpoint does not hold a request to the `@length` its model declares
/// (`unapplied_value_bounds.rs` holds that half end to end).
///
/// The rows differ along the entity kind that carried the name.
#[tokio::test]
async fn another_name_failure_keeps_the_constraint_document() {
    let router = emulator();
    // Past the published maximum, with an upper-case initial so the row is about the length
    // alone: the kinds whose generated source declares a React component refuse a name no
    // component can be declared under whatever its length.
    let too_long = format!("N{}", "n".repeat(NAME_MAX_LENGTH));

    for collection in KINDS {
        let case = format!("a {collection} name past the published maximum");
        let served = call(
            &router,
            "POST",
            &collection_uri(collection),
            Some(create_data(collection, &too_long)),
        )
        .await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: a name past the published maximum must be served, got {} with {:?}",
            served.status, served.body
        );
        assert_eq!(
            served.body["name"].as_str(),
            Some(too_long.as_str()),
            "case {case:?}: the created entity must echo the submitted name, got {:?}",
            served.body["name"]
        );
    }

    for collection in KINDS {
        let case = format!("a {collection} create carrying no name at all");
        let member = match collection {
            "components" => "componentToCreate.name",
            "forms" => "formToCreate.name",
            _ => "themeToCreate.name",
        };
        let mut absent = create_data(collection, "");
        absent
            .as_object_mut()
            .expect("an object")
            .remove("name")
            .expect("the name member");
        let answer = call(&router, "POST", &collection_uri(collection), Some(absent)).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: this class is HTTP 400, got {} with {:?}",
            answer.status, answer.body
        );
        let message = answer.message();
        assert_ne!(
            message, EMPTY_ENTITY_NAME,
            "case {case:?}: this class is not the entity rule, got {message:?}"
        );
        assert!(
            message.contains(&format!("at '{member}'")),
            "case {case:?}: the message must name the member {member:?}, got {message:?}"
        );
    }
}
