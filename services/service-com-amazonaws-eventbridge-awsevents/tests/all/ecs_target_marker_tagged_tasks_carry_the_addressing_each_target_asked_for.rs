// SPDX-License-Identifier: CC0-1.0

//! The discovery path a client that schedules Fargate work from EventBridge takes: it TAGS each
//! Amazon ECS task target of one rule with a marker of its own, publishes a matching event, and
//! then finds that target's launched task by the marker and reads the addressing off its interface.
//!
//! RULE: a rule target whose `Arn` names an Amazon ECS cluster is invoked by RUNNING the task its
//! `EcsParameters` describe in that cluster ("contains the Amazon ECS task definition and task
//! count to be used, if the event target is an Amazon ECS task", `Target$EcsParameters`), and that
//! parameter block's `Tags` are "the metadata that you apply to the task to help you categorize and
//! organize them" — so every tag a target states is a tag of the task it launched, which is what
//! `DescribeTasks` reports for a read asking for them ("if `TAGS` is specified, the tags are
//! included in the response"); and `AwsVpcConfiguration$assignPublicIp` is "whether the task's
//! elastic network interface receives a public IP address", so the task found under one target's
//! marker runs on an interface Amazon EC2 holds a globally routable public address for exactly when
//! THAT target asked for one, whatever its otherwise identical twins on the same rule asked for.
//!
//! What this pins that the sibling suites do not: they tell one target's task from another's by a
//! marker in the target's `Input` (which becomes the run's container overrides,
//! [`crate::ecs_target_launched_interface_addressing`]), by the rule's `startedBy` stamp
//! (`ecs_target_launched_tasks_are_found_by_the_rules_stamp`), or by a COUNT over the cluster
//! (`ecs_target_identical_twins_differ_only_in_their_addressing`). None of them drives the
//! parameter block's OWN `Tags` through to the launched task, which is the handle a client that
//! leaves the task's command alone is left with.
//!
//! The rows differ along what the rule generalises over: which value each target states, the order
//! the targets sit on the rule in, how many targets the rule carries, and where the marker sits
//! among the tags the target states.
//!
//! Every service the launch reaches — Amazon ECS, Amazon EC2 and IAM — is mounted beside
//! EventBridge on ONE engine by [`crate::target_dispatch::emulator`], so every value asserted is
//! read back through the owning service's own API.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::state::SERVICE_PRINCIPAL;

use crate::ecs_target_launched_interface_addressing::given_routed_network;
use crate::ecs_target_public_ip_in_force_at_each_delivery::{
    assert_globally_routable, attached_interface, public_ip_of,
};
use crate::target_dispatch::{
    ecs_ok, emulator, fargate_parameters, given_cluster, given_revision, given_role, given_rule,
    invocations, publish, tasks_until, Emulator,
};

/// The action the role a task target names has to carry: EventBridge starts the task by making
/// this call on the cluster.
const RUN_TASK_ACTION: &str = "ecs:RunTask";

/// The estate every row stands up, and the name IAM holds its one role under.
const CLUSTER: &str = "marker-tagged-launches";
const FAMILY: &str = "ebecs-marker-tagged-launches";
const ROLE_NAME: &str = "events-ecs-marker-tagged-launches";

/// The rule the targets of a row sit on.
const RULE: &str = "ecs-marker-tagged-launches";

/// The tag key a client marks each target with, and the key its filler tags are numbered under.
const MARKER_KEY: &str = "launch-marker";
const FILLER_KEY_PREFIX: &str = "filler-";

/// What a read of a task asks for when it wants the task's tags back
/// (`smithy_query(query="shape",shape="TaskField")`: the one value `DescribeTasks$include` takes).
const TAGS_FIELD: &str = "TAGS";

/// The two values `AwsVpcConfiguration$assignPublicIp` takes
/// (`smithy_query(query="shape",shape="AwsVpcConfiguration")`: an `AssignPublicIp` enum of
/// `ENABLED` and `DISABLED`).
const ENABLED: &str = "ENABLED";
const DISABLED: &str = "DISABLED";

/// One target of a row: the marker it tags its task with, the `AssignPublicIp` it states, and how
/// many filler tags it states BEFORE the marker — which is what moves the marker around inside the
/// tag list.
#[derive(Debug, Clone, Copy)]
struct Marked {
    marker: &'static str,
    assign: &'static str,
    filler: usize,
}

/// One row: the targets of ONE rule, in the order the rule carries them.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    targets: &'static [Marked],
}

/// The rows, spanning the class: each order of the two values, a rule carrying more than two
/// targets, a single target on its own, and the marker first, second and last in the tag list.
const ROWS: &[Row] = &[
    Row {
        case: "two marked twins, the one asking for a public address first",
        targets: &[
            Marked {
                marker: "public",
                assign: ENABLED,
                filler: 0,
            },
            Marked {
                marker: "private",
                assign: DISABLED,
                filler: 0,
            },
        ],
    },
    Row {
        case: "two marked twins, the one asking for none first",
        targets: &[
            Marked {
                marker: "private",
                assign: DISABLED,
                filler: 0,
            },
            Marked {
                marker: "public",
                assign: ENABLED,
                filler: 0,
            },
        ],
    },
    Row {
        case: "three marked targets, each marker beside a filler tag",
        targets: &[
            Marked {
                marker: "alpha",
                assign: ENABLED,
                filler: 1,
            },
            Marked {
                marker: "beta",
                assign: DISABLED,
                filler: 1,
            },
            Marked {
                marker: "gamma",
                assign: ENABLED,
                filler: 1,
            },
        ],
    },
    Row {
        case: "one marked target asking for a public address, its marker last of three tags",
        targets: &[Marked {
            marker: "solo",
            assign: ENABLED,
            filler: 2,
        }],
    },
];

