// SPDX-License-Identifier: CC0-1.0

//! What a launch FROM A LAUNCH-TEMPLATE VERSION leaves on the instance it creates, driven over
//! the wire the service actually speaks — `ec2Query`, through the crate's shared
//! [`super::ec2_query`] harness.
//!
//! The rules under test are:
//!
//! 1. Amazon EC2 itself tags an instance launched from a launch template with the two system
//!    tags `aws:ec2launchtemplate:id` and `aws:ec2launchtemplate:version`, naming the template
//!    the launch read and the version NUMBER it resolved — never the `$Latest` or `$Default`
//!    alias that selected it, since the instance ran one version — beside whatever the version
//!    and the request asked for;
//! 2. the instance runs in the subnet that version declares on its PRIMARY network interface
//!    ("the ID of the subnet for the network interface",
//!    `smithy_query(query="doc",shape="LaunchTemplateInstanceNetworkInterfaceSpecificationRequest",member="SubnetId")`),
//!    which is the whole of what a version says about where its instances run —
//!    `RequestLaunchTemplateData` carries no subnet member of its own — unless the launch
//!    itself names another subnet, which is the nearer source.
//!
//! Both rules are about the LAUNCH and not about one launcher, so the rows span every way this
//! service launches from a version — a caller's own `RunInstances`, an `instant` EC2 Fleet's
//! On-Demand pool, the same fleet's SPOT pool and a Spot Fleet request — against every spelling
//! of the version a launch may name: a number, `$Default` over a moved default pointer,
//! `$Latest`, and no version at all. One further row names a subnet on the fleet's override, so
//! the rule's "unless the launch names another" is a row rather than an assumption.

use std::collections::BTreeMap;
use std::time::Instant;

use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, FLEET_TYPE_INSTANT, LAUNCH_TEMPLATE_ID_TAG,
    LAUNCH_TEMPLATE_VERSION_TAG,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, emulator, POLL_INTERVAL};
use super::wire::{child_text, document};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The instance type the FIRST version of the suite's template names.
const FIRST_TYPE: &str = "t3.micro";

/// The instance type its SECOND version names, so which version a launch resolved is visible in
/// the instance itself as well as in its version tag.
const SECOND_TYPE: &str = "t3.small";

/// The ARN of the IAM role a Spot Fleet request grants the fleet. Its account is the caller's,
/// not this emulator's.
const FLEET_ROLE: &str = "arn:aws:iam::000000000000:role/aws-ec2-spot-fleet-tagging-role";

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// One `LaunchTemplateData.<member>` parameter of a launch-template write.
fn data(member: &str, value: impl Into<String>) -> (String, String) {
    p(&format!("LaunchTemplateData.{member}"), value)
}

/// One `SpotFleetRequestConfig.<member>` parameter.
fn config(member: &str, value: impl Into<String>) -> (String, String) {
    p(&format!("SpotFleetRequestConfig.{member}"), value)
}

/// An AMI of the published catalog a fresh account can already see, read out of the service's
/// OWN state so the suite cannot invent an id.
fn image_id() -> String {
    Ec2State::default()
        .images
        .keys()
        .next()
        .cloned()
        .expect("a fresh account must publish at least one image")
}

/// One action that must succeed, answering its body.
async fn ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {action} must succeed, got {status}: {body}"
    );
    body
}

/// The network this suite launches into: one VPC with two subnets of it, the first declared on
/// the template's primary network interface and the second named by a fleet override.
struct Network {
    declared: String,
    other: String,
    zone: String,
}

async fn seed_network(router: &MultiServiceRouter) -> Network {
    let case = "the suite's own network";
    let zone = format!("{REGION}a");
    let vpc = element(
        &ok(router, case, "CreateVpc", &[p("CidrBlock", "10.7.0.0/16")]).await,
        "vpcId",
    )
    .expect("CreateVpc reports the VPC it created");
    let subnet = |cidr: &str| {
        vec![
            p("VpcId", vpc.clone()),
            p("CidrBlock", cidr),
            p("AvailabilityZone", zone.clone()),
        ]
    };
    let declared = element(
        &ok(router, case, "CreateSubnet", &subnet("10.7.1.0/24")).await,
        "subnetId",
    )
    .expect("CreateSubnet reports the subnet it created");
    let other = element(
        &ok(router, case, "CreateSubnet", &subnet("10.7.2.0/24")).await,
        "subnetId",
    )
    .expect("CreateSubnet reports the subnet it created");
    Network {
        declared,
        other,
        zone,
    }
}

