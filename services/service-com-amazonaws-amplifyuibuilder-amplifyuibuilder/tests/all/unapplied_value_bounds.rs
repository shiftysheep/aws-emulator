// SPDX-License-Identifier: CC0-1.0

//! The modelled `@length` and `@range` bounds this endpoint does NOT apply to a request, end
//! to end over HTTP.
//!
//! The RULE under test: a value outside the `@length` or `@range` bound the model declares for
//! it — a string shorter or longer than the declared length, a number below or above the
//! declared range, in the request's body or outside it — is ADMITTED by this endpoint and
//! served, so the call succeeds and the state it wrote is visible to the reads that follow.
//! Those bounds are documentation bounds here, not requirements of a request.
//!
//! What this endpoint still holds a request to is the other half of the rule, and is asserted
//! beside it: a `@required` member left out, a value outside a declared `@pattern`, a value
//! outside an enumerated type's value set, this service's own empty-entity-name rule, and the
//! bounds the resource-tagging layer in front of it publishes for itself.
//!
//! The rows span what the rule generalises over: which bound was broken (a length maximum, a
//! length minimum, a range maximum, a range minimum), how far outside it the value was, the
//! half of the request the value travelled in (a payload member, a map entry's value, a query
//! parameter), the operation that carried it (a create, an update, a listing, a tagging write)
//! and the entity kind it was carried for.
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

/// The app and backend environment every case addresses.
const APP_ID: &str = "d1234abcd";
const ENVIRONMENT: &str = "staging";

/// The region and account elements of the ARNs built here: the region the requests are signed
/// for, and the one account id a generated emulator presents.
const REGION: &str = "eu-west-1";
const ACCOUNT: &str = "000000000000";

/// The published maximum of the string shapes exercised below: `ComponentName`, `FormName`,
/// `ThemeName` and `ComponentType` are each `@length(min: 1, max: 255)`
/// (`smithy_query(query="shape",shape="ComponentName,FormName,ThemeName,ComponentType")`).
const NAME_MAX_LENGTH: usize = 255;

/// The published bounds of the page-size shapes: `ListEntityLimit` and `ListCodegenJobsLimit`
/// are each `@range(min: 1, max: 100)`
/// (`smithy_query(query="shape",shape="ListEntityLimit,ListCodegenJobsLimit")`).
const MAX_RESULTS_MIN: i64 = 1;
const MAX_RESULTS_MAX: i64 = 100;

/// The published minimum length of `TagValue`, the shape a tag map's values target
/// (`smithy_query(query="shape",shape="TagValue")`: `@length` 1..256), and the maximum the
/// resource-tagging layer in front of this service publishes for one.
const TAG_VALUE_MIN_LENGTH: usize = 1;
const TAG_VALUE_MAX_LENGTH: usize = 256;

