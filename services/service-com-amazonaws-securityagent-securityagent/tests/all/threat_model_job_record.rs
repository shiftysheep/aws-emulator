// SPDX-License-Identifier: CC0-1.0

//! What a threat model job RECORD carries on the wire: every member of the record a start
//! left, projected by `StartThreatModelJob` and by `BatchGetThreatModelJobs` from the one
//! stored job.
//!
//! Every call goes through the real `MultiServiceRouter` the emulator boots, as a
//! `restJson1` `POST /<OperationName>` with a JSON body signed for the `securityagent`
//! signing name; the harness is `crate::support`. So nothing in this file can pass against a
//! handler that answers a canned body: a value must come back out of the shared store
//! through a read before a case counts.
//!
//! The rules this suite owns:
//!
//! * a read of a job reports EVERY member of the record — the account that owns it, the
//!   agent instance running it, the IAM role it assumes, where its logs go, and the scoped
//!   documents under the descriptor they were supplied as, each resolved to the bucket and
//!   the key the S3 object it names lives at;
//! * every COLLECTION of a job is present: one the record holds no entry in is an empty
//!   array, never an absent member;
//! * the start answers the same agent instance the read does, so a caller that starts a job
//!   can address the instance executing it without reading the threat model again.
//!
//! Each case asserts its rule over a TABLE of threat models, the rows differing along which
//! inputs the model was configured with and the descriptor each scoped document carries.

use serde_json::{json, Value};

use crate::support::{
    array, call, documents_with_locations, member, ok, scope_documents_as_reported,
};

/// The IAM role the agent spaces of this suite associate with themselves
/// (`AWSResources$iamRoles`), and so the role a threat model created in one may run as.
const LISTED_ROLE: &str = "arn:aws:iam::000000000000:role/SecurityAgentThreatModelRecord";

/// A second role the spaces list, so a row can show the job reporting the role of the model
/// it runs rather than one fixed string.
const OTHER_LISTED_ROLE: &str = "arn:aws:iam::000000000000:role/SecurityAgentThreatModelAudit";

/// Every COLLECTION a `ThreatModelJob` carries: the four the model declares
/// (`smithy_query(query="shape",shape="ThreatModelJob",
/// model_path="services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json")`)
/// and the three the recorded wire carries beside them.
const JOB_COLLECTIONS: [&str; 7] = [
    "sourceCode",
    "integratedRepositories",
    "documents",
    "scopeDocs",
    "steps",
    "executionContext",
    "documentLocations",
];

