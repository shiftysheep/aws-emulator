// SPDX-License-Identifier: CC0-1.0

//! The interfaces the tasks of an Amazon ECS task target launched run on, found the way a
//! client FINDS them: through Amazon EC2's own selection of its interfaces, rather than by
//! handing it back the id the task's attachment already reported.
//!
//! RULE: a rule target naming an Amazon ECS cluster is invoked by running the task its
//! `EcsParameters` describe in that cluster, an `awsvpc` task is allocated an elastic network
//! interface ("if the network mode is `awsvpc`, the task is allocated an elastic network
//! interface", `RegisterTaskDefinition$networkMode`) in the subnet the launch named, and
//! `AwsVpcConfiguration$assignPublicIp` is "whether the task's elastic network interface
//! receives a public IP address". That interface is Amazon EC2's OWN record, so every
//! documented way of selecting it there resolves it — `DescribeNetworkInterfacesRequest$Filters`
//! documents `subnet-id` ("The ID of the subnet for the network interface"),
//! `private-ip-address` and `association.public-ip` among them — and the association carrying a
//! public address is held by exactly the interfaces of the targets that asked for one.
//!
//! What this suite adds over its siblings, which read each interface back by the id its
//! attachment reported ([`crate::ecs_target_launched_interface_addressing`],
//! [`crate::ecs_target_public_ip_in_force_at_each_delivery`]): a launch is only really backed by
//! the owning service's state if that service SELECTS the interface among its own — a client
//! that enumerates the subnet it placed its tasks in, or that looks an address up, has to find
//! exactly the interfaces of the tasks the rule launched and nothing else. The id-addressed read
//! is what hands this suite the two values it then selects BY.
//!
//! The rows differ along what the rule generalises over: which value of `AssignPublicIp` each
//! target of the one rule states (including the member left out altogether, whose default is
//! `DISABLED`), the ORDER those values are delivered in, and how many of one rule's targets ask
//! for an address.

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::state::SERVICE_PRINCIPAL;

use crate::ecs_target_launched_interface_addressing::{
    assert_globally_routable, detail, eni_attachment, given_routed_network, marker_of,
    marker_overrides,
};
use crate::ecs_target_public_ip_in_force_at_each_delivery::{attached_interface, public_ip_of};
use crate::target_dispatch::{
    described, ec2, emulator, fargate_parameters, given_cluster, given_revision, given_role,
    given_rule, invocations, publish, tasks_until, Emulator,
};

/// The action the role a task target names has to carry: EventBridge starts the task by making
/// this call on the cluster.
const RUN_TASK_ACTION: &str = "ecs:RunTask";

/// The two values `AwsVpcConfiguration$assignPublicIp` takes
/// (`smithy_query(query="shape",shape="AwsVpcConfiguration")`: the member is an `AssignPublicIp`
/// enum of `ENABLED` and `DISABLED`).
const ENABLED: &str = "ENABLED";
const DISABLED: &str = "DISABLED";

/// The `Attachment$details` entry an attached interface reports its private address under, which
/// is one of the values Amazon EC2 is then asked to select the interface BY.
const PRIVATE_IPV4_ADDRESS: &str = "privateIPv4Address";

/// Three of the filters `DescribeNetworkInterfacesRequest$Filters` documents
/// (`smithy_query(query="doc",shape="DescribeNetworkInterfacesRequest",member="Filters")`): the
/// subnet an interface sits in, a private address it holds, and the public address of the
/// association it is reported under.
const SUBNET_FILTER: &str = "subnet-id";
const PRIVATE_ADDRESS_FILTER: &str = "private-ip-address";
const PUBLIC_ADDRESS_FILTER: &str = "association.public-ip";

/// The estate every row below stands on.
const CLUSTER: &str = "eni-listing";
const FAMILY: &str = "ebecs-eni-listing";
const ROLE_NAME: &str = "events-run-task";
const RULE: &str = "to-the-targets";