/// The sentence this service's own entity rule states for an empty entity name, in full.
const EMPTY_ENTITY_NAME: &str = "Entity name cannot be empty";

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
    /// The `id` the answer carries, or the empty string.
    fn id(&self) -> String {
        self.body["id"].as_str().unwrap_or_default().to_string()
    }

    /// The `message` the answer carries, in either spelling a JSON error body uses.
    fn message(&self) -> &str {
        ["message", "Message"]
            .iter()
            .find_map(|member| self.body[*member].as_str())
            .unwrap_or_default()
    }

    /// The `entities` the answer reports, as a list.
    fn entities(&self) -> Vec<Value> {
        self.body["entities"].as_array().cloned().unwrap_or_default()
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

fn collection_uri(collection: &str) -> String {
    format!("/app/{APP_ID}/environment/{ENVIRONMENT}/{collection}")
}

/// Percent-encode one value the way an SDK encodes a non-greedy `@httpLabel`, so a whole ARN
/// is one path segment.
fn encoded(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                char::from(byte).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect()
}

/// A name of exactly `length` characters whose initial is upper case, which every entity kind
/// of this service admits whatever its length: a kind whose generated source declares a React
/// component refuses a name no component can be declared under, so a row about a published
/// LENGTH bound builds its name here and is then about that bound alone.
fn name_of_length(length: usize) -> String {
    match length {
        0 => String::new(),
        _ => format!("N{}", "n".repeat(length - 1)),
    }
}

/// The create payload each entity kind requires, under `name`.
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

/// A component create carrying `component_type` under its `@required` `componentType`.
fn component_typed(name: &str, component_type: &str) -> Value {
    json!({
        "name": name,
        "componentType": component_type,
        "properties": {},
        "variants": [],
        "overrides": {},
        "bindingProperties": {},
    })
}

/// RULE: a string outside the `@length` its shape declares is served, stored and read back —
/// whichever member of whichever entity's create carried it, however far outside the bound it
/// is, and in either direction.
#[tokio::test]
async fn a_string_outside_its_declared_length_is_served_and_stored() {
    let router = emulator();

    // (case, the collection, the payload, the member of the created entity, its value)
    let rows: Vec<(String, &str, Value, &str, String)> = vec![
        (
            "a component type one past the declared maximum".to_string(),
            "components",
            component_typed("TypeOverMax", &"T".repeat(NAME_MAX_LENGTH + 1)),
            "componentType",
            "T".repeat(NAME_MAX_LENGTH + 1),
        ),
        (
            "a component type far past the declared maximum".to_string(),
            "components",
            component_typed("TypeFarOverMax", &"T".repeat(NAME_MAX_LENGTH * 4)),
            "componentType",
            "T".repeat(NAME_MAX_LENGTH * 4),
        ),
        (
            "a component type under the declared minimum".to_string(),
            "components",
            component_typed("TypeEmpty", ""),
            "componentType",
            String::new(),
        ),
        (
            "a component name one past the declared maximum".to_string(),
            "components",
            create_data("components", &name_of_length(NAME_MAX_LENGTH + 1)),
            "name",
            name_of_length(NAME_MAX_LENGTH + 1),
        ),
        (
            "a form name one past the declared maximum".to_string(),
            "forms",
            create_data("forms", &name_of_length(NAME_MAX_LENGTH + 1)),
            "name",
            name_of_length(NAME_MAX_LENGTH + 1),
        ),
        (
            "a theme name one past the declared maximum".to_string(),
            "themes",
            create_data("themes", &name_of_length(NAME_MAX_LENGTH + 1)),
            "name",
            name_of_length(NAME_MAX_LENGTH + 1),
        ),
        (
            "a theme name far past the declared maximum".to_string(),
            "themes",
            create_data("themes", &name_of_length(NAME_MAX_LENGTH * 10)),
            "name",
            name_of_length(NAME_MAX_LENGTH * 10),
        ),
    ];

    for (case, collection, payload, member, expected) in rows {
        let created = call(&router, "POST", &collection_uri(collection), Some(payload)).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the create must be served, got {} with {:?}",
            created.status, created.body
        );
        assert_eq!(
            created.body[member].as_str(),
            Some(expected.as_str()),
            "case {case:?}: the created entity must echo the submitted {member}, got {:?}",
            created.body[member]
        );
        let id = created.id();
        assert!(
            !id.is_empty(),
            "case {case:?}: the create must mint an id, got {:?}",
            created.body
        );
        let read = call(
            &router,
            "GET",
            &format!("{}/{id}", collection_uri(collection)),
            None,
        )
        .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: the created entity must be readable, got {} with {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.body[member].as_str(),
            Some(expected.as_str()),
            "case {case:?}: the read must report the submitted {member}, got {:?}",
            read.body
        );
        let listed = call(&router, "GET", &collection_uri(collection), None).await;
        assert!(
            listed
                .entities()
                .iter()
                .any(|entity| entity["id"].as_str() == Some(id.as_str())),
            "case {case:?}: the listing must report the created entity {id:?}, got {:?}",
            listed.body
        );
    }
}

