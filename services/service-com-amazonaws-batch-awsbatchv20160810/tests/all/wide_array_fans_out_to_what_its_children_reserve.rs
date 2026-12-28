// SPDX-License-Identifier: CC0-1.0

//! What the children of a WIDE array job PRODUCE once the fan-out really happens — driven end to
//! end over the wire against the services that own the facts: Batch, Amazon ECS, Amazon VPC, IAM,
//! CloudWatch Logs and Amazon S3 on one engine.
//!
//! The RULE under test: **each child of an array job is an INDEPENDENT run of the one program its
//! job definition declares, performed with the reserved array-index variable set to its own index
//! and as the job role its container names — `ContainerProperties$jobRoleArn` is "the IAM role
//! that the container can assume for Amazon Web Services permissions" — so every child of a
//! twenty-four wide array reads its own input object and writes its own output object, as its own
//! Amazon ECS task with its own single attempt and its own exit status, and a write the policies
//! in force on that role do not allow is refused by the object store rather than carried out.**
//!
//! Which of those children run TOGETHER is `ComputeResource$maxvCpus`'s, pinned over a table of
//! reservations and maxima by
//! [`crate::fractional_vcpu_reservations_fill_the_published_maximum`] and at this width by
//! [`crate::wide_array_drains_under_its_capacity_cap`]; what those two drive is an array whose
//! children only print. What this suite adds is what a fanned-out array has DONE at the end of it:
//! twenty-four distinct objects, each holding the SHA-256 of its own shard and of no other, which
//! a wave that is reported but never run leaves absent — and the job role's own scope, read off a
//! second job under the same role.
//!
//! Sources: `smithy_query(query="shape",shape="ArrayProperties,ArrayPropertiesDetail")` for the
//! array's `size`, a child's `index` and a parent's `statusSummary`,
//! `smithy_query(query="shape",shape="AttemptDetail,AttemptContainerDetail")` for the attempt and
//! its `taskArn`, `smithy_query(query="shape",shape="JobStatus")` for the statuses,
//! `smithy_query(query="doc",shape="ListJobsRequest",member="arrayJobId")` for the enumeration,
//! `smithy_query(query="doc",shape="ContainerProperties",member="jobRoleArn")` for the role, and
//! `smithy_query(query="doc",shape="ResourceRequirement",member="value")` for the Fargate
//! `VCPU`/`MEMORY` pairing the children are registered with.
//!
//! Nothing here asserts on elapsed time, nothing sleeps outside a poll loop and nothing is written
//! to disk: every wait looks again for the CONDITION under a generous deadline, and what the
//! assertions read is the state the jobs, the bucket and the log group report.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use smithy_server_runtime::MultiServiceRouter;

use crate::fargate_job_execution_role_and_task_tags::{
    batch, ec2, element, execution_role, iam, rpc, DEFAULT_ROUTE, FAILED, IMAGE, POLL_INTERVAL,
    PUBLISHED_EXECUTION_POLICY, REGION, SUCCEEDED, VALID,
};

/// Every `JobStatus` the model declares, which is how an array's children are enumerated:
/// `ListJobs` narrows to `RUNNING` when the request names no status, and a settled array's
/// children are in none of the live ones. Source: `smithy_query(query="shape",shape="JobStatus")`.
const JOB_STATUSES: &[&str] = &[
    "SUBMITTED",
    "PENDING",
    "RUNNABLE",
    "STARTING",
    "RUNNING",
    "SUCCEEDED",
    "FAILED",
];

/// The `JobStatus` values no child of a settled array is in any more.
const LIVE_STATUSES: &[&str] = &["SUBMITTED", "PENDING", "RUNNABLE", "STARTING", "RUNNING"];

/// How long the array is given to settle, polled for the CONDITION rather than waited out: many
/// times the spans the job plane and the Amazon ECS tasks behind it really take, so a loaded host
/// delays the case instead of breaking it.
const SETTLES_WITHIN: Duration = Duration::from_secs(240);

/// How long the setup is given to bring the compute environment and its queue to `VALID`.
const SETUP_WITHIN: Duration = Duration::from_secs(120);

/// The bucket the array reads its shards from and writes its results to.
const BUCKET: &str = "widearray-shards";

