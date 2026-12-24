// SPDX-License-Identifier: CC0-1.0

//! WHICH network configuration decides the ADDRESS of the interface a task an Amazon ECS task
//! target launched runs on: the one stored for that target at the moment of that delivery.
//!
//! RULE: a rule target naming an Amazon ECS cluster is invoked by running the task its
//! `EcsParameters` describe in that cluster, and
//! `AwsVpcConfiguration$assignPublicIp` is "whether the task's elastic network interface receives
//! a public IP address" — so the interface Amazon ECS creates for each launched task holds a
//! public address exactly when the configuration stored for the target that launched it asked for
//! one, read back as Amazon EC2's own record of that interface. Since `PutTargets` writes a target
//! in place ("if a target is already registered with the same `Id`, `PutTargets` replaces it"), the
//! question is answered again for every matching event: rewriting the one target changes the
//! addressing of the tasks LATER deliveries launch and nothing about the tasks already launched,
//! and a delivery that follows no rewrite is decided by the value that still stands rather than by
//! the edit that last happened.
//!
//! The sibling suite `ecs_target_launched_interface_addressing` holds the same addressing rule
//! across twin targets that differ in that member and never change; this one holds the other half
//! of "decided at delivery": that ONE target, rewritten between deliveries, addresses each task by
//! what it said when that task was launched. Every service the launch reaches — Amazon ECS, Amazon
//! EC2 and IAM — is mounted beside EventBridge on ONE engine by
//! [`crate::target_dispatch::emulator`], so every value asserted is read back through the owning
//! service's own API.
//!
//! The phases differ along what the rule generalises over: the value the one target states when
//! each event is delivered, taken through every transition between the two values of the member
//! (asking for none, asking for one, left untouched, back to none, asked for again) and through the
//! member being left out altogether, whose default is `DISABLED`.

use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::state::SERVICE_PRINCIPAL;

use crate::ecs_target_launched_interface_addressing::given_routed_network;
use crate::target_dispatch::{
    described, ec2, emulator, events, fargate_parameters, given_cluster, given_revision, given_role,
    given_rule, invocations, publish, tasks_started_by, xml_text, Emulator, POLL_INTERVAL,
};

/// The action the role the target names has to carry: EventBridge starts the task by making this
/// call on the cluster.
const RUN_TASK_ACTION: &str = "ecs:RunTask";

/// The estate the one target stands on, and the name IAM holds its role under.
const CLUSTER: &str = "publicip-in-force";
const FAMILY: &str = "ebecs-publicip-in-force";
const ROLE_NAME: &str = "events-ecs-publicip-in-force";

/// The rule and the one target of it this suite rewrites.
const RULE: &str = "ecs-publicip-in-force";
const TARGET_ID: &str = "task";

/// The `EcsParameters` member the phases rewrite, and the two values it takes
/// (`smithy_query(query="shape",shape="AwsVpcConfiguration")`: `assignPublicIp` is an
/// `AssignPublicIp` enum of `ENABLED` and `DISABLED`).
const ASSIGN_PUBLIC_IP: &str = "AssignPublicIp";
const ENABLED: &str = "ENABLED";
const DISABLED: &str = "DISABLED";

/// `Attachment$type` of the interface an `awsvpc` task is allocated — "the type of the attachment,
/// such as `ElasticNetworkInterface`".
const ELASTIC_NETWORK_INTERFACE: &str = "ElasticNetworkInterface";

/// The `Attachment$status` an attachment whose interface is IN PLACE reports, out of the member's
/// own list ("`PRECREATED`, `CREATED`, `ATTACHING`, `ATTACHED`, `DETACHING`, `DETACHED`,
/// `DELETED`, and `FAILED`").
const ATTACHED: &str = "ATTACHED";

/// The `Attachment$details` key an attached interface reports its identity under.
const NETWORK_INTERFACE_ID: &str = "networkInterfaceId";

/// The id prefix of an elastic network interface, which Amazon EC2 spells `eni-<hex>`.
const NETWORK_INTERFACE_ID_PREFIX: &str = "eni-";

/// How long one phase's launch — its task placed, its interface created, attached and reported —
/// is given. Generous: what the assertions below depend on is the launch reaching its documented
/// end, never how fast the host runs.
const LAUNCH_BUDGET: Duration = Duration::from_secs(90);

