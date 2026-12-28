// SPDX-License-Identifier: CC0-1.0

//! WHICH job-definition record the definition side of a propagating job's tag set is read off,
//! driven end to end over the wire against the services that own the resources.
//!
//! The RULE under test: **a propagating job settles on a terminal `JobStatus` and the Amazon ECS
//! task it ran as carries the union of its OWN tags and the tags of the job-definition REVISION it
//! runs under — the revision its `jobDefinition` reference resolves to, whatever form that
//! reference took — with the job's value winning on a key both sides carry.**
//! `JobDetail$propagateTags` is "whether to propagate the tags from the job or job definition to
//! the corresponding Amazon ECS task … For tags with the same name, job tags are given priority
//! over job definitions tags", and `SubmitJob$jobDefinition` is "the job definition used by this
//! job … you can also specify just the job definition name or the Amazon Resource Name (ARN) of
//! the job definition with or without the revision", where a reference carrying no revision names
//! the latest active revision — so the tags that travel are that revision's and not another
//! revision's of the same family.
//!
//! The rows differ along what the rule generalises over — the FORM of the reference the submit
//! names the definition by (`name:revision`, the bare name, and the full ARN with a revision) and
//! so WHICH of the family's revisions the definition side comes from, together with whether the
//! job itself carries a value for the key both revisions write.
//!
//! Each row is driven over the chain a client of this pair drives: a `MANAGED` compute environment
//! over `FARGATE` capacity reaching `VALID`, the job queue in front of it reaching `VALID`, and the
//! submitted job reaching a terminal `JobStatus` — which is what makes the propagated set readable
//! at all, and is the convergence this suite pins.
//!
//! Sources: `smithy_query(query="doc",shape="JobDetail",member="propagateTags")` for the
//! propagation and its tie-break; `smithy_query(query="doc",shape="SubmitJobRequest",
//! member="jobDefinition")` for the reference forms; `smithy_query(query="shape",
//! shape="AttemptContainerDetail")` for the attempt container's `taskArn`;
//! `smithy_query(query="shape",shape="JobStatus,CEStatus,JQStatus")` for the statuses polled below.
//!
//! What is NOT asserted here, because other suites assert it: the SHAPES the two sets may take and
//! that each side goes on reporting its own set (`propagated_tag_set_is_a_union_the_job_wins.rs`),
//! which side may ask for the propagation
//! (`core/router/tests/all/batch_propagated_tags_reach_the_ecs_task.rs`), and the ceiling on the
//! combined set (`fargate_job_execution_role_and_task_tags.rs`, whose harness this suite reuses).

use std::collections::BTreeMap;
use std::time::Instant;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::fargate_job_execution_role_and_task_tags::{
    batch, container, fixture, rpc, tag_map, task_tags, until_terminal, DEADLINE, POLL_INTERVAL,
    SUCCEEDED, VALID,
};

/// The key only the FIRST revision of the family carries, the key only the SECOND carries, and the
/// key BOTH write — the one whose value says which revision the definition side came from.
const FIRST_ONLY_KEY: &str = "batchTagOnTheFirstRevision";
const SECOND_ONLY_KEY: &str = "batchTagOnTheSecondRevision";
const SHARED_KEY: &str = "batchTagBothRevisionsWrite";

/// The values each writer puts on a key, so a merged entry says who decided it.
const FROM_FIRST: &str = "written-by-the-first-revision";
const FROM_SECOND: &str = "written-by-the-second-revision";
const FROM_JOB: &str = "written-by-the-job";

/// The program every job below runs: a utility that exits immediately, because nothing in this
/// rule is decided by what the container does — the task carries the set the placement put on it.
const COMMAND: [&str; 2] = ["echo", "propagated"];

/// One pair of key and value, as a row declares it.
fn tag(key: &str, value: &str) -> (String, String) {
    (key.to_string(), value.to_string())
}

/// What one row submits, and the set the task it runs as must then carry.
struct Row {
    case: &'static str,
    /// How the submit names the definition: `Reference::Revision(n)` for `name:n`,
    /// `Reference::Latest` for the bare name, `Reference::Arn(n)` for revision `n`'s full ARN.
    reference: Reference,
    /// `SubmitJob$tags`, left out of the request when empty: the model's map holds at least one
    /// entry, so a job carrying nothing sends no member.
    job_tags: Vec<(String, String)>,
    /// The tags the Amazon ECS task must carry, stated rather than recomputed from the two sides.
    propagated: Vec<(String, String)>,
}

/// The FORM a row's submit names its job definition by. Source:
/// `smithy_query(query="doc",shape="SubmitJobRequest",member="jobDefinition")`.
enum Reference {
    /// `name:revision`.
    Revision(i64),
    /// The bare name, which names the latest active revision.
    Latest,
    /// The full ARN of that revision, as `RegisterJobDefinition` answered it.
    Arn(i64),
}

impl Reference {
    /// The value this form puts in `SubmitJob$jobDefinition`, given the family's `name` and the
    /// ARNs its revisions were registered under (index 0 is revision 1).
    fn value(&self, name: &str, revision_arns: &[String]) -> String {
        match self {
            Self::Revision(revision) => format!("{name}:{revision}"),
            Self::Latest => name.to_string(),
            Self::Arn(revision) => revision_arns
                .get((*revision - 1) as usize)
                .cloned()
                .unwrap_or_else(|| panic!("setup: no ARN was registered for revision {revision}")),
        }
    }
}

