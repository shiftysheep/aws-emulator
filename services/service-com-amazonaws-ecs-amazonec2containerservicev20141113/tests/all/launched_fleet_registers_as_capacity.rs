// SPDX-License-Identifier: CC0-1.0

//! The capacity a FLEET of Amazon EC2 instances launched into one cluster gives it, driven end
//! to end over the shared wire harness in [`crate::ecs_wire`] with Amazon EC2 and AWS IAM
//! mounted beside this service on one engine — so every machine, subnet, role and instance
//! profile is created through its OWN API and every value asserted is read back through one.
//!
//! RULE under test: every Amazon EC2 instance of the account whose user data configures the
//! container agent with a cluster of the account is a container instance of that cluster —
//! `ACTIVE`, with its agent connected, reporting its own `ec2InstanceId` and the resources its
//! instance type offers — and each launch is one container instance of its own, however many
//! instances are launched and whichever subnet or Availability Zone of the Region each one sits
//! in. An instance whose user data names a cluster the account does not hold registers nowhere,
//! exactly as its agent would be refused.
//!
//! `RegisterContainerInstance` is the registration itself ("this action is only used by the
//! Amazon ECS agent, and it is not intended for use outside of the agent. Registers an EC2
//! instance into the specified cluster. This instance becomes available to place containers
//! on"); the agent runs ON the instance, so the cluster it joins is the one the launch put in
//! the instance's user data, and `Cluster$registeredContainerInstancesCount` ("the number of
//! container instances registered into the cluster") is what makes it the cluster's capacity.
//! What this suite spans is the FLEET — one host, two hosts in two zones, two hosts in one
//! subnet, and a host configured for a cluster that is not there — beside
//! [`crate::ec2_launched_cluster_capacity`], which spans the FORMS one instance's user data can
//! carry the configuration in.
//!
//! SECOND RULE under test: the registration is an Amazon ECS call the agent makes with the
//! credentials of the instance profile its machine runs as, so it is subject to the same IAM
//! decision every other call to this service is — a host whose role may not perform
//! `ecs:RegisterContainerInstance` on the cluster the agent registers into never joins it, and a
//! host nothing can be shown about joins exactly as before. That table spans AWS IAM too: the
//! role, the policy in force on it and the instance profile that carries it are read back out of
//! the records `CreateRole`, `PutRolePolicy`, `AttachRolePolicy`, `CreateInstanceProfile` and
//! `AddRoleToInstanceProfile` wrote, and the launch names the profile in each of the two forms it
//! takes.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    create_cluster, ec2_form, iam, list, ok, poll_until, string, xml_element, SIGNED_REGION,
};

/// The cluster the launches join, and one name no `CreateCluster` of this suite creates.
const CLUSTER: &str = "fleetcapacity";
const ABSENT_CLUSTER: &str = "fleetabsent";

/// The AMI every launch boots. Well-formed (`ami-<17 hexadecimal digits>`), which is all a
/// launch needs: which AMI carries the container agent is not a fact this emulator publishes.
const IMAGE_ID: &str = "ami-00000000000000001";

/// The instance type every launch is.
const INSTANCE_TYPE: &str = "t3.micro";

/// The status and the resources a registration reports, spelled out here rather than imported
/// so a wrong constant in the implementation cannot make a row pass.
const ACTIVE: &str = "ACTIVE";
const RESOURCE_CPU: &str = "CPU";
const RESOURCE_MEMORY: &str = "MEMORY";

/// How many further looks a row that expects NO registration takes, and how long it leaves
/// between them. Together a window far longer than the span a registration this emulator does
/// owe falls due in, so the emptiness such a row asserts is one that HELD rather than one read
/// too early.
const QUIET_LOOKS: usize = 20;
const LOOK_AGAIN_AFTER: std::time::Duration = std::time::Duration::from_millis(100);

/// One row: which zones the row's hosts are launched into (one entry per host, so two entries
/// are two hosts), which cluster their user data configures, and how many container instances
/// the cluster must end up with.
struct Row {
    case: &'static str,
    /// The zone LETTER of each host's subnet. Two hosts sharing a letter share one subnet.
    zones: &'static [char],
    cluster: &'static str,
    registered: usize,
}

