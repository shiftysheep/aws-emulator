// SPDX-License-Identifier: CC0-1.0

//! WHICH Amazon ECS task definition the jobs of one job definition revision run as — driven end
//! to end against the services that own the facts: Batch, Amazon ECS, Amazon VPC, CloudWatch Logs
//! and IAM on one engine.
//!
//! The RULE under test: **a task definition belongs to the JOB DEFINITION the jobs share, while
//! the variables AWS Batch sets for ONE job belong to that job's own task — so every job whose
//! container runs the same thing runs as ONE task definition revision, with its per-job variables
//! handed over as the overrides its task receives, and a container that runs something else gets
//! a revision of its own.**
//!
//! Where the halves of that come from. `RegisterTaskDefinition` "registers a new task definition
//! from the supplied `family` and `containerDefinitions`", so every registration is a REVISION of
//! the family — and the family here is the job definition's name, which every job of that
//! definition shares. What may NOT be shared is the value this service sets per job:
//! `ArrayPropertiesDetail$index` is "the job index within the array that's associated with this
//! job. This parameter is returned for array job children", and the container of each child reads
//! its own index, so two children of one array cannot read one registered value. `RunTask` is
//! where a per-task value belongs: `RunTask$overrides` is "a list of container overrides ... that
//! specify the name of a container in the specified task definition and the overrides it should
//! receive", and `ContainerOverride$environment` is "the environment variables to send to the
//! container". So the registration carries what the definition states and the run carries what
//! this job is.
//!
//! Sources: `smithy_query(query="shape",shape="ArrayProperties,ArrayPropertiesDetail")` for the
//! array's `size` and a child's `index`,
//! `smithy_query(query="doc",shape="ContainerProperties",member="command")` for the program a
//! definition states, and the Amazon ECS model for `RegisterTaskDefinition`, `RunTask$overrides`
//! and `ContainerOverride$environment`, read through that crate's own API below.
//!
//! The rows differ along what the rule generalises over: how many jobs run under one revision (an
//! array of children, and a plain job beside them), and — the CONTRAST — a job whose
//! `containerOverrides` make its container run something else, which is a container of its own and
//! so a revision of its own. What is asserted is read back through the OWNING service:
//! `ListTaskDefinitions` for the revisions of the family, and `DescribeTasks` for the revision each
//! task runs and the overrides it was given.
//!
//! Nothing here asserts on elapsed time, nothing sleeps outside a poll loop and nothing is written
//! to disk.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::fargate_job_execution_role_and_task_tags::{
    batch, container, fixture, rpc, until_terminal, SUCCEEDED,
};

/// Every name this suite creates begins with this, so nothing of it collides with another suite's
/// resources in the one test binary.
const PREFIX: &str = "onetaskdef";

/// The reserved variable an array child's container reads to pick the work it owns, which is the
/// value two children may never share. Source:
/// `smithy_query(query="doc",shape="ArrayPropertiesDetail",member="index")`.
const ARRAY_INDEX_VARIABLE: &str = "AWS_BATCH_JOB_ARRAY_INDEX";

/// How many children the array under test spawns: more than one, so what one revision serves is
/// several jobs, and few enough that the whole suite is one wave of the fixture's capacity.
const SIZE: i32 = 4;

/// One Amazon ECS call, through the harness's own RPC helper.
async fn ecs(router: &MultiServiceRouter, operation: &str, body: Value) -> Value {
    rpc(
        router,
        "ecs",
        "AmazonEC2ContainerServiceV20141113",
        operation,
        body,
    )
    .await
}

/// The task definition revisions Amazon ECS holds for `family`, as `ListTaskDefinitions` reports
/// them.
async fn revisions_of(router: &MultiServiceRouter, family: &str) -> Vec<String> {
    let body = ecs(
        router,
        "ListTaskDefinitions",
        json!({"familyPrefix": family}),
    )
    .await;
    body["taskDefinitionArns"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|arn| arn.as_str().map(str::to_string))
        .collect()
}

/// The task Amazon ECS holds under `task_arn` in `cluster`, as `DescribeTasks` reports it.
async fn described_task(router: &MultiServiceRouter, cluster: &str, task_arn: &str) -> Value {
    let body = ecs(
        router,
        "DescribeTasks",
        json!({"cluster": cluster, "tasks": [task_arn]}),
    )
    .await;
    body["tasks"][0].clone()
}