/// The suite's launch template, as its `LaunchTemplateId`: two versions, each naming its own
/// instance type and both declaring the same subnet on their primary network interface, with the
/// DEFAULT pointer moved to the second one — so `$Default` and `$Latest` resolve to a version a
/// number does not.
async fn seed_template(router: &MultiServiceRouter, network: &Network) -> String {
    let case = "the suite's own launch template";
    let version_data = |instance_type: &str| {
        vec![
            data("ImageId", image_id()),
            data("InstanceType", instance_type),
            data("NetworkInterface.1.DeviceIndex", "0"),
            data("NetworkInterface.1.SubnetId", network.declared.clone()),
        ]
    };
    let mut create = vec![p("LaunchTemplateName", "launch-template-system-tags")];
    create.extend(version_data(FIRST_TYPE));
    let id = element(
        &ok(router, case, "CreateLaunchTemplate", &create).await,
        "launchTemplateId",
    )
    .expect("CreateLaunchTemplate reports the template it created");

    let mut second = vec![p("LaunchTemplateId", id.clone())];
    second.extend(version_data(SECOND_TYPE));
    let created = ok(router, case, "CreateLaunchTemplateVersion", &second).await;
    assert_eq!(
        element(&created, "versionNumber").as_deref(),
        Some("2"),
        "case {case:?}: the second version of a template is version 2, got {created}"
    );
    // The DEFAULT pointer moved off version 1: a launch naming `$Default` must follow it. The
    // member is sent under the name the wire spells it with (`SetDefaultVersion`).
    ok(
        router,
        case,
        "ModifyLaunchTemplate",
        &[
            p("LaunchTemplateId", id.clone()),
            p("SetDefaultVersion", "2"),
        ],
    )
    .await;

    id
}

/// Which call launches one row's instance from the template version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Launcher {
    /// A caller's own `RunInstances` naming the template.
    RunInstances,
    /// An `instant` EC2 Fleet, whose On-Demand pool launches directly.
    OnDemandFleet,
    /// The same fleet with its capacity placed as SPOT, so the launch is made through a Spot
    /// Instance request of the account.
    SpotFleet,
    /// A `RequestSpotFleet` placing its pool from the same version.
    SpotFleetRequest,
}

/// One row: who launches, which version it names, and which version that resolves to.
struct Row {
    case: &'static str,
    launcher: Launcher,
    /// The `Version` the launch names, or `None` for a launch that names none.
    version: Option<&'static str>,
    /// The version NUMBER the launch must resolve, as the system tag spells it.
    resolved: &'static str,
    /// The instance type that version names, so the launch is shown to have RUN it.
    instance_type: &'static str,
    /// Whether the launch names a subnet of its own, which the version's must give way to.
    overrides_subnet: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "RunInstances naming version 1 by number",
        launcher: Launcher::RunInstances,
        version: Some("1"),
        resolved: "1",
        instance_type: FIRST_TYPE,
        overrides_subnet: false,
    },
    Row {
        case: "RunInstances following the moved $Default pointer",
        launcher: Launcher::RunInstances,
        version: Some("$Default"),
        resolved: "2",
        instance_type: SECOND_TYPE,
        overrides_subnet: false,
    },
    Row {
        case: "an instant fleet naming version 1 by number",
        launcher: Launcher::OnDemandFleet,
        version: Some("1"),
        resolved: "1",
        instance_type: FIRST_TYPE,
        overrides_subnet: false,
    },
    Row {
        case: "an instant fleet following the moved $Default pointer",
        launcher: Launcher::OnDemandFleet,
        version: Some("$Default"),
        resolved: "2",
        instance_type: SECOND_TYPE,
        overrides_subnet: false,
    },
    Row {
        case: "an instant fleet naming $Latest",
        launcher: Launcher::OnDemandFleet,
        version: Some("$Latest"),
        resolved: "2",
        instance_type: SECOND_TYPE,
        overrides_subnet: false,
    },
    Row {
        // A launch's own `LaunchTemplateSpecification$Version` documents "Default: The default
        // version of the launch template", so a launch that names none follows that pointer.
        // The FLEET surfaces name no such default — "you must specify a value, otherwise the
        // request fails" (`FleetLaunchTemplateSpecificationRequest$Version`) — so a fleet
        // naming no version is a request this API refuses rather than a launch to resolve.
        case: "RunInstances naming no version at all",
        launcher: Launcher::RunInstances,
        version: None,
        resolved: "2",
        instance_type: SECOND_TYPE,
        overrides_subnet: false,
    },
    Row {
        case: "an instant fleet whose override names another subnet",
        launcher: Launcher::OnDemandFleet,
        version: Some("1"),
        resolved: "1",
        instance_type: FIRST_TYPE,
        overrides_subnet: true,
    },
    Row {
        case: "an instant fleet placing its capacity as Spot",
        launcher: Launcher::SpotFleet,
        version: Some("1"),
        resolved: "1",
        instance_type: FIRST_TYPE,
        overrides_subnet: false,
    },
    Row {
        case: "a Spot Fleet request placing its pool from the same version",
        launcher: Launcher::SpotFleetRequest,
        version: Some("$Default"),
        resolved: "2",
        instance_type: SECOND_TYPE,
        overrides_subnet: false,
    },
];

