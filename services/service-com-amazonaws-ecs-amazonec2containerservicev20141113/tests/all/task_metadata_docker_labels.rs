// SPDX-License-Identifier: CC0-1.0

//! The `dockerLabels` a container definition declares, read back from inside the container at
//! the TASK METADATA ENDPOINT.
//!
//! # The rule under test
//!
//! > `ContainerDefinition$dockerLabels` is "a key/value map of labels to add to the container"
//! > which "maps to `Labels` in the docker container create command", so every label a
//! > definition declares is a label OF the container Amazon ECS creates from it: the one
//! > `Labels` object that container's metadata document carries holds those labels beside the
//! > ones the agent authors itself, and holds no label of a SIBLING container of the same task,
//! > because the labels are the container's and not the task's.
//!
//! # What the rows span
//!
//! HOW MANY labels one container's definition declares (several, one, and none at all, which
//! leaves only the agent's own), the SHAPE of the keys and values declared (dotted namespaces,
//! values carrying digits and hyphens, a value that is empty), and WHICH document the labels are
//! read out of (the container's own, and that container's entry in its task's document) — each
//! row read from inside the container it is about, so a label that reached the wrong container
//! fails the row it belongs to AND the row it leaked into.
//!
//! Nothing is asserted off the store: the containers' programs run inside the emulator, fetch
//! the documents with their own HTTP client, and their output is read back out of CloudWatch
//! Logs through that service's own `GetLogEvents`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, cluster_with_capacity, emulator_with_cloudwatch_and_logs, list,
    logs, ok, poll_until, string, with_members, SIGNED_REGION,
};
use crate::task_metadata_readings::METADATA_URI_VARIABLE;

/// The cluster and family of this suite.
const CLUSTER: &str = "metadatalabels";
const FAMILY: &str = "metadatalabelsfamily";

/// The image the containers start from: one this emulator holds no image of, so what the rows
/// observe is each container's own program.
const IMAGE: &str = "public.ecr.aws/amazonlinux/amazonlinux:2023";

/// The log group the containers deliver their output to, and the stream prefix the `awslogs`
/// driver names their streams under.
const LOG_GROUP: &str = "/emulator/ecs/metadata-labels";
const STREAM_PREFIX: &str = "labels";

/// Each container's own memory limit.
const CONTAINER_MEMORY_MIB: i64 = 128;

/// The prefixes the reading program writes each document under, and the line it ends with.
const OWN_DOCUMENT_LINE: &str = "own=";
const TASK_DOCUMENT_LINE: &str = "task=";
const DONE_LINE: &str = "done";

/// The prefix of the labels the AGENT authors for a container it created, as the task metadata
/// endpoint reports them — the namespace Amazon ECS reserves for its own labels. A label whose
/// key does not start with it is one the caller's own definition declared.
const AGENT_LABEL_PREFIX: &str = "com.amazonaws.ecs.";

/// The three agent-authored labels whose values come from the task definition and the running
/// task, which every container's document carries beside whatever its definition declared.
const CONTAINER_NAME_LABEL: &str = "com.amazonaws.ecs.container-name";
const TASK_DEFINITION_FAMILY_LABEL: &str = "com.amazonaws.ecs.task-definition-family";
const TASK_DEFINITION_VERSION_LABEL: &str = "com.amazonaws.ecs.task-definition-version";

/// One row: a container of the family, and the labels its definition declares.
struct Row {
    case: &'static str,
    container: &'static str,
    /// The `dockerLabels` of this container's definition, as declared.
    labels: &'static [(&'static str, &'static str)],
}

/// The rows, which differ along how many labels a container declares and what shape its keys and
/// values take. Every key is outside the namespace the agent reserves, which is the only
/// namespace a definition may not declare into.
const ROWS: &[Row] = &[
    Row {
        case: "a container declaring several labels under its own namespace",
        container: "labelled",
        labels: &[
            ("org.example.tier", "backend"),
            ("org.example.build", "b-7f3a"),
            ("org.example.revision", "42"),
        ],
    },
    Row {
        case: "a container declaring one label, whose value is empty",
        container: "tagged",
        labels: &[("com.example.marker", "")],
    },
    Row {
        case: "a container declaring no labels at all, which carries only the agent's own",
        container: "plain",
        labels: &[],
    },
];

