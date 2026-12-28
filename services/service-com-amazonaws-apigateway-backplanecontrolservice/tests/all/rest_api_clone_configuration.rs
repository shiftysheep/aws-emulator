// SPDX-License-Identifier: CC0-1.0

//! What a REST API created from ANOTHER one starts as — the `cloneFrom` create.
//!
//! The rule the rows assert: **`cloneFrom` is "the ID of the RestApi that you want to clone
//! from" (`CreateRestApiRequest$cloneFrom`), so the API the call creates BEGINS AS that API:
//! every member of its configuration the request does not state itself is the source's, and
//! every member the request does state is the caller's. The source's resource tree is copied
//! AS IT STANDS — each resource at its own path under its own identifier — while the records
//! created against the source rather than configured on it are not: its deployments and the
//! stages that serve them are the source's alone. What is minted per record (the API's own id
//! and its creation date) is the new API's own.**
//!
//! Every value asserted is read back through `GetRestApi`, over the real wire path, so what is
//! asserted is the record the service persisted and not what the create answered.

use serde_json::{json, Value};

use crate::rest_api_lifecycle::{create_api, resource_paths, string_member, Gateway};
use crate::stage_lifecycle::create_deployed_stage;

/// The configuration the source API below is created with: one value for every member of the
/// `RestApi` shape a create may state, so a clone that states none of them has something of
/// each to inherit.
fn source_configuration(name: &str) -> Value {
    json!({
        "name": name,
        "description": "clone source",
        "version": "2026-01-01",
        "binaryMediaTypes": ["image/png", "application/pdf"],
        "minimumCompressionSize": 1024,
        "apiKeySource": "AUTHORIZER",
        "endpointConfiguration": { "types": ["REGIONAL"] },
        "tags": { "team": "payments" },
    })
}

/// `CreateRestApi` sent as given, asserting the modelled 201 and answering the API's id.
async fn created(gateway: &Gateway, case: &str, request: Value) -> String {
    let answer = gateway.call("POST", "/restapis", Some(request)).await;
    assert_eq!(
        answer.status, 201,
        "case {case:?}: expected 201 from CreateRestApi, got {} with {:?}",
        answer.status, answer.body
    );
    string_member(&answer.body, "id", case)
}

/// `GetRestApi` for `api`, asserting the modelled 200.
async fn read_api(gateway: &Gateway, api: &str, case: &str) -> Value {
    let answer = gateway.call("GET", &format!("/restapis/{api}"), None).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected 200 from GetRestApi, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body
}

#[tokio::test]
async fn a_clone_carries_the_sources_configuration_for_every_member_the_request_leaves_unset() {
    let gateway = Gateway::new();
    let source = created(
        &gateway,
        "the source api",
        source_configuration("clone-source"),
    )
    .await;

    let clone = created(
        &gateway,
        "a clone stating nothing but its name",
        json!({ "name": "clone-of-the-source", "cloneFrom": source }),
    )
    .await;
    let read = read_api(&gateway, &clone, "a clone stating nothing but its name").await;

    // Rows differ along the KIND of member being inherited: the two free-text ones, a
    // collection, a number, an enum-typed word and a nested structure. The name is the
    // request's own, because `name` is required of every create.
    let expected: Vec<(&str, Value)> = vec![
        ("name", json!("clone-of-the-source")),
        ("description", json!("clone source")),
        ("version", json!("2026-01-01")),
        ("binaryMediaTypes", json!(["image/png", "application/pdf"])),
        ("minimumCompressionSize", json!(1024)),
        ("apiKeySource", json!("AUTHORIZER")),
    ];
    for (member, value) in &expected {
        assert_eq!(
            read[*member], *value,
            "case \"a clone stating nothing but its name\": expected {member} {value:?}, got {:?}",
            read[*member]
        );
    }
    assert_eq!(
        read["endpointConfiguration"]["types"],
        json!(["REGIONAL"]),
        "case \"a clone stating nothing but its name\": expected the source's endpoint type, got \
         {:?}",
        read["endpointConfiguration"]
    );
    // The API's id is the new record's own; the root resource is the source's, because a
    // clone copies the source's resource tree as it stands, the identifiers included.
    assert_ne!(
        read["id"].as_str(),
        Some(source.as_str()),
        "case \"a clone stating nothing but its name\": a clone is its own record, got {:?}",
        read["id"]
    );
    let source_read = read_api(&gateway, &source, "the source api").await;
    assert_eq!(
        read["rootResourceId"].as_str(),
        source_read["rootResourceId"].as_str(),
        "case \"a clone stating nothing but its name\": expected the source's root resource, got \
         {:?}",
        read["rootResourceId"]
    );
    // Tags are held per resource, so the clone carries none of the source's.
    assert_eq!(
        read["tags"],
        json!({}),
        "case \"a clone stating nothing but its name\": expected no tag on the clone, got {:?}",
        read["tags"]
    );
    // ...and the source itself is untouched by the clone.
    assert_eq!(
        source_read["description"], json!("clone source"),
        "case \"the source api\": the source must be unchanged, got {source_read:?}"
    );
}