/// The `name`d environment variable the container override of `task` carries, or `None`.
fn overridden_variable(task: &Value, name: &str) -> Option<String> {
    task["overrides"]["containerOverrides"]
        .as_array()?
        .iter()
        .flat_map(|overridden| {
            overridden["environment"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .find(|pair| pair["name"].as_str() == Some(name))
        .and_then(|pair| pair["value"].as_str().map(str::to_string))
}

/// The cluster part of an Amazon ECS task ARN, which is the form the sibling suites read it off
/// too: `arn:aws:ecs:<region>:<account>:task/<cluster>/<id>`.
fn cluster_of(task_arn: &str) -> String {
    task_arn.split('/').nth(1).unwrap_or_default().to_string()
}

/// RULE: the jobs of one job definition revision run as ONE Amazon ECS task definition revision,
/// each with its own per-job variables as the overrides its task receives, and a container that
/// runs something else is a revision of its own.
#[tokio::test]
async fn the_jobs_of_one_definition_run_as_one_task_definition_revision() {
    let fixture = fixture(PREFIX).await;
    let router = &fixture.router;
    let definition = format!("{PREFIX}-jd");
    // A program whose output names the index its own child was given, so a child that ran with
    // another's override could not have written it.
    let program = json!([
        "sh",
        "-c",
        format!("echo INDEX=${ARRAY_INDEX_VARIABLE}")
    ]);
    batch(
        router,
        "/v1/registerjobdefinition",
        json!({
            "jobDefinitionName": &definition,
            "type": "container",
            "platformCapabilities": ["FARGATE"],
            "containerProperties": container(&program, &fixture.published),
        }),
    )
    .await;

    // An ARRAY of children and a PLAIN job of the same definition, submitted before either is
    // waited on so they contend for one estate.
    let answered = batch(
        router,
        "/v1/submitjob",
        json!({
            "jobName": format!("{PREFIX}-array"),
            "jobQueue": &fixture.queue,
            "jobDefinition": &definition,
            "arrayProperties": {"size": SIZE},
        }),
    )
    .await;
    let parent_id = answered["jobId"]
        .as_str()
        .unwrap_or_else(|| panic!("expected the array's jobId in {answered}"))
        .to_string();
    let answered = batch(
        router,
        "/v1/submitjob",
        json!({
            "jobName": format!("{PREFIX}-plain"),
            "jobQueue": &fixture.queue,
            "jobDefinition": &definition,
        }),
    )
    .await;
    let plain_id = answered["jobId"]
        .as_str()
        .unwrap_or_else(|| panic!("expected the plain job's jobId in {answered}"))
        .to_string();
    // THE CONTRAST: the same definition with a container override that makes its container run
    // something else, which is a container of its own.
    let answered = batch(
        router,
        "/v1/submitjob",
        json!({
            "jobName": format!("{PREFIX}-overridden"),
            "jobQueue": &fixture.queue,
            "jobDefinition": &definition,
            "containerOverrides": {"command": ["sh", "-c", "echo OVERRIDDEN=1"]},
        }),
    )
    .await;
    let overridden_id = answered["jobId"]
        .as_str()
        .unwrap_or_else(|| panic!("expected the overridden job's jobId in {answered}"))
        .to_string();

    // Every one of them settles on what its own container did.
    let case = "an array, a plain job and an overridden job of one job definition revision";
    let mut ran: Vec<(String, Value)> = Vec::new();
    for index in 0..SIZE {
        let child_id = format!("{parent_id}:{index}");
        let detail = until_terminal(router, case, &child_id).await;
        assert_eq!(
            detail["status"].as_str(),
            Some(SUCCEEDED),
            "case {case:?}: child {index} runs its program, so it settles {SUCCEEDED}, got \
             {detail}"
        );
        ran.push((format!("child {index}"), detail));
    }
    for (name, job_id) in [("the plain job", &plain_id), ("the overridden job", &overridden_id)] {
        let detail = until_terminal(router, case, job_id).await;
        assert_eq!(
            detail["status"].as_str(),
            Some(SUCCEEDED),
            "case {case:?}: {name} runs its program, so it settles {SUCCEEDED}, got {detail}"
        );
        ran.push((name.to_string(), detail));
    }

    // ONE REVISION serves every job whose container runs what the definition states — the array's
    // children and the plain job beside them — and the overridden job's own container is the
    // second revision of that family and the only other one.
    let revisions = revisions_of(router, &definition).await;
    // What each job's TASK runs, read off Amazon ECS: the revision, and the per-job variables the
    // run handed over as its own overrides.
    let mut shared: BTreeSet<String> = BTreeSet::new();
    let mut tasks: BTreeSet<String> = BTreeSet::new();
    let mut ran_as: Vec<(String, String)> = Vec::new();
    for (name, detail) in &ran {
        let task_arn = detail["container"]["taskArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: {name} ran as a task, got {detail}"))
            .to_string();
        tasks.insert(task_arn.clone());
        let task = described_task(router, &cluster_of(&task_arn), &task_arn).await;
        let revision = task["taskDefinitionArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: {name}'s task names its revision, got {task}"))
            .to_string();
        ran_as.push((name.clone(), revision.clone()));
        assert!(
            revisions.contains(&revision),
            "case {case:?}: {name} runs a revision of {definition}, got {revision} of {revisions:?}"
        );
        if name == "the overridden job" {
            // A container of its own, so a revision of its own: not the one the rest share.
            assert!(
                !shared.contains(&revision),
                "case {case:?}: the overridden container is a revision of its own, got \
                 {revision} which the jobs above also run"
            );
        } else {
            shared.insert(revision);
        }
        // The variables this service sets for ONE job travel as that task's overrides.
        let carried = overridden_variable(&task, ARRAY_INDEX_VARIABLE);
        let expected = detail["arrayProperties"]["index"]
            .as_i64()
            .map(|index| index.to_string());
        assert_eq!(
            carried, expected,
            "case {case:?}: {name}'s task carries its own {ARRAY_INDEX_VARIABLE} as an override, \
             got {carried:?} for {expected:?} in {task}"
        );
    }
    assert_eq!(
        shared.len(),
        1,
        "case {case:?}: the children and the plain job run ONE revision between them, got \
         {shared:?} of the family's {revisions:?}, run as {ran_as:?}"
    );
    assert_eq!(
        revisions.len(),
        2,
        "case {case:?}: {SIZE} children and a plain job run as ONE revision of {definition} and \
         the overridden container as one more, got {revisions:?}"
    );
    assert_eq!(
        tasks.len(),
        ran.len(),
        "case {case:?}: every job is a task of its own, got {tasks:?}"
    );
}
