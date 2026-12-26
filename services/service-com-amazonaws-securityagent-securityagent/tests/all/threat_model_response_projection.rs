// SPDX-License-Identifier: CC0-1.0

//! The ONE rule this suite owns: every response that reports a THREAT MODEL reports the same
//! projection of the stored record — the account that owns it, the agent instance it is bound
//! to, its asset bag with every list present, and each scoped document resolved to where it
//! lives and to what it is there for.
//!
//! `ownerId`, `agentInstanceId`, the `assets` lists `excludePaths`/`allowedDomains` and the
//! `purpose` of a document are RECORDED, not modelled: none of them is declared by
//! `CreateThreatModelOutput`, `UpdateThreatModelOutput`, `ThreatModel`, `Assets` or
//! `DocumentInfo` (`smithy_query(query="shape",shape="ThreatModel,Assets,DocumentInfo",
//! model_path="services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json")`),
//! and the recorded wire carries every one of them on the create echo, on the update echo and
//! on each entry of the batch read. A client that iterates `assets.documents` or reads the
//! owning account off any of the three therefore gets a list and a value rather than a null.
//!
//! Every call goes through the real `MultiServiceRouter` the emulator boots, as a `restJson1`
//! `POST /<OperationName>`; the harness is `crate::support`. The owning account is read back
//! out of the store — off the agent space the threat model lives in — rather than spelled out
//! here, so no case can pass against a handler that writes a literal account into a response.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{
    array, assets_as_reported, member, ok, threat_model_title, REPORTED_ASSET_LISTS,
    SCOPE_DOCUMENT_PURPOSE_DEFAULT,
};

/// The IAM role the agent space of this suite associates with itself, and so the role a
/// threat model created in it may run as.
const LISTED_ROLE: &str = "arn:aws:iam::000000000000:role/SecurityAgentProjection";

/// The configurations this suite drives, as `(case, extras)`: the rows differ along which
/// asset lists the configuration names, whether those lists carry entries, how many scoped
/// documents it names and whether each one states a purpose of its own.
fn configuration_rows() -> Vec<(&'static str, Value)> {
    vec![
        (
            "a configuration naming one analysable list alone",
            json!({"assets": {"sourceCode": [{"s3Location": "s3://sec-agent/service.zip"}]}}),
        ),
        (
            "an empty asset bag beside one scoped document",
            json!({
                "assets": {},
                "scopeDocs": [{"s3Location": "s3://sec-agent/scope.md"}],
            }),
        ),
        (
            "documents beside the role that reads them",
            json!({
                "assets": {
                    "documents": [
                        {"s3Location": "s3://sec-agent/design.pdf"},
                        {"artifactId": "art-4"},
                    ],
                    "sourceCode": [{"s3Location": "s3://sec-agent/service.zip"}],
                },
            }),
        ),
        (
            "every asset list at once",
            json!({
                "assets": {
                    "endpoints": [{"uri": "https://example.test/api"}],
                    "actors": [{"identifier": "service-user"}],
                    "documents": [{"s3Location": "s3://sec-agent/threats.md"}],
                    "sourceCode": [{"s3Location": "s3://sec-agent/service.zip"}],
                    "integratedRepositories": [
                        {"integrationId": "int-2", "providerResourceId": "repo-9"},
                    ],
                    "trustedCaCertificates": [
                        {"source": {"s3Location": "s3://sec-agent/ca.pem"}},
                    ],
                    "clientCertificates": [{
                        "name": "mtls",
                        "secretArn": "arn:aws:secretsmanager:us-east-1:000000000000:secret:mtls",
                        "origins": ["https://example.test"],
                    }],
                },
            }),
        ),
        (
            "scoped documents, one of which states its purpose",
            json!({
                "assets": {},
                "scopeDocs": [
                    {"s3Location": "s3://sec-agent/flows.md", "purpose": "data flow"},
                    {"s3Location": "s3://sec-agent/designs/overview.md"},
                    {"artifactId": "art-9"},
                ],
            }),
        ),
    ]
}