/// One target of a row: the marker its `Input` carries into the run's overrides, which is what
/// says which target a launched task came from, and the `AssignPublicIp` its
/// `awsvpcConfiguration` states — `None` leaving the member out altogether.
#[derive(Debug, Clone, Copy)]
struct Target {
    marker: &'static str,
    assign_public_ip: Option<&'static str>,
}

impl Target {
    /// Whether this target asked for the interface of its task to hold a public address.
    fn asked_for_an_address(&self) -> bool {
        self.assign_public_ip == Some(ENABLED)
    }
}

/// One row: the targets one rule carries, in the order it carries them.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    targets: &'static [Target],
}

/// One launched task, as this suite keeps it: the target that launched it, the interface it runs
/// on, and the two values Amazon EC2 is asked to find that interface by.
#[derive(Debug, Clone)]
struct Launched {
    marker: String,
    interface: String,
    private_address: String,
    public_address: Option<String>,
}

/// Every interface a launch placed is one Amazon EC2 SELECTS among its own — by the subnet the
/// target placed it in, by the private address the task's attachment reports and by the public
/// address it holds — and the public address is held by exactly the targets that asked for one.
#[tokio::test]
async fn amazon_ec2_selects_the_launched_interfaces_among_its_own() {
    let rows: [Row; 2] = [
        Row {
            case: "one rule, one target per value of the member",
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
        },
        Row {
            case: "one rule, two addressed targets behind an unaddressed one",
            targets: &[
                Target {
                    marker: "default",
                    assign_public_ip: None,
                },
                Target {
                    marker: "public-first",
                    assign_public_ip: Some(ENABLED),
                },
                Target {
                    marker: "public-second",
                    assign_public_ip: Some(ENABLED),
                },
            ],
        },
    ];

    for row in rows {
        assert_row(row).await;
    }
}

