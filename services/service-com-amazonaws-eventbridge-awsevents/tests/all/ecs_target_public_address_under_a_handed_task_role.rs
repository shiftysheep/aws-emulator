// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS of the interface a task an Amazon ECS task target launched runs on, for a run that
//! also HANDS Amazon ECS the roles its revision declares — the estate a client that drives Fargate
//! tasks from EventBridge builds: a revision whose containers assume a task role, a rule role
//! allowed both the run and the hand-over, and twin targets that differ in one member.
//!
//! RULE: a rule target naming an Amazon ECS cluster is invoked by RUNNING the task its
//! `EcsParameters` describe in that cluster, acting as the role the target names, and
//! `AwsVpcConfiguration$assignPublicIp` is "whether the task's elastic network interface receives a
//! public IP address" — so each launched task is stamped `startedBy` the rule that ran it and runs
//! on an elastic network interface of its own, whose Amazon EC2 record holds a public address
//! exactly when the TARGET that launched it asked for one. What the run hands Amazon ECS decides
//! only whether the run is MADE: once the documents in force on the target's role allow
//! `ecs:RunTask` and allow `iam:PassRole` on every role that run hands over ("to pass a role to a
//! service, a user must have permission to pass the role to the service"), the addressing is the
//! target's own network configuration and nothing else — a task whose run handed over one role is
//! addressed exactly like a task whose run handed over two.
//!
//! What this suite adds over its siblings, which hold one half of that each:
//! [`crate::ecs_target_launched_interface_addressing`] drives the addressing over targets whose
//! revision declares no role at all and whose role is granted the run alone, and
//! `ecs_target_handed_role_provenance` drives which roles the hand-over covers while asserting
//! nothing about where the launched task is reachable. The two paths meet here, which is where the
//! estate above lives: a run that is authorized TWICE still addresses its task by the one member
//! that governs addressing.
//!
//! The rows differ along what the rule generalises over: which value of `AssignPublicIp` each
//! target of the rule states (including the member left out, whose default is `DISABLED`), the
//! ORDER the values are delivered in, how many targets one rule carries, and how many roles the run
//! hands over (the revision's task role alone, or its task role and its execution role).

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::state::{InvocationOutcome, SERVICE_PRINCIPAL};

use crate::ecs_target_launched_interface_addressing::{
    assert_globally_routable, association_public_ip, awaited_task, detail, ec2_interface,
    eni_attachment, given_routed_network, marker_of, marker_overrides,
};
use crate::target_dispatch::{
    ecs_ok, emulator, fargate_parameters, given_cluster, given_rule, iam, invocations, publish,
    started_by_rule, tasks_started_by, trust_policy, xml_text, Emulator, ECS_IMAGE, POLL_INTERVAL,
    TASK_LAUNCH_BUDGET,
};

/// The two actions one delivery to a task target performs: the run itself, and the hand-over of
/// each role that run gives Amazon ECS.
const RUN_TASK_ACTION: &str = "ecs:RunTask";
const PASS_ROLE_ACTION: &str = "iam:PassRole";

/// The condition key naming the service a role is handed TO, and the service principal Amazon ECS
/// assumes a task's roles as — which is the service a run hands them to.
const PASSED_TO_SERVICE_KEY: &str = "iam:PassedToService";
const TASKS_SERVICE_PRINCIPAL: &str = "ecs-tasks.amazonaws.com";

/// The two values `AwsVpcConfiguration$assignPublicIp` takes
/// (`smithy_query(query="shape",shape="AwsVpcConfiguration")`: the member is an `AssignPublicIp`
/// enum of `ENABLED` and `DISABLED`), and the member they are stated under.
const ASSIGN_PUBLIC_IP: &str = "AssignPublicIp";
const ENABLED: &str = "ENABLED";
const DISABLED: &str = "DISABLED";

/// `Attachment$type` of the interface an `awsvpc` task is allocated — "the type of the attachment,
/// such as `ElasticNetworkInterface`".
const ELASTIC_NETWORK_INTERFACE: &str = "ElasticNetworkInterface";

/// The `Attachment$status` an attachment whose interface is IN PLACE reports.
const ATTACHED: &str = "ATTACHED";

/// The `Attachment$details` entry an attached interface reports its identity under.
const NETWORK_INTERFACE_ID: &str = "networkInterfaceId";

/// The estate every row below stands on: the cluster the tasks are placed in, the family the
/// revision belongs to, the container it declares, and the rule the targets hang off.
const CLUSTER: &str = "handed-role-addressing";
const FAMILY: &str = "ebecs-handed-role-addressing";
const CONTAINER: &str = "app";
const RULE: &str = "ecs-handed-role-addressing";

