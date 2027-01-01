// SPDX-License-Identifier: CC0-1.0

//! The two members every reported `ComponentProperty` carries.
//!
//! The rule under test: **a `ComponentProperty` a component's answer reports carries its
//! `bindings` map and its `concat` list — the empty map and the empty list where the stored
//! property has neither — at every place that shape sits in a component and every depth it
//! nests, while a property that supplied either keeps what it supplied.**
//!
//! `ComponentProperty$bindings` (a `FormBindings` map) and `ComponentProperty$concat` (a
//! `ComponentPropertyList`) are optional and neither is `@default`
//! (`smithy_query(query="shape",shape="ComponentProperty")`), so a reported property's member
//! set is observed behaviour rather than something the model fixes — the same standing the
//! empty `children` list every reported `ThemeValue` carries has (`theme_lifecycle.rs` pins
//! that one). A caller reading a component back to render it, to diff it against a template or
//! to feed it into a later `UpdateComponent` body indexes both members without a presence
//! check.
//!
//! The rows differ along what the rule generalises over: WHICH of the property's forms the
//! create supplied (a fixed value, a runtime data binding, a supplied binding map, a
//! concatenation, a conditional), WHERE in the component the property sits (the component's own
//! `properties`, a child's, a grandchild's, the parameters of an event of the component and of
//! a child — including the `fields` map and the property a `state` mutation sets), and HOW
//! DEEPLY it nests (a concatenation three levels down, both branches of a condition).
//!
//! The fill shapes what is REPORTED, so the suite also pins that a property supplying either
//! member keeps it, and that the create, the read and the export report the one stored record
//! alike.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Map, Value};
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service: it is what routes a request here.
const SIGNED_FOR_AMPLIFYUIBUILDER: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/amplifyuibuilder/aws4_request, \
     SignedHeaders=host, Signature=abc";

const APP_ID: &str = "d1234abcd";
const ENVIRONMENT: &str = "staging";

/// The members of `ActionParameters` that target a `ComponentProperty`
/// (`smithy_query(query="shape",shape="ActionParameters")`): six properties beside the
/// `fields` map of properties and the `state` whose `set` is one.
const ACTION_PARAMETER_PROPERTIES: [&str; 6] = ["type", "url", "anchor", "target", "global", "id"];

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
    /// The component id the answer carries, or the empty string.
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
    call(router, "GET", &format!("{}/{id}", components_uri()), None).await
}

async fn export(router: &MultiServiceRouter) -> Answer {
    let uri = format!("/export/app/{APP_ID}/environment/{ENVIRONMENT}/components");
    call(router, "GET", &uri, None).await
}

/// One `ComponentProperty` as a reported component carries it: its `bindings` map and its
/// `concat` list present — the empty ones where the submitted property carried neither — with
/// every property it nests reported the same way.
///
/// Spelled out here rather than taken from the crate's own projection, so a property reported
/// another way cannot make a case pass.
pub(crate) fn reported_property(submitted: &Value) -> Value {
    let Some(members) = submitted.as_object() else {
        return submitted.clone();
    };
    let mut reported = Map::new();
    for (member, value) in members {
        let value = match member.as_str() {
            "concat" => Value::Array(
                value
                    .as_array()
                    .map(|parts| parts.iter().map(reported_property).collect())
                    .unwrap_or_default(),
            ),
            "condition" => reported_condition(value),
            _ => value.clone(),
        };
        reported.insert(member.clone(), value);
    }
    reported
        .entry("bindings".to_string())
        .or_insert_with(|| json!({}));
    reported
        .entry("concat".to_string())
        .or_insert_with(|| json!([]));
    Value::Object(reported)
}

/// A `ComponentConditionProperty` as a reported component carries it: both branches are
/// properties in their own right.
fn reported_condition(submitted: &Value) -> Value {
    let Some(members) = submitted.as_object() else {
        return submitted.clone();
    };
    let mut reported = members.clone();
    for branch in ["then", "else"] {
        if let Some(value) = members.get(branch) {
            reported.insert(branch.to_string(), reported_property(value));
        }
    }
    Value::Object(reported)
}