const ROWS: &[Row] = &[
    Row {
        case: "one host in one zone",
        zones: &['a'],
        cluster: CLUSTER,
        registered: 1,
    },
    Row {
        case: "two hosts in two zones of the Region",
        zones: &['a', 'b'],
        cluster: CLUSTER,
        registered: 2,
    },
    Row {
        case: "two hosts in one subnet",
        zones: &['b', 'b'],
        cluster: CLUSTER,
        registered: 2,
    },
    Row {
        case: "a host configured for a cluster the account does not hold",
        zones: &['a'],
        cluster: ABSENT_CLUSTER,
        registered: 0,
    },
];

/// Amazon ECS, Amazon EC2 and AWS IAM over ONE shared engine: Amazon EC2 holds the machines and
/// the network they sit in, and AWS IAM holds the role a host runs as, which is what decides
/// whether its agent may register the host at all.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(engine));
    router
}

/// Create one VPC through Amazon EC2's own API and answer its id.
async fn vpc(router: &MultiServiceRouter, block: &str, case: &str) -> String {
    let created = ec2_form(router, "CreateVpc", &[("CidrBlock", block)], case).await;
    xml_element(&created, "vpcId")
        .unwrap_or_else(|| panic!("case {case:?}: expected a vpcId, got {created}"))
}

/// Create one subnet of `vpc_id` in the zone `letter` of the Region and answer its id.
async fn subnet(
    router: &MultiServiceRouter,
    vpc_id: &str,
    block: &str,
    letter: char,
    case: &str,
) -> String {
    let zone = format!("{SIGNED_REGION}{letter}");
    let created = ec2_form(
        router,
        "CreateSubnet",
        &[
            ("VpcId", vpc_id),
            ("CidrBlock", block),
            ("AvailabilityZone", zone.as_str()),
        ],
        case,
    )
    .await;
    xml_element(&created, "subnetId")
        .unwrap_or_else(|| panic!("case {case:?}: expected a subnetId, got {created}"))
}

/// How a launch names the instance profile its machine runs as, or that it names none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RunsAs {
    /// The profile's full ARN, as the documented launch of a container instance carries it.
    ProfileArn,
    /// The profile's name, the other form `IamInstanceProfile` takes.
    ProfileName,
    /// No instance profile at all.
    Nothing,
}

