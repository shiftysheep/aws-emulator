// SPDX-License-Identifier: CC0-1.0

//! What the documentation a stage serves PUBLISHES into the definition that stage exports.
//!
//! The rule the rows assert: **a documentation part's `properties` is "a content map of
//! API-specific key-value pairs describing the targeted API entity"
//! (`DocumentationPart$properties`), and an exported definition describes each entity in the
//! node OpenAPI has for it — the document's `info` for the API itself, a path item for a
//! resource, an operation for a method, a response object for a response — so exporting the
//! documentation writes each content map onto its entity's own node. A content map REPLACED
//! wholesale is published wholesale: the keys the new map names are what the definition
//! carries, and a key only the old map named is gone from it.**
//!
//! The set published is the documentation the stage SERVES — the `DocumentationVersion`
//! snapshot its `documentationVersion` pins, the same set the
//! `x-amazon-apigateway-documentation` extension beside it carries (see the sibling
//! `stage_export_documentation` suite, which owns that half of the rule).
//!
//! Every row drives the real wire path through the mounted service: the parts are created and
//! patched through this service's own API, and what is asserted is the document a client
//! downloads.

use serde_json::{json, Value};

use crate::documentation_parts::{created_part_id, get_part};
use crate::documentation_versions::create_version;
use crate::method_response::put_method_response;
use crate::patch_updates::{patch_ok, replace};
use crate::rest_api_lifecycle::{string_member, Gateway};
use crate::stage_export::{api_with_paths, export};

/// The two dialects `exportType` accepts, from `GetExportRequest$exportType`: "'oas30' for
/// OpenAPI 3.0.x and 'swagger' for Swagger/OpenAPI 2.0". The documentation is published into
/// the definition whichever dialect renders it.
const DIALECTS: &[&str] = &["swagger", "oas30"];

/// The stage every case exports, and the two documentation versions it pins in turn.
const STAGE: &str = "prod";
const FIRST_VERSION: &str = "1.0.0";
const SECOND_VERSION: &str = "2.0.0";

/// `CreateDocumentationVersion`, asserting the modelled 201.
async fn snapshot(gateway: &Gateway, api: &str, version: &str, case: &str) {
    let answer = create_version(gateway, api, json!({ "documentationVersion": version })).await;
    assert_eq!(
        answer.status, 201,
        "case {case:?}: expected 201 from CreateDocumentationVersion, got {} with {:?}",
        answer.status, answer.body
    );
}

/// Pin `version` on the stage, the patch a client repins a stage with.
async fn pin(gateway: &Gateway, api: &str, version: &str, case: &str) {
    patch_ok(
        gateway,
        case,
        &format!("/restapis/{api}/stages/{STAGE}"),
        vec![replace("/documentationVersion", version)],
    )
    .await;
}

/// The exported definition of the pinned stage, as the parsed document.
async fn exported(gateway: &Gateway, api: &str, dialect: &str, case: &str) -> Value {
    export(gateway, api, STAGE, dialect, None, &[]).await.json(case)
}

/// The node of an exported document the entity at `pointer` is described by, as a map of its
/// fields; `Value::Null` for a document that has no such node.
fn node<'doc>(document: &'doc Value, pointer: &[&str]) -> &'doc Value {
    let mut at = document;
    for step in pointer {
        at = &at[*step];
    }
    at
}