/// A `ComponentProperties` map as a reported component carries it.
pub(crate) fn reported_properties(submitted: &Value) -> Value {
    let Some(entries) = submitted.as_object() else {
        return submitted.clone();
    };
    Value::Object(
        entries
            .iter()
            .map(|(key, property)| (key.clone(), reported_property(property)))
            .collect(),
    )
}

/// An `ActionParameters` document as a reported component carries it: each of the members that
/// targets a property, the `fields` map of properties, and the property a `state` mutation
/// sets.
fn reported_action_parameters(submitted: &Value) -> Value {
    let Some(members) = submitted.as_object() else {
        return submitted.clone();
    };
    let mut reported = members.clone();
    for member in ACTION_PARAMETER_PROPERTIES {
        if let Some(value) = members.get(member) {
            reported.insert(member.to_string(), reported_property(value));
        }
    }
    if let Some(fields) = members.get("fields") {
        reported.insert("fields".to_string(), reported_properties(fields));
    }
    if let Some(state) = members.get("state").and_then(Value::as_object) {
        let mut mutation = state.clone();
        if let Some(set) = state.get("set") {
            mutation.insert("set".to_string(), reported_property(set));
        }
        reported.insert("state".to_string(), Value::Object(mutation));
    }
    Value::Object(reported)
}

