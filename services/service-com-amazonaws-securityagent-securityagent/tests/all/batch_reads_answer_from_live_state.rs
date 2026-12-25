// SPDX-License-Identifier: CC0-1.0

//! What the batch reads of an agent space's resources answer once the records they resolve
//! are GONE from the store, end to end over the wire.
//!
//! Every call goes through the real `MultiServiceRouter` the emulator boots, as a
//! `restJson1` `POST /<OperationName>` with a JSON body signed for the `securityagent`
//! signing name; the harness is `crate::support`. So nothing in this file can pass against
//! a handler that answers a canned body: what a delete did must come back out of the shared
//! store through a read before a case counts.
//!
//! The rule this suite owns: a batch read of the resources of an agent space partitions the
//! ids it was given against LIVE state — every requested id that still resolves to a stored
//! record of the named space is answered once under the read's record list, and every id
//! that resolves to nothing is answered once under `notFound` — and a resource reachable
//! only through an agent space does not outlive that space, so once the space is deleted
//! ("Deletes an agent space and all of its associated resources, including pentests,
//! findings, and artifacts", source: the `DeleteAgentSpace` operation doc) none of its ids
//! resolves anywhere.
//!
//! The rows span the resource CLASSES the rule holds over — a space's threat models, its
//! code reviews, its pentests, the jobs started from each of those, and the threats a
//! threat model job raised — crossed with the compositions a read can ask for: the removed
//! id alone, the removed id beside an id that is still live, and the removed id twice.
//! `crate::threat_model_lifecycle`, `crate::threat_model_deletion` and
//! `crate::agent_space_deletion` own the partition over a store whose agent space is still
//! there; this suite owns what the same reads answer after the space itself is gone.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::support::{call, emulator, member, ok, resolved_ids, strings};

/// One batch read of a class of resources an agent space holds: the operation, the input
/// list of ids it takes, the output list of records it answers, and the member each of
/// those records carries its own id under (`smithy_query(query="operation",
/// operation="BatchGetThreatModels,BatchGetThreatModelJobs,BatchGetThreats,
/// BatchGetCodeReviews,BatchGetCodeReviewJobs,BatchGetPentests,BatchGetPentestJobs",
/// model_path="services/service-com-amazonaws-securityagent-securityagent/smithy-model/com-amazonaws-securityagent-securityagent.json")`
/// — every one of them pairs its record list with a `notFound` list of the same id list
/// shape and declares no error of its own).
struct BatchRead {
    operation: &'static str,
    ids_member: &'static str,
    records_member: &'static str,
    id_member: &'static str,
    /// The id of this class that a seeded agent space holds.
    seeded: fn(&Seeded) -> String,
}

/// One composition a read is asked in: which agent space it names, the ids it asks for, and
/// the two lists the rule says the answer carries.
#[derive(Debug, Clone)]
struct Composition {
    case: String,
    agent_space_id: String,
    requested: Vec<String>,
    /// The ids of the records the read must answer, in the order it must answer them.
    found: Vec<String>,
    /// The ids the read must report under `notFound`, in the order it must report them.
    missing: Vec<String>,
}

/// Every resource class of an agent space this suite seeds, as the ids the creates minted.
#[derive(Debug, Clone)]
struct Seeded {
    threat_model: String,
    threat_model_job: String,
    threat: String,
    code_review: String,
    code_review_job: String,
    pentest: String,
    pentest_job: String,
}

/// The reads under test, one per seeded class.
fn batch_reads() -> Vec<BatchRead> {
    vec![
        BatchRead {
            operation: "BatchGetThreatModels",
            ids_member: "threatModelIds",
            records_member: "threatModels",
            id_member: "threatModelId",
            seeded: |seeded| seeded.threat_model.clone(),
        },
        BatchRead {
            operation: "BatchGetThreatModelJobs",
            ids_member: "threatModelJobIds",
            records_member: "threatModelJobs",
            id_member: "threatModelJobId",
            seeded: |seeded| seeded.threat_model_job.clone(),
        },
        BatchRead {
            operation: "BatchGetThreats",
            ids_member: "threatIds",
            records_member: "threats",
            id_member: "threatId",
            seeded: |seeded| seeded.threat.clone(),
        },
        BatchRead {
            operation: "BatchGetCodeReviews",
            ids_member: "codeReviewIds",
            records_member: "codeReviews",
            id_member: "codeReviewId",
            seeded: |seeded| seeded.code_review.clone(),
        },
        BatchRead {
            operation: "BatchGetCodeReviewJobs",
            ids_member: "codeReviewJobIds",
            records_member: "codeReviewJobs",
            id_member: "codeReviewJobId",
            seeded: |seeded| seeded.code_review_job.clone(),
        },
        BatchRead {
            operation: "BatchGetPentests",
            ids_member: "pentestIds",
            records_member: "pentests",
            id_member: "pentestId",
            seeded: |seeded| seeded.pentest.clone(),
        },
        BatchRead {
            operation: "BatchGetPentestJobs",
            ids_member: "pentestJobIds",
            records_member: "pentestJobs",
            id_member: "pentestJobId",
            seeded: |seeded| seeded.pentest_job.clone(),
        },
    ]
}