/// The array's own numbers: twenty-four children, each reserving a quarter of a vCPU against the
/// four the environment publishes, so the fan-out really is a fan-out and really drains in waves.
const SIZE: i32 = 24;
const MAX_VCPUS: i64 = 4;

/// How many of those children the published maximum holds at one instant — `maxvCpus / VCPU`,
/// stated from the two numbers above rather than read out of the implementation. The EQUALITY is
/// [`crate::wide_array_drains_under_its_capacity_cap`]'s; what is asserted here is that the width
/// is never exceeded and that the array really did divide into waves.
const CONCURRENCY: usize = 16;

/// The case every assertion below names.
const CASE: &str = "a 24-shard array of quarter-vCPU children under a prefix-scoped job role";

/// A SigV4 credential scope naming Amazon S3, which is what routes the object calls below — the
/// one call shape the sibling harness has no helper for. The key id and signature are not
/// credentials: this harness runs with request authentication off.
fn s3_authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/s3/aws4_request, \
         SignedHeaders=host, Signature=0000"
    )
}

/// AWS Batch, Amazon ECS, Amazon EC2, CloudWatch Logs, IAM and Amazon S3 on ONE shared engine, the
/// way `core/router/src/lib.rs` mounts every service.
///
/// Amazon S3 is mounted beside the five the sibling suites mount because the containers under test
/// READ and WRITE objects: the object a child wrote is the object a later `GetObject` of that
/// bucket reads, and the refusal the out-of-scope write gets is that service's own.
///
/// `pub(crate)` for the sibling suites whose containers read and write objects too
/// ([`crate::array_child_writes_what_its_own_run_composed`],
/// [`crate::array_children_report_their_own_container`]): one mounting of these six services, so no
/// suite drives a different estate from the one beside it.
pub(crate) fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_batch_awsbatchv20160810::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        engine,
    ));
    router
}

/// One CloudWatch Logs call, through the harness's own RPC helper.
async fn logs(router: &MultiServiceRouter, operation: &str, body: Value) -> Value {
    rpc(router, "logs", "Logs_20140328", operation, body).await
}

/// One Amazon S3 call, answered as (status, body text). `pub(crate)` for the sibling suite that
/// watches the children's own objects.
pub(crate) async fn s3(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: &[u8],
) -> (u16, String) {
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://s3.{REGION}.amazonaws.com{path}"))
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("authorization", s3_authorization())
        .body(bytes::Bytes::copy_from_slice(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.into_body().as_ref()).to_string();
    (status, text)
}

/// The network the tasks are placed in: a VPC, one subnet, one security group and a way off the
/// VPC, all minted through Amazon EC2's own API. Answers (subnet, security group).
///
/// `pub(crate)` for the sibling suite, whose tasks need the same way to the registry.
pub(crate) async fn network(router: &MultiServiceRouter) -> (String, String) {
    let vpc = element(
        &ec2(router, "CreateVpc", &[("CidrBlock", "10.97.0.0/16")]).await,
        "vpcId",
    );
    let subnet = element(
        &ec2(
            router,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", "10.97.1.0/24"),
                ("AvailabilityZone", &format!("{REGION}a")),
            ],
        )
        .await,
        "subnetId",
    );
    let security_group = element(
        &ec2(
            router,
            "CreateSecurityGroup",
            &[
                ("GroupName", "widearray-group"),
                ("GroupDescription", "the-group-this-suites-tasks-run-under"),
                ("VpcId", vpc.as_str()),
            ],
        )
        .await,
        "groupId",
    );
    let gateway = element(
        &ec2(router, "CreateInternetGateway", &[]).await,
        "internetGatewayId",
    );
    ec2(
        router,
        "AttachInternetGateway",
        &[
            ("InternetGatewayId", gateway.as_str()),
            ("VpcId", vpc.as_str()),
        ],
    )
    .await;
    let table = element(
        &ec2(router, "CreateRouteTable", &[("VpcId", vpc.as_str())]).await,
        "routeTableId",
    );
    ec2(
        router,
        "AssociateRouteTable",
        &[
            ("RouteTableId", table.as_str()),
            ("SubnetId", subnet.as_str()),
        ],
    )
    .await;
    ec2(
        router,
        "CreateRoute",
        &[
            ("RouteTableId", table.as_str()),
            ("DestinationCidrBlock", DEFAULT_ROUTE),
            ("GatewayId", gateway.as_str()),
        ],
    )
    .await;
    (subnet, security_group)
}

