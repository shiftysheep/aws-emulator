// SPDX-License-Identifier: CC0-1.0

//! The SET a propagating Fargate job puts on the Amazon ECS task it runs as, and where that set
//! is — and is not — written, driven end to end over the wire against the services that own the
//! resources.
//!
//! The RULE under test: **the tags a propagating job carries onto its Amazon ECS task are the
//! UNION of the two sides' sets keyed by tag key — every key either side carries appears exactly
//! once, with the job's value on every key they share — whatever either side's set looks like;
//! and the merge is made for the TASK alone, so each side goes on reporting its own set
//! unchanged.** `JobDetail$propagateTags` is "whether to propagate the tags from the job or job
//! definition to the corresponding Amazon ECS task … For tags with the same name, job tags are
//! given priority over job definitions tags", and the task the set lands on is the one the job
//! publishes (`AttemptContainerDetail$taskArn`) in the cluster its compute environment publishes
//! (`ComputeEnvironmentDetail$ecsClusterArn`), which Amazon ECS reports under `include: [TAGS]`.
//!
//! The chain each row is driven over is the one a client of this pair drives: a `MANAGED` compute
//! environment over `FARGATE` capacity reaching `VALID`, the job queue in front of it reaching
//! `VALID`, and the submitted job reaching a terminal `JobStatus` — which is what makes the
//! propagated set readable at all.
//!
//! The rows differ along what the rule generalises over — the SHAPE of the two sets rather than
//! which side asks for the propagation: how many keys each side carries (none, one, several), how
//! far they OVERLAP (disjoint, partly shared, wholly shared), and the FORM of the values and keys
//! (an empty value, a key and a value at the lengths the model allows).
//!
//! Sources: `smithy_query(query="doc",shape="JobDetail",member="propagateTags")` for the
//! propagation and its tie-break; `smithy_query(query="shape",shape="AttemptContainerDetail")`
//! for the attempt container's `taskArn`; `smithy_query(query="shape",shape="TagrisTagsMap")` for
//! the key and value lengths a side's set may hold (keys 1..128, values 0..256, and a map of at
//! least one entry, so a side carrying nothing sends no `tags` member at all);
//! `smithy_query(query="shape",shape="CEStatus,JQStatus,JobStatus")` for the statuses polled
//! below.
//!
//! What is NOT asserted here, because other suites assert it: which SIDE may ask for the
//! propagation and what a job asking for none carries
//! (`core/router/tests/all/batch_propagated_tags_reach_the_ecs_task.rs`), what the job reports off
//! the run itself and the ceiling on the combined set
//! (`fargate_job_execution_role_and_task_tags.rs`, whose harness this suite reuses), and what a
//! job whose container performed nothing reports (`propagated_task_tags.rs`).

use std::collections::BTreeMap;
use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::fargate_job_execution_role_and_task_tags::{
    authorization, batch, container, fixture, rpc, tag_map, task_tags, until_terminal, DEADLINE,
    POLL_INTERVAL, REGION, SUCCEEDED, VALID,
};
use crate::resource_tags::tags_uri;

/// The value each side writes where a row does not need a value of its own, so a merged entry
/// says which side decided it.
const FROM_DEFINITION: &str = "written-by-the-job-definition";
const FROM_JOB: &str = "written-by-the-job";

/// The longest key and the longest value a side's set may hold. Source:
/// `smithy_query(query="shape",shape="TagrisTagsMap")` — keys 1..128, values 0..256.
const MAX_KEY_LENGTH: usize = 128;
const MAX_VALUE_LENGTH: usize = 256;

/// The program every job below runs: a utility that exits immediately, because nothing in this
/// rule is decided by what the container does — the task carries the set the placement put on it.
const COMMAND: [&str; 2] = ["echo", "propagated"];

/// A key or value of exactly `length` bytes beginning with `prefix`, which is how the row at the
/// model's lengths fills them to the byte.
fn padded(prefix: &str, length: usize) -> String {
    let mut text = prefix.to_string();
    assert!(
        text.len() <= length,
        "setup: {prefix:?} is longer than the {length} bytes asked for"
    );
    while text.len() < length {
        text.push('x');
    }
    text
}

/// One pair of key and value, as a row declares it.
fn tag(key: &str, value: &str) -> (String, String) {
    (key.to_string(), value.to_string())
}

/// What one row declares each side carries, and the set its task must then carry.
struct Row {
    case: &'static str,
    /// `RegisterJobDefinition$tags`, left out of the request when empty: the model's map holds at
    /// least one entry, so a side carrying nothing sends no member.
    definition_tags: Vec<(String, String)>,
    /// `SubmitJob$tags`, left out of the request when empty for the same reason.
    job_tags: Vec<(String, String)>,
    /// The tags the Amazon ECS task must carry, stated rather than recomputed from the two sides.
    propagated: Vec<(String, String)>,
}