/// RULE: a rename past the declared maximum is applied, and the read that follows reports the
/// name the update submitted rather than the one stored before it.
#[tokio::test]
async fn a_rename_outside_the_declared_length_is_applied() {
    let router = emulator();
    let created = call(
        &router,
        "POST",
        &collection_uri("themes"),
        Some(create_data("themes", "Renamed")),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the theme to rename must be created first, got {} with {:?}",
        created.status, created.body
    );
    let id = created.id();

    // The rows differ in how far past the declared maximum the new name runs, each applied
    // over the name the previous row left stored.
    for length in [
        NAME_MAX_LENGTH + 1,
        NAME_MAX_LENGTH + 2,
        NAME_MAX_LENGTH * 3,
    ] {
        let name = name_of_length(length);
        let updated = call(
            &router,
            "PATCH",
            &format!("{}/{id}", collection_uri("themes")),
            Some(json!({"name": name, "values": []})),
        )
        .await;
        assert_eq!(
            updated.status, 200,
            "case name length {length}: the rename must be served, got {} with {:?}",
            updated.status, updated.body
        );
        let read = call(
            &router,
            "GET",
            &format!("{}/{id}", collection_uri("themes")),
            None,
        )
        .await;
        assert_eq!(
            read.body["name"].as_str(),
            Some(name.as_str()),
            "case name length {length}: the read must report the name the rename submitted, \
             got {:?}",
            read.body
        );
    }
}

/// RULE: a page size outside the `@range` its shape declares is served a page, bounded by the
/// ceiling the operation publishes, for every paginated listing of this service.
#[tokio::test]
async fn a_page_size_outside_the_declared_range_is_served() {
    let router = emulator();
    // Two records in each collection, so a bound of one page cuts the list and a bound above
    // the ceiling does not.
    for collection in ["components", "forms", "themes"] {
        for index in 0..2 {
            let created = call(
                &router,
                "POST",
                &collection_uri(collection),
                Some(create_data(collection, &format!("Listed{index}"))),
            )
            .await;
            assert_eq!(
                created.status, 200,
                "the {collection} fixture must be created, got {} with {:?}",
                created.status, created.body
            );
        }
    }
    for index in 0..2 {
        let started = call(
            &router,
            "POST",
            &collection_uri("codegen-jobs"),
            Some(json!({"renderConfig": {"react": {}}, "autoGenerateForms": index == 0})),
        )
        .await;
        assert_eq!(
            started.status, 200,
            "the codegen-job fixture must be started, got {} with {:?}",
            started.status, started.body
        );
    }

    // (case, the page size the request names, how many records the page must carry)
    let sizes: Vec<(String, i64, usize)> = vec![
        (
            "one below the declared minimum".to_string(),
            MAX_RESULTS_MIN - 1,
            1,
        ),
        ("far below the declared minimum".to_string(), -17, 1),
        (
            "one above the declared maximum".to_string(),
            MAX_RESULTS_MAX + 1,
            2,
        ),
        (
            "far above the declared maximum".to_string(),
            MAX_RESULTS_MAX * 100,
            2,
        ),
    ];

    for collection in ["components", "forms", "themes", "codegen-jobs"] {
        for (case, max_results, expected) in &sizes {
            let served = call(
                &router,
                "GET",
                &format!("{}?maxResults={max_results}", collection_uri(collection)),
                None,
            )
            .await;
            assert_eq!(
                served.status, 200,
                "case {collection} {case:?}: a page size outside @range(1, 100) must be \
                 served, got {} with {:?}",
                served.status, served.body
            );
            assert_eq!(
                served.entities().len(),
                *expected,
                "case {collection} {case:?}: the page must carry {expected} records, got {:?}",
                served.body
            );
        }
    }
}

