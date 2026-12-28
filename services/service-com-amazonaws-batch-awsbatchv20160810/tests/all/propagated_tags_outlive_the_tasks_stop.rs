// SPDX-License-Identifier: CC0-1.0

//! What becomes of the tags a propagating job put on its Amazon ECS task once that task has
//! STOPPED, driven over the wire against the services that own the resources.
//!
//! The RULE under test: **the tag set a Batch job propagates is written onto the Amazon ECS
//! task when that task is CREATED, so it is the set the task carries for the whole of its life
//! — including after it has reached its terminal `STOPPED` status, which Amazon ECS goes on
//! reporting the task under — and a job that asks for no propagation carries none at any point
//! of it.** `JobDetail$propagateTags` is "whether to propagate the tags from the job or job
//! definition to the corresponding Amazon ECS task. If no value is specified, the tags aren't
//! propagated. Tags can only be propagated to the tasks during task creation. For tags with the
//! same name, job tags are given priority over job definitions tags", and `DescribeTasks` is
//! documented to serve a stopped task for the window that follows its stop. The task is the one
//! the job publishes (`AttemptContainerDetail$taskArn`) in the cluster its compute environment
//! publishes (`ComputeEnvironmentDetail$ecsClusterArn`).
//!
//! Only a stop the task carried out ON ITS OWN ACCOUNT is read here — `Task$stopCode`
//! `EssentialContainerExited`, "the task stopped because an essential container exited" — which
//! is the stop a job whose container ran to its exit leaves behind. A stop a CALLER asked for is
//! a different fact about the task ("any tags associated with the task will be deleted",
//! `StopTask`) and is not this rule's subject.
//!
//! The rows differ along what the rule generalises over: which side asks for the propagation
//! (the job definition, the submit, neither) and which side carries tags (both with a shared
//! key, the job alone, both while nothing propagates).
//!
//! What is NOT asserted here, because other suites assert it: the merge itself read off a live
//! task (`propagated_tag_set_is_a_union_the_job_wins.rs`, `propagated_task_tags.rs`) and what a
//! job reports off a run nothing performed (`propagated_task_tags.rs`).
//!
//! Sources: `smithy_query(query="doc",shape="JobDetail",member="propagateTags")` for the
//! propagation and its tie-break;
//! `smithy_query(query="shape",shape="AttemptContainerDetail")` for the attempt's `taskArn`;
//! `smithy_query(query="shape",shape="TaskStopCode",model_path="services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/smithy-model/com-amazonaws-ecs-amazonec2containerservicev20141113.json")`
//! for the stop codes and
//! `smithy_query(query="doc",shape="DescribeTasksRequest",member="include",model_path="services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/smithy-model/com-amazonaws-ecs-amazonec2containerservicev20141113.json")`
//! for the `TAGS` field.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for.
const REGION: &str = "us-east-1";

/// The account this emulator mints its ARNs under, which the execution role below names.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The `/16` this suite's VPC is carved out of, and the `/24` its one subnet takes.
const VPC_CIDR: &str = "10.79.0.0/16";
const SUBNET_CIDR: &str = "10.79.1.0/24";

/// The destination of a default route, which is what gives this suite's subnet a way off its
/// VPC — and so a way to the registry the container's image is fetched from, which the run of
/// its program waits on.
const DEFAULT_ROUTE: &str = "0.0.0.0/0";

/// The image every job definition below runs.
const IMAGE: &str = "registry.example.com/simparity/batch-stopped-task-tags:1";

/// The compute environment, the queue and the Amazon ECS cluster behind them, which every row
/// shares: the rule is about the TASK, so one estate serves all of them and their spans run
/// together.
const ENVIRONMENT: &str = "batch-stopped-task-tags-ce";
const QUEUE: &str = "batch-stopped-task-tags-queue";

/// The tag keys the rows use: one only the job definition carries, one only the job carries,
/// and one BOTH carry — the key whose tie-break the rule names.
const DEFINITION_KEY: &str = "stoppedTaskTagFromDefinition";
const JOB_KEY: &str = "stoppedTaskTagFromJob";
const SHARED_KEY: &str = "stoppedTaskTagShared";