/// The tags `DescribeInstances` reports for one instance.
async fn instance_tags(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
) -> BTreeMap<String, String> {
    let body = ok(
        router,
        case,
        "DescribeInstances",
        &[p("InstanceId.1", instance_id)],
    )
    .await;
    let parsed = document(case, &body);
    let mut tags = BTreeMap::new();
    for set in parsed
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "tagSet")
    {
        for item in set.children().filter(roxmltree::Node::is_element) {
            if let (Some(key), Some(value)) = (child_text(item, "key"), child_text(item, "value")) {
                tags.insert(key, value);
            }
        }
    }
    tags
}

/// The `(instance type, subnet id)` `DescribeInstances` reports for one instance.
async fn instance_placement(
    router: &MultiServiceRouter,
    case: &str,
    instance_id: &str,
) -> (Option<String>, Option<String>) {
    let body = ok(
        router,
        case,
        "DescribeInstances",
        &[p("InstanceId.1", instance_id)],
    )
    .await;
    (element(&body, "instanceType"), element(&body, "subnetId"))
}

/// The instance ids an `instant` fleet reports for the capacity it placed: the `<item>` texts of
/// its `instanceIds` sets.
fn placed_instance_ids(case: &str, body: &str) -> Vec<String> {
    document(case, body)
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "instanceIds")
        .flat_map(|set| {
            set.children()
                .filter(roxmltree::Node::is_element)
                .map(|node| node.text().unwrap_or_default().to_string())
                .collect::<Vec<String>>()
        })
        .collect()
}

