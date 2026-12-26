// SPDX-License-Identifier: CC0-1.0

//! What `UpdateThreatModel` WRITES, and what every later read of that threat model — and
//! every job started from it afterwards — reports.
//!
//! Every call goes through the real `MultiServiceRouter` the emulator boots, as a
//! `restJson1` `POST /<OperationName>` with a JSON body signed for the `securityagent`
//! signing name; the harness is `crate::support`. So nothing in this file can pass against a
//! handler that answers a canned body: a value must come back out of the shared store
//! through a read before a case counts.
//!
//! The rules this suite owns:
//!
//! * an update writes the members the request NAMES onto the one stored threat model and
//!   leaves the members it does not name as they were, so the update's own echo, a later
//!   `BatchGetThreatModels` and a job started afterwards all report the updated
//!   configuration;
//! * an update the service cannot accept is refused by the rules the create applies (the
//!   service's title rule among them) and stores nothing.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{array, assets_as_reported, call, member, ok};

/// The IAM roles the agent space of this suite associates with itself, so an update may
/// point a threat model at either of them.
const LISTED_ROLE: &str = "arn:aws:iam::000000000000:role/SecurityAgentThreatModelUpdate";
/// See [`LISTED_ROLE`].
const OTHER_LISTED_ROLE: &str = "arn:aws:iam::000000000000:role/SecurityAgentThreatModelReview";

/// The members `UpdateThreatModelOutput` and `ThreatModel` share, which an update's echo and
/// a later read must therefore agree on
/// (`smithy_query(query="shape",shape="ThreatModel",
/// model_path="services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json")`),
/// plus the two the recorded wire carries on both. `assets` is checked beside this list
/// rather than inside it, because a response reports the asset bag PROJECTED (see
/// [`assets_as_reported`]) rather than as the request spelled it.
const SHARED_MEMBERS: [&str; 10] = [
    "threatModelId",
    "agentSpaceId",
    "title",
    "description",
    "scopeDocs",
    "serviceRole",
    "logConfig",
    "createdAt",
    "ownerId",
    "agentInstanceId",
];

/// An agent space listing both roles of this suite, as the id of the record it minted.
async fn create_agent_space(router: &MultiServiceRouter, name: &str) -> String {
    let created = ok(
        router,
        "CreateAgentSpace",
        &json!({
            "name": name,
            "awsResources": {"iamRoles": [LISTED_ROLE, OTHER_LISTED_ROLE]},
        }),
        "seed",
    )
    .await;
    member(&created, "agentSpaceId").expect("CreateAgentSpace returned an agentSpaceId")
}