/// The IAM role the agent spaces of this suite associate with themselves
/// (`AWSResources$iamRoles`), and so the role the work configured in one may run as — a
/// threat model is refused a `serviceRole` its space does not list.
const LISTED_ROLE: &str = "arn:aws:iam::000000000000:role/SecurityAgentLiveState";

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
        .unwrap_or_else(|| panic!("case {case:?}: CreateAgentSpace minted no agentSpaceId"))
}

/// The id a 200 answer minted under `id_member`.
fn minted(answer: &Value, operation: &str, id_member: &str, case: &str) -> String {
    member(answer, id_member)
        .unwrap_or_else(|| panic!("case {case:?}: {operation} minted no {id_member}: {answer}"))
}

/// One agent space holding one resource of every class this suite reads: a threat model and
/// the job started from it, a threat that job raised, a code review and its job, and a
/// pentest and its job.
async fn seed(router: &MultiServiceRouter, agent_space_id: &str, label: &str) -> Seeded {
    let case = &format!("{label}: seeding");

    let model = ok(
        router,
        "CreateThreatModel",
        &json!({
            "agentSpaceId": agent_space_id,
            "title": format!("{label}-threat-model"),
            "description": format!("the threat model of {label}"),
            "serviceRole": LISTED_ROLE,
            "scopeDocs": [{"s3Location": "s3://sec-agent/scope.md"}],
        }),
        case,
    )
    .await;
    let threat_model = minted(&model, "CreateThreatModel", "threatModelId", case);
    let started = ok(
        router,
        "StartThreatModelJob",
        &json!({"agentSpaceId": agent_space_id, "threatModelId": threat_model}),
        case,
    )
    .await;
    let threat_model_job = minted(&started, "StartThreatModelJob", "threatModelJobId", case);
    let raised = ok(
        router,
        "CreateThreat",
        &json!({
            "agentSpaceId": agent_space_id,
            "threatJobId": threat_model_job,
            "title": format!("{label}-threat"),
        }),
        case,
    )
    .await;
    let threat = minted(&raised, "CreateThreat", "threatId", case);

    let review = ok(
        router,
        "CreateCodeReview",
        &json!({
            "agentSpaceId": agent_space_id,
            "title": format!("{label}-code-review"),
            "assets": {"sourceCode": [{"s3Location": "s3://sec-agent/code.zip"}]},
        }),
        case,
    )
    .await;
    let code_review = minted(&review, "CreateCodeReview", "codeReviewId", case);
    let review_job = ok(
        router,
        "StartCodeReviewJob",
        &json!({"agentSpaceId": agent_space_id, "codeReviewId": code_review}),
        case,
    )
    .await;
    let code_review_job = minted(&review_job, "StartCodeReviewJob", "codeReviewJobId", case);

    let pentest_record = ok(
        router,
        "CreatePentest",
        &json!({
            "agentSpaceId": agent_space_id,
            "title": format!("{label}-pentest"),
            "assets": {"endpoints": [{"uri": "https://example.test/api"}]},
        }),
        case,
    )
    .await;
    let pentest = minted(&pentest_record, "CreatePentest", "pentestId", case);
    let pentest_job_record = ok(
        router,
        "StartPentestJob",
        &json!({"agentSpaceId": agent_space_id, "pentestId": pentest}),
        case,
    )
    .await;
    let pentest_job = minted(&pentest_job_record, "StartPentestJob", "pentestJobId", case);

    Seeded {
        threat_model,
        threat_model_job,
        threat,
        code_review,
        code_review_job,
        pentest,
        pentest_job,
    }
}