/// What is done to the one stored target before the event of one phase is published.
#[derive(Debug, Clone, Copy)]
enum Edit {
    /// Nothing: the target carries whatever the phase before it left on it.
    Keep,
    /// `PutTargets` rewrites it, stating this `AssignPublicIp`.
    Set(&'static str),
    /// `PutTargets` rewrites it with the member left out altogether.
    Omit,
}

/// One phase: what the stored target says when this phase's event is delivered, and what that
/// delivery's task must therefore run on.
#[derive(Debug, Clone, Copy)]
struct Phase {
    case: &'static str,
    edit: Edit,
    /// Whether the interface of the task this phase launches must hold a public address — the
    /// verdict the rule gives for the configuration the phase leaves in force.
    addressed: bool,
}

/// The phases, taken through every transition between the two values of the member and through its
/// absence, with deliveries that rewrite nothing in between.
const PHASES: &[Phase] = &[
    Phase {
        case: "the stored target asks for no public address",
        edit: Edit::Keep,
        addressed: false,
    },
    Phase {
        case: "the target has been rewritten to ask for one",
        edit: Edit::Set(ENABLED),
        addressed: true,
    },
    Phase {
        case: "the target is left exactly as the delivery before it found it",
        edit: Edit::Keep,
        addressed: true,
    },
    Phase {
        case: "the target has been rewritten to ask for none again",
        edit: Edit::Set(DISABLED),
        addressed: false,
    },
    Phase {
        case: "the target has been rewritten to ask for one once more",
        edit: Edit::Set(ENABLED),
        addressed: true,
    },
    Phase {
        case: "the target has been rewritten with the member left out",
        edit: Edit::Omit,
        addressed: false,
    },
];

/// One launched task, as this suite keeps it: which phase launched it, and the interface it runs
/// on.
#[derive(Debug, Clone)]
struct Launched {
    case: &'static str,
    /// `Task$taskArn` of the task the phase's delivery placed.
    task: String,
    /// The interface its `ElasticNetworkInterface` attachment names.
    interface: String,
    /// The public address that interface holds, where its phase asked for one.
    public_ip: Option<String>,
}

/// The one target, stating the `EcsParameters` the phases rewrite: `assign` is the value the
/// `awsvpcConfiguration` states, or `None` for the member left out altogether.
fn target(cluster: &str, revision: &str, role: &str, subnet: &str, assign: Option<&str>) -> Value {
    let mut parameters = fargate_parameters(revision, subnet);
    let configuration = parameters["NetworkConfiguration"]["awsvpcConfiguration"]
        .as_object_mut()
        .unwrap_or_else(|| panic!("the Fargate parameters carry an awsvpcConfiguration object"));
    match assign {
        Some(value) => {
            configuration.insert(ASSIGN_PUBLIC_IP.to_string(), json!(value));
        }
        None => {
            configuration.remove(ASSIGN_PUBLIC_IP);
        }
    }
    json!({
        "Id": TARGET_ID,
        "Arn": cluster,
        "RoleArn": role,
        "EcsParameters": parameters,
    })
}

/// Rewrite the one stored target, naming the same `Id` so the call replaces it in place.
async fn rewrite_target(emulator: &Emulator, case: &str, written: Value) {
    let (status, body) = events(
        emulator,
        "PutTargets",
        &json!({ "Rule": RULE, "Targets": [written] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutTargets answered {status}: {body}"
    );
    assert_eq!(
        body["FailedEntryCount"],
        json!(0),
        "case {case:?}: PutTargets reported a failed entry: {body}"
    );
}

/// The ONE task this phase's delivery placed: the task the rule's `startedBy` stamp narrows to
/// that is not one an earlier phase already accounted for.
///
/// The wait is for the CONDITION — the delivery is made inside `PutEvents`, so the first read
/// usually answers — and the budget is generous.
async fn launched_task(
    emulator: &Emulator,
    case: &str,
    cluster: &str,
    already: &[Launched],
) -> String {
    let deadline = Instant::now() + LAUNCH_BUDGET;
    loop {
        let listed = tasks_started_by(emulator, case, cluster, RULE, None).await;
        let fresh: Vec<String> = listed
            .iter()
            .filter(|arn| !already.iter().any(|launched| &&launched.task == arn))
            .cloned()
            .collect();
        if let Some(task) = fresh.first() {
            assert_eq!(
                fresh.len(),
                1,
                "case {case:?}: one matching event launches one task of the one target, got \
                 {fresh:?} beside the {} already launched; EventBridge recorded {:?}",
                already.len(),
                invocations(emulator)
            );
            return task.clone();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the delivery to launch a task within {LAUNCH_BUDGET:?}, got \
             {listed:?}; EventBridge recorded {:?}",
            invocations(emulator)
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The one `ElasticNetworkInterface` attachment a task carries, or `Value::Null` while it carries
/// none.
fn eni_attachment(task: &Value) -> Value {
    task["attachments"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|attachment| attachment["type"].as_str() == Some(ELASTIC_NETWORK_INTERFACE))
        .cloned()
        .unwrap_or(Value::Null)
}

/// The value of the `Attachment$details` entry called `name`, where the attachment reports one.
fn detail(attachment: &Value, name: &str) -> Option<String> {
    attachment["details"]
        .as_array()?
        .iter()
        .find(|detail| detail["name"].as_str() == Some(name))
        .and_then(|detail| detail["value"].as_str().map(str::to_string))
}

/// The interface the task `task` runs on, read again through `DescribeTasks` until its attachment
/// reports the interface in place: an `awsvpc` task that was placed is allocated one ("if the
/// network mode is `awsvpc`, the task is allocated an elastic network interface"), and the
/// addressing asserted here is that interface's.
///
/// `pub(crate)` because the sibling suite that reaches the same launched tasks through the rule's
/// own `startedBy` stamp (`ecs_target_launched_tasks_are_found_by_the_rules_stamp`) resolves each
/// task's interface exactly this way.
pub(crate) async fn attached_interface(
    emulator: &Emulator,
    case: &str,
    cluster: &str,
    task: &str,
) -> String {
    let deadline = Instant::now() + LAUNCH_BUDGET;
    loop {
        let described = described(emulator, case, cluster, &[task.to_string()])
            .await
            .first()
            .cloned()
            .unwrap_or(Value::Null);
        let attachment = eni_attachment(&described);
        if attachment["status"].as_str() == Some(ATTACHED) {
            let interface = detail(&attachment, NETWORK_INTERFACE_ID).unwrap_or_else(|| {
                panic!("case {case:?}: an attached interface reports its id, got {attachment}")
            });
            assert!(
                interface.starts_with(NETWORK_INTERFACE_ID_PREFIX),
                "case {case:?}: expected the attachment to name an elastic network interface, got \
                 {interface:?}"
            );
            return interface;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the interface of {task} to reach {ATTACHED} within \
             {LAUNCH_BUDGET:?}, got {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The public address the interface `interface` holds, as Amazon EC2 reports it: the address of
/// the association that interface is reported under (`NetworkInterface$Association.PublicIp`), and
/// `None` for an interface holding no association at all — so a public address of some other
/// resource in the same answer is not read as this interface's.
///
/// `pub(crate)` for the sibling suite named on [`attached_interface`], which asks Amazon EC2 the
/// same question about the interfaces it resolved.
pub(crate) async fn public_ip_of(emulator: &Emulator, case: &str, interface: &str) -> Option<String> {
    let (status, body) = ec2(
        emulator,
        "DescribeNetworkInterfaces",
        &[("NetworkInterfaceId.1", interface)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the id {interface} a task's attachment reports is an interface Amazon EC2 \
         holds; DescribeNetworkInterfaces answered {status}: {body}"
    );
    assert_eq!(
        xml_text(&body, "networkInterfaceId").as_deref(),
        Some(interface),
        "case {case:?}: expected Amazon EC2 to answer for {interface}, got {body}"
    );
    let open = "<association>";
    let start = body.find(open)? + open.len();
    let end = body[start..].find("</association>")? + start;
    xml_text(&body[start..end], "publicIp")
}

/// Assert that `published` is an address of the class an Amazon-provided public address has: it
/// parses as IPv4, and it is PUBLIC address space rather than one of the blocks reserved for
/// something other than the internet.
///
/// That question is the OWNING service's, which already answers it for a range brought to AWS
/// (`ProvisionByoipCidr`, whose `Cidr` is "The public IPv4 or IPv6 address range"), so it is asked
/// of Amazon EC2 rather than of a catalogue restated here.
///
/// `pub(crate)` for the sibling suite named on [`attached_interface`], which asserts the same class
/// of every address it found.
pub(crate) fn assert_globally_routable(case: &str, published: &str) {
    let address: Ipv4Addr = published.parse().unwrap_or_else(|error| {
        panic!(
            "case {case:?}: expected the public address of the launched task to be an IPv4 \
             address, got {published:?} ({error})"
        )
    });
    assert!(
        ::service_com_amazonaws_ec2_amazonec2::state::cidr_block_is_public(&format!(
            "{address}/32"
        )),
        "case {case:?}: expected the public address of the launched task to be globally routable, \
         got {published:?}"
    );
}

/// One stored target, rewritten between deliveries, addresses each task it launches by the
/// `AssignPublicIp` that stood when that task was launched — and leaves every task already
/// launched exactly as it is.
#[tokio::test]
async fn the_network_configuration_in_force_at_each_delivery_addresses_that_deliverys_task() {
    let emulator = emulator();
    let setup = "the estate the one target stands on";
    let subnet = given_routed_network(&emulator, setup).await;
    let cluster = given_cluster(&emulator, setup, CLUSTER).await;
    let revision = given_revision(&emulator, setup, FAMILY, None).await;
    let role = given_role(&emulator, ROLE_NAME, SERVICE_PRINCIPAL, Some(RUN_TASK_ACTION)).await;

    // The target is STORED once asking for NO public address, which is what the first phase's
    // delivery is decided by.
    given_rule(
        &emulator,
        RULE,
        json!([target(&cluster, &revision, &role, &subnet, Some(DISABLED))]),
    )
    .await;

    let mut launched: Vec<Launched> = Vec::new();
    for phase in PHASES {
        let case = phase.case;
        match phase.edit {
            Edit::Keep => {}
            Edit::Set(value) => {
                rewrite_target(
                    &emulator,
                    case,
                    target(&cluster, &revision, &role, &subnet, Some(value)),
                )
                .await;
            }
            Edit::Omit => {
                rewrite_target(
                    &emulator,
                    case,
                    target(&cluster, &revision, &role, &subnet, None),
                )
                .await;
            }
        }

        publish(&emulator).await;

        let task = launched_task(&emulator, case, &cluster, &launched).await;
        let interface = attached_interface(&emulator, case, &cluster, &task).await;
        let public_ip = public_ip_of(&emulator, case, &interface).await;
        assert_eq!(
            public_ip.is_some(),
            phase.addressed,
            "case {case:?}: expected the interface {interface} of the task this delivery launched \
             to hold a public address: {}, got {public_ip:?}",
            phase.addressed
        );
        if let Some(public_ip) = public_ip.as_deref() {
            assert_globally_routable(case, public_ip);
        }
        launched.push(Launched {
            case,
            task,
            interface,
            public_ip,
        });

        // Nothing a later delivery was told changes a task already launched: every earlier task
        // still runs on its own interface, holding the address its own phase asked for.
        for earlier in &launched {
            let held = public_ip_of(&emulator, case, &earlier.interface).await;
            assert_eq!(
                held, earlier.public_ip,
                "case {case:?}: expected the interface of the task launched for case {:?} to hold \
                 the address it was launched with, got {held:?}",
                earlier.case
            );
        }
        let mut interfaces: Vec<&str> = launched
            .iter()
            .map(|entry| entry.interface.as_str())
            .collect();
        interfaces.sort_unstable();
        let held = interfaces.len();
        interfaces.dedup();
        assert_eq!(
            interfaces.len(),
            held,
            "case {case:?}: expected each launched task its own interface, got {interfaces:?}"
        );
        let mut addresses: Vec<&str> = launched
            .iter()
            .filter_map(|entry| entry.public_ip.as_deref())
            .collect();
        addresses.sort_unstable();
        let addressed = addresses.len();
        addresses.dedup();
        assert_eq!(
            addresses.len(),
            addressed,
            "case {case:?}: expected each addressed interface its own public address, got \
             {addresses:?}"
        );
    }

    // What the phases asked for is what the cluster holds: one task per delivery, and a public
    // address on exactly the interfaces of the deliveries whose stored target asked for one.
    assert_eq!(
        launched.len(),
        PHASES.len(),
        "expected one launched task per delivery, got {launched:?}"
    );
    let addressed: Vec<&str> = launched
        .iter()
        .filter(|entry| entry.public_ip.is_some())
        .map(|entry| entry.case)
        .collect();
    let expected: Vec<&str> = PHASES
        .iter()
        .filter(|phase| phase.addressed)
        .map(|phase| phase.case)
        .collect();
    assert_eq!(
        addressed, expected,
        "expected exactly the deliveries whose stored target asked for a public address to have \
         launched an addressed task, got {launched:?}"
    );
}