/// The threat model every row of a case starts from: a configuration carrying each member an
/// update may rewrite.
fn threat_model_request(agent_space_id: &str, title: &str) -> Value {
    json!({
        "agentSpaceId": agent_space_id,
        "title": title,
        "description": "the configuration as it was created",
        "serviceRole": LISTED_ROLE,
        "logConfig": {"logGroup": "/custom/securityagent/created"},
        "assets": {"sourceCode": [{"s3Location": "s3://sec-agent/created.zip"}]},
        "scopeDocs": [{
            "purpose": "architecture overview",
            "location": {"bucket": "sec-agent", "key": "design/created.md"},
        }],
    })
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

/// RULE: an update PERSISTS — every member the request names is written onto the one stored
/// threat model, every member it does not name is left as it was, and the update's echo, a
/// later read and a job started afterwards all report that one record.
#[tokio::test]
async fn an_update_persists_to_the_stored_threat_model() {
    let router = crate::support::emulator();
    let agent_space_id = create_agent_space(&router, "threat-model-update").await;

    // The rows differ along which members the update rewrites: the identity members, the
    // configuration members, one member alone, and an update that names none of them.
    let rows: Vec<(&str, Value)> = vec![
        (
            "a new title and description",
            json!({"title": "renamed-threat-model", "description": "re-scoped"}),
        ),
        (
            "a new title alone",
            json!({"title": "renamed-again"}),
        ),
        (
            "new inputs to analyse",
            json!({
                // A write that supplies documents names the role the agent reads them under
                // (`tests/all/threat_model_documents_need_a_service_role.rs` owns that rule),
                // so an update that rewrites the scoped documents names it too.
                "serviceRole": LISTED_ROLE,
                "assets": {
                    "sourceCode": [{"s3Location": "s3://sec-agent/updated.zip"}],
                    "integratedRepositories": [{
                        "integrationId": "int-2",
                        "providerResourceId": "repo-9",
                        "branch": "release",
                    }],
                },
                "scopeDocs": [{
                    "purpose": "data flow",
                    "location": {"bucket": "sec-agent", "key": "flows/updated.md"},
                }],
            }),
        ),
        (
            "a new role and log destination",
            json!({
                "serviceRole": OTHER_LISTED_ROLE,
                "logConfig": {"logGroup": "/custom/securityagent/updated", "logStream": "run"},
            }),
        ),
        (
            "an update that names no member to rewrite",
            json!({}),
        ),
    ];

    for (case, changes) in rows {
        let created = ok(
            &router,
            "CreateThreatModel",
            &threat_model_request(&agent_space_id, "created-threat-model"),
            case,
        )
        .await;
        let threat_model_id = member(&created, "threatModelId").expect("a threatModelId");

        let mut request = changes.clone();
        let body = request.as_object_mut().expect("an update request object");
        body.insert("agentSpaceId".to_string(), json!(agent_space_id));
        body.insert("threatModelId".to_string(), json!(threat_model_id));
        let updated = ok(&router, "UpdateThreatModel", &request, case).await;

        // Every member the request named carries its new value, and every member it did not
        // name carries the one the create left.
        for name in SHARED_MEMBERS {
            let expected = changes
                .get(name)
                .or_else(|| created.get(name))
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the create answered no {name}: {created}")
                });
            assert_eq!(
                updated.get(name),
                Some(expected),
                "case {case:?}: expected the update to answer {name} as {expected}, got \
                 {updated}"
            );
        }
        // The asset bag the update leaves in effect, reported with every one of its lists
        // present: the bag the request named, or the one the create left when it named none.
        let expected_assets = match changes.get("assets") {
            Some(assets) => assets_as_reported(Some(assets)),
            None => created
                .get("assets")
                .cloned()
                .unwrap_or_else(|| panic!("case {case:?}: the create answered no assets")),
        };
        assert_eq!(
            updated.get("assets"),
            Some(&expected_assets),
            "case {case:?}: expected the update to answer assets as {expected_assets}, got \
             {updated}"
        );
        // The record was written, so it says when: `updatedAt` moves, `createdAt` does not.
        assert_eq!(
            updated.get("createdAt"),
            created.get("createdAt"),
            "case {case:?}: expected the update to leave the created instant, got {updated}"
        );
        assert!(
            updated.get("updatedAt").is_some(),
            "case {case:?}: expected the update to report when it wrote, got {updated}"
        );

        // The read of the store answers the SAME record the update echoed, member for
        // member: the update went to the one stored threat model rather than to a copy.
        let stored = read_threat_model(&router, &agent_space_id, &threat_model_id, case).await;
        for name in SHARED_MEMBERS.iter().chain(["assets"].iter()) {
            assert_eq!(
                stored.get(name),
                updated.get(name),
                "case {case:?}: expected the read to report the updated {name}, got {stored}"
            );
        }

        // And a job started AFTER the update runs the updated configuration: its title is the
        // one the update wrote, never the one the create left.
        let started = ok(
            &router,
            "StartThreatModelJob",
            &json!({"agentSpaceId": agent_space_id, "threatModelId": threat_model_id}),
            case,
        )
        .await;
        assert_eq!(
            member(&started, "title"),
            member(&updated, "title"),
            "case {case:?}: expected the job to run under the updated title, got {started}"
        );
        let job_id = member(&started, "threatModelJobId").expect("a threatModelJobId");
        let payload = ok(
            &router,
            "BatchGetThreatModelJobs",
            &json!({"agentSpaceId": agent_space_id, "threatModelJobIds": [job_id]}),
            case,
        )
        .await;
        let job = array(&payload, "threatModelJobs", case)
            .first()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the job must read back: {payload}"));
        assert_eq!(
            member(&job, "title"),
            member(&updated, "title"),
            "case {case:?}: expected the job record to carry the updated title, got {job}"
        );
        assert_eq!(
            member(&job, "serviceRole"),
            member(&updated, "serviceRole"),
            "case {case:?}: expected the job record to carry the updated role, got {job}"
        );
        assert_eq!(
            job.get("log"),
            updated.get("logConfig"),
            "case {case:?}: expected the job record to log where the update says, got {job}"
        );
        assert_eq!(
            job.get("scopeDocs"),
            updated.get("scopeDocs"),
            "case {case:?}: expected the job record to carry the updated scoped documents, \
             got {job}"
        );
    }
}

