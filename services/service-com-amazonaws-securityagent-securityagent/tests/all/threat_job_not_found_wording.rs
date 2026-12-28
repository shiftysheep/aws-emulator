// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS a 404 for a job it cannot resolve, end to end over the wire: the
//! sentence depends on the RESOURCE CLASS the request addressed, which is the one the member
//! it carried names.
//!
//! Every call goes through the real `MultiServiceRouter` the emulator boots (the harness is
//! `crate::support`), so a message asserted here is the one a client reads off the wire.
//!
//! The rules this suite owns:
//!
//! * an operation that addresses a job through `threatJobId` and resolves none refuses with
//!   `ResourceNotFoundException` (HTTP 404) stating the THREAT JOB class's own sentence,
//!   whose whole text is fixed — it echoes neither the id nor the member the request carried;
//! * an operation that addresses a job through `threatModelJobId` keeps the THREAT MODEL JOB
//!   class's own sentence, so the two classes are not conflated.
//!
//! Each case asserts its rule over a TABLE: the rows differ along the SHAPE of the id that
//! resolves to nothing (an id of the class nothing minted, an id of a job of another agent
//! space, an id of another resource class entirely, an id carrying no class prefix, a near
//! miss of a stored id) and along the operation that is asked to resolve it, both of which
//! the rule generalises over.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{call, emulator, member, ok};

/// The IAM role the agent spaces of this suite list, and so the role a threat model created
/// in one may run as.
const LISTED_ROLE: &str = "arn:aws:iam::000000000000:role/SecurityAgentThreatModel";

/// The sentence a refusal of a job addressed as a THREAT job (`threatJobId`) states.
///
/// Source: the recorded 404 for a `CreateThreat` naming a threat job that resolves to
/// nothing. Written out here, independently of the constant the handlers report it from, so
/// the expectation is this suite's rather than the implementation's.
const THREAT_JOB_NOT_FOUND: &str = "Threat job not found";

/// The sentence a refusal of a job addressed as a THREAT MODEL job (`threatModelJobId`)
/// states — the other class's, and so NOT [`THREAT_JOB_NOT_FOUND`]. Written out here for the
/// same reason.
const THREAT_MODEL_JOB_NOT_FOUND: &str = "Threat model job not found";

/// The operations that address a job through `threatJobId` and have to resolve it
/// (`smithy_query(query="operation",operation="CreateThreat,ListThreats")` — both declare
/// `agentSpaceId` and `threatJobId` as their required members).
const THREAT_JOB_OPERATIONS: [&str; 2] = ["CreateThreat", "ListThreats"];

/// `CreateAgentSpace` listing [`LISTED_ROLE`], as the id of the record it minted.
async fn create_agent_space(router: &MultiServiceRouter, name: &str, case: &str) -> String {
    let created = ok(
        router,
        "CreateAgentSpace",
        &json!({"name": name, "awsResources": {"iamRoles": [LISTED_ROLE]}}),
        case,
    )
    .await;
    member(&created, "agentSpaceId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateAgentSpace returned no agentSpaceId"))
}

/// A threat model in `agent_space_id`, started, as the `(threatModelId, threatModelJobId)`
/// pair those two calls minted: a job that DOES resolve, and the id of the model it runs.
async fn start_job(
    router: &MultiServiceRouter,
    agent_space_id: &str,
    title: &str,
    case: &str,
) -> (String, String) {
    let model = ok(
        router,
        "CreateThreatModel",
        &json!({
            "agentSpaceId": agent_space_id,
            "title": title,
            "serviceRole": LISTED_ROLE,
            "scopeDocs": [{"s3Location": "s3://sec-agent/scope.md"}],
        }),
        case,
    )
    .await;
    let threat_model_id = member(&model, "threatModelId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateThreatModel returned no threatModelId"));
    let started = ok(
        router,
        "StartThreatModelJob",
        &json!({"agentSpaceId": agent_space_id, "threatModelId": threat_model_id}),
        case,
    )
    .await;
    let job_id = member(&started, "threatModelJobId")
        .unwrap_or_else(|| panic!("case {case:?}: the start returned no threatModelJobId"));
    (threat_model_id, job_id)
}

/// `id` with its last character changed: an identifier one character away from a stored one,
/// which names no resource either.
fn near_miss(id: &str) -> String {
    let mut characters: Vec<char> = id.chars().collect();
    let last = characters
        .len()
        .checked_sub(1)
        .unwrap_or_else(|| panic!("expected a minted identifier to change a character of, got {id:?}"));
    characters[last] = if characters[last] == '0' { '1' } else { '0' };
    characters.into_iter().collect()
}