/// The program every container runs: its OWN metadata document, then its TASK's document, each
/// fetched with the container's own HTTP client and written on a line of its own. It ends by
/// staying up, so the task is still RUNNING while the rows read the lines back.
fn reading_program() -> String {
    let uri = format!("${METADATA_URI_VARIABLE}");
    [
        format!("printf '{OWN_DOCUMENT_LINE}'; curl -s {uri}; echo"),
        format!("printf '{TASK_DOCUMENT_LINE}'; curl -s {uri}/task; echo"),
        format!("echo {DONE_LINE}"),
        "sleep infinity".to_string(),
    ]
    .join("; ")
}

/// One container definition of [`FAMILY`]: the program above, delivering its output through the
/// `awslogs` driver, declaring the row's own labels where it declares any.
fn container(row: &Row) -> Value {
    let mut definition = json!({
        "name": row.container,
        "image": IMAGE,
        "memory": CONTAINER_MEMORY_MIB,
        "command": ["sh", "-c", reading_program()],
        "logConfiguration": {
            "logDriver": "awslogs",
            "options": {
                "awslogs-group": LOG_GROUP,
                "awslogs-region": SIGNED_REGION,
                "awslogs-stream-prefix": STREAM_PREFIX,
            },
        },
    });
    if !row.labels.is_empty() {
        definition["dockerLabels"] = Value::Object(
            row.labels
                .iter()
                .map(|(key, value)| ((*key).to_string(), Value::from(*value)))
                .collect(),
        );
    }
    definition
}

/// The stream the driver delivers one container of one task to:
/// `<prefix>/<container name>/<task id>`.
fn stream_of(container_name: &str, task_arn: &str) -> String {
    let task_id = task_arn.rsplit('/').next().unwrap_or_default();
    format!("{STREAM_PREFIX}/{container_name}/{task_id}")
}