/// Drive ONE row: launch its tasks, then ask Amazon EC2 for the interfaces they run on.
async fn assert_row(row: Row) {
    let case = row.case;
    let emulator = emulator();
    let subnet = given_routed_network(&emulator, case).await;
    let cluster = given_cluster(&emulator, case, CLUSTER).await;
    let revision = given_revision(&emulator, case, FAMILY, None).await;
    let role = given_role(&emulator, ROLE_NAME, SERVICE_PRINCIPAL, Some(RUN_TASK_ACTION)).await;

    let mut targets: Vec<Value> = Vec::new();
    for target in row.targets {
        let mut parameters = fargate_parameters(&revision, &subnet);
        let configuration = parameters["NetworkConfiguration"]["awsvpcConfiguration"]
            .as_object_mut()
            .expect("the Fargate parameters carry an awsvpcConfiguration object");
        match target.assign_public_ip {
            Some(value) => {
                configuration.insert("AssignPublicIp".to_string(), json!(value));
            }
            None => {
                configuration.remove("AssignPublicIp");
            }
        }
        targets.push(json!({
            "Id": target.marker,
            "Arn": cluster,
            "RoleArn": role,
            "Input": marker_overrides(target.marker).to_string(),
            "EcsParameters": parameters,
        }));
    }
    given_rule(&emulator, RULE, Value::Array(targets)).await;

    publish(&emulator).await;

    let arns = tasks_until(&emulator, case, &cluster, row.targets.len()).await;
    assert_eq!(
        arns.len(),
        row.targets.len(),
        "case {case:?}: expected one task per target of the rule, got {arns:?} ({:?})",
        invocations(&emulator)
    );

    // What the launch left behind, read through the two services that hold a view of it: the
    // task's own attachment, and the interface Amazon EC2 holds under the id it names.
    let mut launched: Vec<Launched> = Vec::new();
    for arn in &arns {
        let interface = attached_interface(&emulator, case, &cluster, arn).await;
        let task = described(&emulator, case, &cluster, std::slice::from_ref(arn))
            .await
            .first()
            .cloned()
            .unwrap_or(Value::Null);
        let marker = marker_of(&task).unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the launched task to run under the overrides its target \
                 named, got {task}"
            )
        });
        let private_address =
            detail(&eni_attachment(&task), PRIVATE_IPV4_ADDRESS).unwrap_or_else(|| {
                panic!("case {case:?}: an attached interface reports its private address, got {task}")
            });
        let target = row
            .targets
            .iter()
            .find(|target| target.marker == marker)
            .unwrap_or_else(|| {
                panic!("case {case:?}: no target of this row carries the marker {marker:?}")
            });
        let public_address = public_ip_of(&emulator, case, &interface).await;
        assert_eq!(
            public_address.is_some(),
            target.asked_for_an_address(),
            "case {case:?}: expected the interface {interface} of the {marker:?} target's task to \
             hold a public address: {}, got {public_address:?}",
            target.asked_for_an_address()
        );
        if let Some(public_address) = public_address.as_deref() {
            assert_globally_routable(case, &marker, public_address);
        }
        launched.push(Launched {
            marker,
            interface,
            private_address,
            public_address,
        });
    }

    // The subnet the targets placed their tasks in holds exactly those interfaces: a client that
    // enumerates it finds every launched task's interface and nothing else.
    let mut expected: Vec<String> = launched
        .iter()
        .map(|entry| entry.interface.clone())
        .collect();
    expected.sort();
    expected.dedup();
    assert_eq!(
        expected.len(),
        launched.len(),
        "case {case:?}: expected each launched task its own interface, got {launched:?}"
    );
    assert_eq!(
        filtered(&emulator, case, SUBNET_FILTER, &subnet).await,
        expected,
        "case {case:?}: expected Amazon EC2 to report the interfaces of the launched tasks in the \
         subnet {subnet} the targets named, got the launches {launched:?}"
    );

    // And each of them is selected on its own by the values it holds: the private address its
    // task's attachment reports, and — for a target that asked for one — the public address.
    for entry in &launched {
        let marker = &entry.marker;
        assert_eq!(
            filtered(
                &emulator,
                case,
                PRIVATE_ADDRESS_FILTER,
                &entry.private_address
            )
            .await,
            vec![entry.interface.clone()],
            "case {case:?}: expected the private address {} the {marker:?} target's task reports \
             to select the interface {} it runs on",
            entry.private_address,
            entry.interface
        );
        if let Some(public_address) = entry.public_address.as_deref() {
            assert_eq!(
                filtered(&emulator, case, PUBLIC_ADDRESS_FILTER, public_address).await,
                vec![entry.interface.clone()],
                "case {case:?}: expected the public address {public_address} of the {marker:?} \
                 target's task to select the interface {} it runs on alone",
                entry.interface
            );
        }
    }
}

/// The interfaces Amazon EC2 reports for ONE documented filter, by id, sorted so the answer is
/// compared as the SET of interfaces it is.
async fn filtered(emulator: &Emulator, case: &str, name: &str, value: &str) -> Vec<String> {
    let (status, body) = ec2(
        emulator,
        "DescribeNetworkInterfaces",
        &[("Filter.1.Name", name), ("Filter.1.Value.1", value)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeNetworkInterfaces filtered by {name}={value} answered {status}: \
         {body}"
    );
    reported_interfaces(&body)
}

/// Every interface one `DescribeNetworkInterfaces` answer names, sorted and without repeats.
fn reported_interfaces(body: &str) -> Vec<String> {
    let open = "<networkInterfaceId>";
    let close = "</networkInterfaceId>";
    let mut found: Vec<String> = Vec::new();
    let mut rest = body;
    while let Some(start) = rest.find(open) {
        let from = start + open.len();
        let Some(length) = rest[from..].find(close) else {
            break;
        };
        found.push(rest[from..from + length].to_string());
        rest = &rest[from + length + close.len()..];
    }
    found.sort();
    found.dedup();
    found
}
