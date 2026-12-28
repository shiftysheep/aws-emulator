// SPDX-License-Identifier: CC0-1.0

//! What the children of an array job whose containers run a PYTHON program do — driven end to end
//! over the wire against the services that own the facts: Batch, Amazon ECS, Amazon EC2, IAM,
//! CloudWatch Logs and Amazon S3 on one engine.
//!
//! The RULE under test: **every child of an array job is an independent run of the one program its
//! job definition declares, and a child's container runs that program from the moment the child is
//! placed — so the children a compute environment's `maxvCpus` admits together each run for the
//! span one container's work takes, whichever language their program is written in. A child is
//! never held behind another child's program: what decides how many of them run at once is the
//! capacity the environment publishes (`ComputeResource$maxvCpus`, "the maximum number of vCPUs
//! that a compute environment can support", against `ResourceRequirement$value` for `VCPU`, "the
//! number of vCPUs reserved for the container") and nothing else.**
//!
//! Why this suite is here: a sharded workload fans its work out over an array job whose children
//! each read their own shard and write their own result, and those programs are routinely written
//! in Python. A client that submits such an array and polls the parent for a terminal status pays
//! the waves its capacity divides the array into — so a child whose program waited for another
//! child's to finish multiplies what that client waits through by however many children the array
//! carries, and the array of a client's own budget never settles.
//!
//! What is asserted, per child: its own `arrayProperties.index`, one attempt carrying its own task
//! ARN and `exitCode` 0, and the object its program really wrote; across the children, that their
//! run windows OVERLAP — the last to start is still inside the window of the first to stop, which a
//! child held behind another child's program cannot be — and of the parent, the terminal status and
//! the `arrayProperties.statusSummary` its children add up to.
//!
//! Sources: `smithy_query(query="shape",shape="ArrayProperties,ArrayPropertiesDetail")` for the
//! array's `size`, a child's `index` and a parent's `statusSummary`,
//! `smithy_query(query="shape",shape="AttemptDetail,AttemptContainerDetail")` for the attempt and
//! its `taskArn`, `smithy_query(query="shape",shape="JobStatus")` for the statuses,
//! `smithy_query(query="doc",shape="ContainerProperties",member="jobRoleArn")` for the role the
//! children's own calls are judged against, and
//! `smithy_query(query="doc",shape="ResourceRequirement",member="value")` for the Fargate
//! `VCPU`/`MEMORY` pairing the children are registered with.
//!
//! Nothing here asserts on elapsed time, sleeps outside a poll loop or writes to disk: every wait
//! looks again for the CONDITION under a generous deadline, and what the assertions read is the
//! state the jobs and the bucket report.
//!
//! Which children run TOGETHER at other widths and reservations is
//! [`crate::fractional_vcpu_reservations_fill_the_published_maximum`]'s and
//! [`crate::wide_array_drains_under_its_capacity_cap`]'s, whose children only print; what this
//! suite adds is the children whose program is run by an interpreter.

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

/// How long the array is given to settle, polled for the CONDITION rather than waited out: many
/// times the spans the job plane and the Amazon ECS tasks behind it really take, so a loaded host
/// delays the case instead of breaking it.
const SETTLES_WITHIN: Duration = Duration::from_secs(240);

/// How long the setup is given to bring the compute environment and its queue to `VALID`.
const SETUP_WITHIN: Duration = Duration::from_secs(120);

/// The bucket the children read their shards from and write their results to.
const BUCKET: &str = "arraypython-shards";

/// The array's own numbers: twelve children, each reserving a quarter of a vCPU against the three
/// the environment publishes — so the published maximum admits every one of them at once, and what
/// they then do is the rule under test. Twelve is several times the handful an emulator might
/// perform at a time, which is the whole point: the capacity decides, not the interpreter.
const SIZE: i32 = 12;
const MAX_VCPUS: i64 = 3;
const VCPUS: &str = "0.25";
const MEMORY: &str = "512";

/// The case every assertion below names.
const CASE: &str = "a 12-shard array whose children run a Python program";

/// A SigV4 credential scope naming Amazon S3, which is what routes the object calls below. The key
/// id and signature are not credentials: this harness runs with request authentication off.
fn s3_authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/s3/aws4_request, \
         SignedHeaders=host, Signature=0000"
    )
}