/// Launch ONE instance into `subnet_id` with the user data that configures the container agent
/// with `cluster`, and answer the instance id Amazon EC2 minted.
///
/// The documented way to launch an instance into a cluster: the agent's `ECS_CLUSTER` variable,
/// appended to its configuration file by the launch's user data. The text is the one the
/// instance reads — a launch that carries it base64, as a client's does, is covered by
/// [`crate::ec2_launched_cluster_capacity`]. `profile` is the instance profile the machine runs
/// as, in the form the row names it by.
async fn launch(
    router: &MultiServiceRouter,
    subnet_id: &str,
    cluster: &str,
    profile: Option<(RunsAs, &str, &str)>,
    case: &str,
) -> String {
    let user_data = format!("#!/bin/bash\necho ECS_CLUSTER={cluster} >> /etc/ecs/ecs.config\n");
    let mut params: Vec<(&str, &str)> = vec![
        ("ImageId", IMAGE_ID),
        ("InstanceType", INSTANCE_TYPE),
        ("SubnetId", subnet_id),
        ("MinCount", "1"),
        ("MaxCount", "1"),
        ("UserData", user_data.as_str()),
    ];
    match profile {
        Some((RunsAs::ProfileArn, arn, _)) => params.push(("IamInstanceProfile.Arn", arn)),
        Some((RunsAs::ProfileName, _, name)) => params.push(("IamInstanceProfile.Name", name)),
        Some((RunsAs::Nothing, _, _)) | None => {}
    }
    let launched = ec2_form(router, "RunInstances", &params, case).await;
    xml_element(&launched, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: expected an instanceId, got {launched}"))
}

/// Every container instance of `cluster`, as `DescribeContainerInstances` reports them —
/// through the listing a client walks first, whose default filter "includes container instances
/// set to all states other than INACTIVE".
async fn capacity_of(router: &MultiServiceRouter, cluster: &str, case: &str) -> Vec<Value> {
    let listed = ok(
        router,
        "ListContainerInstances",
        json!({ "cluster": cluster }),
        case,
    )
    .await;
    let arns = list(&listed, "containerInstanceArns", case);
    if arns.is_empty() {
        return Vec::new();
    }
    let described = ok(
        router,
        "DescribeContainerInstances",
        json!({ "cluster": cluster, "containerInstances": arns }),
        case,
    )
    .await;
    list(&described, "containerInstances", case)
}

/// The `registeredContainerInstancesCount` `DescribeClusters` reports for `cluster`.
async fn registered_count(router: &MultiServiceRouter, cluster: &str, case: &str) -> i64 {
    let described = ok(
        router,
        "DescribeClusters",
        json!({ "clusters": [cluster] }),
        case,
    )
    .await;
    described["clusters"][0]["registeredContainerInstancesCount"]
        .as_i64()
        .unwrap_or_default()
}

/// The integer a named resource of a registration reports.
fn integer_resource(instance: &Value, name: &str) -> Option<i64> {
    instance["registeredResources"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|resource| resource["name"].as_str() == Some(name))
        .and_then(|resource| resource["integerValue"].as_i64())
}

/// The Amazon EC2 instance ids of `cluster`'s container instances, as Amazon ECS reports its
/// membership.
async fn joined_hosts(router: &MultiServiceRouter, cluster: &str, case: &str) -> BTreeSet<String> {
    capacity_of(router, cluster, case)
        .await
        .iter()
        .filter_map(|instance| instance["ec2InstanceId"].as_str().map(str::to_string))
        .collect()
}

#[tokio::test]
async fn every_instance_launched_into_a_cluster_becomes_one_of_its_container_instances() {
    for row in ROWS {
        let case = row.case;
        // A router of its own per row, so what a row reads is the capacity ITS launches gave
        // and nothing another row left behind.
        let router = emulator();
        create_cluster(&router, CLUSTER, case).await;
        let network = vpc(&router, "10.80.0.0/16", case).await;
        // One subnet per DISTINCT zone letter, so two hosts of one letter share a subnet.
        let mut subnets: Vec<(char, String)> = Vec::new();
        let mut launched = Vec::new();
        for letter in row.zones {
            let placed = match subnets.iter().find(|(zone, _)| zone == letter) {
                Some((_, placed)) => placed.clone(),
                None => {
                    let block = format!("10.80.{}.0/24", u32::from(*letter) - u32::from('a'));
                    let placed = subnet(&router, &network, &block, *letter, case).await;
                    subnets.push((*letter, placed.clone()));
                    placed
                }
            };
            launched.push(launch(&router, &placed, row.cluster, None, case).await);
        }

        // The registration is owed by the CLOCK — the agent comes up with the machine, with no
        // client request between the launch and the cluster reporting the capacity — so the row
        // waits for the condition, which is what a client polling the listing does.
        let settled = poll_until(
            case,
            "the cluster to report the capacity its launches gave it",
            || async { json!(capacity_of(&router, CLUSTER, case).await) },
            |reported| reported.as_array().map(Vec::len) == Some(row.registered),
        )
        .await;
        let mut reported: Vec<Value> = settled.as_array().cloned().unwrap_or_default();
        // A row that expects none keeps looking, so what it asserts is an emptiness that held
        // rather than one read before the registration would have fallen due.
        if row.registered == 0 {
            for _ in 0..QUIET_LOOKS {
                ::tokio::time::sleep(LOOK_AGAIN_AFTER).await;
                reported = capacity_of(&router, CLUSTER, case).await;
                assert!(
                    reported.is_empty(),
                    "case {case:?}: expected the hosts {launched:?} to register nowhere, got \
                     {reported:?}"
                );
            }
        }
        assert_eq!(
            reported.len(),
            row.registered,
            "case {case:?}: expected {} container instance(s) of {CLUSTER} for the hosts \
             {launched:?}, got {reported:?}",
            row.registered
        );

        // Each registration is one of the launched instances, `ACTIVE`, agent connected, and
        // reporting the resources its instance type offers.
        let mut registered_ids: BTreeSet<String> = BTreeSet::new();
        for instance in &reported {
            let id = string(instance, "ec2InstanceId", case);
            assert!(
                launched.contains(&id),
                "case {case:?}: expected the capacity to be one of the launched hosts \
                 {launched:?}, got {id}"
            );
            assert_eq!(
                (
                    instance["status"].as_str(),
                    instance["agentConnected"].as_bool(),
                ),
                (Some(ACTIVE), Some(true)),
                "case {case:?}: expected the host {id} to be {ACTIVE} with its agent connected, \
                 got {instance}"
            );
            for resource in [RESOURCE_CPU, RESOURCE_MEMORY] {
                let offered = integer_resource(instance, resource);
                assert!(
                    offered.is_some_and(|value| value > 0),
                    "case {case:?}: expected the host {id} to report the {resource} its instance \
                     type offers, got {offered:?} in {instance}"
                );
            }
            registered_ids.insert(id);
        }
        assert_eq!(
            registered_ids.len(),
            row.registered,
            "case {case:?}: expected one container instance per launched host, got \
             {registered_ids:?}"
        );

        // And the cluster counts exactly that capacity, which is what a placement is made
        // against.
        let counted = registered_count(&router, CLUSTER, case).await;
        assert_eq!(
            counted,
            row.registered as i64,
            "case {case:?}: expected the cluster to count {} registered instance(s), got {counted}",
            row.registered
        );
    }
}

/// The trust policy every instance role below carries: Amazon EC2 is what assumes it, which is
/// what makes the role one a host can run as.
const EC2_TRUST: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow",
 "Principal":{"Service":"ec2.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// The actions the container agent makes on the host's behalf, as AWS publishes them for a
/// container instance role (the managed policy [`AGENT_MANAGED_POLICY`]) — with the registration
/// among them, and without it.
const AGENT_ACTIONS_WITH_REGISTRATION: &str = r#"{"Version":"2012-10-17","Statement":[
 {"Effect":"Allow","Action":["ecs:RegisterContainerInstance","ecs:DeregisterContainerInstance",
 "ecs:DiscoverPollEndpoint","ecs:Poll","ecs:StartTelemetrySession","ecs:Submit*",
 "ecs:UpdateContainerInstancesState"],"Resource":"*"}]}"#;