/// The names IAM holds the roles of a row under: the one EventBridge acts as, and the ones a run
/// of the revision hands Amazon ECS.
const TARGET_ROLE_NAME: &str = "events-handed-role-addressing";
const TASK_ROLE_NAME: &str = "ecs-handed-task-role";
const EXECUTION_ROLE_NAME: &str = "ecs-handed-execution-role";

/// One target of a row: what it asks for, and how it is told apart from its twins.
#[derive(Debug, Clone, Copy)]
struct Target {
    /// The marker its `Input` carries into the run's overrides.
    marker: &'static str,
    /// The `AssignPublicIp` its `awsvpcConfiguration` states, or `None` where it leaves the member
    /// out so the documented default stands.
    assign_public_ip: Option<&'static str>,
}

impl Target {
    /// Whether this target asked for a public address, which is what its task's interface is then
    /// expected to hold: the member's documented default is `DISABLED`, so leaving it out asks for
    /// none.
    fn asked_for_a_public_address(self) -> bool {
        self.assign_public_ip == Some(ENABLED)
    }
}

/// One row: the targets of the rule, and how many roles the run they make hands Amazon ECS.
#[derive(Debug, Clone, Copy)]
struct Row {
    /// What the row is about.
    case: &'static str,
    /// The targets, in the order the rule carries them.
    targets: &'static [Target],
    /// Whether the registered revision declares an execution role beside its task role, so the run
    /// hands over two roles rather than one.
    declares_execution_role: bool,
}

/// Every task a delivery launched is stamped by its rule, runs on an interface of its own, and
/// holds a public address exactly when its own target asked for one — whatever the roles the run
/// handed Amazon ECS on the way.
#[tokio::test]
async fn a_handed_over_run_addresses_each_task_by_its_own_targets_configuration() {
    let rows: [Row; 3] = [
        Row {
            case: "twin targets over a handed task role, the one asking for a public address first",
            targets: &[
                Target {
                    marker: "public",
                    assign_public_ip: Some(ENABLED),
                },
                Target {
                    marker: "private",
                    assign_public_ip: Some(DISABLED),
                },
            ],
            declares_execution_role: false,
        },
        Row {
            case: "twin targets over a handed task and execution role, the one asking for none \
                   first",
            targets: &[
                Target {
                    marker: "private",
                    assign_public_ip: Some(DISABLED),
                },
                Target {
                    marker: "public",
                    assign_public_ip: Some(ENABLED),
                },
            ],
            declares_execution_role: true,
        },
        Row {
            case: "three targets over a handed task and execution role, one leaving the member out",
            targets: &[
                Target {
                    marker: "public",
                    assign_public_ip: Some(ENABLED),
                },
                Target {
                    marker: "private",
                    assign_public_ip: Some(DISABLED),
                },
                Target {
                    marker: "default",
                    assign_public_ip: None,
                },
            ],
            declares_execution_role: true,
        },
    ];

    for row in rows {
        assert_row(row).await;
    }
}

