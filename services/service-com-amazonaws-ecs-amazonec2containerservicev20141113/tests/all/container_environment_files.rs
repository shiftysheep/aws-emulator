// SPDX-License-Identifier: CC0-1.0

//! The ENVIRONMENT FILES a container takes its variables from, driven end to end over the wire.
//!
//! # The rule under test
//!
//! > `ContainerDefinition$environmentFiles` is "a list of files containing the environment
//! > variables to pass to a container ... Environment files are objects in Amazon S3 ... Each
//! > line in an environment file should contain an environment variable in `VARIABLE=VALUE`
//! > format. Lines beginning with `#` are treated as comments and are ignored". The variables
//! > such a file states are in the environment of the container's process, under what the
//! > revision and the launch state: "if there are environment variables specified using the
//! > `environment` parameter in a container definition, they take precedence over the variables
//! > contained within an environment file", and a launch's `ContainerOverride$environment` takes
//! > precedence over that in turn. "If multiple environment files are specified that contain the
//! > same variable, they're processed from the top down", so the last file naming a variable is
//! > the one that sets it.
//!
//! # What the rows span
//!
//! WHERE a variable's value comes from (a file alone, a file a definition also sets, a file a
//! launch override also sets, two files setting one name), the FORM of the line (a plain pair, a
//! value carrying its own `=` and spaces, an empty value, a comment, a blank line), and the KEY
//! the object is held under (one at the root of the bucket and one under a prefix).
//!
//! Nothing is read off the store: each row's object is PUT through Amazon S3's own front door,
//! the container's program echoes the variables its row names, its output travels through the
//! `awslogs` driver into CloudWatch Logs' own store, and every row reads it back through that
//! service's own `GetLogEvents`. Every clock-owed move is POLLED for until it holds.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    cluster_with_capacity, list, logs, ok, poll_until, seed_awsvpc_subnets, string, SIGNED_REGION,
};

/// The bucket every environment file of this suite is held in, created through Amazon S3's own
/// front door before any task is launched — the way a client sets one up.
const BUCKET: &str = "ecs-environment-files";

/// The cluster every row's task runs in.
const CLUSTER: &str = "environmentfiles";

/// The one container of every revision below.
const CONTAINER: &str = "app";

/// The image the containers start from: a release of the one public gallery this emulator serves,
/// which any principal may pull.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The log group every container delivers to, and the `awslogs-stream-prefix` the revisions
/// configure — the first segment of every stream name.
const LOG_GROUP: &str = "/emulator/ecs/environment-files";
const STREAM_PREFIX: &str = "env";

/// The line a row's program writes once it has echoed every variable the row names, so a reading
/// of the EMPTY string is read as the empty string rather than as a line that never arrived.
const DONE_LINE: &str = "read";

/// One row: what the case is, the objects it puts in the bucket, the `environmentFiles` entries
/// its revision carries, what the revision and the launch state themselves, and what the
/// container's process then reads for each name.
struct Row {
    case: &'static str,
    /// The objects the row writes, as `(key, contents)`.
    objects: &'static [(&'static str, &'static str)],
    /// The keys its `environmentFiles` names, in the order the revision lists them.
    files: &'static [&'static str],
    /// `ContainerDefinition$environment`.
    definition_environment: &'static [(&'static str, &'static str)],
    /// `RunTask$overrides.containerOverrides[].environment`.
    override_environment: &'static [(&'static str, &'static str)],
    /// What the container's process must read for each name it echoes.
    expected: &'static [(&'static str, &'static str)],
}