/// The values each side writes, so a merged set says which side a key came from.
const FROM_DEFINITION: &str = "written-by-the-job-definition";
const FROM_JOB: &str = "written-by-the-job";

/// `Task$lastStatus` of a task that has stopped, the terminal status of the task lifecycle.
const TASK_STOPPED: &str = "STOPPED";

/// The `TaskStopCode` of a task that stopped on the account of its own container: "the task
/// stopped because an essential container exited".
const ESSENTIAL_CONTAINER_EXITED: &str = "EssentialContainerExited";

/// How long a wait below gives the clocks: far above the spans Batch and Amazon ECS give the
/// moves a placed job's task makes. Every wait looks again for the CONDITION rather than
/// sleeping a fixed stretch, so a loaded machine delays a row instead of breaking it.
const DEADLINE: Duration = Duration::from_secs(180);

/// How long one look waits before the next.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// One row of the table: which side asks for the propagation, which side carries tags, and the
/// set the task must carry — before and after its stop.
struct Row {
    case: &'static str,
    /// `RegisterJobDefinition$propagateTags`, left out of the request when false.
    definition_propagates: bool,
    /// `SubmitJob$propagateTags`, left out of the request when `None`.
    job_propagates: Option<bool>,
    definition_tags: &'static [(&'static str, &'static str)],
    job_tags: &'static [(&'static str, &'static str)],
    /// The tags the Amazon ECS task must carry.
    propagated: &'static [(&'static str, &'static str)],
}

/// Both sides' tags, sharing one key — the input the tie-break is read off.
const BOTH_SIDES_DEFINITION: &[(&str, &str)] = &[
    (DEFINITION_KEY, FROM_DEFINITION),
    (SHARED_KEY, FROM_DEFINITION),
];
const BOTH_SIDES_JOB: &[(&str, &str)] = &[(JOB_KEY, FROM_JOB), (SHARED_KEY, FROM_JOB)];
const BOTH_SIDES_MERGED: &[(&str, &str)] = &[
    (DEFINITION_KEY, FROM_DEFINITION),
    (JOB_KEY, FROM_JOB),
    (SHARED_KEY, FROM_JOB),
];

/// The table. Its rows differ along what the rule generalises over — see the module header.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the job definition asks for the propagation, both sides carry tags",
            definition_propagates: true,
            job_propagates: None,
            definition_tags: BOTH_SIDES_DEFINITION,
            job_tags: BOTH_SIDES_JOB,
            propagated: BOTH_SIDES_MERGED,
        },
        Row {
            case: "the submit asks for the propagation, only the job carries tags",
            definition_propagates: false,
            job_propagates: Some(true),
            definition_tags: &[],
            job_tags: &[(JOB_KEY, FROM_JOB)],
            propagated: &[(JOB_KEY, FROM_JOB)],
        },
        Row {
            // The boundary: neither side asks, so neither side's tags travel — "if no value is
            // specified, the tags aren't propagated".
            case: "neither side asks for the propagation",
            definition_propagates: false,
            job_propagates: None,
            definition_tags: BOTH_SIDES_DEFINITION,
            job_tags: BOTH_SIDES_JOB,
            propagated: &[],
        },
    ]
}

/// AWS Batch, Amazon ECS, Amazon EC2 and CloudWatch Logs on ONE shared engine, the way the
/// assembled router mounts every service: the task a placed job runs as is Amazon ECS's
/// resource, the subnet and security group its placement names are Amazon VPC's, and the log
/// stream its container writes to is CloudWatch Logs'.
fn router() -> MultiServiceRouter {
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
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 credential scope naming `service`, which is what routes the request. The key id and
/// signature are not credentials: this harness runs with request authentication off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000"
    )
}

/// The parsed body of a response, or the text it carried when that is not JSON.
fn decoded(payload: &[u8]) -> Value {
    if payload.is_empty() {
        return Value::Null;
    }
    serde_json::from_slice(payload)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(payload).into_owned()))
}