/// The table. Its rows differ along what the rule generalises over — see the module header.
fn rows() -> Vec<Row> {
    let long_key = padded("tagKeyAtTheModelsLength", MAX_KEY_LENGTH);
    let long_shared = padded("tagKeySharedAtTheModelsLength", MAX_KEY_LENGTH);
    let long_value = padded("value-at-the-models-length", MAX_VALUE_LENGTH);
    vec![
        Row {
            case: "every key the definition carries is a key the job carries too",
            definition_tags: vec![
                tag("mergeWhollyShared0", FROM_DEFINITION),
                tag("mergeWhollyShared1", FROM_DEFINITION),
                tag("mergeWhollyShared2", FROM_DEFINITION),
            ],
            job_tags: vec![
                tag("mergeWhollyShared0", FROM_JOB),
                tag("mergeWhollyShared1", FROM_JOB),
                tag("mergeWhollyShared2", FROM_JOB),
            ],
            propagated: vec![
                tag("mergeWhollyShared0", FROM_JOB),
                tag("mergeWhollyShared1", FROM_JOB),
                tag("mergeWhollyShared2", FROM_JOB),
            ],
        },
        Row {
            case: "disjoint sets of different sizes",
            definition_tags: vec![
                tag("mergeDisjointDefinition0", FROM_DEFINITION),
                tag("mergeDisjointDefinition1", FROM_DEFINITION),
                tag("mergeDisjointDefinition2", FROM_DEFINITION),
                tag("mergeDisjointDefinition3", FROM_DEFINITION),
            ],
            job_tags: vec![tag("mergeDisjointJob0", FROM_JOB)],
            propagated: vec![
                tag("mergeDisjointDefinition0", FROM_DEFINITION),
                tag("mergeDisjointDefinition1", FROM_DEFINITION),
                tag("mergeDisjointDefinition2", FROM_DEFINITION),
                tag("mergeDisjointDefinition3", FROM_DEFINITION),
                tag("mergeDisjointJob0", FROM_JOB),
            ],
        },
        Row {
            case: "sets that overlap on one key of several",
            definition_tags: vec![
                tag("mergePartlySharedDefinition", FROM_DEFINITION),
                tag("mergePartlyShared", FROM_DEFINITION),
            ],
            job_tags: vec![
                tag("mergePartlySharedJob", FROM_JOB),
                tag("mergePartlyShared", FROM_JOB),
            ],
            propagated: vec![
                tag("mergePartlyShared", FROM_JOB),
                tag("mergePartlySharedDefinition", FROM_DEFINITION),
                tag("mergePartlySharedJob", FROM_JOB),
            ],
        },
        Row {
            case: "only the job carries tags",
            definition_tags: Vec::new(),
            job_tags: vec![tag("mergeJobOnly", FROM_JOB)],
            propagated: vec![tag("mergeJobOnly", FROM_JOB)],
        },
        Row {
            case: "only the job definition carries tags",
            definition_tags: vec![tag("mergeDefinitionOnly", FROM_DEFINITION)],
            job_tags: Vec::new(),
            propagated: vec![tag("mergeDefinitionOnly", FROM_DEFINITION)],
        },
        Row {
            // The boundary of the set itself: a propagation whose two sides carry nothing
            // between them has nothing to carry.
            case: "neither side carries tags, the propagation still asked for",
            definition_tags: Vec::new(),
            job_tags: Vec::new(),
            propagated: Vec::new(),
        },
        Row {
            // The job's value wins because it is the JOB's, not because it says more: the empty
            // value the model allows wins over a value the definition wrote.
            case: "a shared key whose job value is the empty one the model allows",
            definition_tags: vec![tag("mergeEmptyValued", FROM_DEFINITION)],
            job_tags: vec![tag("mergeEmptyValued", "")],
            propagated: vec![tag("mergeEmptyValued", "")],
        },
        Row {
            case: "keys and values at the lengths the model allows",
            definition_tags: vec![
                tag(&long_key, &long_value),
                tag(&long_shared, FROM_DEFINITION),
            ],
            job_tags: vec![tag(&long_shared, FROM_JOB)],
            propagated: vec![tag(&long_key, &long_value), tag(&long_shared, FROM_JOB)],
        },
    ]
}

/// One row's pairs as a map, for comparing with what either service reports.
fn expected_map(tags: &[(String, String)]) -> BTreeMap<String, String> {
    tags.iter().cloned().collect()
}

/// The `{key: value}` map a Batch reader reports a resource's tags as.
fn batch_tags(found: &Value) -> BTreeMap<String, String> {
    found
        .as_object()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|(key, value)| (key, value.as_str().unwrap_or_default().to_string()))
        .collect()
}

/// Look again until the job queue `name` reports `VALID`. Nothing here sleeps for a span: it
/// waits for the CONDITION.
async fn until_queue_valid(router: &MultiServiceRouter, name: &str) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let body = batch(
            router,
            "/v1/describejobqueues",
            json!({"jobQueues": [name]}),
        )
        .await;
        if body["jobQueues"][0]["status"].as_str() == Some(VALID) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "setup: the job queue never reached {VALID}, last {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The tags Batch itself reports for `resource_arn`: `GET /v1/tags/{resourceArn}`, the way the
