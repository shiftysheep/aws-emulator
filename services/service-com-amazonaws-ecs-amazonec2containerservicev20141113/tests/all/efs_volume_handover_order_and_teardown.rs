// SPDX-License-Identifier: CC0-1.0

//! What a client reads off an EFS-backed task chain once each arm is over: the ORDER the
//! records state, the configuration the stored revision echoes, and what a teardown leaves.
//!
//! These are the arms the router's `ecs_efs_fargate_scenario_reaches_its_verdict` and
//! `ecs_efs_shared_volume_handover` drove, now owned by the crate that owns the task record and
//! the revision. They need Amazon EFS and CloudWatch Logs beside Amazon ECS, which this crate
//! already depends on (the `awslogs` driver delivers a container's output, and an
//! `efsVolumeConfiguration` mount reads the named file system's own data), so this crate's own
//! test target mounts the estate on ONE shared engine.
//!
//! The rules under test:
//!
//! * **A reused revision hands a volume's bytes from one run to the next, and the records say in
//!   which order.** A task whose program and marker arrive as the launch's
//!   `overrides.containerOverrides` ("a list of container overrides ... that specify the name of
//!   a container ... and the overrides it should receive") writes through its mount; a LATER run
//!   of the SAME revision reads those exact bytes back; and the first run's `stoppedAt` is no
//!   later than the second run's `startedAt`, so a client reading the two records sees the
//!   hand-over in the order it happened.
//! * **A stored revision echoes the `efsVolumeConfiguration` it was registered with, member for
//!   member** — the file system, the transit encryption and port, the root directory and the
//!   authorization configuration's access point and IAM setting — whatever form it takes.
//! * **A teardown leaves nothing a read reports.** An access point and a file system deleted
//!   through Amazon EFS's own API are reported by no later read of either.
//!
//! Member and doc source: `smithy_query(query="shape", shape="EFSVolumeConfiguration")` for
//! `fileSystemId`, `transitEncryption`, `transitEncryptionPort`, `rootDirectory` and
//! `authorizationConfig`; `smithy_query(query="shape", shape="Task")` for `startedAt` and
//! `stoppedAt`; `smithy_query(query="operation", operation="RunTask")` for `overrides`.
//!
//! Nothing here sleeps for a span: every wait polls its CONDITION until a generous deadline,
//! which is there only so a state that is never reached fails the test instead of hanging it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for.
const REGION: &str = "us-west-2";

/// The cluster every task of this suite runs in.
const CLUSTER: &str = "efshandover";

/// The one container of every task definition below.
const CONTAINER: &str = "app";

/// The image the containers start from. Nothing is fetched from it: what runs is the `command`
/// the launch's own container override states.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// The log group every container delivers its output to.
const LOG_GROUP: &str = "/emulator/ecs/efs-handover";

/// The `awslogs-stream-prefix` the revisions configure, and so the first segment of the stream
/// names they deliver to.
const STREAM_PREFIX: &str = "handover";

/// The EC2 instance the cluster's capacity is registered as.
const INSTANCE_ID: &str = "i-0c0ffee0c0ffee0c0";

/// The account id every emulator ARN carries, which a container-instance registration's
/// identity document has to name.
const ACCOUNT: &str = "000000000000";

/// The TASK role every revision below names, which an Amazon EFS volume mounted with IAM
/// authorization turned on is mounted as.
const TASK_ROLE: &str = "arn:aws:iam::000000000000:role/efsHandoverTaskRole";

/// Where the volume is mounted inside the containers.
const MOUNT_PATH: &str = "/mnt/shared";

/// The text the kernel's EROFS is reported with, which a write through a read-only mount is
/// refused with. Spelled out here rather than imported, so a wrong wording in the
/// implementation cannot make a test pass.
const READ_ONLY_FILE_SYSTEM: &str = "Read-only file system";

/// How long a poll keeps looking before it calls a clock-owed move stalled, and how long it
/// leaves between looks. Generous on purpose: the wait ends on the CONDITION, and the deadline
/// is only there so a move that never happens fails the test instead of hanging it.
const DEADLINE: Duration = Duration::from_secs(120);
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(150);