/// A MANAGED Fargate compute environment publishing [`MAX_VCPUS`] and a queue over it, polled
/// until both report `VALID`; answers the queue's name.
async fn queue_over(router: &MultiServiceRouter, subnet: &str, security_group: &str) -> String {
    let environment = String::from("widearray-ce");
    let queue = String::from("widearray-queue");
    batch(
        router,
        "/v1/createcomputeenvironment",
        json!({
            "computeEnvironmentName": &environment,
            "type": "MANAGED",
            "computeResources": {
                "type": "FARGATE",
                "maxvCpus": MAX_VCPUS,
                "subnets": [subnet],
                "securityGroupIds": [security_group],
            },
        }),
    )
    .await;
    batch(
        router,
        "/v1/createjobqueue",
        json!({
            "jobQueueName": &queue,
            "priority": 1,
            "computeEnvironmentOrder": [{"order": 1, "computeEnvironment": &environment}],
        }),
    )
    .await;
    let deadline = Instant::now() + SETUP_WITHIN;
    loop {
        let environments = batch(
            router,
            "/v1/describecomputeenvironments",
            json!({"computeEnvironments": [&environment]}),
        )
        .await;
        let queues = batch(
            router,
            "/v1/describejobqueues",
            json!({"jobQueues": [&queue]}),
        )
        .await;
        if environments["computeEnvironments"][0]["status"].as_str() == Some(VALID)
            && queues["jobQueues"][0]["status"].as_str() == Some(VALID)
        {
            return queue;
        }
        assert!(
            Instant::now() < deadline,
            "setup: the compute environment and the queue never both reached {VALID}, last \
             {environments} {queues}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `containerProperties` of a Fargate job definition that runs `program` as `job_role`.
fn container(program: &str, execution_role: &str, job_role: &str, group: &str) -> Value {
    json!({
        "image": IMAGE,
        "command": ["sh", "-c", program],
        // "For jobs that run on Fargate resources, you must provide an execution role"
        // (`ContainerProperties$executionRoleArn`); the JOB role is what the container's own
        // calls are judged against.
        "executionRoleArn": execution_role,
        "jobRoleArn": job_role,
        // The public address an internet gateway carries traffic for, which is what lets the
        // task's interface reach the registry the image names.
        "networkConfiguration": {"assignPublicIp": "ENABLED"},
        // One of the `VCPU`/`MEMORY` pairs `ResourceRequirement$value` documents for Fargate.
        "resourceRequirements": [
            {"type": "VCPU", "value": "0.25"},
            {"type": "MEMORY", "value": "512"},
        ],
        "logConfiguration": {
            "logDriver": "awslogs",
            "options": {"awslogs-group": group},
        },
    })
}

/// The `JobDetail` `DescribeJobs` reports for each of `ids`, in the order asked for — ONE call, so
/// every value is read from one instant of the store.
async fn described(router: &MultiServiceRouter, ids: &[String]) -> Vec<Value> {
    let body = batch(router, "/v1/describejobs", json!({"jobs": ids})).await;
    let answered = body["jobs"].as_array().cloned().unwrap_or_default();
    ids.iter()
        .map(|id| {
            answered
                .iter()
                .find(|detail| detail["jobId"].as_str() == Some(id.as_str()))
                .cloned()
                .unwrap_or(Value::Null)
        })
        .collect()
}

/// Look again until `job_id` reports a terminal `JobStatus`, and answer its detail.
async fn until_terminal(router: &MultiServiceRouter, job_id: &str) -> Value {
    let deadline = Instant::now() + SETTLES_WITHIN;
    loop {
        let detail = described(router, &[job_id.to_string()]).await.remove(0);
        let status = detail["status"].as_str().unwrap_or_default();
        if status == SUCCEEDED || status == FAILED {
            return detail;
        }
        assert!(
            Instant::now() < deadline,
            "case {CASE:?}: expected {job_id} to settle inside {SETTLES_WITHIN:?}, last {detail}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The ids `ListJobs` enumerates for the array `parent_id` across EVERY `JobStatus`, sorted.
async fn listed_children(router: &MultiServiceRouter, parent_id: &str) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for status in JOB_STATUSES {
        let body = batch(
            router,
            "/v1/listjobs",
            json!({"arrayJobId": parent_id, "jobStatus": status}),
        )
        .await;
        ids.extend(
            body["jobSummaryList"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .filter_map(|summary| summary["jobId"].as_str().map(str::to_string)),
        );
    }
    ids.sort_unstable();
    ids
}

/// How many of `windows` — each a child's own (`startedAt`, `stoppedAt`) — are open at once at the
/// deepest instant any of them starts.
///
/// A window is open from the instant the child started up to, but not including, the instant it
/// stopped, so two children that merely touch at one millisecond do not count as overlapping.
fn deepest_overlap(windows: &[(i64, i64)]) -> usize {
    windows
        .iter()
        .map(|(start, _)| {
            windows
                .iter()
                .filter(|(other_start, other_stop)| other_start <= start && start < other_stop)
                .count()
        })
        .max()
        .unwrap_or_default()
}

/// The body of input shard `index`, whose SHA-256 its own child must write back.
fn shard_body(index: i32) -> String {
    format!("the-bytes-of-shard-{index}-and-nothing-else")
}

/// RULE: every child of a twenty-four wide array is an independent run under the job role its
/// container names — its own task, its own single attempt, its own exit status — so the bucket
/// holds one object per child carrying the digest of that child's own shard, and a write outside
/// the prefix that role grants is refused rather than carried out.
#[tokio::test]
async fn every_child_of_a_wide_array_writes_its_own_object_under_the_job_role() {
    let router = router();

    // The bucket and the input shards, written by this client before anything is submitted.
    let (status, text) = s3(&router, "PUT", &format!("/{BUCKET}"), b"").await;
    assert_eq!(status, 200, "setup: CreateBucket answered {status}: {text}");
    let mut digests: Vec<String> = Vec::with_capacity(SIZE as usize);
    for index in 0..SIZE {
        let body = shard_body(index);
        let (status, text) = s3(
            &router,
            "PUT",
            &format!("/{BUCKET}/in/shard-{index}"),
            body.as_bytes(),
        )
        .await;
        assert_eq!(
            status, 200,
            "setup: PutObject in/shard-{index} answered {status}: {text}"
        );
        digests.push(format!("{:x}", Sha256::digest(body.as_bytes())));
    }

    let (subnet, security_group) = network(&router).await;
    // The EXECUTION role, carrying the policy AWS publishes for a task execution role, and the
    // JOB role beside it: the latter may READ under `in/` and WRITE under `out/`, and nothing
    // else — the scope the out-of-scope write below is refused by.
    let task_execution_role =
        execution_role(&router, "wideArrayExec", &[PUBLISHED_EXECUTION_POLICY]).await;
    let job_role = execution_role(&router, "wideArrayJob", &[]).await;
    iam(
        &router,
        "PutRolePolicy",
        &[
            ("RoleName", "wideArrayJob".to_string()),
            ("PolicyName", "wideArrayShardAccess".to_string()),
            (
                "PolicyDocument",
                json!({
                    "Version": "2012-10-17",
                    "Statement": [
                        {
                            "Effect": "Allow",
                            "Action": "s3:GetObject",
                            "Resource": format!("arn:aws:s3:::{BUCKET}/in/*"),
                        },
                        {
                            "Effect": "Allow",
                            "Action": "s3:PutObject",
                            "Resource": format!("arn:aws:s3:::{BUCKET}/out/*"),
                        },
                    ],
                })
                .to_string(),
            ),
        ],
    )
    .await;

    let group = String::from("/emulator/batch/widearray-shards");
    logs(&router, "CreateLogGroup", json!({"logGroupName": &group})).await;
    let queue = queue_over(&router, &subnet, &security_group).await;

    // Each child reads ITS OWN shard and writes that shard's digest back under `out/`.
    let shard_program = format!(
        "DIGEST=$(aws s3 cp s3://{BUCKET}/in/shard-$AWS_BATCH_JOB_ARRAY_INDEX - | sha256sum | \
         cut -c1-64); printf '%s' \"$DIGEST\" | aws s3 cp - \
         s3://{BUCKET}/out/shard-$AWS_BATCH_JOB_ARRAY_INDEX"
    );
    // The probe: one write inside the prefix the role grants and one outside it, each followed by
    // the status its command exited with.
    let probe_program = format!(
        "printf inside | aws s3 cp - s3://{BUCKET}/out/probe; echo INSIDE=$?; \
         printf outside | aws s3 cp - s3://{BUCKET}/elsewhere/probe; echo OUTSIDE=$?"
    );
    for (name, program) in [("shard", &shard_program), ("probe", &probe_program)] {
        batch(
            &router,
            "/v1/registerjobdefinition",
            json!({
                "jobDefinitionName": format!("widearray-jd-{name}"),
                "type": "container",
                "platformCapabilities": ["FARGATE"],
                "containerProperties": container(program, &task_execution_role, &job_role, &group),
            }),
        )
        .await;
    }

    // Both jobs are submitted before either is waited on, so they contend for the one estate.
    let answered = batch(
        &router,
        "/v1/submitjob",
        json!({
            "jobName": "widearray-shards",
            "jobQueue": &queue,
            "jobDefinition": "widearray-jd-shard",
            "arrayProperties": {"size": SIZE},
        }),
    )
    .await;
    let parent_id = answered["jobId"]
        .as_str()
        .unwrap_or_else(|| panic!("expected the array's jobId in {answered}"))
        .to_string();
    let answered = batch(
        &router,
        "/v1/submitjob",
        json!({
            "jobName": "widearray-probe",
            "jobQueue": &queue,
            "jobDefinition": "widearray-jd-probe",
        }),
    )
    .await;
    let probe_id = answered["jobId"]
        .as_str()
        .unwrap_or_else(|| panic!("expected the probe job's jobId in {answered}"))
        .to_string();

    // THE PARENT settles on what its children add up to.
    let parent = until_terminal(&router, &parent_id).await;
    assert_eq!(
        parent["status"].as_str(),
        Some(SUCCEEDED),
        "case {CASE:?}: every child's program exits zero, so the parent settles {SUCCEEDED}, got \
         {parent}"
    );
    let summary = &parent["arrayProperties"]["statusSummary"];
    assert_eq!(
        summary[SUCCEEDED].as_i64(),
        Some(i64::from(SIZE)),
        "case {CASE:?}: expected all {SIZE} children counted as {SUCCEEDED}, got {parent}"
    );
    assert_eq!(
        summary[FAILED].as_i64(),
        Some(0),
        "case {CASE:?}: no child failed, so {FAILED} counts none, got {parent}"
    );
    for live in LIVE_STATUSES {
        assert_eq!(
            summary[*live].as_i64(),
            Some(0),
            "case {CASE:?}: every child is terminal, so {live} counts none, got {parent}"
        );
    }

    let child_ids: Vec<String> = (0..SIZE).map(|index| format!("{parent_id}:{index}")).collect();
    let mut sorted_ids = child_ids.clone();
    sorted_ids.sort_unstable();
    assert_eq!(
        listed_children(&router, &parent_id).await,
        sorted_ids,
        "case {CASE:?}: expected the statuses to enumerate exactly the array's {SIZE} children"
    );

    // EACH CHILD is a run of its own: its own index, its own task, its own single attempt and the
    // status its own program exited with.
    let details = described(&router, &child_ids).await;
    let mut tasks: BTreeSet<String> = BTreeSet::new();
    let mut windows: Vec<(i64, i64)> = Vec::with_capacity(details.len());
    for (index, detail) in details.iter().enumerate() {
        let child = format!("{CASE}: child {index}");
        assert_eq!(
            detail["status"].as_str(),
            Some(SUCCEEDED),
            "case {child}: expected the child to settle {SUCCEEDED}, got {detail}"
        );
        assert_eq!(
            detail["arrayProperties"]["index"].as_i64(),
            i32::try_from(index).ok().map(i64::from),
            "case {child}: expected the child to report its own index, got {detail}"
        );
        assert_eq!(
            detail["container"]["exitCode"].as_i64(),
            Some(0),
            "case {child}: expected the status its program exited with, got {detail}"
        );
        assert_eq!(
            detail["attempts"].as_array().map(Vec::len),
            Some(1),
            "case {child}: one placement is one attempt, got {detail}"
        );
        let task = detail["container"]["taskArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {child}: expected the task it ran as, got {detail}"))
            .to_string();
        assert_eq!(
            detail["attempts"][0]["container"]["taskArn"].as_str(),
            Some(task.as_str()),
            "case {child}: the attempt and the container report one task, got {detail}"
        );
        tasks.insert(task);
        let started = detail["startedAt"].as_i64().unwrap_or_else(|| {
            panic!("case {child}: a child whose container ran reports startedAt, got {detail}")
        });
        let stopped = detail["stoppedAt"].as_i64().unwrap_or_else(|| {
            panic!("case {child}: a child whose container ran reports stoppedAt, got {detail}")
        });
        windows.push((started, stopped));
    }
    assert_eq!(
        tasks.len(),
        details.len(),
        "case {CASE:?}: {SIZE} children are {SIZE} Amazon ECS tasks, got {tasks:?}"
    );

    // The published maximum is a bound, and more children than it holds is a fan-out that really
    // divided into waves: the equality is `wide_array_drains_under_its_capacity_cap`'s.
    let deepest = deepest_overlap(&windows);
    assert!(
        deepest <= CONCURRENCY,
        "case {CASE:?}: {MAX_VCPUS} published vCPUs hold at most {CONCURRENCY} quarter-vCPU \
         children at once, got {deepest} overlapping of the windows {windows:?}"
    );
    let earliest_stop = windows.iter().map(|(_, stop)| *stop).min().unwrap_or(0);
    assert!(
        windows.iter().any(|(start, _)| *start >= earliest_stop),
        "case {CASE:?}: more children than the maximum holds, so one of them starts only once \
         another has stopped, got the windows {windows:?}"
    );

    // WHAT THE CHILDREN PRODUCED: one object per child, each holding the digest of its own shard
    // and of no other — a wave that was reported but never run would leave the prefix empty.
    for index in 0..SIZE {
        let (status, text) = s3(&router, "GET", &format!("/{BUCKET}/out/shard-{index}"), b"").await;
        assert_eq!(
            status, 200,
            "case {CASE:?}: child {index} ran, so out/shard-{index} exists, got {status}: {text}"
        );
        assert_eq!(
            text, digests[index as usize],
            "case {CASE:?}: out/shard-{index} holds the SHA-256 of in/shard-{index}"
        );
    }

    // THE JOB ROLE's own scope, read off a second job under the same role: the write inside the
    // prefix it grants lands, the one outside it is refused and nothing is written.
    let probe = until_terminal(&router, &probe_id).await;
    assert_eq!(
        probe["status"].as_str(),
        Some(SUCCEEDED),
        "case {CASE:?}: the probe program's last command exits zero on nothing, so the job itself \
         settles {SUCCEEDED}, got {probe}"
    );
    let (status, text) = s3(&router, "GET", &format!("/{BUCKET}/out/probe"), b"").await;
    assert_eq!(
        (status, text.as_str()),
        (200, "inside"),
        "case {CASE:?}: the in-scope write of the job role is carried out"
    );
    let (status, text) = s3(&router, "GET", &format!("/{BUCKET}/elsewhere/probe"), b"").await;
    assert_eq!(
        status, 404,
        "case {CASE:?}: the write outside the job role's prefix is refused, so nothing is there, \
         got {status}: {text}"
    );

    // The refusal the container was answered is the object store's own, delivered to the stream
    // that container wrote to.
    let stream = probe["container"]["logStreamName"]
        .as_str()
        .unwrap_or_else(|| panic!("case {CASE:?}: expected the probe's stream, got {probe}"))
        .to_string();
    let deadline = Instant::now() + SETTLES_WITHIN;
    let lines = loop {
        let events = logs(
            &router,
            "GetLogEvents",
            json!({
                "logGroupName": &group,
                "logStreamName": &stream,
                "startFromHead": true,
            }),
        )
        .await;
        let lines: Vec<String> = events["events"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|event| event["message"].as_str().map(str::to_string))
            .collect();
        if lines.iter().any(|line| line.starts_with("OUTSIDE=")) {
            break lines;
        }
        assert!(
            Instant::now() < deadline,
            "case {CASE:?}: expected the probe's own lines in {stream}, got {lines:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };
    assert!(
        lines.iter().any(|line| line == "INSIDE=0"),
        "case {CASE:?}: the in-scope write succeeds, so its command exits zero, got {lines:?}"
    );
    assert!(
        lines.iter().any(|line| line.contains("AccessDenied")),
        "case {CASE:?}: the out-of-scope write is refused AccessDenied by the object store, got \
         {lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("OUTSIDE=") && line != "OUTSIDE=0"),
        "case {CASE:?}: a refused write is a failed command, so it exits non-zero, got {lines:?}"
    );
}