#[tokio::test]
async fn a_clone_keeps_every_member_the_request_states_for_itself() {
    let gateway = Gateway::new();
    let source = created(
        &gateway,
        "the source api",
        source_configuration("clone-source-overridden"),
    )
    .await;

    // Rows differ along WHICH member the clone states for itself: each kind of member the
    // row above inherited, one request at a time, so a stated value is never overwritten by
    // the source's.
    let rows: Vec<(&str, &str, Value)> = vec![
        ("its own description", "description", json!("the clone's own")),
        ("its own version", "version", json!("2027-02-02")),
        (
            "its own binary media types",
            "binaryMediaTypes",
            json!(["text/csv"]),
        ),
        ("its own compression size", "minimumCompressionSize", json!(2048)),
        ("its own api key source", "apiKeySource", json!("HEADER")),
    ];

    for (index, (case, member, value)) in rows.iter().enumerate() {
        let mut request = json!({
            "name": format!("clone-stating-{index}"),
            "cloneFrom": source,
        });
        request[*member] = value.clone();
        let clone = created(&gateway, case, request).await;
        let read = read_api(&gateway, &clone, case).await;
        assert_eq!(
            read[*member], *value,
            "case {case:?}: expected the request's own {member} {value:?}, got {:?}",
            read[*member]
        );
        // The members it did NOT state are still the source's, so one stated member does
        // not switch the inheritance off.
        assert!(
            read["apiKeySource"] == json!("AUTHORIZER") || *member == "apiKeySource",
            "case {case:?}: expected the source's apiKeySource beside the stated member, got {:?}",
            read["apiKeySource"]
        );
    }

    // A source that states NO description gives the clone none: the member is inherited, not
    // invented.
    let (bare, _root) = create_api(&gateway, "clone-source-bare").await;
    let clone = created(
        &gateway,
        "a clone of a source with no description",
        json!({ "name": "clone-of-the-bare", "cloneFrom": bare }),
    )
    .await;
    let read = read_api(&gateway, &clone, "a clone of a source with no description").await;
    assert_eq!(
        read["description"],
        Value::Null,
        "case \"a clone of a source with no description\": expected no description, got {:?}",
        read["description"]
    );
}

#[tokio::test]
async fn a_clone_copies_the_sources_resources_and_none_of_its_stages() {
    let gateway = Gateway::new();
    let source = created(
        &gateway,
        "the source api",
        source_configuration("clone-source-deployed"),
    )
    .await;
    let root = string_member(
        &read_api(&gateway, &source, "the source api").await,
        "rootResourceId",
        "the source api",
    );
    let pets = string_member(
        &crate::rest_api_lifecycle::create_resource(&gateway, &source, &root, "pets").await,
        "id",
        "pets",
    );
    let put = gateway
        .call(
            "PUT",
            &format!("/restapis/{source}/resources/{pets}/methods/GET"),
            Some(json!({ "authorizationType": "NONE" })),
        )
        .await;
    assert_eq!(
        put.status, 201,
        "setup PutMethod: expected 201, got {} with {:?}",
        put.status, put.body
    );
    create_deployed_stage(&gateway, &source, "prod").await;

    let clone = created(
        &gateway,
        "a clone of a deployed api",
        json!({ "name": "clone-of-the-deployed", "cloneFrom": source }),
    )
    .await;
    assert_eq!(
        resource_paths(&gateway, &clone).await,
        resource_paths(&gateway, &source).await,
        "case \"a clone of a deployed api\": expected the source's resource tree"
    );
    // ...at the identifiers the source's resources are reached at: a clone copies the tree as
    // it stands.
    let identified = |answer: &Value| -> Vec<(String, String)> {
        crate::rest_api_lifecycle::page_items(answer, "GetResources")
            .iter()
            .map(|item| {
                (
                    item["path"].as_str().unwrap_or_default().to_string(),
                    item["id"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect()
    };
    let cloned_resources = gateway
        .call("GET", &format!("/restapis/{clone}/resources"), None)
        .await;
    let source_resources = gateway
        .call("GET", &format!("/restapis/{source}/resources"), None)
        .await;
    assert_eq!(
        identified(&cloned_resources.body),
        identified(&source_resources.body),
        "case \"a clone of a deployed api\": expected every resource at the source's own \
         identifier"
    );
    let stages = gateway
        .call("GET", &format!("/restapis/{clone}/stages"), None)
        .await;
    assert_eq!(
        stages.body["item"],
        json!([]),
        "case \"a clone of a deployed api\": a clone copies no stage of the source, got {:?}",
        stages.body["item"]
    );
}