const ROWS: &[Row] = &[
    Row {
        // The reported class: the launch's override wins the name the file also sets, and the
        // name only the file sets is still what the process reads.
        case: "an override wins a shared name and the file supplies the one only it sets",
        objects: &[("shared.env", "SHARED=from-the-file\nFILE_ONLY=only-the-file\n")],
        files: &["shared.env"],
        definition_environment: &[],
        override_environment: &[("SHARED", "from-the-launch")],
        expected: &[("SHARED", "from-the-launch"), ("FILE_ONLY", "only-the-file")],
    },
    Row {
        // The documented precedence against the revision's own list.
        case: "the revision's environment takes precedence over the file",
        objects: &[(
            "definition.env",
            "DEFINED=from-the-file\nUNDEFINED=only-the-file\n",
        )],
        files: &["definition.env"],
        definition_environment: &[("DEFINED", "from-the-revision")],
        override_environment: &[],
        expected: &[
            ("DEFINED", "from-the-revision"),
            ("UNDEFINED", "only-the-file"),
        ],
    },
    Row {
        // The forms one file's lines are written in.
        case: "a value with its own equals sign and spaces, an empty value, a comment and a blank line",
        objects: &[(
            "forms.env",
            "QUERY=a=b c\nEMPTY=\n# COMMENTED=commented\n\nAFTER=after-the-blank-line\n",
        )],
        files: &["forms.env"],
        definition_environment: &[],
        override_environment: &[],
        expected: &[
            ("QUERY", "a=b c"),
            ("EMPTY", ""),
            ("COMMENTED", ""),
            ("AFTER", "after-the-blank-line"),
        ],
    },
    Row {
        // Several files, "processed from the top down", with the objects under a prefix.
        case: "two files, the later one setting a name the earlier one also sets",
        objects: &[
            (
                "envs/prod/first.env",
                "TWICE=from-the-first\nFIRST_ONLY=only-the-first\n",
            ),
            ("envs/prod/second.env", "TWICE=from-the-second\n"),
        ],
        files: &["envs/prod/first.env", "envs/prod/second.env"],
        definition_environment: &[],
        override_environment: &[],
        expected: &[
            ("TWICE", "from-the-second"),
            ("FIRST_ONLY", "only-the-first"),
        ],
    },
];

/// Amazon ECS, Amazon S3 and CloudWatch Logs over ONE shared engine — the three services these
/// launches travel through: the objects live in Amazon S3's own store, and the container's output
/// in CloudWatch Logs'.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    seed_awsvpc_subnets(&engine);
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
    );
    router
}