/// The `(resolved ids, unresolved ids)` one batch read answers for `ids` in
/// `agent_space_id`.
async fn partition(
    router: &MultiServiceRouter,
    read: &BatchRead,
    agent_space_id: &str,
    ids: &[String],
    case: &str,
) -> (Vec<String>, Vec<String>) {
    let payload = ok(
        router,
        read.operation,
        &json!({"agentSpaceId": agent_space_id, read.ids_member: ids}),
        case,
    )
    .await;
    (
        resolved_ids(&payload, read.records_member, read.id_member, case),
        strings(&payload, "notFound", case),
    )
}

/// RULE: a batch read answers from live state — once the agent space that held a resource
/// is deleted, that resource's id resolves to nothing, so the read reports it under
/// `notFound` (once per distinct id, in the order asked) and carries no record for it,
/// while every id that is still live is answered with its own record.
#[tokio::test]
async fn a_batch_read_reports_the_ids_of_a_deleted_agent_space_as_not_found() {
    let router = emulator();
    let removed_space = create_agent_space(&router, "live-state-removed", "seed").await;
    let kept_space = create_agent_space(&router, "live-state-kept", "seed").await;
    let removed = seed(&router, &removed_space, "removed").await;
    let kept = seed(&router, &kept_space, "kept").await;
    let reads = batch_reads();

    // Each seeded id resolves in the space that holds it BEFORE the delete, so the cases
    // below cannot pass against a store that never held the record.
    for read in &reads {
        let case = &format!("{}: before the delete", read.operation);
        let id = (read.seeded)(&removed);
        let (found, missing) = partition(
            &router,
            read,
            &removed_space,
            std::slice::from_ref(&id),
            case,
        )
        .await;
        assert_eq!(
            found,
            vec![id.clone()],
            "case {case:?}: expected {id:?} to resolve while its agent space is stored, got \
             {found:?}"
        );
        assert!(
            missing.is_empty(),
            "case {case:?}: expected no unresolved id, got {missing:?}"
        );
    }

    let deleted = call(
        &router,
        "DeleteAgentSpace",
        &json!({"agentSpaceId": removed_space}),
    )
    .await;
    assert_eq!(
        deleted.status, 200,
        "expected DeleteAgentSpace to answer 200, got {} ({}) with {}",
        deleted.status, deleted.error_code, deleted.body
    );

    for read in &reads {
        let gone = (read.seeded)(&removed);
        let live = (read.seeded)(&kept);

        // The compositions a read can ask the removed id in: alone, beside an id that is
        // still live, and twice — the rows differ along how many ids are asked for, how many
        // resolve and how often each is repeated.
        let rows: Vec<Composition> = vec![
            Composition {
                case: format!("{}: the removed id alone", read.operation),
                agent_space_id: kept_space.clone(),
                requested: vec![gone.clone()],
                found: Vec::new(),
                missing: vec![gone.clone()],
            },
            Composition {
                case: format!("{}: the removed id beside a live one", read.operation),
                agent_space_id: kept_space.clone(),
                requested: vec![gone.clone(), live.clone()],
                found: vec![live.clone()],
                missing: vec![gone.clone()],
            },
            Composition {
                case: format!("{}: a live id before the removed one", read.operation),
                agent_space_id: kept_space.clone(),
                requested: vec![live.clone(), gone.clone()],
                found: vec![live.clone()],
                missing: vec![gone.clone()],
            },
            Composition {
                case: format!("{}: the removed id twice", read.operation),
                agent_space_id: kept_space.clone(),
                requested: vec![gone.clone(), gone.clone()],
                found: Vec::new(),
                missing: vec![gone.clone()],
            },
            Composition {
                case: format!("{}: the removed id in its own deleted space", read.operation),
                agent_space_id: removed_space.clone(),
                requested: vec![gone.clone()],
                found: Vec::new(),
                missing: vec![gone.clone()],
            },
        ];

        for row in rows {
            let case = row.case.as_str();
            let (found, missing) =
                partition(&router, read, &row.agent_space_id, &row.requested, case).await;
            assert_eq!(
                found, row.found,
                "case {case:?}: expected the records {:?} for {:?}, got {found:?}",
                row.found, row.requested
            );
            assert_eq!(
                missing, row.missing,
                "case {case:?}: expected {:?} to be reported unresolved, got {missing:?}",
                row.missing
            );
        }
    }
}
