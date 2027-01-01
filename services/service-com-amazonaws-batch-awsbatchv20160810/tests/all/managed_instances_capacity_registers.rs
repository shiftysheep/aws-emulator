// SPDX-License-Identifier: CC0-1.0

//! The CAPACITY behind an AMAZON ECS MANAGED INSTANCES compute environment: the machines its
//! jobs run on, read back where Amazon EC2 and Amazon ECS hold them.
//!
//! # The rule under test
//!
//! > The machines a MANAGED compute environment provisions are launched from the configuration
//! > that OWNS its capacity. Where AWS Batch manages them itself that is the compute resources'
//! > own `subnets`, `securityGroupIds` and `instanceRole`; where the Amazon ECS Managed
//! > Instances capacity provider owns them
//! > (`computeResources.type` = `ECS_MANAGED_INSTANCES`) it is the provider's own
//! > `instanceLaunchTemplate` — "the network configuration for the managed instances … the VPC
//! > subnets and security groups where instances are launched", "the Amazon Resource Name (ARN)
//! > of the Amazon EC2 instance profile for the managed instances", and the instance types its
//! > `instanceRequirements` leaves eligible ("use this to constrain which Amazon EC2 instance
//! > types Amazon ECS can launch. If not specified, all available instance types are
//! > eligible"). So a job placed on such an environment runs on a machine Amazon EC2 really
//! > holds, in the provider's subnet and behind its security group, which the container agent
//! > registers as a container instance of the environment's own Amazon ECS cluster.
//!
//! Sources:
//! `smithy_query(query="shape",shape="InstanceLaunchTemplate,ManagedInstancesNetworkConfiguration,InstanceRequirementsRequest")`
//! for the provider's launch configuration and
//! `smithy_query(query="doc",shape="ComputeResource",member="managedInstancesProvider")` for the
//! compute type it belongs to.
//!
//! # What the rows span
//!
//! What the provider says about the TYPES its machines may be: a provider that constrains
//! nothing (every type eligible, so the size follows the demand), one that allows a single
//! named size, one that allows a whole family the way Amazon EC2 spells one (`r6i.*`), and one
//! whose wild card opens the name (`*6g.large`). The negative rows are the two ways nothing can
//! be launched at all: an environment naming no provider states nowhere for a machine to come
//! up, and a provider whose `allowedInstanceTypes` names only a type Amazon EC2 publishes none
//! of has constrained its capacity to machines that cannot exist.
//!
//! No client call stands between the environment and its capacity: the demand is a job the
//! queue admitted, the machines are launched by AWS Batch and the registration is made by the
//! agent on each of them, so every row POLLS Amazon EC2 and Amazon ECS exactly as a client
//! waiting for its capacity does.

use std::time::Instant;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::fargate_job_execution_role_and_task_tags::{
    batch, ec2, element, iam, router, rpc, DEADLINE, IMAGE, POLL_INTERVAL, REGION, SUBNET_CIDR,
    VALID, VPC_CIDR,
};

/// One row: what the provider allows, and the type its machines come up as.
struct Row {
    case: &'static str,
    /// `InstanceRequirementsRequest$allowedInstanceTypes`, and `None` for a provider that
    /// constrains nothing.
    allowed_instance_types: Option<&'static [&'static str]>,
    /// The family every machine of this row is launched from — the part of the type before its
    /// size — and `""` where the row's constraint leaves the family open.
    family: &'static str,
    /// The size every machine of this row is launched at — the part after the family — and `""`
    /// where the row's constraint leaves the size to the demand.
    size: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a provider that constrains nothing, so every type is eligible",
        allowed_instance_types: None,
        // The general-purpose family of the unconstrained set, the one `optimal` also picks
        // from (`ComputeResource$instanceTypes`).
        family: "m6i",
        size: "",
    },
    Row {
        case: "a provider allowing one named size",
        allowed_instance_types: Some(&["c5.large"]),
        family: "c5",
        size: "large",
    },
    Row {
        case: "a provider allowing a whole family",
        allowed_instance_types: Some(&["r6i.*"]),
        family: "r6i",
        size: "",
    },
    Row {
        case: "a provider allowing a wildcard that opens the name",
        // A wildcard that OPENS the name: every family's `6g.large`, so the size is what the
        // constraint fixes and the family is left to the match.
        allowed_instance_types: Some(&["*6g.large"]),
        family: "",
        size: "large",
    },
];

/// The network and the identities one row's environment is created over, each built through the
/// service that OWNS it.
struct Infrastructure {
    subnet: String,
    security_group: String,
    infrastructure_role: String,
    instance_profile: String,
}