/// model binds that operation — so the read goes through the same front door a client uses.
async fn listed_tags(router: &MultiServiceRouter, resource_arn: &str) -> BTreeMap<String, String> {
    let request = http::Request::builder()
        .method("GET")
        .uri(format!(
            "https://batch.{REGION}.amazonaws.com{}",
            tags_uri(resource_arn)
        ))
        .header("host", format!("batch.{REGION}.amazonaws.com"))
        .header("authorization", authorization("batch"))
        .body(bytes::Bytes::new())
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body: Value =
        serde_json::from_slice(response.into_body().as_ref()).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "expected HTTP 200 from ListTagsForResource for {resource_arn}, got {status} with {body}"
    );
    batch_tags(&body["tags"])
}

/// RULE: a propagating job's Amazon ECS task carries the union of the two sides' tag sets keyed by
/// key, with the job's value on every shared key, whatever shape those sets take — and each side
/// goes on reporting its own set, because the merge is made for the task alone.
#[tokio::test]
async fn a_propagating_jobs_task_carries_the_union_of_both_sides_sets() {
    let rows = rows();
    let fixture = fixture("batchtagmerge").await;
    let router = &fixture.router;

    // The queue in front of that compute environment settles too: a client submits to a queue it
    // has seen reach `VALID`.
    until_queue_valid(router, &fixture.queue).await;

    // One job definition per row, carrying that row's definition-side set.
    let mut definition_arns: Vec<String> = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let name = format!("batchtagmerge-jd-{index}");
        let mut request = json!({
            "jobDefinitionName": &name,
            "type": "container",
            "platformCapabilities": ["FARGATE"],
            "containerProperties": container(&json!(COMMAND), &fixture.published),
        });
        if !row.definition_tags.is_empty() {
            request["tags"] = tag_map(&row.definition_tags);
        }
        let answered = batch(router, "/v1/registerjobdefinition", request).await;
        definition_arns.push(
            answered["jobDefinitionArn"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: expected a jobDefinitionArn in {answered}",
                        row.case
                    )
                })
                .to_string(),
        );
    }

    // Every row is submitted BEFORE any is waited on, so the spans the clocks owe them run
    // together rather than one after another.
    let mut jobs: Vec<(String, String)> = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let mut request = json!({
            "jobName": format!("batchtagmerge-job-{index}"),
            "jobQueue": &fixture.queue,
            "jobDefinition": format!("batchtagmerge-jd-{index}"),
            "propagateTags": true,
        });
        if !row.job_tags.is_empty() {
            request["tags"] = tag_map(&row.job_tags);
        }
        let answered = batch(router, "/v1/submitjob", request).await;
        let job_id = answered["jobId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: expected a jobId in {answered}", row.case))
            .to_string();
        let job_arn = answered["jobArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: expected a jobArn in {answered}", row.case))
            .to_string();
        jobs.push((job_id, job_arn));
    }

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let (job_id, job_arn) = &jobs[index];

        // The job SETTLES, which is what makes the set on its task readable at all.
        let detail = until_terminal(router, case, job_id).await;
        assert_eq!(
            detail["status"].as_str(),
            Some(SUCCEEDED),
            "case {case:?}: expected the job to settle {SUCCEEDED}, got {detail}"
        );

        // The ATTEMPT names the task the job ran as, in the cluster backing the environment, and
        // Amazon ECS answers for it.
        let task_arn = detail["attempts"][0]["container"]["taskArn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the task the job ran as, got {detail}")
            })
            .to_string();
        let cluster = task_arn
            .split('/')
            .nth(1)
            .unwrap_or_else(|| panic!("case {case:?}: expected a task ARN, got {task_arn}"))
            .to_string();
        let answered = rpc(
            router,
            "ecs",
            "AmazonEC2ContainerServiceV20141113",
            "DescribeTasks",
            json!({"cluster": &cluster, "tasks": [&task_arn], "include": ["TAGS"]}),
        )
        .await;
        assert_eq!(
            answered["failures"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: expected Amazon ECS to answer for {task_arn}, got {answered}"
        );
        let task = answered["tasks"][0].clone();

        // The UNION itself: one entry per key either side carries, the job's value on every key
        // they share.
        let found = task_tags(&task);
        let expected = expected_map(&row.propagated);
        assert_eq!(
            found, expected,
            "case {case:?}: expected {expected:?} on the task, got {found:?} in {task}"
        );

        // And the merge is the TASK's: each side reports the set it was given, so no key of the
        // other side appears on it.
        let definition_side = listed_tags(router, &definition_arns[index]).await;
        assert_eq!(
            definition_side,
            expected_map(&row.definition_tags),
            "case {case:?}: expected the job definition's own set to be unchanged, got \
             {definition_side:?}"
        );
        let job_side = listed_tags(router, job_arn).await;
        assert_eq!(
            job_side,
            expected_map(&row.job_tags),
            "case {case:?}: expected the job's own set to be unchanged, got {job_side:?}"
        );
    }
}