/// The lines CloudWatch Logs holds in `stream`, oldest first. A stream nothing has been
/// delivered to yet reads as no lines at all.
async fn delivered(router: &MultiServiceRouter, stream: &str) -> Vec<String> {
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

/// What one container's program wrote, waited for until its last line is among the lines
/// delivered: the output of a line is delivered as the line runs, so this waits for the
/// CONDITION rather than for a span.
async fn readings(
    router: &MultiServiceRouter,
    task_arn: &str,
    container_name: &str,
    case: &str,
) -> Vec<String> {
    let stream = stream_of(container_name, task_arn);
    let settled = poll_until(
        case,
        "the container's program to deliver the documents it read to its own log stream",
        || async { json!({ "lines": delivered(router, &stream).await }) },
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

/// The document one of those lines carries, parsed.
fn document(lines: &[String], prefix: &str, case: &str) -> Value {
    let text = lines
        .iter()
        .find_map(|line| line.strip_prefix(prefix))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a line starting {prefix:?}, got {lines:?}")
        });
    serde_json::from_str(text).unwrap_or_else(|error| {
        panic!("case {case:?}: expected a JSON document, got {text:?} ({error})")
    })
}

/// The `Labels` object of a document, as its members.
fn labels_of(document: &Value, case: &str) -> serde_json::Map<String, Value> {
    document["Labels"]
        .as_object()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected a Labels object, got {document}"))
}

/// Assert what the `Labels` of one container's document hold: every label the row declared with
/// the value it declared, the agent's own three whose values come from the task definition and
/// the task, and — outside the agent's namespace — the row's own labels and NOTHING else, so a
/// sibling's label cannot be among them.
fn assert_labels(labels: &serde_json::Map<String, Value>, row: &Row, revision: &str, case: &str) {
    for (key, value) in row.labels {
        assert_eq!(
            labels.get(*key),
            Some(&Value::from(*value)),
            "case {case:?}: expected the declared label {key:?} to be {value:?}, got {labels:?}"
        );
    }
    for (key, wanted) in [
        (CONTAINER_NAME_LABEL, row.container),
        (TASK_DEFINITION_FAMILY_LABEL, FAMILY),
        (TASK_DEFINITION_VERSION_LABEL, revision),
    ] {
        assert_eq!(
            labels.get(key),
            Some(&Value::from(wanted)),
            "case {case:?}: expected the agent label {key:?} to be {wanted:?}, got {labels:?}"
        );
    }
    let mut declared: Vec<&str> = labels
        .keys()
        .filter(|key| !key.starts_with(AGENT_LABEL_PREFIX))
        .map(String::as_str)
        .collect();
    declared.sort_unstable();
    let mut wanted: Vec<&str> = row.labels.iter().map(|(key, _)| *key).collect();
    wanted.sort_unstable();
    assert_eq!(
        declared, wanted,
        "case {case:?}: expected the container to carry its own declared labels and no other, \
         got {labels:?}"
    );
}

/// The cluster and family of the case below, kept apart from the one above so neither case's
/// task is placed beside the other's.
const EXITING_CLUSTER: &str = "metadatalabelsexits";
const EXITING_FAMILY: &str = "metadatalabelsexitsfamily";

/// The container of that family, and the labels it declares.
const EXITING_CONTAINER: &str = "reader";
const EXITING_LABELS: &[(&str, &str)] = &[
    ("org.example.tier", "backend"),
    ("org.example.build", "b-7f3a"),
];

/// The status that container's program exits with for a label it did NOT find, and the one it
/// ends with having found every label it looked for.
const LABEL_MISSING_STATUS: i64 = 3;
const EVERY_LABEL_FOUND_STATUS: i64 = 0;

/// The program that container runs: it fetches its own metadata document with its own HTTP
/// client and looks in it for each label it was told to find, exiting
/// [`LABEL_MISSING_STATUS`] at the first one that is not there and
/// [`EVERY_LABEL_FOUND_STATUS`] once it has found them all.
fn label_reading_program(wanted: &[String]) -> String {
    let uri = format!("${METADATA_URI_VARIABLE}");
    let mut lines = vec![format!("DOC=$(curl -s {uri})")];
    for label in wanted {
        lines.push(format!(
            "echo \"$DOC\" | grep -q '{label}' || exit {LABEL_MISSING_STATUS}"
        ));
    }
    lines.push(format!("exit {EVERY_LABEL_FOUND_STATUS}"));
    lines.join("; ")
}

/// The family the same container is declared under for a FARGATE placement, which the launch
/// type requires the `awsvpc` network mode and a task size of.
const EXITING_FARGATE_FAMILY: &str = "metadatalabelsexitsfargatefamily";
const FARGATE_TASK_CPU_UNITS: &str = "256";
const FARGATE_TASK_MEMORY_MIB: &str = "512";

/// One container definition of either family: the labels above, and a program replaced per run.
fn exiting_container() -> Value {
    json!({
        "name": EXITING_CONTAINER,
        "image": IMAGE,
        "memory": CONTAINER_MEMORY_MIB,
        "essential": true,
        "command": ["sh", "-c", "sleep infinity"],
        "dockerLabels": Value::Object(
            EXITING_LABELS
                .iter()
                .map(|(key, value)| ((*key).to_string(), Value::from(*value)))
                .collect(),
        ),
    })
}

/// The revision of a registered definition, as the last segment of its ARN.
fn revision_of(registered: &Value, case: &str) -> String {
    let arn = string(&registered["taskDefinition"], "taskDefinitionArn", case);
    arn.rsplit(':').next().unwrap_or_default().to_string()
}

/// RULE, from the side a client sees it from: a container's program reads those labels at the
/// endpoint and EXITS on what it found, so the task it belongs to stops with the status that
/// reading came to — which is how a label-driven program reports its own verdict.
///
/// The rows span what the program looks for — every label its own definition declared beside the
/// agent's own three, which it finds, and a label no definition of the task declared, which it
/// does not — and WHICH launch type placed the task, since the labels are the container's
/// whichever capacity runs it.
#[tokio::test]
async fn a_container_exits_on_the_labels_it_reads_at_the_endpoint() {
    let router = emulator_with_cloudwatch_and_logs();
    let case = "a container whose program exits on the labels it read";
    cluster_with_capacity(&router, EXITING_CLUSTER, case).await;
    let on_ec2 = ok(
        &router,
        "RegisterTaskDefinition",
        json!({
            "family": EXITING_FAMILY,
            "containerDefinitions": [exiting_container()],
        }),
        case,
    )
    .await;
    let on_fargate = ok(
        &router,
        "RegisterTaskDefinition",
        json!({
            "family": EXITING_FARGATE_FAMILY,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": FARGATE_TASK_CPU_UNITS,
            "memory": FARGATE_TASK_MEMORY_MIB,
            "containerDefinitions": [exiting_container()],
        }),
        case,
    )
    .await;

    // (the case, the family, what `RunTask` carries to place it there, that family's revision)
    let placements: Vec<(&str, &str, Value, String)> = vec![
        (
            "placed on the cluster's own capacity",
            EXITING_FAMILY,
            json!({ "launchType": "EC2" }),
            revision_of(&on_ec2, case),
        ),
        (
            "placed on FARGATE, which runs it in its own network namespace",
            EXITING_FARGATE_FAMILY,
            json!({
                "launchType": "FARGATE",
                "networkConfiguration": awsvpc_network_configuration(),
            }),
            revision_of(&on_fargate, case),
        ),
    ];

    // (the case, the labels the program looks for, the status it then exits with)
    let readings: Vec<(&str, Vec<&str>, i64)> = vec![
        (
            "every label the definition declared, beside the agent's own",
            EXITING_LABELS
                .iter()
                .map(|(key, _)| *key)
                .chain([
                    CONTAINER_NAME_LABEL,
                    TASK_DEFINITION_FAMILY_LABEL,
                    TASK_DEFINITION_VERSION_LABEL,
                ])
                .collect(),
            EVERY_LABEL_FOUND_STATUS,
        ),
        (
            "a label no definition of the task declared",
            vec!["org.example.absent"],
            LABEL_MISSING_STATUS,
        ),
    ];
    for (placed, family, extra, revision) in &placements {
        for (reading, labels, status) in &readings {
            let row = format!("{reading}, {placed}");
            let row = row.as_str();
            // The version label is looked for with the VALUE this family's revision gives it, so
            // a reading that found it found the revision the task really runs.
            let wanted: Vec<String> = labels
                .iter()
                .map(|label| {
                    if *label == TASK_DEFINITION_VERSION_LABEL {
                        format!("{label}\":\"{revision}")
                    } else {
                        (*label).to_string()
                    }
                })
                .collect();
            let mut request = json!({
                "cluster": EXITING_CLUSTER,
                "taskDefinition": family,
                "count": 1,
                "overrides": {
                    "containerOverrides": [{
                        "name": EXITING_CONTAINER,
                        "command": ["sh", "-c", label_reading_program(&wanted)],
                    }],
                },
            });
            with_members(&mut request, extra.clone());
            let launched = ok(&router, "RunTask", request, row).await;
            let task_arn = string(&list(&launched, "tasks", row)[0], "taskArn", row);
            let settled = poll_until(
                row,
                "the task to stop with the status its container's program exited with",
                || {
                    ok(
                        &router,
                        "DescribeTasks",
                        json!({ "cluster": EXITING_CLUSTER, "tasks": [task_arn] }),
                        row,
                    )
                },
                |body| body["tasks"][0]["lastStatus"].as_str() == Some("STOPPED"),
            )
            .await;
            let reported = settled["tasks"][0]["containers"][0]["exitCode"].clone();
            assert_eq!(
                reported,
                json!(status),
                "case {row:?}: expected the container to exit {status}, got {}",
                settled["tasks"][0]
            );
        }
    }
}

#[tokio::test]
async fn a_containers_declared_labels_reach_its_metadata_document() {
    let router = emulator_with_cloudwatch_and_logs();
    let case = "a task whose containers declare their own labels";
    let (status, body) = logs(
        &router,
        "CreateLogGroup",
        json!({ "logGroupName": LOG_GROUP }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateLogGroup to answer 200, got {status} with {body}"
    );
    cluster_with_capacity(&router, CLUSTER, case).await;
    let registered = ok(
        &router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            "containerDefinitions": ROWS.iter().map(container).collect::<Vec<Value>>(),
        }),
        case,
    )
    .await;
    let definition_arn = string(&registered["taskDefinition"], "taskDefinitionArn", case);
    let revision = definition_arn
        .rsplit(':')
        .next()
        .unwrap_or_default()
        .to_string();
    let launched = ok(
        &router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": FAMILY,
            "launchType": "EC2",
            "count": 1,
        }),
        case,
    )
    .await;
    let task_arn = string(&list(&launched, "tasks", case)[0], "taskArn", case);

    for row in ROWS {
        let case = format!("{}: read inside {:?}", row.case, row.container);
        let case = case.as_str();
        let lines = readings(&router, &task_arn, row.container, case).await;

        // The container's OWN document: the labels it carries are its definition's beside the
        // agent's own.
        let own = document(&lines, OWN_DOCUMENT_LINE, case);
        let own_labels = labels_of(&own, case);
        assert_labels(&own_labels, row, &revision, case);

        // Its TASK's document reports the same labels for the same container — one account of
        // what a container carries, whichever document names it — and each sibling's own.
        let task = document(&lines, TASK_DOCUMENT_LINE, case);
        let containers = list(&task, "Containers", case);
        for sibling in ROWS {
            let entry = containers
                .iter()
                .find(|entry| entry["Name"].as_str() == Some(sibling.container))
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected the container {:?} in the task document, got \
                         {task}",
                        sibling.container
                    )
                });
            let entry_labels = labels_of(entry, case);
            assert_labels(&entry_labels, sibling, &revision, case);
            if sibling.container == row.container {
                assert_eq!(
                    entry_labels, own_labels,
                    "case {case:?}: expected the task document to report the same labels for \
                     this container as its own document, got {entry_labels:?}"
                );
            }
        }
    }
}