/// Any document of a component — the whole answer, or the fragment one member of it carries —
/// with every `ComponentProperty` in it reported as a reported component carries one.
///
/// The member names are where the shape sits: a component's and a child's own `properties`, and
/// the `parameters` of an event of either ([`reported_action_parameters`] walks what one holds).
/// Every other member is copied, which is what carries the walk through a `children` list of any
/// depth.
pub(crate) fn reported_document(submitted: &Value) -> Value {
    match submitted {
        Value::Object(members) => Value::Object(
            members
                .iter()
                .map(|(member, value)| {
                    let value = match member.as_str() {
                        "properties" => reported_properties(value),
                        "parameters" => reported_action_parameters(value),
                        _ => reported_document(value),
                    };
                    (member.clone(), value)
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(reported_document).collect()),
        _ => submitted.clone(),
    }
}

/// Every path of `document` at which a `ComponentProperty` is reported WITHOUT one of the two
/// members, naming the member that is missing — read off the answer's own structure rather than
/// off the request, so a property the create never mentioned is examined too.
fn properties_missing_members(document: &Value) -> Vec<String> {
    let mut missing = Vec::new();
    let mut pending: Vec<(String, &Value)> = vec![(String::new(), document)];
    while let Some((path, value)) = pending.pop() {
        let Some(members) = value.as_object() else {
            if let Some(items) = value.as_array() {
                for (index, item) in items.iter().enumerate() {
                    pending.push((format!("{path}/{index}"), item));
                }
            }
            continue;
        };
        for (member, inner) in members {
            let path = format!("{path}/{member}");
            match member.as_str() {
                "properties" | "fields" => {
                    for (key, property) in inner.as_object().into_iter().flatten() {
                        pending.push((format!("{path}/{key}"), property));
                        check_property(&format!("{path}/{key}"), property, &mut missing);
                    }
                }
                "parameters" => {
                    for named in ACTION_PARAMETER_PROPERTIES {
                        if let Some(property) = inner.get(named) {
                            check_property(&format!("{path}/{named}"), property, &mut missing);
                            pending.push((format!("{path}/{named}"), property));
                        }
                    }
                    if let Some(set) = inner.get("state").and_then(|state| state.get("set")) {
                        check_property(&format!("{path}/state/set"), set, &mut missing);
                        pending.push((format!("{path}/state/set"), set));
                    }
                    pending.push((path, inner));
                }
                "concat" => {
                    for (index, part) in inner.as_array().into_iter().flatten().enumerate() {
                        check_property(&format!("{path}/{index}"), part, &mut missing);
                        pending.push((format!("{path}/{index}"), part));
                    }
                }
                "condition" => {
                    for branch in ["then", "else"] {
                        if let Some(property) = inner.get(branch) {
                            check_property(&format!("{path}/{branch}"), property, &mut missing);
                            pending.push((format!("{path}/{branch}"), property));
                        }
                    }
                }
                _ => pending.push((path, inner)),
            }
        }
    }
    missing.sort();
    missing
}

/// Record the members `property` does not report, at `path`.
fn check_property(path: &str, property: &Value, missing: &mut Vec<String>) {
    if !property.get("bindings").is_some_and(Value::is_object) {
        missing.push(format!("{path}/bindings"));
    }
    if !property.get("concat").is_some_and(Value::is_array) {
        missing.push(format!("{path}/concat"));
    }
}

/// One row: the create payload, and the case it stands for.
struct Row {
    case: &'static str,
    data: Value,
}

/// The six members `CreateComponentData` requires, carrying `properties`.
fn create_data(name: &str, properties: Value) -> Value {
    json!({
        "name": name,
        "componentType": "View",
        "properties": properties,
        "variants": [],
        "overrides": {},
        "bindingProperties": {},
    })
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "no properties at all",
            data: create_data("Empty", json!({})),
        },
        Row {
            case: "a property carrying only a value",
            data: create_data("Heading", json!({"children": {"value": "Quarterly report"}})),
        },
        Row {
            case: "a property bound to data at runtime, and one with a default",
            data: create_data(
                "Bound",
                json!({
                    "src": {"bindingProperties": {"property": "image", "field": "url"}},
                    "alt": {"defaultValue": "an image", "type": "String"},
                }),
            ),
        },
        Row {
            case: "a property that supplies its own bindings",
            data: create_data(
                "Supplied",
                json!({
                    "label": {"bindings": {"title": {"element": "TitleField", "property": "value"}}},
                }),
            ),
        },
        Row {
            case: "a concatenation of two properties",
            data: create_data(
                "Concatenated",
                json!({"label": {"concat": [{"value": "Quarterly"}, {"value": " report"}]}}),
            ),
        },
        Row {
            case: "a concatenation three levels deep",
            data: create_data(
                "DeepConcat",
                json!({
                    "label": {"concat": [{"concat": [{"concat": [{"value": "deep"}]}]}]},
                }),
            ),
        },
        Row {
            case: "a conditional property with both branches",
            data: create_data(
                "Conditional",
                json!({
                    "label": {"condition": {
                        "property": "status",
                        "operator": "eq",
                        "operand": "done",
                        "operandType": "String",
                        "then": {"value": "Done"},
                        "else": {"concat": [{"value": "Still "}, {"value": "open"}]},
                    }},
                }),
            ),
        },
        Row {
            case: "a property of a child and of a grandchild",
            data: {
                let mut data = create_data("Nested", json!({"label": {"value": "outer"}}));
                data["children"] = json!([
                    {
                        "componentType": "Flex",
                        "name": "Row",
                        "properties": {"gap": {"value": "16px"}},
                        "children": [
                            {
                                "componentType": "Text",
                                "name": "Title",
                                "properties": {"children": {"value": "a title"}},
                            },
                        ],
                    },
                ]);
                data
            },
        },
        Row {
            case: "the properties an event's action parameters carry",
            data: {
                let mut data = create_data("Eventful", json!({}));
                data["events"] = json!({
                    "click": {
                        "action": "Amplify.Navigation",
                        "parameters": {
                            "type": {"value": "url"},
                            "url": {"value": "/home"},
                            "anchor": {"value": "top"},
                            "target": {"value": "Title"},
                            "global": {"value": "false"},
                            "id": {"value": "hero"},
                            "model": "Post",
                            "fields": {"title": {"value": "Hello"}},
                            "state": {
                                "componentName": "Title",
                                "property": "children",
                                "set": {"value": "clicked"},
                            },
                        },
                    },
                });
                data
            },
        },
        Row {
            case: "the properties of an event on a child",
            data: {
                let mut data = create_data("ChildEvent", json!({}));
                data["children"] = json!([
                    {
                        "componentType": "Button",
                        "name": "Save",
                        "properties": {},
                        "events": {
                            "click": {
                                "action": "Amplify.DataStoreCreateItem",
                                "parameters": {"fields": {"title": {"value": "new"}}},
                            },
                        },
                    },
                ]);
                data
            },
        },
    ]
}

