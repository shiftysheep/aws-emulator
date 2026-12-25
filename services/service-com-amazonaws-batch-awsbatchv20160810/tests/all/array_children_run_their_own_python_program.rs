// SPDX-License-Identifier: CC0-1.0

//! A WIDE array job whose children's containers run a PYTHON program — the interpreter an image
//! built on a language runtime invokes — driven end to end against the services that own the
//! facts: Batch, Amazon ECS, Amazon VPC, IAM, CloudWatch Logs and Amazon S3 on one engine.
//!
//! The RULE under test: **every child of an array job is an independent run of the one program its
//! job definition declares, performed with the reserved array-index variable set to its own index
//! and as the job role its container names, WHATEVER language that program is written in — so a
//! wide array whose children's containers invoke the Python interpreter settles on what those runs
//! came to, with one object written per child, exactly as one whose children run a shell program
//! does.**
//!
//! `ArrayProperties$size` is "the size of the array job" and `ArrayPropertiesDetail$statusSummary`
//! is "a summary of the number of array job children in each available job status";
//! `ContainerProperties$command` is "the command that's passed to the container", which is the
//! argument vector the image runs, and `ContainerProperties$jobRoleArn` is "the IAM role that the
//! container can assume for Amazon Web Services permissions", which is what the container's own
//! calls are judged against. `JobDetail$status` reaching `SUCCEEDED` or `FAILED` is what a polling
//! client waits for, and `ContainerDetail$exitCode` is "the exit code returned upon completion".
//!
//! Sources: `smithy_query(query="shape",shape="ArrayProperties,ArrayPropertiesDetail")`,
//! `smithy_query(query="doc",shape="ContainerProperties",member="command")`,
//! `smithy_query(query="doc",shape="ContainerProperties",member="jobRoleArn")` and
//! `smithy_query(query="shape",shape="JobStatus")`.
//!
//! What the rule generalises over is the CHILD: the array's children differ along the index each
//! is given, the object each of them reads and the digest each of them writes, and every one of
//! them is asserted — a child that was reported but never run leaves its own object absent, and a
//! child run with another's index leaves the wrong digest under its key. The sibling suite
//! [`crate::wide_array_fans_out_to_what_its_children_reserve`] drives the same width with a SHELL
//! program and asserts the attempt, task identity and job-role scope; what this one adds is the
//! same fan-out performed by the contained interpreter, which is what an image built on a language
//! runtime gives its work to.
//!
//! Nothing here asserts on elapsed time, nothing sleeps outside a poll loop and nothing is written
//! to disk: every wait looks again for the CONDITION under a generous deadline, and what the
//! assertions read is the state the jobs and the bucket report.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use smithy_server_runtime::MultiServiceRouter;

use crate::fargate_job_execution_role_and_task_tags::{
    batch, ec2, element, execution_role, iam, rpc, DEFAULT_ROUTE, FAILED, IMAGE, POLL_INTERVAL,
    PUBLISHED_EXECUTION_POLICY, REGION, SUCCEEDED, VALID,
};

/// Every name this suite creates begins with this, so nothing of it collides with another suite's
/// resources in the one test binary.
const PREFIX: &str = "pyshard";

/// The bucket the children read their shards from and write their digests to.
const BUCKET: &str = "pyshard-array-shards";

/// The array's own numbers: a sharded fan-out of children each reserving a quarter of a vCPU
/// against the four the compute environment publishes, which is the shape a client that fans work
/// out over an array job submits.
const SIZE: i32 = 24;
const MAX_VCPUS: i64 = 4;

/// How long the array is given to settle, polled for the CONDITION rather than waited out: many
/// times the spans the job plane, the Amazon ECS tasks and the interpreter runs behind them really
/// take, so a loaded host delays the case instead of breaking it.
const SETTLES_WITHIN: Duration = Duration::from_secs(300);

/// How long the setup is given to bring the compute environment and its queue to `VALID`.
const SETUP_WITHIN: Duration = Duration::from_secs(120);

/// The case every assertion below names.
const CASE: &str = "a 24-shard array whose children's containers invoke the Python interpreter";

/// A SigV4 credential scope naming Amazon S3, which is what routes the object calls below. The key
/// id and signature are not credentials: this harness runs with request authentication off.
fn s3_authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/s3/aws4_request, \
         SignedHeaders=host, Signature=0000"
    )
}

/// AWS Batch, Amazon ECS, Amazon EC2, CloudWatch Logs, IAM and Amazon S3 on ONE shared engine, the
/// way `core/router/src/lib.rs` mounts every service: the objects the children read and write are
/// the object store's own.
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