/// RULE: a tag value under the declared minimum — the empty value — is stored, by the tagging
/// write and by a create that carries tags, and every read reports it.
#[tokio::test]
async fn a_tag_value_under_the_declared_minimum_is_stored_and_reported() {
    let router = emulator();
    let created = call(
        &router,
        "POST",
        &collection_uri("components"),
        Some({
            let mut data = component_typed("TaggedOnCreate", "View");
            data["tags"] = json!({"blank": "v".repeat(TAG_VALUE_MIN_LENGTH - 1)});
            data
        }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "a create carrying an empty tag value must be served, got {} with {:?}",
        created.status, created.body
    );
    assert_eq!(
        created.body["tags"]["blank"].as_str(),
        Some(""),
        "the created component must report the empty-valued tag, got {:?}",
        created.body["tags"]
    );

    let resource_arn = format!(
        "arn:aws:amplifyuibuilder:{REGION}:{ACCOUNT}:app/{APP_ID}/environment/{ENVIRONMENT}\
         /components/{}",
        created.id()
    );
    let tags_uri = format!("/tags/{}", encoded(&resource_arn));

    // (case, the map the tagging write carried, the map every later read must report)
    let rows: Vec<(&str, Value, Value)> = vec![
        (
            "one empty value",
            json!({"blank": ""}),
            json!({"blank": ""}),
        ),
        (
            "an empty value beside a filled one",
            json!({"blank": "", "owner": "ui"}),
            json!({"blank": "", "owner": "ui"}),
        ),
        (
            "an empty value at the layer's own maximum beside it",
            json!({"blank": "", "wide": "v".repeat(TAG_VALUE_MAX_LENGTH)}),
            json!({
                "blank": "",
                "owner": "ui",
                "wide": "v".repeat(TAG_VALUE_MAX_LENGTH),
            }),
        ),
    ];

    for (case, tags, expected) in rows {
        let written = call(&router, "POST", &tags_uri, Some(json!({"tags": tags}))).await;
        assert_eq!(
            written.status, 204,
            "case {case:?}: the tagging write must be served at the no-content status, got {} \
             with {:?}",
            written.status, written.body
        );
        let listed = call(&router, "GET", &tags_uri, None).await;
        assert_eq!(
            listed.body["tags"], expected,
            "case {case:?}: the tag listing must report every stored tag, got {:?}",
            listed.body
        );
    }
}

/// The other half of the rule: the requirements this endpoint DOES apply are unchanged, so a
/// request that breaks one of them is still refused rather than served.
///
/// The rows differ along the class of requirement: a `@required` member left out, a value
/// outside a declared `@pattern`, a value outside an enumerated type's value set, this
/// service's own empty-entity-name rule, and the maximum the resource-tagging layer publishes
/// for a tag value.
#[tokio::test]
async fn the_requirements_this_endpoint_applies_are_still_refused() {
    let router = emulator();
    let created = call(
        &router,
        "POST",
        &collection_uri("components"),
        Some(component_typed("Refusals", "View")),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "the fixture component must be created, got {} with {:?}",
        created.status, created.body
    );
    let resource_arn = format!(
        "arn:aws:amplifyuibuilder:{REGION}:{ACCOUNT}:app/{APP_ID}/environment/{ENVIRONMENT}\
         /components/{}",
        created.id()
    );

    // (case, method, uri, payload, what the refusal's message must contain)
    let rows: Vec<(&str, &str, String, Option<Value>, String)> = vec![
        (
            "a required member left out",
            "POST",
            collection_uri("themes"),
            Some(json!({"name": "NoValues"})),
            "at 'themeToCreate.values'".to_string(),
        ),
        (
            "an appId outside the expression its shape declares",
            "POST",
            format!("/app/NotAnAppId/environment/{ENVIRONMENT}/codegen-jobs"),
            Some(json!({"renderConfig": {"react": {}}})),
            "at 'appId'".to_string(),
        ),
        (
            "a provider outside the value set the enum the URI binds declares",
            "POST",
            "/tokens/sketch/refresh".to_string(),
            Some(json!({"token": "figd_token"})),
            "at 'provider'".to_string(),
        ),
        (
            "an entity name submitted empty",
            "POST",
            collection_uri("themes"),
            Some(create_data("themes", "")),
            EMPTY_ENTITY_NAME.to_string(),
        ),
        (
            "a tag value past the maximum the tagging layer publishes",
            "POST",
            format!("/tags/{}", encoded(&resource_arn)),
            Some(json!({"tags": {"wide": "v".repeat(TAG_VALUE_MAX_LENGTH + 1)}})),
            "at 'addedTags'".to_string(),
        ),
    ];

    for (case, method, uri, payload, expected) in rows {
        let refused = call(&router, method, &uri, payload).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: this requirement must still be refused with HTTP 400, got {} with \
             {:?}",
            refused.status, refused.body
        );
        let message = refused.message();
        assert!(
            message.contains(&expected),
            "case {case:?}: the refusal must state {expected:?}, got {message:?}"
        );
    }
}