/// One raw request to the emulator's Amazon S3 front door: path-style, so the bucket and the key
/// live in the URI and the body is the object's own bytes.
async fn s3(router: &MultiServiceRouter, method: &str, path: &str, body: &[u8]) -> (u16, String) {
    let request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", format!("s3.{SIGNED_REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDECSTEST/20260101/{SIGNED_REGION}\
                 /s3/aws4_request, SignedHeaders=host, Signature=00"
            ),
        )
        .header("content-type", "text/plain")
        .body(bytes::Bytes::copy_from_slice(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (
        status,
        String::from_utf8_lossy(response.into_body().as_ref()).to_string(),
    )
}

/// Put one object, through that same front door.
async fn put_object(router: &MultiServiceRouter, key: &str, contents: &str, case: &str) {
    let (status, body) = s3(
        router,
        "PUT",
        &format!("/{BUCKET}/{key}"),
        contents.as_bytes(),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the object {key:?} to be stored, got {status} with {body}"
    );
}

/// The ARN of one of those objects, which is what an `environmentFiles` entry's `value` carries:
/// `arn:aws:s3:::<bucket>/<key>`. Spelled out here rather than imported, so a wrong spelling in
/// the implementation cannot make a row pass.
fn object_arn(key: &str) -> String {
    format!("arn:aws:s3:::{BUCKET}/{key}")
}

/// The program one row's container runs: it echoes each name the row expects under that name's
/// own prefix, then the line that says it has read them all.
fn reading_program(row: &Row) -> String {
    let mut program = String::new();
    for (name, _) in row.expected {
        program.push_str(&format!("echo {name}=${name}; "));
    }
    program.push_str(&format!("echo {DONE_LINE}"));
    program
}

/// Register one row's revision and place one task of it, answering the task's ARN.
async fn place(router: &MultiServiceRouter, index: usize, row: &Row) -> String {
    let case = row.case;
    let family = format!("envfiles{index}");
    let mut container = json!({
        "name": CONTAINER,
        "image": IMAGE,
        "essential": true,
        "memory": 128,
        "command": ["sh", "-c", reading_program(row)],
        "environmentFiles": row
            .files
            .iter()
            .map(|key| json!({ "value": object_arn(key), "type": "s3" }))
            .collect::<Vec<Value>>(),
        "logConfiguration": {
            "logDriver": "awslogs",
            "options": {
                "awslogs-group": LOG_GROUP,
                "awslogs-region": SIGNED_REGION,
                "awslogs-stream-prefix": STREAM_PREFIX,
            },
        },
    });
    if !row.definition_environment.is_empty() {
        container["environment"] = row
            .definition_environment
            .iter()
            .map(|(name, value)| json!({ "name": name, "value": value }))
            .collect::<Vec<Value>>()
            .into();
    }
    ok(
        router,
        "RegisterTaskDefinition",
        json!({ "family": &family, "containerDefinitions": [container] }),
        case,
    )
    .await;
    let mut placement = json!({
        "cluster": CLUSTER,
        "taskDefinition": &family,
        "count": 1,
    });
    if !row.override_environment.is_empty() {
        placement["overrides"] = json!({
            "containerOverrides": [{
                "name": CONTAINER,
                "environment": row
                    .override_environment
                    .iter()
                    .map(|(name, value)| json!({ "name": name, "value": value }))
                    .collect::<Vec<Value>>(),
            }],
        });
    }
    let placed = ok(router, "RunTask", placement, case).await;
    assert!(
        list(&placed, "failures", case).is_empty(),
        "case {case:?}: expected the placement to report no failure, got {placed}"
    );
    let tasks = list(&placed, "tasks", case);
    assert_eq!(
        tasks.len(),
        1,
        "case {case:?}: expected RunTask to place one task, got {placed}"
    );
    string(&tasks[0], "taskArn", case)
}

/// The messages one stream holds, oldest first, and no lines at all for a stream nothing has been
/// delivered to yet.
async fn delivered_lines(router: &MultiServiceRouter, stream: &str) -> Vec<String> {
    let (status, body) = logs(
        router,
        "GetLogEvents",
        json!({
            "logGroupName": LOG_GROUP,
            "logStreamName": stream,
            "startFromHead": true,
        }),
    )
    .await;
    if status != 200 {
        return Vec::new();
    }
    body["events"]
        .as_array()
        .map(|events| {
            events
                .iter()
                .filter_map(|event| event["message"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// What one row's container read, waited for until the line that says it has read everything is
/// among the lines delivered — the CONDITION rather than a span.
async fn readings(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Vec<String> {
    let task_id = task_arn.rsplit('/').next().unwrap_or_default();
    let stream = format!("{STREAM_PREFIX}/{CONTAINER}/{task_id}");
    let settled = poll_until(
        case,
        "the container's program to deliver every reading it took to its own log stream",
        || async { json!({ "lines": delivered_lines(router, &stream).await }) },
        |body| {
            body["lines"]
                .as_array()
                .is_some_and(|lines| lines.iter().any(|line| line == DONE_LINE))
        },
    )
    .await;
    list(&settled, "lines", case)
        .iter()
        .filter_map(|line| line.as_str().map(str::to_string))
        .collect()
}

/// RULE: the variables a container's `environmentFiles` objects state are in the environment of
/// its process — under the revision's own `environment` and under the launch's container
/// override, and with the last file naming a variable the one that sets it.
#[tokio::test]
async fn a_containers_environment_files_supply_the_variables_nothing_else_sets() {
    let router = emulator();
    let setup = "the environment-file bucket and log group";
    // "If you want to create a bucket in a specific Region ... send the create request with a
    // `LocationConstraint`" (`CreateBucket`): a create sent to a REGIONAL endpoint without one
    // names the unspecified constraint, which S3 refuses for that endpoint.
    let configuration = format!(
        "<CreateBucketConfiguration><LocationConstraint>{SIGNED_REGION}\
         </LocationConstraint></CreateBucketConfiguration>"
    );
    let (status, created) = s3(
        &router,
        "PUT",
        &format!("/{BUCKET}"),
        configuration.as_bytes(),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {setup:?}: expected CreateBucket to answer 200, got {status} with {created}"
    );
    let (status, created) = logs(
        &router,
        "CreateLogGroup",
        json!({ "logGroupName": LOG_GROUP }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {setup:?}: expected CreateLogGroup to answer 200, got {status} with {created}"
    );
    cluster_with_capacity(&router, CLUSTER, setup).await;
    for row in ROWS {
        for (key, contents) in row.objects {
            put_object(&router, key, contents, row.case).await;
        }
    }

    // Every row's task is placed up front, so the clock-owed start of each runs beside the
    // others rather than one row's after another's.
    let mut placed: Vec<String> = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        placed.push(place(&router, index, row).await);
    }

    for (row, task_arn) in ROWS.iter().zip(&placed) {
        let case = row.case;
        let lines = readings(&router, task_arn, case).await;
        for (name, expected) in row.expected {
            let prefix = format!("{name}=");
            let read = lines
                .iter()
                .find_map(|line| line.strip_prefix(prefix.as_str()));
            assert_eq!(
                read,
                Some(*expected),
                "case {case:?}: expected the container to read {name}={expected:?}, got {read:?} \
                 among {lines:?}"
            );
        }
    }
}