/// The network the tasks are placed in: a VPC, one subnet, one security group and a way off the
/// VPC, all minted through Amazon EC2's own API. Answers (subnet, security group).
async fn network(router: &MultiServiceRouter) -> (String, String) {
    let vpc = element(
        &ec2(router, "CreateVpc", &[("CidrBlock", "10.98.0.0/16")]).await,
        "vpcId",
    );
    let subnet = element(
        &ec2(
            router,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", "10.98.1.0/24"),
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
                ("GroupName", &format!("{PREFIX}-group")),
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

/// A MANAGED Fargate compute environment publishing [`MAX_VCPUS`] and a queue over it, polled until
/// both report `VALID`; answers the queue's name.
async fn queue_over(router: &MultiServiceRouter, subnet: &str, security_group: &str) -> String {
    let environment = format!("{PREFIX}-ce");
    let queue = format!("{PREFIX}-queue");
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
        let detail = described(router, std::slice::from_ref(&job_id.to_string()))
            .await
            .remove(0);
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

/// The body of input shard `index`, whose SHA-256 its own child must write back.
fn shard_body(index: i32) -> String {
    format!("the-bytes-of-python-shard-{index}-and-nothing-else")
}

/// The PYTHON program every child runs: it reads the object its own index names, writes that
/// object's digest back under its own key, and says which index it was.
///
/// One program for the whole array — the job definition declares one — so what makes each run
/// different is the reserved array-index variable AWS Batch sets on the child's own container.
fn shard_program() -> String {
    format!(
        "import hashlib, os, boto3\n\
         index = os.environ[\"AWS_BATCH_JOB_ARRAY_INDEX\"]\n\
         objects = boto3.client(\"s3\")\n\
         body = objects.get_object(Bucket=\"{BUCKET}\", Key=\"in/shard-\" + index)[\"Body\"].read()\n\
         digest = hashlib.sha256(body).hexdigest()\n\
         objects.put_object(Bucket=\"{BUCKET}\", Key=\"out/shard-\" + index, Body=digest.encode())\n\
         print(\"SHARD=\" + index)\n"
    )
}

/// The PYTHON program the PROBE job runs: one write inside the prefix the job role grants, one
/// outside it, and a report of what the object store answered the second with.
///
/// The report is written through the same client, so what a reader of it is told is what the
/// program was told: a write the policies in force on the role do not allow is REFUSED, and the
/// SDK raises that refusal as the error the service answered rather than letting the write happen.
fn probe_program() -> String {
    format!(
        "import boto3, botocore\n\
         objects = boto3.client(\"s3\")\n\
         objects.put_object(Bucket=\"{BUCKET}\", Key=\"out/probe-inside\", Body=b\"inside\")\n\
         status = 0\n\
         code = \"none\"\n\
         try:\n\
         \x20   objects.put_object(Bucket=\"{BUCKET}\", Key=\"other/probe\", Body=b\"outside\")\n\
         except botocore.exceptions.ClientError as error:\n\
         \x20   status = error.response[\"ResponseMetadata\"][\"HTTPStatusCode\"]\n\
         \x20   code = error.response[\"Error\"][\"Code\"]\n\
         report = \"DENIED_STATUS=%s DENIED_CODE=%s REPORT=ok\" % (status, code)\n\
         objects.put_object(Bucket=\"{BUCKET}\", Key=\"out/probe-report\", Body=report.encode())\n\
         print(report)\n"
    )
}

/// What [`probe_program`] must leave under `out/probe-report`: the status and the code the object
/// store refused the write outside the role's prefix with. `AccessDenied` at HTTP 403 is what S3
/// answers a request no policy in force allows.
const PROBE_REPORT: &str = "DENIED_STATUS=403 DENIED_CODE=AccessDenied REPORT=ok";

/// A Fargate `containerProperties` running `program` in the contained interpreter as `job_role`.
fn container(program: String, execution_role: &str, job_role: &str, group: &str) -> Value {
    json!({
        "image": IMAGE,
        // The interpreter an image built on a language runtime invokes, over the program itself:
        // `python3 -c <source>`.
        "command": ["python3", "-c", program],
        // "For jobs that run on Fargate resources, you must provide an execution role"
        // (`ContainerProperties$executionRoleArn`); the JOB role is what the container's own
        // calls are judged against.
        "executionRoleArn": execution_role,
        "jobRoleArn": job_role,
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

/// RULE: every child of a wide array job is an independent run of the one program its definition
/// declares, whatever language that program is written in — so an array whose children's
/// containers invoke the Python interpreter settles on what those runs came to, with one object
/// per child holding the digest of that child's own shard.
#[tokio::test]
async fn every_child_of_a_wide_array_runs_its_own_python_program() {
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
    // every child's own calls are judged against.
    let task_execution_role =
        execution_role(&router, &format!("{PREFIX}Exec"), &[PUBLISHED_EXECUTION_POLICY]).await;
    let job_role = execution_role(&router, &format!("{PREFIX}Job"), &[]).await;
    iam(
        &router,
        "PutRolePolicy",
        &[
            ("RoleName", format!("{PREFIX}Job")),
            ("PolicyName", format!("{PREFIX}ShardAccess")),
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

    let group = format!("/emulator/batch/{PREFIX}");
    logs(&router, "CreateLogGroup", json!({"logGroupName": &group})).await;
    let queue = queue_over(&router, &subnet, &security_group).await;

    let definition = format!("{PREFIX}-jd");
    for (name, program) in [
        (definition.clone(), shard_program()),
        (format!("{PREFIX}-probe-jd"), probe_program()),
    ] {
        batch(
            &router,
            "/v1/registerjobdefinition",
            json!({
                "jobDefinitionName": &name,
                "type": "container",
                "platformCapabilities": ["FARGATE"],
                "containerProperties": container(
                    program,
                    &task_execution_role,
                    &job_role,
                    &group,
                ),
            }),
        )
        .await;
    }
    let answered = batch(
        &router,
        "/v1/submitjob",
        json!({
            "jobName": format!("{PREFIX}-job"),
            "jobQueue": &queue,
            "jobDefinition": &definition,
            "arrayProperties": {"size": SIZE},
        }),
    )
    .await;
    let parent_id = answered["jobId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {CASE:?}: expected the array's jobId in {answered}"))
        .to_string();
    // The probe is submitted BEFORE the array is waited on, so both contend for the one estate,
    // as a client that submits them together has them do.
    let answered = batch(
        &router,
        "/v1/submitjob",
        json!({
            "jobName": format!("{PREFIX}-probe-job"),
            "jobQueue": &queue,
            "jobDefinition": format!("{PREFIX}-probe-jd"),
        }),
    )
    .await;
    let probe_id = answered["jobId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {CASE:?}: expected the probe's jobId in {answered}"))
        .to_string();

    // THE PARENT settles on what its children add up to.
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

    // EVERY CHILD IS ENUMERABLE once the array has settled: `arrayJobId` "lists all child jobs
    // from within the specified array", and the status each ended in is what the listing is
    // asked for, because a listing that names none answers only RUNNING jobs
    // (`ListJobsRequest$jobStatus`).
    let listed = batch(
        &router,
        "/v1/listjobs",
        json!({"arrayJobId": &parent_id, "jobStatus": SUCCEEDED}),
    )
    .await;
    let mut indexes: Vec<i64> = listed["jobSummaryList"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|summary| summary["arrayProperties"]["index"].as_i64())
        .collect();
    indexes.sort_unstable();
    assert_eq!(
        indexes,
        (0..i64::from(SIZE)).collect::<Vec<i64>>(),
        "case {CASE:?}: expected the settled array to enumerate its own {SIZE} children, got \
         {listed}"
    );

    // EACH CHILD: the status its own program exited with, and the object that program wrote.
    let child_ids: Vec<String> = (0..SIZE).map(|index| format!("{parent_id}:{index}")).collect();
    let details = described(&router, &child_ids).await;
    for (index, detail) in details.iter().enumerate() {
        let child = format!("{CASE}: child {index}");
        assert_eq!(
            detail["status"].as_str(),
            Some(SUCCEEDED),
            "case {child}: expected the child to settle {SUCCEEDED}, got {detail}"
        );
        assert_eq!(
            detail["container"]["exitCode"].as_i64(),
            Some(0),
            "case {child}: expected the status its program exited with, got {detail}"
        );
        let (status, body) = s3(&router, "GET", &format!("/{BUCKET}/out/shard-{index}"), b"").await;
        assert_eq!(
            (status, body.as_str()),
            (200, digests[index].as_str()),
            "case {child}: expected the digest of its OWN shard under out/shard-{index}"
        );
    }

    // THE PROBE: the same role, read off a job of its own — the write inside the prefix it grants
    // lands, the one outside it is refused, and the program is told which refusal it was.
    let probe = until_terminal(&router, &probe_id).await;
    assert_eq!(
        probe["status"].as_str(),
        Some(SUCCEEDED),
        "case {CASE:?}: the probe's program handles the refusal and returns, so the job settles \
         {SUCCEEDED}, got {probe}"
    );
    let (status, report) = s3(&router, "GET", &format!("/{BUCKET}/out/probe-report"), b"").await;
    assert_eq!(
        (status, report.as_str()),
        (200, PROBE_REPORT),
        "case {CASE:?}: expected the probe's own report of the refusal under out/probe-report"
    );
    let (status, outside) = s3(&router, "GET", &format!("/{BUCKET}/other/probe"), b"").await;
    assert_eq!(
        status, 404,
        "case {CASE:?}: a refused write leaves nothing behind, got {status}: {outside}"
    );
}