/// One AWS Batch call, as a client makes it: `POST /v1/<operation>` with a JSON body.
async fn batch(router: &MultiServiceRouter, uri: &str, body: Value) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://batch.{REGION}.amazonaws.com{uri}"))
        .header("host", format!("batch.{REGION}.amazonaws.com"))
        .header("authorization", authorization("batch"))
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered = decoded(response.into_body().as_ref());
    assert_eq!(
        status, 200,
        "case {uri}: expected HTTP 200, got {status} with {answered}"
    );
    answered
}

/// One Amazon ECS call, as a client makes it.
async fn ecs(router: &MultiServiceRouter, operation: &str, body: Value) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ecs.{REGION}.amazonaws.com"))
        .header("authorization", authorization("ecs"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AmazonEC2ContainerServiceV20141113.{operation}"),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered = decoded(response.into_body().as_ref());
    assert_eq!(
        status, 200,
        "case ecs {operation}: expected HTTP 200, got {status} with {answered}"
    );
    answered
}

/// One Amazon EC2 call: an `ec2Query` service, so a form body naming the action, answered as
/// XML. Every value below is a literal nothing form encoding exists for, so the body carries
/// them as they are.
async fn ec2(router: &MultiServiceRouter, action: &str, params: &[(&str, &str)]) -> String {
    let mut body = format!("Action={action}&Version=2016-11-15");
    for (name, value) in params {
        assert!(
            !value.contains(['&', '=', '+', '%', ' ']),
            "setup: the value of {name} needs form escaping: {value:?}"
        );
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(value);
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ec2.{REGION}.amazonaws.com"))
        .header("authorization", authorization("ec2"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(bytes::Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "setup: EC2 {action} must succeed, got {status} with {text}"
    );
    text
}

/// The text of the first `<name>` element of an XML answer: the id Amazon EC2 minted.
fn element(xml: &str, name: &str) -> String {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let from = xml
        .find(&open)
        .unwrap_or_else(|| panic!("setup: expected a {name} in {xml}"))
        + open.len();
    let rest = &xml[from..];
    let to = rest
        .find(&close)
        .unwrap_or_else(|| panic!("setup: expected a closing {name} in {xml}"));
    rest[..to].to_string()
}

/// One tag list as the JSON map both Batch tag members take.
fn tag_map(tags: &[(&str, &str)]) -> Value {
    Value::Object(
        tags.iter()
            .map(|(key, value)| ((*key).to_string(), Value::String((*value).to_string())))
            .collect(),
    )
}

/// The same pairs as a map, for comparing with what Amazon ECS reports.
fn expected_map(tags: &[(&str, &str)]) -> BTreeMap<String, String> {
    tags.iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// The `{key, value}` list a described Amazon ECS task reports its tags as, read into a map so a
/// comparison does not depend on the order the entries came back in.
fn task_tags(task: &Value) -> BTreeMap<String, String> {
    task["tags"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|tag| {
            Some((
                tag["key"].as_str()?.to_string(),
                tag["value"].as_str().unwrap_or_default().to_string(),
            ))
        })
        .collect()
}

/// The network every placement names, built through Amazon EC2's own API so every id is one
/// that service minted and holds — with a way off the VPC, so the registry the container's
/// image names is reachable from the subnet its task is placed in.
async fn network_of(router: &MultiServiceRouter) -> (String, String) {
    let vpc = element(
        &ec2(router, "CreateVpc", &[("CidrBlock", VPC_CIDR)]).await,
        "vpcId",
    );
    let subnet = element(
        &ec2(
            router,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", SUBNET_CIDR),
                ("AvailabilityZone", &format!("{REGION}a")),
            ],
        )
        .await,
        "subnetId",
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
    let security_group = element(
        &ec2(
            router,
            "CreateSecurityGroup",
            &[
                ("GroupName", "batch-stopped-task-tags"),
                ("GroupDescription", "the-group-this-suites-tasks-run-under"),
                ("VpcId", vpc.as_str()),
            ],
        )
        .await,
        "groupId",
    );
    (subnet, security_group)
}

/// Look again until the compute environment reports `VALID`, and answer the Amazon ECS cluster
/// it publishes then.
async fn until_environment_valid(router: &MultiServiceRouter) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let body = batch(
            router,
            "/v1/describecomputeenvironments",
            json!({"computeEnvironments": [ENVIRONMENT]}),
        )
        .await;
        let described = &body["computeEnvironments"][0];
        if described["status"].as_str() == Some("VALID") {
            return described["ecsClusterArn"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("setup: a VALID environment publishes its cluster, got {body}")
                })
                .to_string();
        }
        assert!(
            Instant::now() < deadline,
            "setup: the compute environment never reached VALID, last {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look again until the job queue reports `VALID`.
async fn until_queue_valid(router: &MultiServiceRouter) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let body = batch(router, "/v1/describejobqueues", json!({"jobQueues": [QUEUE]})).await;
        if body["jobQueues"][0]["status"].as_str() == Some("VALID") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "setup: the job queue never reached VALID, last {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look again until `job_id` has been PLACED — each container attempt receives a task ARN when
/// it reaches `STARTING` — and answer the ARN of the task it was placed as.
async fn until_placed(router: &MultiServiceRouter, case: &str, job_id: &str) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let body = batch(router, "/v1/describejobs", json!({"jobs": [job_id]})).await;
        let detail = body["jobs"][0].clone();
        if let Some(task_arn) = detail["attempts"][0]["container"]["taskArn"].as_str() {
            return task_arn.to_string();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the job was never placed as a task, last {detail}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look again until `job_id` reports a terminal `JobStatus`, and answer its detail.
async fn until_terminal(router: &MultiServiceRouter, case: &str, job_id: &str) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let body = batch(router, "/v1/describejobs", json!({"jobs": [job_id]})).await;
        let detail = body["jobs"][0].clone();
        let status = detail["status"].as_str().unwrap_or_default();
        if status == "SUCCEEDED" || status == "FAILED" {
            return detail;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the job never reached a terminal status, last {detail}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One `DescribeTasks` for `task_arn` in `cluster`, with its tags, answered with no failure.
async fn described_task(
    router: &MultiServiceRouter,
    case: &str,
    cluster: &str,
    task_arn: &str,
) -> Value {
    let answered = ecs(
        router,
        "DescribeTasks",
        json!({"cluster": cluster, "tasks": [task_arn], "include": ["TAGS"]}),
    )
    .await;
    let failures = answered["failures"].as_array().cloned().unwrap_or_default();
    assert!(
        failures.is_empty(),
        "case {case:?}: Amazon ECS must resolve {task_arn} in {cluster}, got failures {failures:?}"
    );
    let tasks = answered["tasks"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        tasks.len(),
        1,
        "case {case:?}: expected one described task for {task_arn}, got {answered}"
    );
    tasks[0].clone()
}

/// Look again until Amazon ECS reports `task_arn` in its terminal `STOPPED` status, and answer
/// the task as it reports it then.
async fn until_task_stopped(
    router: &MultiServiceRouter,
    case: &str,
    cluster: &str,
    task_arn: &str,
) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let task = described_task(router, case, cluster, task_arn).await;
        if task["lastStatus"].as_str() == Some(TASK_STOPPED) {
            return task;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the task never reached {TASK_STOPPED}, last {task}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `containerProperties` of this suite's Fargate job definitions: a program that exits at
/// once, so every task stops on the account of its own container rather than on a stop anybody
/// asked for.
fn container_properties() -> Value {
    json!({
        "image": IMAGE,
        "command": ["echo", "the batch job ran this"],
        // "For jobs that run on Fargate resources, you must provide an execution role"
        // (`ContainerProperties$executionRoleArn`).
        "executionRoleArn": format!("arn:aws:iam::{ACCOUNT}:role/batchExecutionRole"),
        // The public address an internet gateway carries traffic for, which is what lets the
        // task's interface reach the registry the image names.
        "networkConfiguration": {"assignPublicIp": "ENABLED"},
        "resourceRequirements": [
            {"type": "VCPU", "value": "0.25"},
            {"type": "MEMORY", "value": "512"},
        ],
    })
}

/// RULE: the tags a propagating job put on its Amazon ECS task at creation are the tags that
/// task still carries once it has stopped on the account of its own container, and a job that
/// propagates nothing carries none then either.
#[tokio::test]
async fn propagated_tags_are_still_reported_once_the_task_has_stopped() {
    let rows = rows();
    let router = router();
    let (subnet, security_group) = network_of(&router).await;

    batch(
        &router,
        "/v1/createcomputeenvironment",
        json!({
            "computeEnvironmentName": ENVIRONMENT,
            "type": "MANAGED",
            "computeResources": {
                "type": "FARGATE",
                "maxvCpus": 16,
                "subnets": [&subnet],
                "securityGroupIds": [&security_group],
            },
        }),
    )
    .await;
    batch(
        &router,
        "/v1/createjobqueue",
        json!({
            "jobQueueName": QUEUE,
            "priority": 1,
            "computeEnvironmentOrder": [{"order": 1, "computeEnvironment": ENVIRONMENT}],
        }),
    )
    .await;

    let mut definitions = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let name = format!("batch-stopped-task-tags-definition-{index}");
        let mut body = json!({
            "jobDefinitionName": &name,
            "type": "container",
            "platformCapabilities": ["FARGATE"],
            "containerProperties": container_properties(),
        });
        // `TagrisTagsMap` is modelled `len 1..50`, so a row carrying no tags sends no `tags`
        // member rather than an empty map, which is not a value the member takes.
        if !row.definition_tags.is_empty() {
            body["tags"] = tag_map(row.definition_tags);
        }
        if row.definition_propagates {
            body["propagateTags"] = json!(true);
        }
        batch(&router, "/v1/registerjobdefinition", body).await;
        definitions.push(name);
    }

    let cluster = until_environment_valid(&router).await;
    until_queue_valid(&router).await;

    // Every job is submitted BEFORE any is waited on, so the spans the clocks owe them run
    // together rather than one after another.
    let mut submitted = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let mut body = json!({
            "jobName": format!("batch-stopped-task-tags-job-{index}"),
            "jobQueue": QUEUE,
            "jobDefinition": &definitions[index],
        });
        if !row.job_tags.is_empty() {
            body["tags"] = tag_map(row.job_tags);
        }
        if let Some(propagates) = row.job_propagates {
            body["propagateTags"] = json!(propagates);
        }
        let answer = batch(&router, "/v1/submitjob", body).await;
        submitted.push(
            answer["jobId"]
                .as_str()
                .unwrap_or_else(|| panic!("case {:?}: expected a jobId in {answer}", row.case))
                .to_string(),
        );
    }

    let mut task_arns = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        task_arns.push(until_placed(&router, row.case, &submitted[index]).await);
    }

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let task_arn = &task_arns[index];
        let expected = expected_map(row.propagated);

        // What the CREATION of the task put on it, read off the task the job published.
        let created = described_task(&router, case, &cluster, task_arn).await;
        let at_creation = task_tags(&created);
        assert_eq!(
            at_creation, expected,
            "case {case:?}: expected the created task's tags to be {expected:?}, got \
             {at_creation:?}"
        );

        // The job runs to its end on the exit of its container, so the task that ran it stops
        // on its own account rather than on a stop anybody asked for.
        let ended = until_terminal(&router, case, &submitted[index]).await;
        assert_eq!(
            ended["status"].as_str(),
            Some("SUCCEEDED"),
            "case {case:?}: expected the job to settle SUCCEEDED, got {ended}"
        );
        assert_eq!(
            ended["attempts"][0]["container"]["exitCode"].as_i64(),
            Some(0),
            "case {case:?}: expected the status its program exited with, got {ended}"
        );

        // And the set survives the task's STOP: Amazon ECS still serves the stopped task, and
        // the tags it reports for it are the ones the creation put there.
        let stopped = until_task_stopped(&router, case, &cluster, task_arn).await;
        assert_eq!(
            stopped["stopCode"].as_str(),
            Some(ESSENTIAL_CONTAINER_EXITED),
            "case {case:?}: expected the task to have stopped on its container's exit, got \
             {stopped}"
        );
        let after_stop = task_tags(&stopped);
        assert_eq!(
            after_stop, expected,
            "case {case:?}: expected the stopped task to keep the tags {expected:?}, got \
             {after_stop:?}"
        );
    }
}