/// The refusal `operation` answers for `request`, asserted to be the 404 of the service's
/// not-found shape stating `sentence` and nothing else.
async fn assert_not_found(
    router: &MultiServiceRouter,
    operation: &str,
    request: &Value,
    sentence: &str,
    case: &str,
) {
    let answer = call(router, operation, request).await;
    assert_eq!(
        answer.status, 404,
        "case {case:?}: expected {operation} to answer HTTP 404, got {} ({}) with {}",
        answer.status, answer.error_code, answer.body
    );
    assert_eq!(
        answer.error_code, "ResourceNotFoundException",
        "case {case:?}: expected {operation} to answer ResourceNotFoundException, got {} with {}",
        answer.error_code, answer.body
    );
    assert_eq!(
        member(&answer.body, "message").as_deref(),
        Some(sentence),
        "case {case:?}: expected {operation} to state {sentence:?}, got {}",
        answer.body
    );
}

/// RULE: an operation that addresses a job through `threatJobId` and resolves none refuses
/// with HTTP 404 `ResourceNotFoundException` stating the threat job class's own fixed
/// sentence, whatever the shape of the unresolvable id and whichever operation resolved it;
/// the job that DOES resolve is served by the same operations.
#[tokio::test]
async fn an_unresolvable_threat_job_states_the_threat_job_sentence() {
    let router = emulator();
    let agent_space_id = create_agent_space(&router, "threat-job-wording", "seed").await;
    let (threat_model_id, threat_job_id) =
        start_job(&router, &agent_space_id, "threat-job-wording", "seed").await;
    let other_space_id = create_agent_space(&router, "threat-job-wording-other", "seed").await;
    let (_, other_job_id) =
        start_job(&router, &other_space_id, "threat-job-wording-other", "seed").await;

    // The rows differ along WHY the id resolves to nothing: a well-formed id of the class
    // that nothing minted, a job that exists but in another agent space, an id of another
    // resource class, an id stripped of its class prefix, and a stored id off by one
    // character.
    let unresolvable: Vec<(&str, String)> = vec![
        (
            "an id of the class nothing started",
            "tj-00000000-0000-4000-8000-000000000000".to_string(),
        ),
        ("a job of another agent space", other_job_id.clone()),
        (
            "the id of the threat model the job runs",
            threat_model_id.clone(),
        ),
        (
            "an id carrying no resource class prefix",
            threat_job_id
                .split_once('-')
                .map(|(_, body)| body.to_string())
                .unwrap_or_else(|| threat_job_id.clone()),
        ),
        ("a near miss of the job's own id", near_miss(&threat_job_id)),
    ];

    for (case, unknown_job) in &unresolvable {
        for operation in THREAT_JOB_OPERATIONS {
            assert_not_found(
                &router,
                operation,
                &json!({"agentSpaceId": agent_space_id, "threatJobId": unknown_job}),
                THREAT_JOB_NOT_FOUND,
                &format!("{case} via {operation}"),
            )
            .await;
        }
    }

    // The control: the job the start minted resolves through the very operations that
    // refused every row above, so the sentence is about the id and not about the path.
    for operation in THREAT_JOB_OPERATIONS {
        ok(
            &router,
            operation,
            &json!({"agentSpaceId": agent_space_id, "threatJobId": threat_job_id}),
            &format!("the started job via {operation}"),
        )
        .await;
    }
}

/// RULE: the sentence names the class the REQUEST addressed, so an operation that addresses
/// a job through `threatModelJobId` keeps the threat model job class's own sentence rather
/// than the threat job one.
#[tokio::test]
async fn a_job_addressed_as_a_threat_model_job_states_its_own_sentence() {
    let router = emulator();
    let agent_space_id = create_agent_space(&router, "threat-model-job-wording", "seed").await;
    let (threat_model_id, threat_job_id) =
        start_job(&router, &agent_space_id, "threat-model-job-wording", "seed").await;
    let other_space_id = create_agent_space(&router, "threat-model-job-other", "seed").await;
    let (_, other_job_id) =
        start_job(&router, &other_space_id, "threat-model-job-other", "seed").await;

    // The same row shapes as the threat job table, addressed through the other member.
    let unresolvable: Vec<(&str, String)> = vec![
        (
            "an id of the class nothing started",
            "tj-00000000-0000-4000-8000-000000000000".to_string(),
        ),
        ("a job of another agent space", other_job_id),
        ("the id of the threat model the job runs", threat_model_id),
        ("a near miss of the job's own id", near_miss(&threat_job_id)),
    ];

    for (case, unknown_job) in &unresolvable {
        assert_not_found(
            &router,
            "StopThreatModelJob",
            &json!({"agentSpaceId": agent_space_id, "threatModelJobId": unknown_job}),
            THREAT_MODEL_JOB_NOT_FOUND,
            case,
        )
        .await;
    }
}