/// A trust document for `principal`, written compactly so the form body carries it literally.
fn trust(principal: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": principal},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// Stand one row's network and identities up, named after `suffix` so the rows do not collide.
async fn infrastructure(router: &MultiServiceRouter, suffix: &str) -> Infrastructure {
    let vpc = element(
        &ec2(router, "CreateVpc", &[("CidrBlock", VPC_CIDR)]).await,
        "vpcId",
    );
    let subnet = element(
        &ec2(
            router,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", SUBNET_CIDR),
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
                ("VpcId", vpc.as_str()),
                ("GroupName", &format!("batch-mi-{suffix}")),
                ("GroupDescription", "managed-instances"),
            ],
        )
        .await,
        "groupId",
    );

    let node_role = format!("batchManagedInstancesNode{suffix}");
    let profile_name = format!("batchManagedInstancesProfile{suffix}");
    iam(
        router,
        "CreateRole",
        &[
            ("RoleName", node_role.clone()),
            ("AssumeRolePolicyDocument", trust("ec2.amazonaws.com")),
        ],
    )
    .await;
    // The actions the container agent on each machine makes against the cluster it joins: the
    // documented managed policy for these machines ("the instance profile must use the
    // `AmazonECSInstanceRolePolicyForManagedInstances` managed policy",
    // `InstanceLaunchTemplate$ec2InstanceProfileArn`), written out as an inline document so the
    // registration is authorized where IAM holds the documents.
    iam(
        router,
        "PutRolePolicy",
        &[
            ("RoleName", node_role.clone()),
            ("PolicyName", "ecsContainerAgent".to_string()),
            (
                "PolicyDocument",
                json!({
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Action": [
                            "ecs:RegisterContainerInstance",
                            "ecs:DeregisterContainerInstance",
                            "ecs:DiscoverPollEndpoint",
                            "ecs:Poll",
                            "ecs:StartTelemetrySession",
                            "ecs:UpdateContainerInstancesState",
                            "ecs:Submit*",
                        ],
                        "Resource": "*",
                    }],
                })
                .to_string(),
            ),
        ],
    )
    .await;
    let instance_profile = element(
        &iam(
            router,
            "CreateInstanceProfile",
            &[("InstanceProfileName", profile_name.clone())],
        )
        .await,
        "Arn",
    );
    iam(
        router,
        "AddRoleToInstanceProfile",
        &[
            ("InstanceProfileName", profile_name),
            ("RoleName", node_role.clone()),
        ],
    )
    .await;
    let infrastructure_role = element(
        &iam(
            router,
            "CreateRole",
            &[
                (
                    "RoleName",
                    format!("batchManagedInstancesInfrastructure{suffix}"),
                ),
                ("AssumeRolePolicyDocument", trust("ecs.amazonaws.com")),
            ],
        )
        .await,
        "Arn",
    );

    Infrastructure {
        subnet,
        security_group,
        infrastructure_role,
        instance_profile,
    }
}

/// Look again until the compute environment `name` reports `VALID`, and answer its
/// `ecsClusterArn`.
async fn cluster_of_settled_environment(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = batch(
            router,
            "/v1/describecomputeenvironments",
            json!({"computeEnvironments": [name]}),
        )
        .await;
        let record = described["computeEnvironments"][0].clone();
        if record["status"].as_str() == Some(VALID) {
            return record["ecsClusterArn"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case}: expected the backing cluster, got {record}")
                })
                .to_string();
        }
        assert!(
            Instant::now() < deadline,
            "case {case}: the compute environment never reached {VALID}, last {record}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The same for the job queue `name`.
async fn queue_until_valid(router: &MultiServiceRouter, case: &str, name: &str) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = batch(router, "/v1/describejobqueues", json!({"jobQueues": [name]})).await;
        let record = described["jobQueues"][0].clone();
        if record["status"].as_str() == Some(VALID) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case}: the job queue never reached {VALID}, last {record}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `DescribeInstances` answer for the machines Amazon EC2 holds in `subnet`.
async fn instances_in(router: &MultiServiceRouter, subnet: &str) -> String {
    ec2(
        router,
        "DescribeInstances",
        &[("Filter.1.Name", "subnet-id"), ("Filter.1.Value.1", subnet)],
    )
    .await
}

/// Submit one Amazon ECS task job onto `queue` and answer its id: the DEMAND the environment
/// scales out for.
async fn submit_managed_instances_job(
    router: &MultiServiceRouter,
    definition: &str,
    queue: &str,
    name: &str,
) -> String {
    let answered = batch(
        router,
        "/v1/submitjob",
        json!({"jobName": name, "jobQueue": queue, "jobDefinition": definition}),
    )
    .await;
    answered["jobId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name}: expected an accepted job, got {answered}"))
        .to_string()
}