/// Drive ONE row: stand its estate up, publish the event the rule matches, and read every launched
/// task back through the services that hold a view of it.
async fn assert_row(row: Row) {
    let case = row.case;
    let emulator = emulator();
    let subnet = given_routed_network(&emulator, case).await;
    let cluster = given_cluster(&emulator, case, CLUSTER).await;

    // The roles the run HANDS Amazon ECS: trusted by the tasks service, which is what lets that
    // service assume them, and declared on the revision the targets run.
    let task_role = given_role_with(
        &emulator,
        case,
        TASK_ROLE_NAME,
        TASKS_SERVICE_PRINCIPAL,
        &json!([]),
    )
    .await;
    let execution_role = if row.declares_execution_role {
        Some(
            given_role_with(
                &emulator,
                case,
                EXECUTION_ROLE_NAME,
                TASKS_SERVICE_PRINCIPAL,
                &json!([]),
            )
            .await,
        )
    } else {
        None
    };
    let revision =
        given_revision_declaring(&emulator, case, &task_role, execution_role.as_deref()).await;

    // The role EventBridge is invoked AS, allowed both halves of this target kind's authorization:
    // the run, and the hand-over of every role that run gives Amazon ECS.
    let handed: Vec<&str> = std::iter::once(task_role.as_str())
        .chain(execution_role.as_deref())
        .collect();
    let target_role = given_role_with(
        &emulator,
        case,
        TARGET_ROLE_NAME,
        SERVICE_PRINCIPAL,
        &target_role_statements(&handed),
    )
    .await;

    let targets: Vec<Value> = row
        .targets
        .iter()
        .map(|target| {
            json!({
                "Id": target.marker,
                "Arn": cluster,
                "RoleArn": target_role,
                "Input": marker_overrides(target.marker).to_string(),
                "EcsParameters": parameters_for(*target, &revision, &subnet),
            })
        })
        .collect();
    given_rule(&emulator, RULE, Value::Array(targets)).await;

    publish(&emulator).await;

    // Every handover the publication made was accepted: a run either half of the authorization
    // withheld would place nothing, so this says the launches below are the rule's own work.
    let arns = launched_until(&emulator, case, &cluster, row.targets.len()).await;
    for (rule, arn, outcome) in invocations(&emulator) {
        assert!(
            matches!(outcome, InvocationOutcome::Invoked),
            "case {case:?}: expected the handover of {rule}'s target {arn} to be invoked, got \
             {outcome:?}"
        );
    }
    assert_eq!(
        arns.len(),
        row.targets.len(),
        "case {case:?}: expected one task per target of the rule, got {arns:?}"
    );

    // Every interface the row's tasks reported, and every public address they hold: one task runs
    // on one interface of its own, and an interface holds one address of its own.
    let mut interfaces: Vec<String> = Vec::new();
    let mut public_addresses: Vec<String> = Vec::new();
    let mut markers: Vec<String> = Vec::new();
    for arn in &arns {
        let launched = awaited_task(&emulator, case, &cluster, arn).await;
        assert_eq!(
            launched["startedBy"].as_str(),
            Some(started_by_rule(RULE).as_str()),
            "case {case:?}: expected the launched task {arn} to be stamped by the rule that ran \
             it, got {launched}"
        );
        let marker = marker_of(&launched).unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the launched task to run under the overrides its target \
                 named, got {launched}"
            )
        });
        let target = row
            .targets
            .iter()
            .find(|target| target.marker == marker)
            .unwrap_or_else(|| {
                panic!("case {case:?}: no target of this row carries the marker {marker:?}")
            });
        markers.push(marker.clone());

        let attachment = eni_attachment(&launched);
        assert_eq!(
            attachment["type"].as_str(),
            Some(ELASTIC_NETWORK_INTERFACE),
            "case {case:?}: expected the {marker:?} target's task to be allocated an elastic \
             network interface, got {launched}"
        );
        assert_eq!(
            attachment["status"].as_str(),
            Some(ATTACHED),
            "case {case:?}: expected the interface attachment of the {marker:?} target's task to \
             reach {ATTACHED}, got {attachment}"
        );
        let interface_id = detail(&attachment, NETWORK_INTERFACE_ID).unwrap_or_else(|| {
            panic!("case {case:?}: an attached interface reports its id, got {attachment}")
        });

        // The one thing `AssignPublicIp` governs, read off Amazon EC2's own record of that
        // interface: the public address it holds, which a target asking for none has none of.
        let interface = ec2_interface(&emulator, case, &interface_id).await;
        let public_ip = association_public_ip(&interface);
        let asked_for_one = target.asked_for_a_public_address();
        assert_eq!(
            public_ip.is_some(),
            asked_for_one,
            "case {case:?}: expected the interface of the {marker:?} target's task to hold a \
             public address: {asked_for_one}, got {public_ip:?} in {interface}"
        );
        if let Some(public_ip) = public_ip {
            assert_globally_routable(case, &marker, &public_ip);
            public_addresses.push(public_ip);
        }
        interfaces.push(interface_id);
    }

    assert_eq!(
        deduplicated(&markers).len(),
        row.targets.len(),
        "case {case:?}: expected one launched task per target of the rule, got {markers:?}"
    );
    assert_eq!(
        deduplicated(&interfaces).len(),
        interfaces.len(),
        "case {case:?}: expected each launched task its own interface, got {interfaces:?}"
    );
    assert_eq!(
        deduplicated(&public_addresses).len(),
        public_addresses.len(),
        "case {case:?}: expected each addressed interface its own public address, got \
         {public_addresses:?}"
    );
    let wanted_addresses = row
        .targets
        .iter()
        .filter(|target| target.asked_for_a_public_address())
        .count();
    assert_eq!(
        public_addresses.len(),
        wanted_addresses,
        "case {case:?}: expected a public address for every target that asked for one, got \
         {public_addresses:?}"
    );
}