const AGENT_ACTIONS_WITHOUT_REGISTRATION: &str = r#"{"Version":"2012-10-17","Statement":[
 {"Effect":"Allow","Action":["ecs:DeregisterContainerInstance","ecs:DiscoverPollEndpoint",
 "ecs:Poll","ecs:StartTelemetrySession","ecs:Submit*","ecs:UpdateContainerInstancesState"],
 "Resource":"*"}]}"#;

/// The same grant SCOPED to one cluster: `{cluster}` stands for the ARN of the cluster the hosts
/// register into and `{other}` for another cluster's, each filled in by the test.
const REGISTRATION_ON_THIS_CLUSTER: &str = r#"{"Version":"2012-10-17","Statement":[
 {"Effect":"Allow","Action":"ecs:RegisterContainerInstance","Resource":"{cluster}"}]}"#;
const REGISTRATION_ON_ANOTHER_CLUSTER: &str = r#"{"Version":"2012-10-17","Statement":[
 {"Effect":"Allow","Action":"ecs:RegisterContainerInstance","Resource":"{other}"}]}"#;

/// A document that grants everything and then DENIES the registration: an explicit deny is final,
/// whatever else the role carries.
const EVERYTHING_BUT_THE_REGISTRATION: &str = r#"{"Version":"2012-10-17","Statement":[
 {"Effect":"Allow","Action":"*","Resource":"*"},
 {"Effect":"Deny","Action":"ecs:RegisterContainerInstance","Resource":"*"}]}"#;

/// The managed policy AWS publishes for a container instance role, which a documented
/// ECS-on-EC2 setup attaches rather than writing a document of its own.
const AGENT_MANAGED_POLICY: &str =
    "arn:aws:iam::aws:policy/service-role/AmazonEC2ContainerServiceforEC2Role";