/// The body of the `MANAGED_INSTANCES` job definition every row submits: an Amazon ECS task, as
/// that capability's definitions must be.
fn managed_instances_definition(name: &str) -> serde_json::Value {
    json!({
        "jobDefinitionName": name,
        "type": "container",
        "platformCapabilities": ["MANAGED_INSTANCES"],
        "ecsProperties": {
            "taskProperties": [{
                "containers": [{
                    "name": "main",
                    "image": IMAGE,
                    "command": ["echo", "managed-instances"],
                    "resourceRequirements": [
                        {"type": "VCPU", "value": "1"},
                        {"type": "MEMORY", "value": "512"},
                    ],
                }],
            }],
        },
    })
}

/// RULE: the capacity an Amazon ECS Managed Instances compute environment places a job on is
/// machines Amazon EC2 holds in the provider's own network, of a type its `instanceRequirements`
/// leaves eligible, registered as container instances of the environment's cluster.
#[tokio::test]
async fn managed_instances_capacity_is_launched_into_the_providers_network() {
    let router = router();

    for (index, row) in ROWS.iter().enumerate() {
        let suffix = format!("{index}");
        let infrastructure = infrastructure(&router, &suffix).await;
        let mut launch_template = json!({
            "ec2InstanceProfileArn": infrastructure.instance_profile,
            "networkConfiguration": {
                "subnets": [infrastructure.subnet],
                "securityGroups": [infrastructure.security_group],
            },
        });
        if let Some(allowed) = row.allowed_instance_types {
            launch_template["instanceRequirements"] = json!({"allowedInstanceTypes": allowed});
        }

        let environment = format!("ce-managed-instances-capacity-{index}");
        batch(
            &router,
            "/v1/createcomputeenvironment",
            json!({
                "computeEnvironmentName": &environment,
                "type": "MANAGED",
                "state": "ENABLED",
                "computeResources": {
                    "type": "ECS_MANAGED_INSTANCES",
                    "maxvCpus": 4,
                    "managedInstancesProvider": {
                        "infrastructureRoleArn": infrastructure.infrastructure_role,
                        "instanceLaunchTemplate": launch_template,
                    },
                },
            }),
        )
        .await;
        let cluster = cluster_of_settled_environment(&router, row.case, &environment).await;

        // Nothing is holding capacity here yet, so nothing has been launched for it: the
        // machines follow the DEMAND and never the create.
        let before = instances_in(&router, &infrastructure.subnet).await;
        assert_eq!(
            before.matches("<instanceId>").count(),
            0,
            "case {}: an environment no job is resting on launches nothing, got {before}",
            row.case
        );

        let queue = format!("jq-managed-instances-capacity-{index}");
        batch(
            &router,
            "/v1/createjobqueue",
            json!({
                "jobQueueName": &queue,
                "priority": 1,
                "computeEnvironmentOrder": [{"order": 1, "computeEnvironment": &environment}],
            }),
        )
        .await;
        queue_until_valid(&router, row.case, &queue).await;

        let definition = batch(
            &router,
            "/v1/registerjobdefinition",
            managed_instances_definition(&format!("jd-managed-instances-capacity-{index}")),
        )
        .await;
        let definition_arn = definition["jobDefinitionArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {}: expected a definition ARN, got {definition}", row.case))
            .to_string();
        submit_managed_instances_job(
            &router,
            &definition_arn,
            &queue,
            &format!("job-managed-instances-capacity-{index}"),
        )
        .await;

        // The machine the demand launched, in the provider's subnet.
        let deadline = Instant::now() + DEADLINE;
        let described = loop {
            let described = instances_in(&router, &infrastructure.subnet).await;
            if described.contains("<instanceId>") {
                break described;
            }
            assert!(
                Instant::now() < deadline,
                "case {}: the capacity behind the queue never launched a machine into the \
                 provider's subnet, got {described}",
                row.case
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        };
        let instance_type = element(&described, "instanceType");
        if !row.family.is_empty() {
            assert_eq!(
                instance_type.split('.').next().unwrap_or_default(),
                row.family,
                "case {}: expected a machine of the family the provider allows, got \
                 {instance_type:?}",
                row.case
            );
        }
        if !row.size.is_empty() {
            assert_eq!(
                instance_type.split('.').next_back().unwrap_or_default(),
                row.size,
                "case {}: expected a machine of the size the provider allows, got \
                 {instance_type:?}",
                row.case
            );
        }
        assert!(
            described.contains(&infrastructure.security_group),
            "case {}: expected the machine behind the provider's security group {}, got \
             {described}",
            row.case,
            infrastructure.security_group
        );
        assert!(
            described.contains(&infrastructure.instance_profile),
            "case {}: expected the machine running as the provider's instance profile {}, got \
             {described}",
            row.case,
            infrastructure.instance_profile
        );

        // And the agent on it registers it into the environment's own cluster, which is where a
        // client finds the capacity behind the queue.
        let deadline = Instant::now() + DEADLINE;
        loop {
            let listed = rpc(
                &router,
                "ecs",
                "AmazonEC2ContainerServiceV20141113",
                "ListContainerInstances",
                json!({"cluster": &cluster}),
            )
            .await;
            let registered = listed["containerInstanceArns"]
                .as_array()
                .map(Vec::len)
                .unwrap_or_default();
            if registered > 0 {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {}: the machine never registered as a container instance of {cluster}, \
                 got {listed}",
                row.case
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// RULE (the other half): where the configuration that owns the capacity names nothing a machine
/// could be launched as — no network at all, or only instance types Amazon EC2 publishes none of
/// — a job resting on the environment launches none.
#[tokio::test]
async fn an_environment_nothing_can_be_launched_for_launches_no_machine() {
    let router = router();

    // (case, the provider the environment is created with, the suffix its estate is named after)
    // — the two ways a launch is impossible: no provider to name a network, and a provider whose
    // `allowedInstanceTypes` names a type the catalog does not publish.
    for (index, (case, states_a_provider, allowed)) in [
        ("an environment naming no provider", false, None),
        (
            "a provider allowing only a type Amazon EC2 does not publish",
            true,
            Some("zz9.24xlarge"),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let infrastructure = infrastructure(&router, &format!("Unlaunchable{index}")).await;
        let mut resources = json!({"type": "ECS_MANAGED_INSTANCES", "maxvCpus": 4});
        if states_a_provider {
            let mut launch_template = json!({
                "ec2InstanceProfileArn": infrastructure.instance_profile,
                "networkConfiguration": {
                    "subnets": [infrastructure.subnet],
                    "securityGroups": [infrastructure.security_group],
                },
            });
            if let Some(allowed) = allowed {
                launch_template["instanceRequirements"] =
                    json!({"allowedInstanceTypes": [allowed]});
            }
            resources["managedInstancesProvider"] = json!({
                "infrastructureRoleArn": infrastructure.infrastructure_role,
                "instanceLaunchTemplate": launch_template,
            });
        }

        let environment = format!("ce-managed-instances-unlaunchable-{index}");
        batch(
            &router,
            "/v1/createcomputeenvironment",
            json!({
                "computeEnvironmentName": &environment,
                "type": "MANAGED",
                "state": "ENABLED",
                "computeResources": resources,
            }),
        )
        .await;
        cluster_of_settled_environment(&router, case, &environment).await;

        let queue = format!("jq-managed-instances-unlaunchable-{index}");
        batch(
            &router,
            "/v1/createjobqueue",
            json!({
                "jobQueueName": &queue,
                "priority": 1,
                "computeEnvironmentOrder": [{"order": 1, "computeEnvironment": &environment}],
            }),
        )
        .await;
        queue_until_valid(&router, case, &queue).await;

        let definition = batch(
            &router,
            "/v1/registerjobdefinition",
            managed_instances_definition(&format!("jd-managed-instances-unlaunchable-{index}")),
        )
        .await;
        let definition_arn = definition["jobDefinitionArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: expected a definition ARN, got {definition}"))
            .to_string();
        let job = submit_managed_instances_job(
            &router,
            &definition_arn,
            &queue,
            &format!("job-managed-instances-unlaunchable-{index}"),
        )
        .await;

        // The job is admitted and advances on the clock, and no machine is ever launched for
        // it. Read once the job has moved at all, so the window a launch would have fallen in
        // has passed.
        let deadline = Instant::now() + DEADLINE;
        loop {
            let described = batch(&router, "/v1/describejobs", json!({"jobs": [&job]})).await;
            let status = described["jobs"][0]["status"].as_str().unwrap_or_default();
            if status != "SUBMITTED" {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case}: the admitted job never left SUBMITTED, last {described}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
        let described = instances_in(&router, &infrastructure.subnet).await;
        assert_eq!(
            described.matches("<instanceId>").count(),
            0,
            "case {case}: nothing may be launched for this environment, got {described}"
        );
    }
}