/// `values` with every repetition removed, which is how "one each" is asserted above.
fn deduplicated(values: &[String]) -> Vec<String> {
    let mut held = values.to_vec();
    held.sort();
    held.dedup();
    held
}

/// The `EcsParameters` one target of a row carries: the Fargate placement every target of this
/// suite shares, with the `AssignPublicIp` this target states — or with the member taken out
/// altogether where it states none, so what stands is the documented default.
fn parameters_for(target: Target, revision: &str, subnet: &str) -> Value {
    let mut parameters = fargate_parameters(revision, subnet);
    let configuration = parameters["NetworkConfiguration"]["awsvpcConfiguration"]
        .as_object_mut()
        .expect("the shared Fargate parameters carry an awsvpcConfiguration object");
    match target.assign_public_ip {
        Some(value) => {
            configuration.insert(ASSIGN_PUBLIC_IP.to_string(), json!(value));
        }
        None => {
            configuration.remove(ASSIGN_PUBLIC_IP);
        }
    }
    parameters
}

/// The statements the target's own role carries: the run itself, and the hand-over of each role
/// `handed` names, under the key naming the service they are handed to.
fn target_role_statements(handed: &[&str]) -> Value {
    json!([
        {
            "Effect": "Allow",
            "Action": RUN_TASK_ACTION,
            "Resource": "*",
        },
        {
            "Effect": "Allow",
            "Action": PASS_ROLE_ACTION,
            "Resource": handed,
            "Condition": { "StringEquals": { PASSED_TO_SERVICE_KEY: TASKS_SERVICE_PRINCIPAL } },
        },
    ])
}

/// One `awsvpc`/Fargate revision of [`FAMILY`], declaring `task_role` as the role its containers
/// assume and `execution_role` as the role its agent acts as where the row gives one; answers the
/// ARN it was registered under.
async fn given_revision_declaring(
    emulator: &Emulator,
    case: &str,
    task_role: &str,
    execution_role: Option<&str>,
) -> String {
    let mut request = json!({
        "family": FAMILY,
        "networkMode": "awsvpc",
        "requiresCompatibilities": ["FARGATE"],
        "cpu": "256",
        "memory": "512",
        "taskRoleArn": task_role,
        "containerDefinitions": [{
            "name": CONTAINER,
            "image": ECS_IMAGE,
            "essential": true,
        }],
    });
    if let Some(execution_role) = execution_role {
        request["executionRoleArn"] = json!(execution_role);
    }
    let registered = ecs_ok(emulator, case, "RegisterTaskDefinition", &request).await;
    registered["taskDefinition"]["taskDefinitionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no taskDefinitionArn in {registered}"))
        .to_string()
}

/// A role called `name` trusting `principal`, carrying the inline document `statements` state where
/// a caller states any; answers the ARN IAM persisted.
async fn given_role_with(
    emulator: &Emulator,
    case: &str,
    name: &str,
    principal: &str,
    statements: &Value,
) -> String {
    let trust = trust_policy(principal);
    let (status, created) = iam(
        emulator,
        "CreateRole",
        &[("RoleName", name), ("AssumeRolePolicyDocument", &trust)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole {name} answered {status}: {created}"
    );
    let arn =
        xml_text(&created, "Arn").unwrap_or_else(|| panic!("case {case:?}: no Arn in {created}"));
    if statements.as_array().is_some_and(|list| !list.is_empty()) {
        let document = json!({ "Version": "2012-10-17", "Statement": statements }).to_string();
        let (status, written) = iam(
            emulator,
            "PutRolePolicy",
            &[
                ("RoleName", name),
                ("PolicyName", "delivery"),
                ("PolicyDocument", &document),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: PutRolePolicy {name} answered {status}: {written}"
        );
    }
    arn
}

/// The tasks the rule's firing ran, as `ListTasks` narrowed by that stamp reports them, read again
/// until there are `wanted` of them or [`TASK_LAUNCH_BUDGET`] runs out: the condition is looked for
/// again rather than waited out, so what an assertion depends on is the run having been made and
/// never how fast the host runs.
async fn launched_until(
    emulator: &Emulator,
    case: &str,
    cluster: &str,
    wanted: usize,
) -> Vec<String> {
    let deadline = std::time::Instant::now() + TASK_LAUNCH_BUDGET;
    loop {
        let launched = tasks_started_by(emulator, case, cluster, RULE, None).await;
        if launched.len() >= wanted || std::time::Instant::now() >= deadline {
            return launched;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