/// RULE: the create echo, the update echo and each entry of the batch read are ONE projection
/// of one stored record — so all three carry the owning account, the bound agent instance,
/// every asset list and the resolved scoped documents, and they agree member for member.
#[tokio::test]
async fn every_threat_model_response_reports_the_same_projection() {
    let router = crate::support::emulator();
    let agent_space = create_agent_space(&router, "threat-model-projection").await;

    for (case, extras) in configuration_rows() {
        let mut request = extras.clone();
        request["agentSpaceId"] = json!(agent_space.agent_space_id);
        request["title"] = json!(threat_model_title(&format!("projection {case}")));
        request["serviceRole"] = json!(LISTED_ROLE);

        let created = ok(&router, "CreateThreatModel", &request, case).await;
        let threat_model_id = member(&created, "threatModelId")
            .unwrap_or_else(|| panic!("case {case:?}: the create returned no threatModelId"));

        // An update that rewrites nothing of the configuration still answers the same
        // projection, so the three responses can be compared member for member.
        let updated = ok(
            &router,
            "UpdateThreatModel",
            &json!({
                "agentSpaceId": agent_space.agent_space_id,
                "threatModelId": threat_model_id,
            }),
            case,
        )
        .await;
        let read = read_threat_model(&router, &agent_space.agent_space_id, &threat_model_id, case)
            .await;

        for (source, answered) in [
            ("the create echo", &created),
            ("the update echo", &updated),
            ("the batch read", &read),
        ] {
            let case = &format!("{case}: {source}");
            // The account that owns the threat model is the one that owns the agent space it
            // lives in, read back off that space rather than spelled out here.
            assert_eq!(
                member(answered, "ownerId").as_deref(),
                Some(agent_space.owner_id.as_str()),
                "case {case:?}: expected the owning account {}, got {answered}",
                agent_space.owner_id
            );
            // The agent INSTANCE a threat model is bound to is the agent space that holds it:
            // the service's own name for an agent space is an agent instance, and a read of
            // the space answers the same id under `id`.
            assert_eq!(
                member(answered, "agentInstanceId").as_deref(),
                Some(agent_space.agent_space_id.as_str()),
                "case {case:?}: expected the bound agent instance {}, got {answered}",
                agent_space.agent_space_id
            );
            // Every list of the asset bag is PRESENT, carrying the entries the configuration
            // named and nothing where it named none.
            let expected = assets_as_reported(extras.get("assets"));
            assert_eq!(
                answered.get("assets"),
                Some(&expected),
                "case {case:?}: expected the asset bag {expected}, got {answered}"
            );
            for list in REPORTED_ASSET_LISTS {
                assert!(
                    answered
                        .pointer(&format!("/assets/{list}"))
                        .is_some_and(Value::is_array),
                    "case {case:?}: expected assets.{list} to be an array, got {answered}"
                );
            }
            // Every scoped document states what it is there for: the purpose the request
            // supplied, or the service's own default where it supplied none.
            let supplied = extras
                .get("scopeDocs")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let reported = array(answered, "scopeDocs", case);
            assert_eq!(
                reported.len(),
                supplied.len(),
                "case {case:?}: expected {} scoped documents, got {answered}",
                supplied.len()
            );
            for (index, document) in reported.iter().enumerate() {
                let expected_purpose = supplied[index]
                    .get("purpose")
                    .and_then(Value::as_str)
                    .unwrap_or(SCOPE_DOCUMENT_PURPOSE_DEFAULT);
                assert_eq!(
                    member(document, "purpose").as_deref(),
                    Some(expected_purpose),
                    "case {case:?}: expected scopeDocs[{index}] to state the purpose \
                     {expected_purpose:?}, got {document}"
                );
            }
        }

        // The three answers are the one record: every member one of them reports, the others
        // report identically — apart from `updatedAt`, which the update moved.
        for name in ["ownerId", "agentInstanceId", "assets", "scopeDocs"] {
            assert_eq!(
                created.get(name),
                updated.get(name),
                "case {case:?}: expected the update to echo the created {name}, got {updated}"
            );
            assert_eq!(
                created.get(name),
                read.get(name),
                "case {case:?}: expected the read to report the created {name}, got {read}"
            );
        }
    }
}