/// One emulator carrying the three services this chain spans over ONE shared engine, as the
/// production router mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_efs_magnolioapiservice_v20150201::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `signing_name`, which is what
/// routes the request; the signature is never checked.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}\
         /aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// One awsJson1_1 call to the service `signing_name` serves, answered with the HTTP status and
/// the parsed body.
async fn rpc(
    router: &MultiServiceRouter,
    signing_name: &str,
    target_prefix: &str,
    operation: &str,
    body: Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .header("authorization", authorization(signing_name))
        .body(Bytes::from(
            serde_json::to_vec(&body).expect("the test body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    (status, parsed)
}

/// One Amazon ECS call that has to succeed.
async fn ecs_ok(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    let (status, answer) = rpc(
        router,
        "ecs",
        "AmazonEC2ContainerServiceV20141113",
        operation,
        body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ecs {operation} must answer 200, got {status} with {answer}"
    );
    answer
}

/// One CloudWatch Logs call, answered with the HTTP status and the parsed body.
async fn logs(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    rpc(router, "logs", "Logs_20140328", operation, body).await
}

/// One Amazon EFS call — restJson1, so a METHOD and a PATH rather than a target header.
async fn efs(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://elasticfilesystem.{REGION}.amazonaws.com{path}"
        ))
        .header("host", format!("elasticfilesystem.{REGION}.amazonaws.com"))
        .header("authorization", authorization("elasticfilesystem"));
    let bytes = match &body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            Bytes::from(serde_json::to_vec(value).expect("the test body serializes"))
        }
        None => Bytes::new(),
    };
    let request = builder.body(bytes).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    (status, parsed)
}

