// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the layer versions a function may MOUNT.
//!
//! The rule under test: naming a layer version in `Layers` — "a list of function layers to add to
//! the function's execution environment. Specify each layer by its ARN, including the version" —
//! is a READ of that layer version, and a read of a version belonging to ANOTHER ACCOUNT is
//! decided by that version's own permissions policy ("to grant layer-usage permission to another
//! account, add a statement to the layer version's permissions policy"). This endpoint serves one
//! account and holds no policy for anybody else's layer, so such a call is refused as the
//! authorization failure it is — `AccessDeniedException`, HTTP 403, carrying the one sentence
//! every resource-policy decision in this tree words — rather than reported as a version that
//! does not exist.
//!
//! Why it matters to a client: told the version does not exist, a caller publishes a layer of its
//! own instead of asking the owning account for a layer-version permission, and a 400 is a
//! different retry and alarm class from a 403.
//!
//! The rows differ along what the rule generalises over: the ACCOUNT the entry names (another
//! account, this one, none at all for a layer Lambda itself provides), whether this account holds
//! a layer of the same bare name, WHERE in the list the foreign entry sits, and the OPERATION
//! that mounts it (`CreateFunction`, `UpdateFunctionConfiguration`).

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, package_bytes, router_on, zip_file, Answer,
    ACCOUNT, REGION, ROLE,
};

/// Where `CreateFunction` and the function reads are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The AWS common error a call no policy allows is refused with, and its status.
const ACCESS_DENIED: (u16, &str) = (403, "AccessDeniedException");

/// The action a read of a layer version is performed under, as the IAM Service Authorization
/// Reference publishes it ("Actions defined by AWS Lambda").
const READ_ACTION: &str = "lambda:GetLayerVersion";

/// An account that is not the one this endpoint serves.
const OTHER_ACCOUNT: &str = "111122223333";

/// The bare name of the layer this account publishes, which the cross-account rows name too — so
/// what refuses them is the ACCOUNT and not the name.
const LAYER: &str = "shared-layer";

/// The ARN of version `version` of the layer `name` in `account`.
fn layer_version_arn(account: &str, name: &str, version: i64) -> String {
    format!("arn:aws:lambda:{REGION}:{account}:layer:{name}:{version}")
}

/// The principal the emulator's own credential speaks for, which is what an authorization refusal
/// blames. Read from the one definition of it rather than written out, so the suite pins the rule
/// and not one run's identity.
fn caller() -> String {
    ::service_common::caller_principal::ambient_user_arn()
}

/// The sentence a refusal carries when the resource's own policy grants the caller nothing.
fn not_authorized(resource: &str) -> String {
    format!(
        "User: {caller} is not authorized to perform: {READ_ACTION} on resource: {resource} \
         because no resource-based policy allows the {READ_ACTION} action",
        caller = caller()
    )
}

/// The `message` of an answer, under either casing this model's error shapes spell it.
fn message(answer: &Answer) -> String {
    let body = answer.json();
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .map_or_else(
            || String::from_utf8_lossy(&answer.body).to_string(),
            str::to_string,
        )
}