/// RULE: an update the service cannot accept is refused with the service's own error and
/// writes NOTHING — the stored threat model is left exactly as the create answered it.
#[tokio::test]
async fn a_refused_update_writes_nothing() {
    let router = crate::support::emulator();
    let here = create_agent_space(&router, "threat-model-update-refusals").await;
    let elsewhere = create_agent_space(&router, "threat-model-update-elsewhere").await;
    let created = ok(
        &router,
        "CreateThreatModel",
        &threat_model_request(&here, "untouched-threat-model"),
        "seed",
    )
    .await;
    let threat_model_id = member(&created, "threatModelId").expect("a threatModelId");

    // The rows differ along which member is at fault and how: an id that resolves to
    // nothing, an id that never could, a value the create's own rules refuse, and a
    // configuration that would leave nothing to analyse.
    let rows: Vec<(&str, Value, u16, &str)> = vec![
        (
            "a threat model nothing created",
            json!({
                "agentSpaceId": here,
                "threatModelId": "tm-00000000-0000-4000-8000-000000000000",
                "title": "never-written",
            }),
            404,
            "ResourceNotFoundException",
        ),
        (
            "a threat model of another agent space",
            json!({
                "agentSpaceId": elsewhere,
                "threatModelId": threat_model_id,
                "title": "never-written",
            }),
            404,
            "ResourceNotFoundException",
        ),
        (
            "an agent space nothing created",
            json!({
                "agentSpaceId": "as-00000000-0000-4000-8000-000000000000",
                "threatModelId": threat_model_id,
                "title": "never-written",
            }),
            404,
            "ResourceNotFoundException",
        ),
        (
            "an update whose threat model id is empty",
            json!({"agentSpaceId": here, "threatModelId": "", "title": "never-written"}),
            400,
            "ValidationException",
        ),
        (
            "an update whose agent space id is empty",
            json!({"agentSpaceId": "", "threatModelId": threat_model_id}),
            400,
            "ValidationException",
        ),
        (
            "a title that is only whitespace",
            json!({
                "agentSpaceId": here,
                "threatModelId": threat_model_id,
                "title": "   ",
            }),
            400,
            "ValidationException",
        ),
        (
            "a title that opens with a hyphen",
            json!({
                "agentSpaceId": here,
                "threatModelId": threat_model_id,
                "title": "-renamed",
            }),
            400,
            "ValidationException",
        ),
        (
            "a title carrying a character the rule does not accept",
            json!({
                "agentSpaceId": here,
                "threatModelId": threat_model_id,
                "title": "renamed model",
            }),
            400,
            "ValidationException",
        ),
        (
            "a service role the agent space does not list",
            json!({
                "agentSpaceId": here,
                "threatModelId": threat_model_id,
                "serviceRole": "arn:aws:iam::000000000000:role/NotListed",
            }),
            400,
            "ValidationException",
        ),
        (
            "an update that would leave nothing to analyse",
            json!({
                "agentSpaceId": here,
                "threatModelId": threat_model_id,
                "assets": {"endpoints": [{"uri": "https://example.test/"}]},
                "scopeDocs": [],
            }),
            400,
            "ValidationException",
        ),
    ];

    for (case, request, status, code) in rows {
        let answer = call(&router, "UpdateThreatModel", &request).await;
        assert_eq!(
            answer.status, status,
            "case {case:?}: expected {status} from UpdateThreatModel, got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        assert_eq!(
            answer.error_code, code,
            "case {case:?}: expected {code}, got {} with {}",
            answer.error_code, answer.body
        );
        assert!(
            member(&answer.body, "message").is_some_and(|message| !message.trim().is_empty()),
            "case {case:?}: expected the refusal to say what was wrong, got {}",
            answer.body
        );
        // Nothing the refusal named was written: the stored record still reads back exactly
        // as the create answered it.
        let stored = read_threat_model(&router, &here, &threat_model_id, case).await;
        for name in SHARED_MEMBERS.iter().chain(["assets"].iter()) {
            assert_eq!(
                stored.get(name),
                created.get(name),
                "case {case:?}: expected a refused update to leave {name} as it was, got \
                 {stored}"
            );
        }
    }
}