/// The tags the target `marked` states, with its marker after however many filler tags it carries.
fn tags_of(marked: Marked) -> Vec<Value> {
    let mut tags: Vec<Value> = (0..marked.filler)
        .map(|index| {
            json!({
                "Key": format!("{FILLER_KEY_PREFIX}{index}"),
                "Value": marked.marker,
            })
        })
        .collect();
    tags.push(json!({ "Key": MARKER_KEY, "Value": marked.marker }));
    tags
}

/// ONE target of the rule, differing from its twins in nothing but its `Id`, the tags it states and
/// the `AssignPublicIp` under test: the same cluster, the same revision, the same role, the same
/// subnet, and no `Input` of its own — so the task it launches runs the revision's own command and
/// the marker is the only handle a client has on it.
fn marked_target(
    index: usize,
    marked: Marked,
    cluster: &str,
    revision: &str,
    role: &str,
    subnet: &str,
) -> Value {
    let mut parameters = fargate_parameters(revision, subnet);
    parameters["NetworkConfiguration"]["awsvpcConfiguration"]["AssignPublicIp"] =
        json!(marked.assign);
    parameters["Tags"] = Value::Array(tags_of(marked));
    json!({
        "Id": format!("marked-{index}"),
        "Arn": cluster,
        "RoleArn": role,
        "EcsParameters": parameters,
    })
}

/// What `DescribeTasks` reports for `arns` when the read asks for the tasks' tags too.
async fn described_with_tags(
    emulator: &Emulator,
    case: &str,
    cluster: &str,
    arns: &[String],
) -> Vec<Value> {
    let described = ecs_ok(
        emulator,
        case,
        "DescribeTasks",
        &json!({ "cluster": cluster, "tasks": arns, "include": [TAGS_FIELD] }),
    )
    .await;
    described["tasks"].as_array().cloned().unwrap_or_default()
}

/// The value of a described task's [`MARKER_KEY`] tag, where it carries one.
fn marker_of(task: &Value) -> Option<String> {
    task["tags"]
        .as_array()?
        .iter()
        .find(|tag| tag["key"].as_str() == Some(MARKER_KEY))
        .and_then(|tag| tag["value"].as_str().map(str::to_string))
}

/// Each marked Amazon ECS task target of a matched rule launches a task carrying that target's
/// marker, and that task's interface is addressed exactly as that target asked.
#[tokio::test]
async fn each_markers_task_is_addressed_as_the_target_that_marked_it_asked() {
    for row in ROWS {
        assert_row(*row).await;
    }
}

/// Drive ONE row on an emulator of its own.
async fn assert_row(row: Row) {
    let case = row.case;
    let emulator = emulator();
    let subnet = given_routed_network(&emulator, case).await;
    let cluster = given_cluster(&emulator, case, CLUSTER).await;
    let revision = given_revision(&emulator, case, FAMILY, None).await;
    let role = given_role(&emulator, ROLE_NAME, SERVICE_PRINCIPAL, Some(RUN_TASK_ACTION)).await;

    let targets: Vec<Value> = row
        .targets
        .iter()
        .enumerate()
        .map(|(index, marked)| {
            marked_target(index, *marked, &cluster, &revision, &role, &subnet)
        })
        .collect();
    given_rule(&emulator, RULE, Value::Array(targets)).await;

    publish(&emulator).await;

    // One task per target: the targets ask for no task count, and "the default is 1"
    // (`EcsParameters$TaskCount`).
    let wanted = row.targets.len();
    let arns = tasks_until(&emulator, case, &cluster, wanted).await;
    assert_eq!(
        arns.len(),
        wanted,
        "case {case:?}: expected one task per target of the rule, got {arns:?}; EventBridge \
         recorded {:?}",
        invocations(&emulator)
    );

    // Which task each marker names, read back through the owning service's own API.
    let described = described_with_tags(&emulator, case, &cluster, &arns).await;
    let mut by_marker: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for task in &described {
        let marker = marker_of(task).unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected every launched task to carry its target's {MARKER_KEY:?} \
                 tag, got {task}"
            )
        });
        let arn = task["taskArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a described task reports no taskArn: {task}"))
            .to_string();
        by_marker.entry(marker).or_default().push(arn);
    }

    for marked in row.targets {
        let found = by_marker.get(marked.marker).cloned().unwrap_or_default();
        assert_eq!(
            found.len(),
            1,
            "case {case:?}: expected the marker {:?} to name exactly one launched task, got \
             {found:?} of {:?}",
            marked.marker,
            by_marker
        );
        let task = &found[0];

        // The interface that task runs on, and the address Amazon EC2 holds for it.
        let interface = attached_interface(&emulator, case, &cluster, task).await;
        let public_ip = public_ip_of(&emulator, case, &interface).await;
        match marked.assign {
            ENABLED => {
                let published = public_ip.clone().unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected the task of the {:?} target, which asked for \
                         {ENABLED}, to hold a public address on {interface}, got none",
                        marked.marker
                    )
                });
                assert_globally_routable(case, &published);
            }
            other => assert!(
                public_ip.is_none(),
                "case {case:?}: expected the task of the {:?} target, which asked for {other}, to \
                 hold no public address on {interface}, got {public_ip:?}",
                marked.marker
            ),
        }
    }

    // Each marker its own task: a rule whose targets all launched is one task per marker, never
    // one task answering to two of them.
    let found: usize = by_marker.values().map(Vec::len).sum();
    assert_eq!(
        found, wanted,
        "case {case:?}: expected the {wanted} launched tasks to carry one marker each, got \
         {by_marker:?}"
    );
}