/// Every `ComponentProperty` a component's answer reports carries its `bindings` map and its
/// `concat` list, at every place the shape sits and every depth it nests — and a property that
/// supplied either keeps what it supplied.
#[tokio::test]
async fn every_reported_component_property_carries_its_bindings_and_concat() {
    let router = emulator();

    for Row { case, data } in rows() {
        let created = create(&router, data.clone()).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected HTTP 200 from CreateComponent, got {} with {:?}",
            created.status, created.body
        );
        let id = created.id();

        let read = get(&router, &id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected HTTP 200 from GetComponent, got {} with {:?}",
            read.status, read.body
        );

        // Every property in the answer carries both members, wherever it sits.
        let missing = properties_missing_members(&read.body);
        assert!(
            missing.is_empty(),
            "case {case:?}: GetComponent must report every component property with its bindings \
             map and its concat list, these are missing: {missing:?} in {:?}",
            read.body
        );

        // And the values are the ones the create supplied: the fill adds the two members and
        // changes nothing else, including the bindings and the concat a property supplied.
        for (member, submitted) in data.as_object().expect("each row is a JSON object") {
            // The expectation keeps its own member name, which is where the walk that states
            // the reported form reads the shape off.
            let expected = reported_document(&json!({ member: submitted }))[member].clone();
            let observed = read.body.get(member).cloned().unwrap_or(Value::Null);
            assert_eq!(
                observed, expected,
                "case {case:?}: member {member:?} was created as {submitted:?}, so the read must \
                 report {expected:?}, got {observed:?}"
            );
        }

        // One stored record has one reported form: the create's own answer and the export
        // report what the read does.
        assert_eq!(
            created.body, read.body,
            "case {case:?}: CreateComponent must answer the component GetComponent reports, got \
             {:?}",
            created.body
        );
        let exported = export(&router).await;
        let entity = exported
            .body
            .get("entities")
            .and_then(Value::as_array)
            .and_then(|entities| {
                entities
                    .iter()
                    .find(|entity| entity.get("id") == Some(&json!(id)))
            })
            .cloned()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the component must be exported, got {:?}",
                    exported.body
                )
            });
        assert_eq!(
            entity, read.body,
            "case {case:?}: the exported entity must be the component GetComponent reports, got \
             {entity:?}"
        );
    }
}

/// The two members are reported for a property an UPDATE wrote as well: the answer of the
/// update and the read that follows it both carry them, for the property the patch replaced.
#[tokio::test]
async fn a_property_an_update_wrote_is_reported_with_both_members() {
    let router = emulator();
    let created = create(
        &router,
        create_data("Patched", json!({"label": {"value": "before"}})),
    )
    .await;
    let id = created.id();

    // Rows differ in the form the patch's property takes.
    let patches = [
        ("a plain value", json!({"label": {"value": "after"}})),
        (
            "a concatenation",
            json!({"label": {"concat": [{"value": "a"}, {"value": "b"}]}}),
        ),
        (
            "supplied bindings",
            json!({"label": {"bindings": {"title": {"element": "T", "property": "value"}}}}),
        ),
    ];

    for (case, properties) in patches {
        let patch = json!({"properties": properties});
        let updated = call(
            &router,
            "PATCH",
            &format!("{}/{id}", components_uri()),
            Some(patch.clone()),
        )
        .await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: expected HTTP 200 from UpdateComponent, got {} with {:?}",
            updated.status, updated.body
        );
        let expected = reported_properties(&properties);
        for (label, answered) in [
            ("UpdateComponent", updated.body.clone()),
            ("GetComponent", get(&router, &id).await.body),
        ] {
            let observed = answered.get("properties").cloned().unwrap_or(Value::Null);
            assert_eq!(
                observed, expected,
                "case {case:?}: {label} must report {expected:?} for the patched properties, got \
                 {observed:?}"
            );
        }
    }
}