/// Look again until the Spot Fleet request `fleet_id` reports an instance, or the harness's
/// deadline passes: a Spot Fleet places Spot Instance requests the clock fulfils, so what is
/// waited on is the INSTANCE appearing and never a span of time.
async fn spot_fleet_instance(router: &MultiServiceRouter, case: &str, fleet_id: &str) -> String {
    let deadline = Instant::now() + super::ec2_query::poll_deadline();
    loop {
        let body = ok(
            router,
            case,
            "DescribeSpotFleetInstances",
            &[p("SpotFleetRequestId", fleet_id)],
        )
        .await;
        if let Some(instance_id) = elements(&body, "instanceId").into_iter().next() {
            return instance_id;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the Spot Fleet request {fleet_id} never reported an instance"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Launch one row's instance and answer its id.
async fn launch(
    router: &MultiServiceRouter,
    row: &Row,
    template_id: &str,
    network: &Network,
) -> String {
    let case = row.case;
    match row.launcher {
        Launcher::RunInstances => {
            let mut params = vec![
                p("LaunchTemplate.LaunchTemplateId", template_id),
                p("MinCount", "1"),
                p("MaxCount", "1"),
            ];
            if let Some(version) = row.version {
                params.push(p("LaunchTemplate.Version", version));
            }
            let body = ok(router, case, "RunInstances", &params).await;
            element(&body, "instanceId")
                .unwrap_or_else(|| panic!("case {case:?}: RunInstances reports what it launched"))
        }
        Launcher::OnDemandFleet | Launcher::SpotFleet => {
            let spot = row.launcher == Launcher::SpotFleet;
            let mut params = vec![
                p(
                    "LaunchTemplateConfigs.1.LaunchTemplateSpecification.LaunchTemplateId",
                    template_id,
                ),
                p("Type", FLEET_TYPE_INSTANT),
                p("TargetCapacitySpecification.TotalTargetCapacity", "1"),
                p(
                    "TargetCapacitySpecification.DefaultTargetCapacityType",
                    if spot { "spot" } else { "on-demand" },
                ),
            ];
            if let Some(version) = row.version {
                params.push(p(
                    "LaunchTemplateConfigs.1.LaunchTemplateSpecification.Version",
                    version,
                ));
            }
            if row.overrides_subnet {
                params.push(p(
                    "LaunchTemplateConfigs.1.Overrides.1.SubnetId",
                    network.other.clone(),
                ));
                params.push(p(
                    "LaunchTemplateConfigs.1.Overrides.1.AvailabilityZone",
                    network.zone.clone(),
                ));
            }
            let body = ok(router, case, "CreateFleet", &params).await;
            let placed = placed_instance_ids(case, &body);
            assert_eq!(
                placed.len(),
                1,
                "case {case:?}: the instant fleet must place the one instance its target asks \
                 for, got {body}"
            );
            placed
                .into_iter()
                .next()
                .unwrap_or_else(|| panic!("case {case:?}: no instance placed"))
        }
        Launcher::SpotFleetRequest => {
            let mut params = vec![
                config("IamFleetRole", FLEET_ROLE),
                config("TargetCapacity", "1"),
                config(
                    "LaunchTemplateConfigs.1.LaunchTemplateSpecification.LaunchTemplateId",
                    template_id,
                ),
            ];
            if let Some(version) = row.version {
                params.push(config(
                    "LaunchTemplateConfigs.1.LaunchTemplateSpecification.Version",
                    version,
                ));
            }
            let body = ok(router, case, "RequestSpotFleet", &params).await;
            let fleet_id = element(&body, "spotFleetRequestId").unwrap_or_else(|| {
                panic!("case {case:?}: RequestSpotFleet reports the request it placed: {body}")
            });
            spot_fleet_instance(router, case, &fleet_id).await
        }
    }
}

#[tokio::test]
async fn an_instance_launched_from_a_template_carries_its_template_and_version_system_tags() {
    let (router, _engine) = emulator();
    let network = seed_network(&router).await;
    let template_id = seed_template(&router, &network).await;

    for row in ROWS {
        let case = row.case;
        let instance_id = launch(&router, row, &template_id, &network).await;

        let tags = instance_tags(&router, case, &instance_id).await;
        assert_eq!(
            tags.get(LAUNCH_TEMPLATE_ID_TAG).map(String::as_str),
            Some(template_id.as_str()),
            "case {case:?}: expected {instance_id} to carry \
             {LAUNCH_TEMPLATE_ID_TAG}={template_id}, its tags are {tags:?}"
        );
        assert_eq!(
            tags.get(LAUNCH_TEMPLATE_VERSION_TAG).map(String::as_str),
            Some(row.resolved),
            "case {case:?}: expected {instance_id} to carry \
             {LAUNCH_TEMPLATE_VERSION_TAG}={}, its tags are {tags:?}",
            row.resolved
        );

        let (instance_type, subnet_id) = instance_placement(&router, case, &instance_id).await;
        assert_eq!(
            instance_type.as_deref(),
            Some(row.instance_type),
            "case {case:?}: the launch must RUN the version it resolved, whose instance type is \
             {}, got {instance_type:?}",
            row.instance_type
        );
        let wanted_subnet = if row.overrides_subnet {
            network.other.clone()
        } else {
            network.declared.clone()
        };
        assert_eq!(
            subnet_id.as_deref(),
            Some(wanted_subnet.as_str()),
            "case {case:?}: expected {instance_id} in the subnet {wanted_subnet}, got \
             {subnet_id:?}"
        );
    }
}