/// A string member of a body, which has to be there.
fn string(body: &Value, member: &str, case: &str) -> String {
    body[member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string {member}, got {body}"))
        .to_string()
}

/// Create one Amazon EFS file system through that service's own API and wait for the clock-owed
/// `creating` -> `available` move, which is what a client does before it mounts one.
async fn available_file_system(router: &MultiServiceRouter, token: &str, case: &str) -> String {
    let (status, created) = efs(
        router,
        "POST",
        "/2015-02-01/file-systems",
        Some(json!({ "CreationToken": token })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateFileSystem must answer 201, got {status} with {created}"
    );
    let id = string(&created, "FileSystemId", case);
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (_, read) = efs(
            router,
            "GET",
            &format!("/2015-02-01/file-systems?FileSystemId={id}"),
            None,
        )
        .await;
        if read["FileSystems"][0]["LifeCycleState"].as_str() == Some("available") {
            return id;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: file system {id} never reached available, last read {read}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// Create one access point on `file_system_id`, rooted at `/data`, and wait for it to report
/// `available`.
async fn available_access_point(
    router: &MultiServiceRouter,
    file_system_id: &str,
    case: &str,
) -> String {
    let (status, created) = efs(
        router,
        "POST",
        "/2015-02-01/access-points",
        Some(json!({
            "FileSystemId": file_system_id,
            "ClientToken": format!("token-{file_system_id}"),
            "RootDirectory": {
                "Path": "/data",
                "CreationInfo": { "OwnerUid": 0, "OwnerGid": 0, "Permissions": "0755" },
            },
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateAccessPoint must answer 200, got {status} with {created}"
    );
    let id = string(&created, "AccessPointId", case);
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (_, read) = efs(
            router,
            "GET",
            &format!("/2015-02-01/access-points?AccessPointId={id}"),
            None,
        )
        .await;
        if read["AccessPoints"][0]["LifeCycleState"].as_str() == Some("available") {
            return id;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: access point {id} never reached available, last read {read}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// The cluster every task runs in, with ONE container instance registered into it through the
/// agent's own operation so an `EC2` launch has somewhere to run, and the log group the
/// containers deliver to.
async fn cluster_and_log_group(router: &MultiServiceRouter, case: &str) {
    ecs_ok(
        router,
        case,
        "CreateCluster",
        json!({ "clusterName": CLUSTER }),
    )
    .await;
    let identity = json!({
        "accountId": ACCOUNT,
        "instanceId": INSTANCE_ID,
        "region": REGION,
        "instanceType": "m5.large",
        "availabilityZone": format!("{REGION}a"),
    })
    .to_string();
    ecs_ok(
        router,
        case,
        "RegisterContainerInstance",
        json!({
            "cluster": CLUSTER,
            "instanceIdentityDocument": identity,
            // A registration presents the document's signature beside it; nothing here signs
            // anything, so this is base64 text of the right shape.
            "instanceIdentityDocumentSignature": "ZXhhbXBsZQ".repeat(35),
        }),
    )
    .await;
    let (status, created) = logs(
        router,
        "CreateLogGroup",
        json!({ "logGroupName": LOG_GROUP }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateLogGroup must answer 200, got {status} with {created}"
    );
}

/// Register one revision of `family` declaring `volumes`, mounting the volume `volume_name` at
/// [`MOUNT_PATH`], and answering with the whole stored `taskDefinition`.
///
/// The container's own `command` is a placeholder: every run below states the program it wants
/// as the launch's container override, which is how one revision serves several runs.
async fn register(
    router: &MultiServiceRouter,
    family: &str,
    volumes: Value,
    volume_name: &str,
    case: &str,
) -> Value {
    register_mounts(
        router,
        family,
        volumes,
        json!([{
            "sourceVolume": volume_name,
            "containerPath": MOUNT_PATH,
            "readOnly": false,
        }]),
        case,
    )
    .await
}

/// [`register`], with the `mountPoints` stated rather than derived — a volume mounted TWICE,
/// once read-write and once read-only, is one container definition with two entries.
async fn register_mounts(
    router: &MultiServiceRouter,
    family: &str,
    volumes: Value,
    mount_points: Value,
    case: &str,
) -> Value {
    let body = ecs_ok(
        router,
        case,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            // A volume mounted with `EFSAuthorizationConfig$iam` turned on is mounted AS the
            // task role, which the revision has to define for the registration to be accepted.
            "taskRoleArn": TASK_ROLE,
            "volumes": volumes,
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "memory": 128,
                "essential": true,
                "command": ["sh", "-c", "echo registered"],
                "mountPoints": mount_points,
                "logConfiguration": {
                    "logDriver": "awslogs",
                    "options": {
                        "awslogs-group": LOG_GROUP,
                        "awslogs-region": REGION,
                        "awslogs-stream-prefix": STREAM_PREFIX,
                    },
                },
            }],
        }),
    )
    .await;
    body["taskDefinition"].clone()
}

/// Run one standalone task of `family` whose program and marker arrive as the launch's
/// `overrides.containerOverrides`, and answer its ARN.
async fn run_overridden(
    router: &MultiServiceRouter,
    family: &str,
    program: &str,
    marker: &str,
    case: &str,
) -> String {
    let body = ecs_ok(
        router,
        case,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": family,
            "launchType": "EC2",
            "overrides": {
                "containerOverrides": [{
                    "name": CONTAINER,
                    "command": ["sh", "-c", program],
                    "environment": [{ "name": "MARKER", "value": marker }],
                }],
            },
        }),
    )
    .await;
    let task = body["tasks"][0].clone();
    string(&task, "taskArn", case)
}

/// Look again until the task `task_arn` reports `STOPPED`, and answer its record.
async fn stopped_task(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let body = ecs_ok(
            router,
            case,
            "DescribeTasks",
            json!({ "cluster": CLUSTER, "tasks": [task_arn] }),
        )
        .await;
        let task = body["tasks"][0].clone();
        if task["lastStatus"].as_str() == Some("STOPPED") {
            return task;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the task never stopped, last read {task}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// The lines the container of `task_arn` delivered to its own `awslogs` stream
/// (`<prefix>/<container name>/<task id>`), in the order they were written.
async fn delivered_lines(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Vec<String> {
    let task_id = task_arn.rsplit('/').next().unwrap_or_default();
    let (status, read) = logs(
        router,
        "GetLogEvents",
        json!({
            "logGroupName": LOG_GROUP,
            "logStreamName": format!("{STREAM_PREFIX}/{CONTAINER}/{task_id}"),
            "startFromHead": true,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetLogEvents must answer 200, got {status} with {read}"
    );
    read["events"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|event| event["message"].as_str().map(str::to_string))
        .collect()
}

/// The value a line `NAME=<value>` carries, and `None` when no line names it.
fn reported(lines: &[String], name: &str) -> Option<String> {
    lines
        .iter()
        .find_map(|line| line.strip_prefix(&format!("{name}=")))
        .map(str::to_string)
}

/// The epoch seconds a task-record timestamp carries, whichever numeric form the wire gives it.
fn instant_of(task: &Value, member: &str, case: &str) -> f64 {
    task[member]
        .as_f64()
        .or_else(|| task[member].as_i64().map(|seconds| seconds as f64))
        .unwrap_or_else(|| panic!("case {case:?}: expected a {member} on the record, got {task}"))
}

/// RULE: a reused revision hands the volume's bytes from one run to the next — the program and
/// the marker arriving as the launch's container override — and the records state the order: the
/// earlier run's `stoppedAt` is no later than the later run's `startedAt`.
#[tokio::test]
async fn a_reused_revision_hands_its_volume_over_in_the_order_the_records_state() {
    let case = "the hand-over order";
    let router = emulator();
    cluster_and_log_group(&router, case).await;
    let file_system = available_file_system(&router, "efs-handover-order", case).await;
    let access_point = available_access_point(&router, &file_system, case).await;
    let volumes = json!([{
        "name": "shared",
        "efsVolumeConfiguration": {
            "fileSystemId": file_system,
            "transitEncryption": "ENABLED",
            "authorizationConfig": { "accessPointId": access_point, "iam": "ENABLED" },
        },
    }]);
    let family = "efshandover";
    register(&router, family, volumes, "shared", case).await;

    let marker = "handed-over-payload";
    let path = format!("{MOUNT_PATH}/payload");
    let writing = run_overridden(
        &router,
        family,
        &format!(
            "set -e; echo \"$MARKER\" > {path}; sync; \
             echo \"WROTE=$(cat {path})\"; echo DONE"
        ),
        marker,
        case,
    )
    .await;
    let first = stopped_task(&router, &writing, case).await;
    let wrote = delivered_lines(&router, &writing, case).await;
    assert_eq!(
        reported(&wrote, "WROTE").as_deref(),
        Some(marker),
        "case {case:?}: the first run must write through its mount, got {wrote:?}"
    );

    // The SAME revision, run again with a program of its own: what it reads is the first run's
    // bytes, because the volume is one namespace rather than one run's own.
    let reading = run_overridden(
        &router,
        family,
        &format!("set -e; echo \"READ=$(cat {path})\"; echo \"$MARKER\" >> {path}; echo DONE"),
        "appended-by-the-second-run",
        case,
    )
    .await;
    let second = stopped_task(&router, &reading, case).await;
    let read_back = delivered_lines(&router, &reading, case).await;
    assert_eq!(
        reported(&read_back, "READ").as_deref(),
        Some(marker),
        "case {case:?}: the later run of the same revision must read the earlier run's bytes, \
         got {read_back:?}"
    );

    let stopped_first = instant_of(&first, "stoppedAt", case);
    let started_second = instant_of(&second, "startedAt", case);
    assert!(
        stopped_first <= started_second,
        "case {case:?}: the records must state the hand-over order, got stoppedAt \
         {stopped_first} of the first run after startedAt {started_second} of the second"
    );
    assert!(
        instant_of(&first, "startedAt", case) <= stopped_first,
        "case {case:?}: a record's own startedAt must not be later than its stoppedAt, got \
         {first}"
    );

    // The FIRST read that reported `STOPPED` is the one asserted above, and it already carried
    // everything a client acts on — nothing a settled stage reports arrives later than the
    // status that reports it — so one look per stage is enough.
    for (which, settled) in [("the first run", &first), ("the later run", &second)] {
        assert_eq!(
            settled["stopCode"].as_str(),
            Some("EssentialContainerExited"),
            "case {case:?}: {which}'s first settled read must carry its stopCode, got {settled}"
        );
        assert_eq!(
            settled["containers"][0]["exitCode"].as_i64(),
            Some(0),
            "case {case:?}: {which}'s first settled read must carry its container's exitCode, \
             got {settled}"
        );
        assert_eq!(
            settled["containers"][0]["lastStatus"].as_str(),
            Some("STOPPED"),
            "case {case:?}: {which}'s container must be reported stopped with its task, got \
             {settled}"
        );
    }

    // And a read changes nothing a later caller sees: `DescribeTasks` is a reporting call, so
    // the record a client acted on is the record the next read answers.
    let read_again = stopped_task(&router, &writing, case).await;
    assert_eq!(
        read_again, first,
        "case {case:?}: a second read of a settled task must answer exactly what the first \
         read answered, got {read_again} after {first}"
    );
    let lines_again = delivered_lines(&router, &writing, case).await;
    assert_eq!(
        lines_again, wrote,
        "case {case:?}: reading the stream again must re-deliver nothing, got {lines_again:?} \
         after {wrote:?}"
    );
}

/// RULE: a stored revision echoes the `efsVolumeConfiguration` it was registered with, member
/// for member, whatever form that configuration takes.
#[tokio::test]
async fn a_stored_revision_echoes_its_efs_volume_configuration() {
    let router = emulator();
    // The rows span the forms the configuration takes: with and without an access point, with
    // and without the IAM setting, transit encryption on and off, a transit encryption port,
    // and a root directory both at `/` and at a subtree of its own.
    let rows: [(&str, Value); 4] = [
        (
            "an access point with IAM authorization",
            json!({
                "fileSystemId": "fs-0123456789abcdef0",
                "transitEncryption": "ENABLED",
                "authorizationConfig": {
                    "accessPointId": "fsap-0123456789abcdef0",
                    "iam": "ENABLED",
                },
            }),
        ),
        (
            "an access point with no IAM setting of its own",
            json!({
                "fileSystemId": "fs-00000000000000001",
                "transitEncryption": "ENABLED",
                "authorizationConfig": { "accessPointId": "fsap-00000000000000001" },
            }),
        ),
        (
            "a root directory of its own, transit encryption off",
            json!({
                "fileSystemId": "fs-00000000000000002",
                "transitEncryption": "DISABLED",
                "rootDirectory": "/subtree",
            }),
        ),
        (
            "the file system's own root, through a stated transit encryption port",
            json!({
                "fileSystemId": "fs-00000000000000003",
                "transitEncryption": "ENABLED",
                "transitEncryptionPort": 2049,
                "rootDirectory": "/",
            }),
        ),
    ];

    for (index, (case, configuration)) in rows.iter().enumerate() {
        let family = format!("efsecho{index}");
        let volumes = json!([{ "name": "shared", "efsVolumeConfiguration": configuration }]);
        let registered = register(&router, &family, volumes, "shared", case).await;
        let read = ecs_ok(
            &router,
            case,
            "DescribeTaskDefinition",
            json!({ "taskDefinition": registered["taskDefinitionArn"] }),
        )
        .await;
        for stored in [
            &registered["volumes"][0]["efsVolumeConfiguration"],
            &read["taskDefinition"]["volumes"][0]["efsVolumeConfiguration"],
        ] {
            for (member, submitted) in configuration
                .as_object()
                .expect("the case's configuration is an object")
            {
                assert_eq!(
                    &stored[member], submitted,
                    "case {case:?}: the stored revision must echo {member}, got {stored}"
                );
            }
        }
    }
}

/// RULE: a teardown leaves nothing a read reports — an access point and a file system deleted
/// through Amazon EFS's own API are reported by no later read of either.
#[tokio::test]
async fn a_torn_down_file_system_is_reported_by_no_read() {
    let case = "the teardown";
    let router = emulator();
    let file_system = available_file_system(&router, "efs-handover-teardown", case).await;
    let access_point = available_access_point(&router, &file_system, case).await;

    let (status, answer) = efs(
        &router,
        "DELETE",
        &format!("/2015-02-01/access-points/{access_point}"),
        None,
    )
    .await;
    assert!(
        (200..300).contains(&status),
        "case {case:?}: DeleteAccessPoint must be served, got {status} with {answer}"
    );
    poll_until_gone(
        &router,
        &format!("/2015-02-01/access-points?AccessPointId={access_point}"),
        "AccessPoints",
        case,
    )
    .await;

    let (status, answer) = efs(
        &router,
        "DELETE",
        &format!("/2015-02-01/file-systems/{file_system}"),
        None,
    )
    .await;
    assert!(
        (200..300).contains(&status),
        "case {case:?}: DeleteFileSystem must be served, got {status} with {answer}"
    );
    poll_until_gone(
        &router,
        &format!("/2015-02-01/file-systems?FileSystemId={file_system}"),
        "FileSystems",
        case,
    )
    .await;
}

/// Look again at `path` until the read reports the resource gone: either the refusal a read of
/// something this account does not hold is answered with, or a list holding none.
async fn poll_until_gone(
    router: &MultiServiceRouter,
    path: &str,
    collection: &str,
    case: &str,
) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (status, read) = efs(router, "GET", path, None).await;
        let listed = read[collection].as_array().map(Vec::len).unwrap_or(0);
        if status == 404 || (status == 200 && listed == 0) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {path} still reports the deleted resource, last read {status} \
             with {read}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// The `SizeInBytes` Amazon EFS reports for `file_system_id`, read through its own route.
async fn reported_size(router: &MultiServiceRouter, file_system_id: &str, case: &str) -> Value {
    let (status, read) = efs(
        router,
        "GET",
        &format!("/2015-02-01/file-systems?FileSystemId={file_system_id}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeFileSystems must answer 200, got {status} with {read}"
    );
    read["FileSystems"][0]["SizeInBytes"].clone()
}

/// RULE: `FileSystemSize$Value` is "the latest known metered size (in bytes) of data stored in
/// the file system", so the size Amazon EFS reports is a metering of the data the file system
/// HOLDS, whichever client stored it: the bytes a container wrote through its mount are metered
/// with the `Timestamp` the metering determined them at, and a write the mount REFUSED stores
/// nothing, so it moves that size not at all.
#[tokio::test]
async fn the_metered_size_is_the_data_a_task_wrote_through_its_mount() {
    let case = "the metered file system";
    let router = emulator();
    cluster_and_log_group(&router, case).await;
    let file_system = available_file_system(&router, "efs-metering", case).await;
    let volumes = json!([{
        "name": "shared",
        "efsVolumeConfiguration": { "fileSystemId": file_system, "transitEncryption": "ENABLED" },
    }]);
    // The same file system mounted read-write by one revision and read-only by another, so one
    // write reaches it and the other is refused.
    register(&router, "efsmetered", volumes.clone(), "shared", case).await;
    register_mounts(
        &router,
        "efsmeteredro",
        volumes,
        json!([{ "sourceVolume": "shared", "containerPath": MOUNT_PATH, "readOnly": true }]),
        case,
    )
    .await;
    let empty = reported_size(&router, &file_system, case).await;
    let before = empty["Value"].as_i64().unwrap_or_default();

    // The write that REACHES the file system: the bytes it stored are metered.
    let payload = "metered-payload";
    let written = run_overridden(
        &router,
        "efsmetered",
        &format!(
            "set -e; echo \"$MARKER\" > {MOUNT_PATH}/metered; sync; \
             echo \"SIZE=$(wc -c < {MOUNT_PATH}/metered)\"; echo DONE"
        ),
        payload,
        case,
    )
    .await;
    stopped_task(&router, &written, case).await;
    let lines = delivered_lines(&router, &written, case).await;
    let wrote = reported(&lines, "SIZE")
        .and_then(|size| size.parse::<i64>().ok())
        .unwrap_or_else(|| panic!("case {case:?}: the program must report its SIZE, got {lines:?}"));
    let metered = reported_size(&router, &file_system, case).await;
    let after = metered["Value"].as_i64().unwrap_or_default();
    assert!(
        after >= before + wrote,
        "case {case:?}: expected the metered size to carry the {wrote} bytes the container \
         wrote (was {before}), got {metered}"
    );
    assert!(
        metered["Timestamp"].is_number(),
        "case {case:?}: a metered size carries the instant it was determined at, got {metered}"
    );
    // `DescribeFileSystems` is a reporting call: reading the size again re-meters nothing.
    let read_again = reported_size(&router, &file_system, case).await;
    assert_eq!(
        read_again, metered,
        "case {case:?}: a second read of the metered size must answer what the first answered, \
         got {read_again} after {metered}"
    );

    // The write the mount REFUSES stores nothing, so the metering does not move.
    let refused = run_overridden(
        &router,
        "efsmeteredro",
        &format!(
            "if echo \"$MARKER\" > {MOUNT_PATH}/refused 2>/dev/null; then echo WROTE; \
             else echo REFUSED; fi; echo DONE"
        ),
        "refused-payload",
        case,
    )
    .await;
    stopped_task(&router, &refused, case).await;
    let refused_lines = delivered_lines(&router, &refused, case).await;
    assert!(
        refused_lines.iter().any(|line| line == "REFUSED"),
        "case {case:?}: the read-only mount must refuse the write, got {refused_lines:?}"
    );
    let unmoved = reported_size(&router, &file_system, case).await;
    assert_eq!(
        unmoved["Value"].as_i64(),
        Some(after),
        "case {case:?}: a refused write stores nothing, so the metered size stays {after}, got \
         {unmoved}"
    );
}

/// Where a row expects the shell's own diagnostic about the write to go.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Diagnostic {
    /// Nothing redirects the command's standard error, so the diagnostic is DELIVERED beside
    /// the container's output and nothing about it is in a file.
    Delivered,
    /// A `2> path` redirection names a file, so the program reads the diagnostic back out of
    /// the volume and NOTHING about the refusal is delivered.
    InTheFile,
    /// Nothing was refused at all: the write went through the read-write mount point, so the
    /// redirected file holds nothing and no diagnostic is delivered.
    None,
}

/// One row of the read-only table: the program, where its diagnostic belongs, what the volume
/// must hold afterwards, whether the write was refused, and the status the program exits with.
struct Refusal {
    case: &'static str,
    program: &'static str,
    diagnostic: Diagnostic,
    /// What the program reports as `BACK=…` — the bytes the volume holds after the run.
    held: &'static str,
    refused: bool,
    exit_code: i64,
}

/// RULE: a `mountPoints` entry whose `readOnly` is `true` gives the container read-only access
/// to the volume, so the kernel refuses every write through it with EROFS (`Read-only file
/// system`) and the volume keeps exactly what it held — a truncating write included — while the
/// same volume's read-write mount point serves the same write forms. The account of the refusal
/// goes exactly where that command's standard error is directed, and nowhere else. The program
/// runs to its end either way, so the container exits with a status of its own and the task
/// reaches `STOPPED` with `EssentialContainerExited`, carrying that status at the first read
/// that reports it.
#[tokio::test]
async fn a_read_only_mount_point_refuses_every_write_and_keeps_the_bytes() {
    let case = "the read-only mount point";
    let router = emulator();
    cluster_and_log_group(&router, case).await;
    // A volume whose data belongs to the task, mounted TWICE into the one container: read-write
    // at `/data` and read-only at `/readonly`, so one run writes through one mount point and
    // has the same write through the other refused.
    register_mounts(
        &router,
        "readonlymount",
        json!([{ "name": "scratch", "host": {} }]),
        json!([
            { "sourceVolume": "scratch", "containerPath": "/data", "readOnly": false },
            { "sourceVolume": "scratch", "containerPath": "/readonly", "readOnly": true },
        ]),
        case,
    )
    .await;

    // The rows differ along what the rule generalises over: the write form the refusal is met
    // with (an append and a truncation, because a refused truncation must not empty the file
    // either), where the command's standard error is directed (nowhere, so it is delivered;
    // into a file the program reads back), whether the mount point refuses the write at all
    // (the read-write mount of the SAME volume is the control, where both forms succeed and
    // nothing is reported), and the status the program exits with.
    let rows: [Refusal; 5] = [
        Refusal {
            case: "an append refused, its diagnostic delivered beside the output",
            program: "echo kept > /data/payload; \
                      if echo appended >> /readonly/payload; then echo WROTE; else echo REFUSED; \
                      fi; echo \"BACK=$(cat /data/payload)\"; echo DONE",
            diagnostic: Diagnostic::Delivered,
            held: "kept",
            refused: true,
            exit_code: 0,
        },
        Refusal {
            case: "a truncation refused, its diagnostic redirected into a file",
            program: "echo kept > /data/payload; \
                      if echo truncated > /readonly/payload 2>/data/diagnostic; then echo WROTE; \
                      else echo REFUSED; fi; \
                      echo \"BACK=$(cat /data/payload)\"; \
                      echo \"SAID=$(cat /data/diagnostic)\"; echo DONE",
            diagnostic: Diagnostic::InTheFile,
            held: "kept",
            refused: true,
            exit_code: 0,
        },
        Refusal {
            case: "the same append through the read-write mount point",
            program: "echo kept > /data/payload; \
                      if echo appended >> /data/second 2>/data/diagnostic; then echo WROTE; \
                      else echo REFUSED; fi; \
                      echo \"BACK=$(cat /data/second)\"; \
                      echo \"SAID=$(cat /data/diagnostic)\"; echo DONE",
            diagnostic: Diagnostic::None,
            held: "appended",
            refused: false,
            exit_code: 0,
        },
        Refusal {
            case: "the same truncation through the read-write mount point",
            program: "echo kept > /data/payload; \
                      if echo truncated > /data/payload 2>/data/diagnostic; then echo WROTE; \
                      else echo REFUSED; fi; \
                      echo \"BACK=$(cat /data/payload)\"; \
                      echo \"SAID=$(cat /data/diagnostic)\"; echo DONE",
            diagnostic: Diagnostic::None,
            held: "truncated",
            refused: false,
            exit_code: 0,
        },
        Refusal {
            case: "a refused write in a program that then exits non-zero",
            program: "echo kept > /data/payload; \
                      if echo appended >> /readonly/payload; then echo WROTE; else echo REFUSED; \
                      fi; echo \"BACK=$(cat /data/payload)\"; echo DONE; exit 7",
            diagnostic: Diagnostic::Delivered,
            held: "kept",
            refused: true,
            exit_code: 7,
        },
    ];

    for row in rows {
        let case = row.case;
        let arn = run_overridden(&router, "readonlymount", row.program, "unused", case).await;
        let task = stopped_task(&router, &arn, case).await;
        let lines = delivered_lines(&router, &arn, case).await;
        let expected_outcome = if row.refused { "REFUSED" } else { "WROTE" };
        assert!(
            lines.iter().any(|line| line == expected_outcome),
            "case {case:?}: expected the write to report {expected_outcome}, got {lines:?}"
        );
        assert_eq!(
            reported(&lines, "BACK").as_deref(),
            Some(row.held),
            "case {case:?}: expected the volume to hold {:?}, got {lines:?}",
            row.held
        );

        // WHERE the account of the write went, asserted per row rather than in either place:
        // a diagnostic delivered beside the output is a line of its own, not one of the
        // program's `NAME=…` reports.
        let delivered: Vec<&String> = lines
            .iter()
            .filter(|line| {
                line.contains(READ_ONLY_FILE_SYSTEM)
                    && !line.starts_with("BACK=")
                    && !line.starts_with("SAID=")
            })
            .collect();
        let said = reported(&lines, "SAID");
        match row.diagnostic {
            Diagnostic::Delivered => {
                assert!(
                    !delivered.is_empty(),
                    "case {case:?}: with nothing redirecting it, the kernel's \
                     {READ_ONLY_FILE_SYSTEM:?} must be delivered beside the output, got {lines:?}"
                );
                assert!(
                    said.is_none(),
                    "case {case:?}: this row redirects nothing, so the program reports no \
                     diagnostic file, got {lines:?}"
                );
            }
            Diagnostic::InTheFile => {
                assert!(
                    said.as_deref()
                        .is_some_and(|said| said.contains(READ_ONLY_FILE_SYSTEM)),
                    "case {case:?}: the redirection must put the kernel's \
                     {READ_ONLY_FILE_SYSTEM:?} into the file the program reads back, got \
                     {lines:?}"
                );
                assert!(
                    delivered.is_empty(),
                    "case {case:?}: a redirected diagnostic is not delivered beside the output \
                     as well, got {delivered:?}"
                );
            }
            Diagnostic::None => {
                assert_eq!(
                    said.as_deref(),
                    Some(""),
                    "case {case:?}: a write the mount point served says nothing, so the \
                     redirected file holds nothing, got {lines:?}"
                );
                assert!(
                    delivered.is_empty(),
                    "case {case:?}: a write the mount point served delivers no diagnostic, got \
                     {delivered:?}"
                );
            }
        }

        assert!(
            lines.iter().any(|line| line == "DONE"),
            "case {case:?}: the program must run to its end, got {lines:?}"
        );
        assert_eq!(
            task["containers"][0]["exitCode"].as_i64(),
            Some(row.exit_code),
            "case {case:?}: the first settled read must carry the status the program exited \
             with, got {task}"
        );
        assert_eq!(
            task["stopCode"].as_str(),
            Some("EssentialContainerExited"),
            "case {case:?}: the task must stop because its essential container exited, got {task}"
        );
    }
}