/// AWS Batch, Amazon ECS, Amazon EC2, CloudWatch Logs, IAM and Amazon S3 on ONE shared engine, the
/// way `core/router/src/lib.rs` mounts every service.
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

/// One Amazon S3 call, answered as (status, body text).
async fn s3(router: &MultiServiceRouter, method: &str, path: &str, body: &[u8]) -> (u16, String) {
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

/// The network the children's tasks are placed in: a VPC, one subnet, one security group and a way
/// off the VPC, all minted through Amazon EC2's own API. Answers (subnet, security group).
async fn network(router: &MultiServiceRouter) -> (String, String) {
    let vpc = element(
        &ec2(router, "CreateVpc", &[("CidrBlock", "10.96.0.0/16")]).await,
        "vpcId",
    );
    let subnet = element(
        &ec2(
            router,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", "10.96.1.0/24"),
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
                ("GroupName", "arraypython-group"),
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
    let environment = String::from("arraypython-ce");
    let queue = String::from("arraypython-queue");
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

/// The body of input shard `index`, whose SHA-256 its own child must write back.
fn shard_body(index: i32) -> String {
    format!("the-bytes-of-shard-{index}-and-nothing-else")
}

/// The program every child runs, handed to the interpreter the container's vector names: it reads
/// the shard its own `AWS_BATCH_JOB_ARRAY_INDEX` names and writes that shard's digest back under
/// `out/`, through the AWS SDK the interpreter supplies it.
fn shard_program() -> String {
    format!(
        "import boto3, hashlib, os\n\
         index = os.environ['AWS_BATCH_JOB_ARRAY_INDEX']\n\
         client = boto3.client('s3')\n\
         body = client.get_object(Bucket='{BUCKET}', Key='in/shard-' + index)['Body'].read()\n\
         client.put_object(Bucket='{BUCKET}', Key='out/shard-' + index, \
         Body=hashlib.sha256(body).hexdigest().encode('utf-8'))\n"
    )
}

/// The `containerProperties` of the Fargate job definition the array runs.
fn container(program: &str, execution_role: &str, job_role: &str, group: &str) -> Value {
    json!({
        "image": IMAGE,
        // The interpreter's own invocation over an inline program, which is how a container whose
        // image is a language runtime is given its work.
        "command": ["python3", "-c", program],
        // "For jobs that run on Fargate resources, you must provide an execution role"
        // (`ContainerProperties$executionRoleArn`); the JOB role is what the container's own calls
        // are judged against.
        "executionRoleArn": execution_role,
        "jobRoleArn": job_role,
        "networkConfiguration": {"assignPublicIp": "ENABLED"},
        "resourceRequirements": [
            {"type": "VCPU", "value": VCPUS},
            {"type": "MEMORY", "value": MEMORY},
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

/// RULE: the children a published maximum admits together each run their own Python program AT THE
/// SAME TIME — none of them waiting for another child's program, so their run windows overlap — and
/// each leaves the object that program wrote.
#[tokio::test]
async fn array_children_run_their_python_programs_without_waiting_for_each_other() {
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
    // The EXECUTION role, carrying the policy AWS publishes for a task execution role, and the JOB
    // role beside it: the latter may READ under `in/` and WRITE under `out/`, which is the scope
    // the children's own calls are judged against.
    let task_execution_role =
        execution_role(&router, "arrayPythonExec", &[PUBLISHED_EXECUTION_POLICY]).await;
    let job_role = execution_role(&router, "arrayPythonJob", &[]).await;
    iam(
        &router,
        "PutRolePolicy",
        &[
            ("RoleName", "arrayPythonJob".to_string()),
            ("PolicyName", "arrayPythonShardAccess".to_string()),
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

    let group = String::from("/emulator/batch/arraypython-shards");
    logs(&router, "CreateLogGroup", json!({"logGroupName": &group})).await;
    let queue = queue_over(&router, &subnet, &security_group).await;
    batch(
        &router,
        "/v1/registerjobdefinition",
        json!({
            "jobDefinitionName": "arraypython-jd",
            "type": "container",
            "platformCapabilities": ["FARGATE"],
            "containerProperties": container(
                &shard_program(),
                &task_execution_role,
                &job_role,
                &group,
            ),
        }),
    )
    .await;

    let answered = batch(
        &router,
        "/v1/submitjob",
        json!({
            "jobName": "arraypython-shards",
            "jobQueue": &queue,
            "jobDefinition": "arraypython-jd",
            "arrayProperties": {"size": SIZE},
        }),
    )
    .await;
    let parent_id = answered["jobId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {CASE:?}: expected the array parent's jobId, got {answered}"))
        .to_string();

    // THE PARENT: what its children add up to.
    let parent = until_terminal(&router, &parent_id).await;
    assert_eq!(
        parent["status"].as_str(),
        Some(SUCCEEDED),
        "case {CASE:?}: every child's program exits zero, so the parent settles {SUCCEEDED}, got \
         {parent}"
    );
    assert_eq!(
        parent["arrayProperties"]["statusSummary"][SUCCEEDED].as_i64(),
        Some(i64::from(SIZE)),
        "case {CASE:?}: expected all {SIZE} children counted as {SUCCEEDED}, got {parent}"
    );
    assert_eq!(
        parent["arrayProperties"]["statusSummary"][FAILED].as_i64(),
        Some(0),
        "case {CASE:?}: no child failed, so the summary counts none, got {parent}"
    );

    // THE CHILDREN: each its own run, none of them stretched by another child's program.
    let ids: Vec<String> = (0..SIZE)
        .map(|index| format!("{parent_id}:{index}"))
        .collect();
    let children = described(&router, &ids).await;
    let mut tasks: BTreeSet<String> = BTreeSet::new();
    let mut windows: Vec<(usize, i64, i64)> = Vec::new();
    for (index, child) in children.iter().enumerate() {
        let child_case = format!("{CASE}: child {index}");
        assert_eq!(
            child["arrayProperties"]["index"].as_i64(),
            Some(index as i64),
            "case {child_case}: expected the child to report its own index, got {child}"
        );
        assert_eq!(
            child["container"]["exitCode"].as_i64(),
            Some(0),
            "case {child_case}: the program exits zero, so the container reports it, got {child}"
        );
        let attempts = child["attempts"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            attempts.len(),
            1,
            "case {child_case}: one run is one attempt, got {child}"
        );
        let task_arn = attempts[0]["container"]["taskArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {child_case}: expected the attempt's taskArn, got {child}"))
            .to_string();
        assert!(
            tasks.insert(task_arn.clone()),
            "case {child_case}: each child runs as a task of its own, got {task_arn} twice"
        );

        // The RUN itself: the window the child was RUNNING in, kept for the overlap below.
        let started = child["startedAt"].as_i64().unwrap_or_else(|| {
            panic!("case {child_case}: a child whose container ran reports startedAt, got {child}")
        });
        let stopped = child["stoppedAt"].as_i64().unwrap_or_else(|| {
            panic!("case {child_case}: a child whose container ran reports stoppedAt, got {child}")
        });
        assert!(
            stopped >= started,
            "case {child_case}: a run stops no earlier than it starts, got {started} to {stopped}"
        );
        windows.push((index, started, stopped));
    }

    // TOGETHER: the children ran at the SAME TIME rather than one behind another. A child held
    // behind another child's program starts only once that one has stopped, so the two windows do
    // not overlap; children that ran together are all RUNNING at one instant, which is what the
    // latest start being inside every window says. Asserted on the ORDER of the reported instants
    // rather than on how long a window is, so a loaded or a fast host cannot decide it.
    let latest_start = windows
        .iter()
        .max_by_key(|(_, started, _)| *started)
        .copied()
        .unwrap_or_default();
    let earliest_stop = windows
        .iter()
        .min_by_key(|(_, _, stopped)| *stopped)
        .copied()
        .unwrap_or_default();
    assert!(
        latest_start.1 <= earliest_stop.2,
        "case {CASE:?}: every child runs while the others do, so the last to start (child {}, at \
         {}) starts no later than the first to stop (child {}, at {}) — a child held behind \
         another child's program starts only once that one stopped",
        latest_start.0,
        latest_start.1,
        earliest_stop.0,
        earliest_stop.2
    );

    // WHAT THE CHILDREN PRODUCED: one object per child, holding the digest of its OWN shard — a
    // child that was reported as run but ran nothing leaves none.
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
}