/// The table. Its rows differ along what the rule generalises over — see the module header.
fn rows() -> Vec<Row> {
    vec![
        Row {
            // The earlier revision is still the one this job runs, so its set is the one that
            // travels — the later revision's keys reach nothing.
            case: "name:revision naming the first revision, the job writing the shared key",
            reference: Reference::Revision(1),
            job_tags: vec![tag(SHARED_KEY, FROM_JOB)],
            propagated: vec![tag(FIRST_ONLY_KEY, FROM_FIRST), tag(SHARED_KEY, FROM_JOB)],
        },
        Row {
            case: "name:revision naming the second revision, the job writing the shared key",
            reference: Reference::Revision(2),
            job_tags: vec![tag(SHARED_KEY, FROM_JOB)],
            propagated: vec![tag(SECOND_ONLY_KEY, FROM_SECOND), tag(SHARED_KEY, FROM_JOB)],
        },
        Row {
            // No revision in the reference: the latest active one, so the shared key keeps the
            // value THAT revision wrote, the job carrying none of its own.
            case: "the bare name, which names the latest active revision",
            reference: Reference::Latest,
            job_tags: Vec::new(),
            propagated: vec![
                tag(SECOND_ONLY_KEY, FROM_SECOND),
                tag(SHARED_KEY, FROM_SECOND),
            ],
        },
        Row {
            // The same revision as the first row, named by its full ARN rather than by
            // `name:revision`: the form of the reference decides nothing about the set.
            case: "the full ARN of the first revision, the job carrying no tags",
            reference: Reference::Arn(1),
            job_tags: Vec::new(),
            propagated: vec![tag(FIRST_ONLY_KEY, FROM_FIRST), tag(SHARED_KEY, FROM_FIRST)],
        },
    ]
}

/// One row's pairs as a map, for comparing with what Amazon ECS reports.
fn expected_map(tags: &[(String, String)]) -> BTreeMap<String, String> {
    tags.iter().cloned().collect()
}

/// Look again until the job queue `name` reports `VALID`. Nothing here sleeps for a span: it waits
/// for the CONDITION.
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

/// RULE: a propagating job settles, and the Amazon ECS task it ran as carries the union of its own
/// tags and the tags of the job-definition REVISION it runs under — whatever form its reference
/// took — with the job's value winning the key both sides carry.
#[tokio::test]
async fn a_propagating_jobs_task_carries_the_tags_of_the_revision_it_runs() {
    let rows = rows();
    let fixture = fixture("batchtagrevision").await;
    let router = &fixture.router;

    // The queue in front of that compute environment settles too: a client submits to a queue it
    // has seen reach `VALID`.
    until_queue_valid(router, &fixture.queue).await;

    // ONE family, two revisions, each carrying a tag set of its own — and the same container, so
    // nothing about which set travels can be decided by what the task runs.
    let name = "batchtagrevision-jd";
    let properties = container(&json!(COMMAND), &fixture.published);
    let mut revision_arns: Vec<String> = Vec::new();
    for (revision, tags) in [
        (
            1,
            vec![tag(FIRST_ONLY_KEY, FROM_FIRST), tag(SHARED_KEY, FROM_FIRST)],
        ),
        (
            2,
            vec![
                tag(SECOND_ONLY_KEY, FROM_SECOND),
                tag(SHARED_KEY, FROM_SECOND),
            ],
        ),
    ] {
        let answered = batch(
            router,
            "/v1/registerjobdefinition",
            json!({
                "jobDefinitionName": name,
                "type": "container",
                "platformCapabilities": ["FARGATE"],
                "containerProperties": properties.clone(),
                "tags": tag_map(&tags),
            }),
        )
        .await;
        assert_eq!(
            answered["revision"].as_i64(),
            Some(revision),
            "setup: expected registration {revision} to take that revision, got {answered}"
        );
        revision_arns.push(
            answered["jobDefinitionArn"]
                .as_str()
                .unwrap_or_else(|| panic!("setup: expected a jobDefinitionArn in {answered}"))
                .to_string(),
        );
    }

    // Every row is submitted BEFORE any is waited on, so the spans the clocks owe them run
    // together rather than one after another.
    let mut job_ids: Vec<String> = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let mut request = json!({
            "jobName": format!("batchtagrevision-job-{index}"),
            "jobQueue": &fixture.queue,
            "jobDefinition": row.reference.value(name, &revision_arns),
            "propagateTags": true,
        });
        if !row.job_tags.is_empty() {
            request["tags"] = tag_map(&row.job_tags);
        }
        let answered = batch(router, "/v1/submitjob", request).await;
        job_ids.push(
            answered["jobId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {:?}: expected a jobId in {answered}", row.case))
                .to_string(),
        );
    }

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;

        // The job SETTLES, which is what makes the set on its task readable at all.
        let detail = until_terminal(router, case, &job_ids[index]).await;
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

        // The set itself: the revision's keys and the job's, the job's value on the key they
        // share, and no key of the family's OTHER revision.
        let found = task_tags(&task);
        let expected = expected_map(&row.propagated);
        assert_eq!(
            found, expected,
            "case {case:?}: expected {expected:?} on the task, got {found:?} in {task}"
        );
    }
}