/// A cluster name no `CreateCluster` of this suite creates, named only by the policy of the row
/// whose grant is scoped elsewhere.
const ELSEWHERE_CLUSTER: &str = "fleetelsewhere";

/// One row of the authorization table: what the host's instance-profile role carries, how its
/// launch names that profile, and whether the host joins the cluster.
struct RoleRow {
    case: &'static str,
    /// The inline identity policy put on the role, or `None` for a row that puts none.
    inline: Option<&'static str>,
    /// The managed policy attached to the role, or `None` for a row that attaches none.
    attached: Option<&'static str>,
    /// How the launch names the instance profile the host runs as.
    runs_as: RunsAs,
    joins: bool,
}

const ROLE_ROWS: &[RoleRow] = &[
    RoleRow {
        case: "a role granting the agent's actions, the registration among them",
        inline: Some(AGENT_ACTIONS_WITH_REGISTRATION),
        attached: None,
        runs_as: RunsAs::ProfileArn,
        joins: true,
    },
    RoleRow {
        case: "the same role, named by the profile's NAME rather than its ARN",
        inline: Some(AGENT_ACTIONS_WITH_REGISTRATION),
        attached: None,
        runs_as: RunsAs::ProfileName,
        joins: true,
    },
    RoleRow {
        case: "a role granting only the agent's other actions",
        inline: Some(AGENT_ACTIONS_WITHOUT_REGISTRATION),
        attached: None,
        runs_as: RunsAs::ProfileArn,
        joins: false,
    },
    RoleRow {
        case: "a role whose registration grant names this cluster",
        inline: Some(REGISTRATION_ON_THIS_CLUSTER),
        attached: None,
        runs_as: RunsAs::ProfileArn,
        joins: true,
    },
    RoleRow {
        case: "a role whose registration grant names another cluster",
        inline: Some(REGISTRATION_ON_ANOTHER_CLUSTER),
        attached: None,
        runs_as: RunsAs::ProfileArn,
        joins: false,
    },
    RoleRow {
        case: "a role granting everything and denying the registration",
        inline: Some(EVERYTHING_BUT_THE_REGISTRATION),
        attached: None,
        runs_as: RunsAs::ProfileArn,
        joins: false,
    },
    RoleRow {
        case: "a role carrying no identity policy at all",
        inline: None,
        attached: None,
        runs_as: RunsAs::ProfileArn,
        joins: false,
    },
    RoleRow {
        case: "a role carrying the managed policy AWS publishes for a container instance role",
        inline: None,
        attached: Some(AGENT_MANAGED_POLICY),
        runs_as: RunsAs::ProfileArn,
        joins: true,
    },
    RoleRow {
        case: "a host running as no instance profile at all",
        inline: None,
        attached: None,
        runs_as: RunsAs::Nothing,
        joins: true,
    },
];

/// Build the instance profile the row's host runs as — `CreateRole` with the trust policy, the
/// identity policy the row carries, `CreateInstanceProfile` and `AddRoleToInstanceProfile`, each
/// through AWS IAM's own API — and answer that profile's ARN and name.
///
/// Each row gets a role and a profile of its own, so one row's grant cannot decide another's
/// host.
async fn instance_profile_for(
    router: &MultiServiceRouter,
    index: usize,
    inline: Option<String>,
    attached: Option<&str>,
    case: &str,
) -> (String, String) {
    let role = format!("fleetAuthRole{index}");
    let profile = format!("fleetAuthProfile{index}");
    iam(
        router,
        "CreateRole",
        &[
            ("RoleName", role.clone()),
            ("AssumeRolePolicyDocument", EC2_TRUST.to_string()),
        ],
        case,
    )
    .await;
    if let Some(document) = inline {
        iam(
            router,
            "PutRolePolicy",
            &[
                ("RoleName", role.clone()),
                ("PolicyName", "agent".to_string()),
                ("PolicyDocument", document),
            ],
            case,
        )
        .await;
    }
    if let Some(policy_arn) = attached {
        iam(
            router,
            "AttachRolePolicy",
            &[
                ("RoleName", role.clone()),
                ("PolicyArn", policy_arn.to_string()),
            ],
            case,
        )
        .await;
    }
    let created = iam(
        router,
        "CreateInstanceProfile",
        &[("InstanceProfileName", profile.clone())],
        case,
    )
    .await;
    iam(
        router,
        "AddRoleToInstanceProfile",
        &[
            ("InstanceProfileName", profile.clone()),
            ("RoleName", role.clone()),
        ],
        case,
    )
    .await;
    let arn = xml_element(&created, "Arn")
        .unwrap_or_else(|| panic!("case {case:?}: expected the profile's Arn, got {created}"));
    (arn, profile)
}