#[tokio::test]
async fn the_documentation_a_stage_serves_is_published_into_the_definition_it_exports() {
    let gateway = Gateway::new();
    let (api, by_path) = api_with_paths(&gateway, "published-documentation", &[("/pets", &["GET"])])
        .await;
    let pets = by_path
        .get("/pets")
        .cloned()
        .expect("the /pets resource was created");
    let answered = put_method_response(
        &gateway,
        &api,
        &pets,
        "GET",
        "200",
        json!({ "statusCode": "200" }),
    )
    .await;
    assert_eq!(
        answered.status, 201,
        "setup PutMethodResponse: expected 201, got {} with {:?}",
        answered.status, answered.body
    );

    // Rows differ along the ENTITY TYPE a part documents and so along the node of the
    // document it is published into: the API itself, one resource of it, one method of that
    // resource, and one response of that method. The API entity's content map carries its
    // fields under `info`, which is the member an imported definition's own `info` is read
    // back under.
    let rows: Vec<(&str, Value, Value, Vec<&str>)> = vec![
        (
            "the API itself",
            json!({ "type": "API" }),
            json!({ "info": { "description": "the pet store" } }),
            vec!["info"],
        ),
        (
            "one resource of the API",
            json!({ "type": "RESOURCE", "path": "/pets" }),
            json!({ "description": "the pets collection", "summary": "pets" }),
            vec!["paths", "/pets"],
        ),
        (
            "one method of that resource",
            json!({ "type": "METHOD", "path": "/pets", "method": "GET" }),
            json!({ "description": "list every pet", "summary": "list pets" }),
            vec!["paths", "/pets", "get"],
        ),
        (
            "one response of that method",
            json!({ "type": "RESPONSE", "path": "/pets", "method": "GET", "statusCode": "200" }),
            json!({ "description": "every pet of the store" }),
            vec!["paths", "/pets", "get", "responses", "200"],
        ),
    ];

    let mut parts: Vec<(usize, String)> = Vec::new();
    for (index, (case, location, properties, _)) in rows.iter().enumerate() {
        parts.push((
            index,
            created_part_id(
                &gateway,
                &api,
                location.clone(),
                &properties.to_string(),
                case,
            )
            .await,
        ));
    }
    snapshot(&gateway, &api, FIRST_VERSION, "the first snapshot").await;
    let deployment = gateway
        .call(
            "POST",
            &format!("/restapis/{api}/deployments"),
            Some(json!({ "stageName": STAGE })),
        )
        .await;
    assert_eq!(
        deployment.status, 201,
        "setup CreateDeployment: expected 201, got {} with {:?}",
        deployment.status, deployment.body
    );
    pin(&gateway, &api, FIRST_VERSION, "the first snapshot").await;

    for dialect in DIALECTS {
        let document = exported(&gateway, &api, dialect, "the first snapshot").await;
        for (case, _, properties, pointer) in &rows {
            let published = node(&document, pointer);
            // The API entity's map is nested under `info`; every other entity's map is the
            // node's own fields.
            let expected = properties.get("info").unwrap_or(properties);
            for (field, value) in expected.as_object().expect("a content map") {
                assert_eq!(
                    published[field.as_str()],
                    *value,
                    "case {case:?} as {dialect}: expected {field} {value:?} on {pointer:?}, got \
                     {published:?}"
                );
            }
        }
    }

    // The content map of every part is REPLACED with a new one, naming fewer keys than it
    // did, and a second snapshot published to the stage: what the export then carries is the
    // new map, and the key only the old map named is gone from the definition.
    for (index, part) in &parts {
        let replaced = json!({ "summary": format!("replaced summary {index}") });
        patch_ok(
            &gateway,
            rows[*index].0,
            &format!("/restapis/{api}/documentation/parts/{part}"),
            vec![replace("/properties", &replaced.to_string())],
        )
        .await;
        let read = get_part(&gateway, &api, part).await;
        assert_eq!(
            read.body["properties"].as_str(),
            Some(replaced.to_string().as_str()),
            "case {:?}: expected the replaced map stored wholesale, got {:?}",
            rows[*index].0,
            read.body["properties"]
        );
    }
    snapshot(&gateway, &api, SECOND_VERSION, "the second snapshot").await;
    pin(&gateway, &api, SECOND_VERSION, "the second snapshot").await;

    for dialect in DIALECTS {
        let document = exported(&gateway, &api, dialect, "the second snapshot").await;
        for (index, (case, _, _, pointer)) in rows.iter().enumerate() {
            let published = node(&document, pointer);
            assert_eq!(
                published["summary"],
                json!(format!("replaced summary {index}")),
                "case {case:?} as {dialect}: expected the replaced summary on {pointer:?}, got \
                 {published:?}"
            );
            // The `description` the first map carried is absent from the new map, so the
            // definition no longer states one — read on the two nodes whose fields are the
            // documentation's alone, rather than on the response object, whose own
            // description the definition renders for every response it carries, or on `info`,
            // which states the api's own description where it has one.
            if *case == "one resource of the API" || *case == "one method of that resource" {
                assert_eq!(
                    published["description"],
                    Value::Null,
                    "case {case:?} as {dialect}: a key absent from the new map must be gone from \
                     {pointer:?}, got {published:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_part_the_definition_has_no_node_for_publishes_nothing() {
    let gateway = Gateway::new();
    let (api, _) = api_with_paths(&gateway, "unpublished-documentation", &[("/pets", &["GET"])]).await;

    // Rows differ along WHY the definition has no node for the part's entity: a path the API
    // does not carry, a method the resource does not carry, a response the method does not
    // declare, and a model the definition declares no schema for. None of them changes the
    // document, and none of them makes the export fail.
    let rows: Vec<(&str, Value)> = vec![
        (
            "a resource the API does not carry",
            json!({ "type": "RESOURCE", "path": "/owners" }),
        ),
        (
            "a method the resource does not carry",
            json!({ "type": "METHOD", "path": "/pets", "method": "DELETE" }),
        ),
        (
            "a response the method does not declare",
            json!({ "type": "RESPONSE", "path": "/pets", "method": "GET", "statusCode": "404" }),
        ),
        (
            "a model the definition declares no schema for",
            json!({ "type": "MODEL", "name": "Pet" }),
        ),
    ];
    for (case, location) in &rows {
        created_part_id(
            &gateway,
            &api,
            location.clone(),
            &json!({ "description": "documented nowhere" }).to_string(),
            case,
        )
        .await;
    }
    snapshot(&gateway, &api, FIRST_VERSION, "the only snapshot").await;
    let deployment = gateway
        .call(
            "POST",
            &format!("/restapis/{api}/deployments"),
            Some(json!({ "stageName": STAGE })),
        )
        .await;
    assert_eq!(
        deployment.status, 201,
        "setup CreateDeployment: expected 201, got {} with {:?}",
        deployment.status, deployment.body
    );
    pin(&gateway, &api, FIRST_VERSION, "the only snapshot").await;

    for dialect in DIALECTS {
        let document = exported(&gateway, &api, dialect, "the only snapshot").await;
        assert_eq!(
            document["paths"]["/owners"],
            Value::Null,
            "case \"a resource the API does not carry\" as {dialect}: expected no such path, got \
             {:?}",
            document["paths"]
        );
        assert_eq!(
            document["paths"]["/pets"]["delete"],
            Value::Null,
            "case \"a method the resource does not carry\" as {dialect}: expected no such \
             operation, got {:?}",
            document["paths"]["/pets"]
        );
        assert_eq!(
            document["paths"]["/pets"]["get"]["responses"]["404"],
            Value::Null,
            "case \"a response the method does not declare\" as {dialect}: expected no such \
             response, got {:?}",
            document["paths"]["/pets"]["get"]["responses"]
        );
        // The method that IS carried is still rendered, so the rows above published nothing
        // rather than breaking the export.
        let operation = &document["paths"]["/pets"]["get"];
        assert!(
            operation.is_object(),
            "case \"the method the resource carries\" as {dialect}: expected the operation, got \
             {operation:?}"
        );
    }

    // The stage reads back pinned to the snapshot, so the export above was of a stage that
    // serves that documentation.
    let stage = gateway
        .call("GET", &format!("/restapis/{api}/stages/{STAGE}"), None)
        .await;
    assert_eq!(
        string_member(&stage.body, "documentationVersion", "the only snapshot"),
        FIRST_VERSION,
        "case \"the only snapshot\": expected the stage pinned to it, got {:?}",
        stage.body
    );
}