/// RULE: a job started from a threat model reports its scoped documents the same way — each
/// one resolved and stating what it is there for — so a client round-tripping a job's scope
/// documents never loses the purpose it was given.
#[tokio::test]
async fn a_job_reports_the_purpose_of_every_scoped_document() {
    let router = crate::support::emulator();
    let agent_space = create_agent_space(&router, "threat-model-job-projection").await;

    // The rows differ along whether each scoped document states a purpose of its own and the
    // descriptor it arrives under.
    let rows: Vec<(&str, Value)> = vec![
        (
            "a scoped document stating no purpose",
            json!([{"s3Location": "s3://sec-agent/scope.md"}]),
        ),
        (
            "a scoped document stating its purpose",
            json!([{"artifactId": "art-2", "purpose": "threat library"}]),
        ),
        (
            "scoped documents mixing both",
            json!([
                {"s3Location": "s3://sec-agent/flows.md", "purpose": "data flow"},
                {"s3Location": "s3://sec-agent/scope.md"},
                {"artifactId": "art-3"},
            ]),
        ),
    ];

    for (case, scope_docs) in rows {
        let created = ok(
            &router,
            "CreateThreatModel",
            &json!({
                "agentSpaceId": agent_space.agent_space_id,
                "title": threat_model_title(&format!("job purpose {case}")),
                "serviceRole": LISTED_ROLE,
                "scopeDocs": scope_docs.clone(),
            }),
            case,
        )
        .await;
        let threat_model_id = member(&created, "threatModelId").expect("a threatModelId");

        let started = ok(
            &router,
            "StartThreatModelJob",
            &json!({
                "agentSpaceId": agent_space.agent_space_id,
                "threatModelId": threat_model_id,
            }),
            case,
        )
        .await;
        let job_id = member(&started, "threatModelJobId").expect("a threatModelJobId");
        let payload = ok(
            &router,
            "BatchGetThreatModelJobs",
            &json!({
                "agentSpaceId": agent_space.agent_space_id,
                "threatModelJobIds": [job_id],
            }),
            case,
        )
        .await;
        let job = array(&payload, "threatModelJobs", case)
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the job must read back: {payload}"));

        // The job's scoped documents are the threat model's, reported the same way: purpose
        // for purpose, entry for entry.
        assert_eq!(
            job.get("scopeDocs"),
            created.get("scopeDocs"),
            "case {case:?}: expected the job to carry the threat model's scoped documents, \
             got {job}"
        );
        let supplied = scope_docs.as_array().expect("a scoped document list");
        for (index, document) in array(&job, "scopeDocs", case).iter().enumerate() {
            let expected_purpose = supplied[index]
                .get("purpose")
                .and_then(Value::as_str)
                .unwrap_or(SCOPE_DOCUMENT_PURPOSE_DEFAULT);
            assert_eq!(
                member(document, "purpose").as_deref(),
                Some(expected_purpose),
                "case {case:?}: expected the job's scopeDocs[{index}] to state the purpose \
                 {expected_purpose:?}, got {document}"
            );
        }
    }
}

/// The agent space this suite's threat models live in: its id and the account a read of that
/// space reports as its owner.
struct AgentSpace {
    agent_space_id: String,
    owner_id: String,
}

/// An agent space listing this suite's role, with the owning account read back off the
/// stored record of that space.
async fn create_agent_space(router: &MultiServiceRouter, name: &str) -> AgentSpace {
    let created = ok(
        router,
        "CreateAgentSpace",
        &json!({"name": name, "awsResources": {"iamRoles": [LISTED_ROLE]}}),
        "seed",
    )
    .await;
    let agent_space_id =
        member(&created, "agentSpaceId").expect("CreateAgentSpace returned an agentSpaceId");
    let owner_id = member(&created, "ownerId").expect("CreateAgentSpace returned an ownerId");
    AgentSpace {
        agent_space_id,
        owner_id,
    }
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
