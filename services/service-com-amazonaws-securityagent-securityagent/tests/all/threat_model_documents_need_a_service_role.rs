// SPDX-License-Identifier: CC0-1.0

//! The ONE rule this suite owns: a write of a threat model that supplies DOCUMENTS supplies
//! the IAM service role beside them, in the same request.
//!
//! The agent reads a customer's documents by assuming the role the request names ("ARN of an
//! IAM role that the service can assume to access customer resources", source: the
//! `ServiceRole` shape), so `CreateThreatModel` declares `serviceRole` `@required` beside its
//! optional `assets`, and `UpdateThreatModel` — whose `serviceRole` is optional — refuses an
//! update whose assets carry documents while the request names no role
//! (`smithy_query(query="operation",operation="CreateThreatModel,UpdateThreatModel",
//! model_path="services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json")`).
//! The refusal is the service's `ValidationException` (HTTP 400) stating the rule, and it
//! writes NOTHING: the stored threat model reads back exactly as it was.
//!
//! Every call goes through the real `MultiServiceRouter` the emulator boots, as a `restJson1`
//! `POST /<OperationName>`; the harness is `crate::support`. So no case here can pass against
//! a handler that answers a canned body: every verdict is read back out of the shared store.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{array, call, member, ok, threat_model_title};

/// The IAM role the agent space of this suite associates with itself
/// (`AWSResources$iamRoles`), and so the role a threat model created in it may run as.
const LISTED_ROLE: &str = "arn:aws:iam::000000000000:role/SecurityAgentDocumentReader";

/// The sentence the service states when a write supplies documents and names no role.
///
/// RECORDED, not modelled: wholly FIXED text — it names no member, no id and no value the
/// caller sent, so every request that breaks the rule is refused with this one sentence.
const SERVICE_ROLE_REQUIRED: &str = "Service role is required when documents are provided";

/// An agent space listing the role of this suite, as the id of the record it minted.
async fn create_agent_space(router: &MultiServiceRouter, name: &str) -> String {
    let created = ok(
        router,
        "CreateAgentSpace",
        &json!({"name": name, "awsResources": {"iamRoles": [LISTED_ROLE]}}),
        "seed",
    )
    .await;
    member(&created, "agentSpaceId").expect("CreateAgentSpace returned an agentSpaceId")
}

/// A threat model carrying no document at all, as the id of the record it minted: the
/// configuration every update row of this suite starts from.
async fn seed_threat_model(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    case: &str,
) -> String {
    let created = ok(
        router,
        "CreateThreatModel",
        &json!({
            "agentSpaceId": agent_space_id,
            "title": threat_model_title(&format!("documents {case}")),
            "serviceRole": LISTED_ROLE,
            "assets": {"sourceCode": [{"s3Location": "s3://sec-agent/service.zip"}]},
        }),
        case,
    )
    .await;
    member(&created, "threatModelId").expect("CreateThreatModel returned a threatModelId")
}

/// The one threat model `threat_model_id` names, as `BatchGetThreatModels` reports it.
async fn read_threat_model(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    threat_model_id: &str,
    case: &str,
) -> Value {
    let payload = ok(
        router,
        "BatchGetThreatModels",
        &json!({"agentSpaceId": agent_space_id, "threatModelIds": [threat_model_id]}),
        case,
    )
    .await;
    array(&payload, "threatModels", case)
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the threat model {threat_model_id} must read back"))
}

/// The document descriptors an entry of `assets.documents` may take, by the members
/// `DocumentInfo` declares (`smithy_query(query="shape",shape="DocumentInfo")`): an S3
/// object, an artifact of the agent space, and a document of an integrated provider.
fn document_descriptors() -> Vec<(&'static str, Value)> {
    vec![
        (
            "an S3 document",
            json!({"s3Location": "s3://sec-agent/design.pdf"}),
        ),
        ("an artifact document", json!({"artifactId": "art-11"})),
        (
            "an integrated document",
            json!({"integratedDocument": {"integrationId": "int-3", "resourceId": "page-7"}}),
        ),
    ]
}