#[tokio::test]
async fn only_a_host_whose_role_allows_the_registration_joins_the_cluster() {
    let case = "hosts of one cluster, each running as its own role";
    let router = emulator();
    create_cluster(&router, CLUSTER, case).await;
    let network = vpc(&router, "10.81.0.0/16", case).await;
    let placed = subnet(&router, &network, "10.81.0.0/24", 'a', case).await;
    // The resource a registration is judged against is the ARN of the cluster the agent
    // registers into, in the account every ARN of this emulator carries.
    let account = ::engine::emulator_account_id();
    let cluster_arn = format!("arn:aws:ecs:{SIGNED_REGION}:{account}:cluster/{CLUSTER}");
    let elsewhere_arn = format!("arn:aws:ecs:{SIGNED_REGION}:{account}:cluster/{ELSEWHERE_CLUSTER}");

    // Every role and its profile exist BEFORE the host that runs as it is launched, so what
    // decides each registration is the document in force when the agent reports in.
    let mut hosts: Vec<(&RoleRow, String)> = Vec::new();
    for (index, row) in ROLE_ROWS.iter().enumerate() {
        let profile = if row.runs_as == RunsAs::Nothing {
            None
        } else {
            let document = row.inline.map(|document| {
                document
                    .replace("{cluster}", &cluster_arn)
                    .replace("{other}", &elsewhere_arn)
            });
            Some(instance_profile_for(&router, index, document, row.attached, row.case).await)
        };
        let named = profile
            .as_ref()
            .map(|(arn, name)| (row.runs_as, arn.as_str(), name.as_str()));
        let host = launch(&router, &placed, CLUSTER, named, row.case).await;
        hosts.push((row, host));
    }
    let expected: BTreeSet<String> = hosts
        .iter()
        .filter(|(row, _)| row.joins)
        .map(|(_, host)| host.clone())
        .collect();

    // The registration is owed by the CLOCK, so the test waits for the CONDITION — the
    // membership the allowed hosts earn — which is what a client polling the listing does.
    poll_until(
        case,
        "the cluster's members to be the hosts whose role allows the registration",
        || async { json!(joined_hosts(&router, CLUSTER, case).await) },
        |joined| {
            joined
                .as_array()
                .map(|members| {
                    members
                        .iter()
                        .filter_map(|member| member.as_str().map(str::to_string))
                        .collect::<BTreeSet<String>>()
                })
                .as_ref()
                == Some(&expected)
        },
    )
    .await;
    // And the hosts their role withholds it from never join: the membership is read again over
    // a window far longer than the span a registration this emulator does owe falls due in, so
    // what the row asserts HELD rather than was read too early.
    let mut joined = joined_hosts(&router, CLUSTER, case).await;
    for _ in 0..QUIET_LOOKS {
        ::tokio::time::sleep(LOOK_AGAIN_AFTER).await;
        joined = joined_hosts(&router, CLUSTER, case).await;
        assert_eq!(
            joined, expected,
            "case {case:?}: expected the cluster's membership to stay {expected:?}, got {joined:?}"
        );
    }
    // Each row's own verdict, named, so a failure says which document was read how.
    for (row, host) in &hosts {
        let member = joined.contains(host);
        assert_eq!(
            member,
            row.joins,
            "case {:?}: expected the host {host} {} the cluster, got the members {joined:?}",
            row.case,
            if row.joins {
                "to join"
            } else {
                "never to join"
            }
        );
    }
}