/// Publish one version of `name` into THIS account, so every row runs against a store that holds
/// a layer under the bare name the cross-account rows name.
async fn publish_layer(router: &MultiServiceRouter, name: &str) -> i64 {
    let answer = json_call(
        router,
        "POST",
        &format!("/2018-10-31/layers/{name}/versions"),
        &json!({ "Content": { "ZipFile": zip_file(&package_bytes(96)) } }),
    )
    .await;
    assert_eq!(
        answer.status,
        201,
        "setup: PublishLayerVersion({name:?}) must succeed, got {} {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    answer
        .json()
        .get("Version")
        .and_then(Value::as_i64)
        .unwrap_or_else(|| {
            panic!(
                "setup: a published version must report its Version, got {}",
                String::from_utf8_lossy(&answer.body)
            )
        })
}

/// One row: the `Layers` list a request states, and what mounting it must be answered with.
struct Row {
    case: &'static str,
    /// The entries the request names.
    layers: Vec<String>,
    /// The layer version ARN the 403 must name, and `None` for a list this account may mount.
    refused_resource: Option<String>,
}

/// The rows, built against the version this account published.
fn rows(own_version: i64) -> Vec<Row> {
    let foreign = layer_version_arn(OTHER_ACCOUNT, LAYER, 1);
    let foreign_other_name = layer_version_arn(OTHER_ACCOUNT, "nobody-elses", 7);
    let own = layer_version_arn(ACCOUNT, LAYER, own_version);
    vec![
        Row {
            case: "a version of another account, under a name this account also holds",
            layers: vec![foreign.clone()],
            refused_resource: Some(foreign.clone()),
        },
        Row {
            case: "a version of another account, under a name nothing here holds",
            layers: vec![foreign_other_name.clone()],
            refused_resource: Some(foreign_other_name),
        },
        Row {
            case: "a foreign version AFTER one this account holds",
            layers: vec![own.clone(), foreign.clone()],
            refused_resource: Some(foreign.clone()),
        },
        Row {
            case: "a foreign version BEFORE one this account holds",
            layers: vec![foreign.clone(), own.clone()],
            refused_resource: Some(foreign),
        },
        Row {
            case: "a version of this account",
            layers: vec![own],
            refused_resource: None,
        },
        Row {
            case: "no layer at all",
            layers: Vec::new(),
            refused_resource: None,
        },
    ]
}

/// RULE: a `CreateFunction` that mounts a layer version of another account is refused 403 naming
/// the read action and that version, and nothing is created.
#[tokio::test]
async fn a_create_that_mounts_a_foreign_layer_version_is_refused_unauthorized() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let own_version = publish_layer(&router, LAYER).await;

    for (index, row) in rows(own_version).iter().enumerate() {
        let case = row.case;
        let name = format!("mounts-layers-{index}");
        let answer = create_function(
            &router,
            &json!({
                "FunctionName": name,
                "Role": ROLE,
                "Runtime": "python3.12",
                "Handler": "index.handler",
                "Layers": row.layers,
                "Code": { "ZipFile": zip_file(&package_bytes(64)) },
            }),
        )
        .await;
        let read = json_call(
            &router,
            "GET",
            &format!("{FUNCTIONS_URI}/{name}"),
            &Value::Null,
        )
        .await;

        match &row.refused_resource {
            Some(resource) => {
                assert_eq!(
                    (answer.status, answer.error_code()),
                    (ACCESS_DENIED.0, ACCESS_DENIED.1.to_string()),
                    "case {case:?}: expected {} {}, got {} {} {}",
                    ACCESS_DENIED.0,
                    ACCESS_DENIED.1,
                    answer.status,
                    answer.error_code(),
                    String::from_utf8_lossy(&answer.body)
                );
                assert_eq!(
                    message(&answer),
                    not_authorized(resource),
                    "case {case:?}: expected the resource-policy sentence, got {:?}",
                    message(&answer)
                );
                assert_eq!(
                    read.status, 404,
                    "case {case:?}: a refused create must leave no function behind, got {} {}",
                    read.status,
                    String::from_utf8_lossy(&read.body)
                );
            }
            None => {
                assert_eq!(
                    answer.status,
                    201,
                    "case {case:?}: expected the create to be served, got {} {}",
                    answer.status,
                    String::from_utf8_lossy(&answer.body)
                );
                assert_eq!(
                    read.status, 200,
                    "case {case:?}: a served create must leave the function behind, got {} {}",
                    read.status,
                    String::from_utf8_lossy(&read.body)
                );
            }
        }
    }
}

/// RULE: the same decision is taken where an UPDATE mounts the list, and a refused update leaves
/// the layers the function already carries.
#[tokio::test]
async fn an_update_that_mounts_a_foreign_layer_version_is_refused_unauthorized() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let own_version = publish_layer(&router, LAYER).await;
    let own = layer_version_arn(ACCOUNT, LAYER, own_version);
    let name = "mounts-layers-on-update";

    let created = create_function(
        &router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Layers": [own.clone()],
            "Code": { "ZipFile": zip_file(&package_bytes(64)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "setup: the function must be created with its own layer, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(&engine);

    for row in rows(own_version).iter().filter(|row| !row.layers.is_empty()) {
        let case = row.case;
        let answer = json_call(
            &router,
            "PUT",
            &format!("{FUNCTIONS_URI}/{name}/configuration"),
            &json!({ "Layers": row.layers }),
        )
        .await;
        match &row.refused_resource {
            Some(resource) => {
                assert_eq!(
                    (answer.status, answer.error_code()),
                    (ACCESS_DENIED.0, ACCESS_DENIED.1.to_string()),
                    "case {case:?}: expected {} {}, got {} {} {}",
                    ACCESS_DENIED.0,
                    ACCESS_DENIED.1,
                    answer.status,
                    answer.error_code(),
                    String::from_utf8_lossy(&answer.body)
                );
                assert_eq!(
                    message(&answer),
                    not_authorized(resource),
                    "case {case:?}: expected the resource-policy sentence, got {:?}",
                    message(&answer)
                );
                // The function still mounts the layer it was created with.
                let read = json_call(
                    &router,
                    "GET",
                    &format!("{FUNCTIONS_URI}/{name}/configuration"),
                    &Value::Null,
                )
                .await;
                let mounted: Vec<String> = read.json()["Layers"]
                    .as_array()
                    .unwrap_or(&Vec::new())
                    .iter()
                    .filter_map(|layer| layer.get("Arn").and_then(Value::as_str))
                    .map(str::to_string)
                    .collect();
                assert_eq!(
                    mounted,
                    vec![own.clone()],
                    "case {case:?}: a refused update must leave the mounted layers as they were"
                );
            }
            None => {
                assert_eq!(
                    answer.status,
                    200,
                    "case {case:?}: expected the update to be served, got {} {}",
                    answer.status,
                    String::from_utf8_lossy(&answer.body)
                );
                make_activation_due(&engine);
            }
        }
    }
}