/// RULE: an update that supplies documents — under the asset bag or as scoped documents —
/// while the request names no `serviceRole` is refused with the service's
/// `ValidationException` (HTTP 400) and that one sentence, and writes nothing.
#[tokio::test]
async fn an_update_supplying_documents_without_a_service_role_is_refused() {
    let (router, agent_space_id) = emulator_for("threat-model-documents-refused").await;

    // The rows differ along WHICH list of documents the request supplies, the descriptor each
    // document carries, how many it supplies, and what else it supplies beside them.
    let mut rows: Vec<(String, Value)> = Vec::new();
    for (case, descriptor) in document_descriptors() {
        rows.push((
            format!("{case} under the asset bag"),
            json!({
                "assets": {
                    "documents": [descriptor.clone()],
                    "sourceCode": [{"s3Location": "s3://sec-agent/service.zip"}],
                },
            }),
        ));
        rows.push((
            format!("{case} as a scoped document"),
            json!({"scopeDocs": [descriptor.clone()]}),
        ));
    }
    let every_descriptor: Vec<Value> = document_descriptors()
        .into_iter()
        .map(|(_, descriptor)| descriptor)
        .collect();
    rows.push((
        "every descriptor at once".to_string(),
        json!({
            "assets": {
                "documents": every_descriptor.clone(),
                "integratedRepositories": [
                    {"integrationId": "int-2", "providerResourceId": "repo-9"},
                ],
            },
        }),
    ));
    rows.push((
        "documents under both lists".to_string(),
        json!({
            "assets": {"documents": [{"s3Location": "s3://sec-agent/design.pdf"}]},
            "scopeDocs": every_descriptor,
        }),
    ));
    rows.push((
        "documents beside the endpoints they describe".to_string(),
        json!({
            "assets": {
                "documents": [{"s3Location": "s3://sec-agent/threats.md"}],
                "endpoints": [{"uri": "https://example.test/api"}],
                "sourceCode": [{"s3Location": "s3://sec-agent/service.zip"}],
            },
        }),
    ));

    for (case, changes) in rows {
        let case = case.as_str();
        let threat_model_id = seed_threat_model(&router, &agent_space_id, case).await;
        let before = read_threat_model(&router, &agent_space_id, &threat_model_id, case).await;

        let mut request = changes.clone();
        let body = request.as_object_mut().expect("an update request object");
        body.insert("agentSpaceId".to_string(), json!(agent_space_id));
        body.insert("threatModelId".to_string(), json!(threat_model_id));
        let answer = call(&router, "UpdateThreatModel", &request).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected a 400 for documents with no service role, got {} ({}) \
             with {}",
            answer.status, answer.error_code, answer.body
        );
        assert_eq!(
            answer.error_code, "ValidationException",
            "case {case:?}: expected the ValidationException error code, got {:?} with {}",
            answer.error_code, answer.body
        );
        assert_eq!(
            member(&answer.body, "message").as_deref(),
            Some(SERVICE_ROLE_REQUIRED),
            "case {case:?}: expected the refusal to state the rule, got {}",
            answer.body
        );
        // The refusal wrote nothing: the stored record reads back exactly as it was, so no
        // document the refusal named reached the store.
        let after = read_threat_model(&router, &agent_space_id, &threat_model_id, case).await;
        assert_eq!(
            after, before,
            "case {case:?}: expected a refused update to leave the stored threat model \
             untouched, got {after}"
        );
    }
}