/// `CreateAgentSpace` listing both roles of this suite, as the id of the record it minted.
async fn create_agent_space(router: &smithy_server_runtime::MultiServiceRouter, name: &str) -> String {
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

/// The one job `threat_model_job_id` names, as `BatchGetThreatModelJobs` reports it.
async fn read_job(
    router: &smithy_server_runtime::MultiServiceRouter,
    agent_space_id: &str,
    threat_model_job_id: &str,
    case: &str,
) -> Value {
    let payload = ok(
        router,
        "BatchGetThreatModelJobs",
        &json!({
            "agentSpaceId": agent_space_id,
            "threatModelJobIds": [threat_model_job_id],
        }),
        case,
    )
    .await;
    array(&payload, "threatModelJobs", case)
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the job {threat_model_job_id} must read back"))
}

/// RULE: a read of a threat model job reports the WHOLE stored record — the account it
/// belongs to, the agent instance running it, the role it assumes, its log destination and
/// the inputs it analyses — and every collection of it is present, as an empty array when the
/// record holds no entry in it.
#[tokio::test]
async fn a_job_record_reports_every_member_of_the_stored_job() {
    let router = crate::support::emulator();
    let agent_space_id = create_agent_space(&router, "threat-model-job-record").await;

    // The rows differ along the inputs the threat model configures, the role it runs as, the
    // descriptor its scoped documents carry and whether it names a log destination of its
    // own.
    let rows: Vec<(&str, Value)> = vec![
        (
            "a model configured with every input a job snapshots",
            json!({
                "agentSpaceId": agent_space_id,
                "title": "fully-configured",
                "serviceRole": LISTED_ROLE,
                "logConfig": {"logGroup": "/custom/securityagent/full", "logStream": "run"},
                "assets": {
                    "documents": [{"s3Location": "s3://sec-agent/design.pdf"}],
                    "sourceCode": [{"s3Location": "s3://sec-agent/service.zip"}],
                    "integratedRepositories": [{
                        "integrationId": "int-1",
                        "providerResourceId": "repo-7",
                        "branch": "main",
                    }],
                },
                "scopeDocs": [{
                    "purpose": "architecture overview",
                    "location": {"bucket": "sec-agent", "key": "design/overview.md"},
                }],
            }),
        ),
        (
            "a model whose scoped documents mix every descriptor",
            json!({
                "agentSpaceId": agent_space_id,
                "title": "mixed-scope-documents",
                "serviceRole": OTHER_LISTED_ROLE,
                "scopeDocs": [
                    {
                        "purpose": "data flow",
                        "location": {"bucket": "sec-agent-eu", "key": "flows/payments.md"},
                    },
                    {"s3Location": "s3://sec-agent/scope.md"},
                    {"s3Location": "s3://sec-agent/designs/2026/overview.md"},
                    {"s3Location": "s3://sec-agent"},
                    {"purpose": "threat library", "artifactId": "art-9"},
                ],
            }),
        ),
        (
            "a model configured with the least the service accepts",
            json!({
                "agentSpaceId": agent_space_id,
                "title": "bare",
                "serviceRole": LISTED_ROLE,
                "assets": {},
                "scopeDocs": [{"s3Location": "s3://sec-agent/bare-scope.md"}],
            }),
        ),
        (
            "a model configured with source code and no scoped document",
            json!({
                "agentSpaceId": agent_space_id,
                "title": "source-only",
                "serviceRole": OTHER_LISTED_ROLE,
                "assets": {"sourceCode": [{"s3Location": "s3://sec-agent/only.zip"}]},
            }),
        ),
    ];

    for (case, request) in rows {
        let created = ok(&router, "CreateThreatModel", &request, case).await;
        let threat_model_id =
            member(&created, "threatModelId").expect("CreateThreatModel returned a threatModelId");

        let started = ok(
            &router,
            "StartThreatModelJob",
            &json!({"agentSpaceId": agent_space_id, "threatModelId": threat_model_id}),
            case,
        )
        .await;
        let job_id =
            member(&started, "threatModelJobId").expect("the start returned a threatModelJobId");
        let job = read_job(&router, &agent_space_id, &job_id, case).await;

        // The account the job belongs to: the one every record of this emulator belongs to,
        // never a value out of the request.
        assert_eq!(
            member(&job, "ownerId").as_deref(),
            Some(engine::emulator_account_id()),
            "case {case:?}: expected the job to report the owning account, got {job}"
        );
        // The agent INSTANCE executing the job is the instance of the job's agent space, and
        // the start names the same one the read does.
        assert_eq!(
            member(&job, "agentInstanceId").as_deref(),
            Some(agent_space_id.as_str()),
            "case {case:?}: expected the job to report its agent space's instance, got {job}"
        );
        assert_eq!(
            member(&started, "agentInstanceId"),
            member(&job, "agentInstanceId"),
            "case {case:?}: expected the start and the read to name one agent instance, got \
             {started} and {job}"
        );
        // The role the analysis assumes and the destination its logs go to are the threat
        // model's own, as the create answered them.
        assert_eq!(
            member(&job, "serviceRole"),
            member(&created, "serviceRole"),
            "case {case:?}: expected the job to run as the threat model's role, got {job}"
        );
        assert_eq!(
            job.get("log"),
            created.get("logConfig"),
            "case {case:?}: expected the job to log where the threat model does, got {job}"
        );
        // Every collection is PRESENT, so a client iterates it rather than guarding it.
        for name in JOB_COLLECTIONS {
            array(&job, name, case);
        }
        // The scoped documents come back under the descriptor they were supplied as, each
        // resolved to where it lives and carrying what it is there for: the purpose the
        // request carried — or the service's own default where it carried none — and the
        // bucket and key of the S3 object its location names, entry for entry.
        let supplied = scope_documents_as_reported(
            &request.get("scopeDocs").cloned().unwrap_or(json!([])),
        );
        assert_eq!(
            job.get("scopeDocs"),
            Some(&supplied),
            "case {case:?}: expected the job to carry the scoped documents as supplied, got \
             {job}"
        );
        // And the inputs the analysis reads are the model's, each under the job's own member.
        let assets = request.get("assets").cloned().unwrap_or(json!({}));
        for (job_member, asset_member) in [
            ("sourceCode", "sourceCode"),
            ("integratedRepositories", "integratedRepositories"),
            ("documents", "documents"),
        ] {
            let configured = assets.get(asset_member).cloned().unwrap_or(json!([]));
            let configured = match job_member {
                "documents" => documents_with_locations(&configured),
                _ => configured,
            };
            assert_eq!(
                job.get(job_member),
                Some(&configured),
                "case {case:?}: expected the job's {job_member} to be the threat model's \
                 {asset_member}, got {job}"
            );
        }
    }
}

/// One row of the location case: the case name, the `s3Location` a scoped document is
/// supplied with, and the `(bucket, key)` the service must resolve it to, or `None` when it
/// names no object.
type LocationRow<'a> = (&'a str, &'a str, Option<(&'a str, &'a str)>);

/// RULE: the location a document is reported at is the S3 object its `s3Location` NAMES —
/// so a location that names no object (a URI with no key, an authority that is no name Amazon
/// S3 holds a bucket under, another scheme) resolves to no location at all, and the entry is
/// reported with the members the request supplied and nothing invented beside them.
#[tokio::test]
async fn a_document_that_names_no_s3_object_carries_no_location() {
    let router = crate::support::emulator();
    let agent_space_id = create_agent_space(&router, "threat-model-job-locations").await;

    // The rows differ along what the supplied location names: an object, and each way a
    // location can name none. The expected bucket and key are the suite's own reading of the
    // URI.
    let rows: Vec<LocationRow> = vec![
        (
            "an object under a bucket",
            "s3://sec-agent/design/overview.md",
            Some(("sec-agent", "design/overview.md")),
        ),
        (
            "an object under a nested prefix",
            "s3://sec-agent/design/2026/q1/overview.md",
            Some(("sec-agent", "design/2026/q1/overview.md")),
        ),
        ("a bucket with no object under it", "s3://sec-agent", None),
        ("a bucket with an empty key", "s3://sec-agent/", None),
        (
            "an authority no bucket is named by",
            "s3://Not_A_Bucket/overview.md",
            None,
        ),
        (
            "a location in another scheme",
            "https://sec-agent.example.test/overview.md",
            None,
        ),
        ("a location that is not a URI at all", "overview.md", None),
    ];

    for (case, s3_location, expected) in rows {
        let created = ok(
            &router,
            "CreateThreatModel",
            &json!({
                "agentSpaceId": agent_space_id,
                "title": "document-locations",
                "serviceRole": LISTED_ROLE,
                "scopeDocs": [{"s3Location": s3_location}],
            }),
            case,
        )
        .await;
        let threat_model_id = member(&created, "threatModelId").expect("a threatModelId");
        let started = ok(
            &router,
            "StartThreatModelJob",
            &json!({"agentSpaceId": agent_space_id, "threatModelId": threat_model_id}),
            case,
        )
        .await;
        let job_id = member(&started, "threatModelJobId").expect("a threatModelJobId");
        let job = read_job(&router, &agent_space_id, &job_id, case).await;

        let scope_docs = array(&job, "scopeDocs", case);
        let document = scope_docs
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: the job carries the scoped document: {job}"));
        assert_eq!(
            member(document, "s3Location").as_deref(),
            Some(s3_location),
            "case {case:?}: expected the supplied location to be reported back, got {document}"
        );
        let expected = expected.map(|(bucket, key)| json!({"bucket": bucket, "key": key}));
        assert_eq!(
            document.get("location"),
            expected.as_ref(),
            "case {case:?}: expected the resolved location {expected:?}, got {document}"
        );
    }
}

/// RULE: a job is reachable only through the agent space whose threat model it runs, so a
/// read through another space resolves nothing — the record's own members are never answered
/// to a caller naming a space that does not hold the job.
#[tokio::test]
async fn a_job_record_is_answered_only_through_its_own_agent_space() {
    let router = crate::support::emulator();
    let here = create_agent_space(&router, "threat-model-job-record-here").await;
    let elsewhere = create_agent_space(&router, "threat-model-job-record-elsewhere").await;
    let created = ok(
        &router,
        "CreateThreatModel",
        &json!({
            "agentSpaceId": here,
            "title": "reachable-only-here",
            "serviceRole": LISTED_ROLE,
            "scopeDocs": [{
                "purpose": "architecture overview",
                "location": {"bucket": "sec-agent", "key": "design/overview.md"},
            }],
        }),
        "seed",
    )
    .await;
    let threat_model_id = member(&created, "threatModelId").expect("a threatModelId");
    let started = ok(
        &router,
        "StartThreatModelJob",
        &json!({"agentSpaceId": here, "threatModelId": threat_model_id}),
        "seed",
    )
    .await;
    let job_id = member(&started, "threatModelJobId").expect("a threatModelJobId");

    // The rows differ along the agent space the read names.
    let rows: Vec<(&str, &str, bool)> = vec![
        ("the space that holds the job", here.as_str(), true),
        ("another space of the same account", elsewhere.as_str(), false),
        (
            "a space nothing created",
            "as-00000000-0000-4000-8000-000000000000",
            false,
        ),
    ];

    for (case, agent_space_id, resolves) in rows {
        let answer = call(
            &router,
            "BatchGetThreatModelJobs",
            &json!({"agentSpaceId": agent_space_id, "threatModelJobIds": [job_id]}),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected 200, got {} ({}) with {}",
            answer.status, answer.error_code, answer.body
        );
        let jobs = array(&answer.body, "threatModelJobs", case);
        assert_eq!(
            jobs.len(),
            usize::from(resolves),
            "case {case:?}: expected the id to resolve to {} job(s), got {}",
            usize::from(resolves),
            answer.body
        );
        if resolves {
            assert_eq!(
                member(&jobs[0], "agentInstanceId").as_deref(),
                Some(agent_space_id),
                "case {case:?}: expected the resolved job to report that space's instance, \
                 got {}",
                answer.body
            );
        }
    }
}