/// RULE: the same write IS accepted once the role is named beside the documents — and a
/// request that supplies no document needs no role of its own at all, because the one the
/// create stored still runs the analysis.
#[tokio::test]
async fn an_update_naming_the_role_beside_its_documents_is_stored() {
    let (router, agent_space_id) = emulator_for("threat-model-documents-stored").await;

    // The rows differ along whether the update supplies documents, whether it names the role
    // beside them, and the form the documents list takes: every row here is one the service
    // accepts, so the rule refuses exactly the combination the suite's first test drives.
    let mut rows: Vec<(String, Value)> = Vec::new();
    for (case, descriptor) in document_descriptors() {
        rows.push((
            format!("{case} under the asset bag with the role beside it"),
            json!({
                "serviceRole": LISTED_ROLE,
                "assets": {"documents": [descriptor.clone()], "sourceCode": [
                    {"s3Location": "s3://sec-agent/service.zip"}
                ]},
            }),
        ));
        rows.push((
            format!("{case} as a scoped document with the role beside it"),
            json!({"serviceRole": LISTED_ROLE, "scopeDocs": [descriptor.clone()]}),
        ));
    }
    rows.push((
        "no documents and no role".to_string(),
        json!({"assets": {"sourceCode": [{"s3Location": "s3://sec-agent/other.zip"}]}}),
    ));
    rows.push((
        "an empty documents list and no role".to_string(),
        json!({
            "assets": {
                "documents": [],
                "sourceCode": [{"s3Location": "s3://sec-agent/other.zip"}],
            },
        }),
    ));
    rows.push((
        "an empty scoped document list and no role".to_string(),
        json!({
            "scopeDocs": [],
            "assets": {"sourceCode": [{"s3Location": "s3://sec-agent/other.zip"}]},
        }),
    ));
    rows.push((
        "no assets member at all and no role".to_string(),
        json!({"description": "re-scoped, nothing added"}),
    ));

    for (case, changes) in rows {
        let case = case.as_str();
        let threat_model_id = seed_threat_model(&router, &agent_space_id, case).await;

        let mut request = changes.clone();
        let body = request.as_object_mut().expect("an update request object");
        body.insert("agentSpaceId".to_string(), json!(agent_space_id));
        body.insert("threatModelId".to_string(), json!(threat_model_id));
        let updated = ok(&router, "UpdateThreatModel", &request, case).await;

        // Stored, not merely echoed: the read of the store reports the documents the update
        // supplied, under the role that is now in effect.
        let stored = read_threat_model(&router, &agent_space_id, &threat_model_id, case).await;
        let expected_documents = changes
            .pointer("/assets/documents")
            .cloned()
            .unwrap_or_else(|| json!([]));
        assert_eq!(
            stored.pointer("/assets/documents").cloned(),
            updated.pointer("/assets/documents").cloned(),
            "case {case:?}: expected the read to report the documents the update echoed, got \
             {stored}"
        );
        assert_eq!(
            stored
                .pointer("/assets/documents")
                .and_then(Value::as_array)
                .map(Vec::len),
            expected_documents.as_array().map(Vec::len),
            "case {case:?}: expected the stored documents to be the ones the update \
             supplied {expected_documents}, got {stored}"
        );
        // The scoped documents an update supplied are stored too, entry for entry.
        if let Some(supplied) = changes.get("scopeDocs").and_then(Value::as_array) {
            assert_eq!(
                stored.get("scopeDocs").and_then(Value::as_array).map(Vec::len),
                Some(supplied.len()),
                "case {case:?}: expected the stored scoped documents to be the {} the update \
                 supplied, got {stored}",
                supplied.len()
            );
        }
        assert_eq!(
            member(&stored, "serviceRole").as_deref(),
            Some(LISTED_ROLE),
            "case {case:?}: expected the stored record to run as the listed role, got {stored}"
        );
    }
}

/// RULE: the create path carries the same requirement through the model itself — `serviceRole`
/// is `@required` on `CreateThreatModel`, so a create supplying documents without one never
/// reaches the store.
#[tokio::test]
async fn a_create_supplying_documents_without_a_service_role_is_refused() {
    let (router, agent_space_id) = emulator_for("threat-model-documents-create").await;

    for (case, descriptor) in document_descriptors() {
        let answer = call(
            &router,
            "CreateThreatModel",
            &json!({
                "agentSpaceId": agent_space_id,
                "title": threat_model_title(&format!("create {case}")),
                "assets": {
                    "documents": [descriptor],
                    "sourceCode": [{"s3Location": "s3://sec-agent/service.zip"}],
                },
            }),
        )
        .await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected a 400 for a create with documents and no service role, \
             got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        assert_eq!(
            answer.error_code, "ValidationException",
            "case {case:?}: expected the ValidationException error code, got {:?} with {}",
            answer.error_code, answer.body
        );
        // Nothing was stored: the agent space holds no threat model at all.
        let listed = ok(
            &router,
            "ListThreatModels",
            &json!({"agentSpaceId": agent_space_id}),
            case,
        )
        .await;
        assert!(
            array(&listed, "threatModelSummaries", case).is_empty(),
            "case {case:?}: expected a refused create to store nothing, got {listed}"
        );
    }
}

/// A router and an agent space of `name` listing this suite's role.
async fn emulator_for(name: &str) -> (MultiServiceRouter, String) {
    let router = crate::support::emulator();
    let agent_space_id = create_agent_space(&router, name).await;
    (router, agent_space_id)
}
