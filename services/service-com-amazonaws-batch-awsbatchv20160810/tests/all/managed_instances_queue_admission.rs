// SPDX-License-Identifier: CC0-1.0

//! Admission onto an AMAZON ECS MANAGED INSTANCES job queue, walked end to end over the wire
//! against the services that own every resource the sequence names.
//!
//! The RULE under test: **a MANAGED compute environment whose `computeResources.type` is
//! `ECS_MANAGED_INSTANCES` — the capacity the Amazon ECS Managed Instances provider owns, named
//! through `managedInstancesProvider` — settles into `VALID` as every other managed environment
//! does, its queue settles with it, and that queue then admits exactly the jobs its capacity can
//! place: a definition asking for the `MANAGED_INSTANCES` platform capability is accepted, while
//! one asking for any other capability is refused with the modelled `ClientException` (HTTP 400)
//! naming that capability, leaving no job, no machine and no container instance behind.**
//!
//! Sources: `smithy_query(query="doc",shape="ComputeResource",member="managedInstancesProvider")`
//! for the member that carries that capacity's own configuration and networking,
//! `smithy_query(query="shape",shape="PlatformCapability")` for the capabilities a definition may
//! ask for, and `smithy_query(query="operation",operation="SubmitJob")` for the one client error
//! the operation declares.
//!
//! The rows differ along what the rule generalises over: the capability the definition asks for
//! (the documented `EC2` default a definition that declares none falls back to, `FARGATE`, and
//! `MANAGED_INSTANCES` itself), the body it carries (`containerProperties` against
//! `ecsProperties`), whether the submit carries `containerOverrides`, and the `state` the
//! capacity is in when the submit arrives (`ENABLED` and `DISABLED`).
//!
//! WHAT ONLY THIS SUITE REACHES. [`super::refused_before_anything_is_created`] pins the capability
//! refusal itself on a hand-mounted Batch alone, where an environment of this compute type is
//! created with nothing but `type`/`maxvCpus` and the residue of a refused submit can only be
//! read back through Batch's own `DescribeJobDefinitions`/`DescribeJobQueues`. This suite is the
//! one that stands the WHOLE estate up through the services that own it — a subnet and an
//! ingress-free security group Amazon EC2 minted, a node role inside an instance profile and the
//! `ecs.amazonaws.com` infrastructure role IAM holds, named by the `managedInstancesProvider` the
//! environment is really created with — settles that environment and its queue, and then reads the
//! NEGATIVE SPACE where each of those services holds it: no machine in the environment's subnet
//! (`ec2:DescribeInstances`) and no container instance in the cluster the environment reports
//! (`ecs:ListContainerInstances`), with the accepted `MANAGED_INSTANCES` control job read back
//! beside them.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::fargate_job_execution_role_and_task_tags::{
    batch, batch_answered, ec2, element, iam, router, rpc, DEADLINE, IMAGE, POLL_INTERVAL, REGION,
    SUBNET_CIDR, VALID, VPC_CIDR,
};

/// The only client error this service's model declares, so the only code a refusal of `SubmitJob`
/// can carry.
const CLIENT_EXCEPTION: &str = "ClientException";

/// The account this emulator mints its ARNs under.
const ACCOUNT_ID: &str = engine::EMULATOR_ACCOUNT_ID;

/// How many `<name>` elements an XML answer carries.
fn element_count(xml: &str, name: &str) -> usize {
    xml.matches(&format!("<{name}>")).count()
}

/// The network and the identities an Amazon ECS Managed Instances environment is created over,
/// each built through the service that OWNS it.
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

/// A permissions document granting `actions` on everything, written the same way.
fn permissions(actions: &[&str]) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{"Effect": "Allow", "Action": actions, "Resource": "*"}],
    })
    .to_string()
}

/// Stand the network and the identities up: a subnet of a VPC, an ingress-free security group,
/// the node role its machines run under inside an instance profile, and the infrastructure role
/// the Managed Instances provider assumes.
async fn infrastructure(router: &MultiServiceRouter) -> Infrastructure {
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
    // An ingress-free group: created with no authorization at all, so nothing may reach the
    // machines behind it.
    let security_group = element(
        &ec2(
            router,
            "CreateSecurityGroup",
            &[
                ("VpcId", vpc.as_str()),
                ("GroupName", "batch-managed-instances"),
                ("GroupDescription", "ingress-free"),
            ],
        )
        .await,
        "groupId",
    );

    // The node role the container agent on each machine runs as, held by an instance profile.
    iam(
        router,
        "CreateRole",
        &[
            ("RoleName", "batchManagedInstancesNodeRole".to_string()),
            ("AssumeRolePolicyDocument", trust("ec2.amazonaws.com")),
        ],
    )
    .await;
    iam(
        router,
        "PutRolePolicy",
        &[
            ("RoleName", "batchManagedInstancesNodeRole".to_string()),
            ("PolicyName", "ecsContainerAgent".to_string()),
            (
                "PolicyDocument",
                permissions(&[
                    "ecs:RegisterContainerInstance",
                    "ecs:DeregisterContainerInstance",
                    "ecs:DiscoverPollEndpoint",
                    "ecs:Poll",
                    "ecs:StartTelemetrySession",
                    "ecs:UpdateContainerInstancesState",
                    "ecs:Submit*",
                ]),
            ),
        ],
    )
    .await;
    let profile = iam(
        router,
        "CreateInstanceProfile",
        &[(
            "InstanceProfileName",
            "batchManagedInstancesProfile".to_string(),
        )],
    )
    .await;
    let instance_profile = element(&profile, "Arn");
    iam(
        router,
        "AddRoleToInstanceProfile",
        &[
            (
                "InstanceProfileName",
                "batchManagedInstancesProfile".to_string(),
            ),
            ("RoleName", "batchManagedInstancesNodeRole".to_string()),
        ],
    )
    .await;

    // And the infrastructure role the provider itself assumes, which is Amazon ECS's principal.
    let created = iam(
        router,
        "CreateRole",
        &[
            ("RoleName", "batchManagedInstancesRole".to_string()),
            ("AssumeRolePolicyDocument", trust("ecs.amazonaws.com")),
        ],
    )
    .await;
    let infrastructure_role = element(&created, "Arn");
    iam(
        router,
        "PutRolePolicy",
        &[
            ("RoleName", "batchManagedInstancesRole".to_string()),
            ("PolicyName", "managedInstancesInfrastructure".to_string()),
            (
                "PolicyDocument",
                permissions(&[
                    "ec2:CreateFleet",
                    "ec2:CreateLaunchTemplate",
                    "ec2:RunInstances",
                    "ec2:TerminateInstances",
                    "iam:PassRole",
                ]),
            ),
        ],
    )
    .await;

    Infrastructure {
        subnet,
        security_group,
        infrastructure_role,
        instance_profile,
    }
}

/// The `computeResources` of the environment under test: the two required members plus the
/// provider that owns its capacity, whose own networking the machines are placed in.
fn managed_instances_resources(infrastructure: &Infrastructure) -> Value {
    json!({
        "type": "ECS_MANAGED_INSTANCES",
        "maxvCpus": 4,
        "managedInstancesProvider": {
            "infrastructureRoleArn": infrastructure.infrastructure_role,
            "instanceLaunchTemplate": {
                "ec2InstanceProfileArn": infrastructure.instance_profile,
                "networkConfiguration": {
                    "subnets": [infrastructure.subnet],
                    "securityGroups": [infrastructure.security_group],
                },
            },
        },
    })
}

/// Look again until the compute environment `name` reports `VALID`, then answer its record.
async fn environment_until_valid(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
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
            return record;
        }
        assert!(
            Instant::now() < deadline,
            "case {case}: the compute environment never reached {VALID}, last {record}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The same for the job queue `name`.
async fn queue_until_valid(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = batch(
            router,
            "/v1/describejobqueues",
            json!({"jobQueues": [name]}),
        )
        .await;
        let record = described["jobQueues"][0].clone();
        if record["status"].as_str() == Some(VALID) {
            return record;
        }
        assert!(
            Instant::now() < deadline,
            "case {case}: the job queue never reached {VALID}, last {record}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One definition a row submits: what it asks for, and whether the queue's capacity can place it.
struct Row {
    case: &'static str,
    /// The `platformCapabilities` the definition declares, and `None` for the documented `EC2`
    /// default a definition that declares none falls back to.
    declared: Option<&'static str>,
    /// The capability the refusal must name, and `None` for a definition the queue admits.
    refused_capability: Option<&'static str>,
    /// Whether the body is an Amazon ECS task (`ecsProperties`) rather than one container.
    ecs_task: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a container definition declaring no capability, which asks for EC2",
        declared: None,
        refused_capability: Some("EC2"),
        ecs_task: false,
    },
    Row {
        case: "a container definition asking for FARGATE",
        declared: Some("FARGATE"),
        refused_capability: Some("FARGATE"),
        ecs_task: false,
    },
    Row {
        case: "an Amazon ECS task definition asking for MANAGED_INSTANCES",
        declared: Some("MANAGED_INSTANCES"),
        refused_capability: None,
        ecs_task: true,
    },
];

/// The body a row registers.
fn definition_body(row: &Row, name: &str) -> Value {
    let mut request = json!({"jobDefinitionName": name, "type": "container"});
    if let Some(capability) = row.declared {
        request["platformCapabilities"] = json!([capability]);
    }
    if row.ecs_task {
        request["ecsProperties"] = json!({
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
        });
    } else {
        let mut properties = json!({
            "image": IMAGE,
            "command": ["echo", "hello"],
            "resourceRequirements": [
                {"type": "VCPU", "value": "1"},
                {"type": "MEMORY", "value": "512"},
            ],
        });
        if row.declared == Some("FARGATE") {
            // "For jobs that run on Fargate resources, you must provide an execution role", and
            // the pair of amounts has to be one Fargate offers.
            properties["executionRoleArn"] =
                json!(format!("arn:aws:iam::{ACCOUNT_ID}:role/ecsTaskExecutionRole"));
            properties["resourceRequirements"] = json!([
                {"type": "VCPU", "value": "1"},
                {"type": "MEMORY", "value": "2048"},
            ]);
        }
        request["containerProperties"] = properties;
    }
    request
}

/// RULE: an Amazon ECS Managed Instances compute environment and its queue settle, and that queue
/// admits a `MANAGED_INSTANCES` definition while refusing a definition of any other capability —
/// identically with and without `containerOverrides` and whatever `state` the capacity is in —
/// leaving no job, no machine in the environment's subnet and no container instance in its
/// cluster behind.
#[tokio::test]
async fn a_managed_instances_queue_admits_only_what_its_capacity_can_place() {
    let router = router();
    let infrastructure = infrastructure(&router).await;

    let environment = "ce-managed-instances";
    batch(
        &router,
        "/v1/createcomputeenvironment",
        json!({
            "computeEnvironmentName": environment,
            "type": "MANAGED",
            "state": "ENABLED",
            "computeResources": managed_instances_resources(&infrastructure),
        }),
    )
    .await;
    let settled = environment_until_valid(&router, "the created environment", environment).await;
    let cluster = settled["ecsClusterArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case the created environment: expected the backing cluster, got {settled}"))
        .to_string();

    let queue_name = "jq-managed-instances";
    let queue = batch(
        &router,
        "/v1/createjobqueue",
        json!({
            "jobQueueName": queue_name,
            "priority": 1,
            "computeEnvironmentOrder": [{"order": 1, "computeEnvironment": environment}],
        }),
    )
    .await;
    let queue_arn = queue["jobQueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case the created queue: expected a queue ARN, got {queue}"))
        .to_string();
    queue_until_valid(&router, "the created queue", queue_name).await;

    // Whether this queue has admitted a job yet: what the negative space may be asserted
    // against ([`assert_no_residue`]).
    let mut admitted_anything = false;

    // Every definition is registered once; the rows then submit each of them in both forms and
    // in both states of the capacity.
    let mut definitions: Vec<String> = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        let name = format!("jd-managed-instances-{index}");
        let answered = batch(
            &router,
            "/v1/registerjobdefinition",
            definition_body(row, &name),
        )
        .await;
        let arn = answered["jobDefinitionArn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {}: expected a job definition ARN, got {answered}",
                    row.case
                )
            })
            .to_string();
        // A definition that declared no capability reads back carrying none.
        let described = batch(
            &router,
            "/v1/describejobdefinitions",
            json!({"jobDefinitions": [&arn]}),
        )
        .await;
        let read_back = described["jobDefinitions"][0]["platformCapabilities"].clone();
        let expected = match row.declared {
            Some(capability) => json!([capability]),
            None => Value::Null,
        };
        assert_eq!(
            read_back, expected,
            "case {}: expected the registered platformCapabilities {expected}, got {described}",
            row.case
        );
        definitions.push(arn);
    }

    for (state, state_case) in [("ENABLED", "while the capacity is ENABLED"), ("DISABLED", "while the capacity is DISABLED")] {
        if state == "DISABLED" {
            batch(
                &router,
                "/v1/updatecomputeenvironment",
                json!({"computeEnvironment": environment, "state": "DISABLED"}),
            )
            .await;
            let after = environment_until_valid(&router, state_case, environment).await;
            assert_eq!(
                after["state"].as_str(),
                Some("DISABLED"),
                "case {state_case}: expected the updated state, got {after}"
            );
        }

        for (row, definition) in ROWS.iter().zip(&definitions) {
            for (form, overrides) in [
                ("no overrides", Value::Null),
                ("containerOverrides", json!({"command": ["echo", "override"]})),
            ] {
                let case = format!("{} with {form} {state_case}", row.case);
                let job_name = format!(
                    "job-mi-{}-{}-{}",
                    definition.rsplit('/').next().unwrap_or_default().replace(':', "-"),
                    form.replace(' ', "-"),
                    state.to_lowercase()
                );
                let mut submit = json!({
                    "jobName": &job_name,
                    "jobQueue": &queue_arn,
                    "jobDefinition": definition,
                });
                if !overrides.is_null() {
                    submit["containerOverrides"] = overrides;
                }
                let (status, answered) = batch_answered(&router, "/v1/submitjob", submit).await;

                let Some(capability) = row.refused_capability else {
                    assert_eq!(
                        status, 200,
                        "case {case}: expected the submit to be admitted, got {status} with \
                         {answered}"
                    );
                    let job_id = answered["jobId"].as_str().unwrap_or_default();
                    assert_eq!(
                        job_id.len(),
                        36,
                        "case {case}: expected a UUID-shaped job id, got {answered}"
                    );
                    let described = batch(&router, "/v1/describejobs", json!({"jobs": [job_id]}))
                        .await;
                    let job = described["jobs"][0].clone();
                    assert_eq!(
                        job["platformCapabilities"],
                        json!(["MANAGED_INSTANCES"]),
                        "case {case}: expected the submitted capability, got {described}"
                    );
                    assert_eq!(
                        job["jobQueue"].as_str(),
                        Some(queue_arn.as_str()),
                        "case {case}: expected the queue it was submitted to, got {described}"
                    );
                    assert_eq!(
                        job["jobDefinition"].as_str(),
                        Some(definition.as_str()),
                        "case {case}: expected the definition it was submitted from, got \
                         {described}"
                    );
                    // The POSITIVE side of the same filter the refusals are read through: the
                    // job this queue DID admit is the one `ListJobs` answers for its name, so an
                    // empty page above is the refusal's doing and not a filter that answers
                    // nothing.
                    let listed = batch(
                        &router,
                        "/v1/listjobs",
                        json!({
                            "jobQueue": &queue_arn,
                            "filters": [{"name": "JOB_NAME", "values": [&job_name]}],
                        }),
                    )
                    .await;
                    let found: Vec<&str> = listed["jobSummaryList"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|summary| summary["jobId"].as_str())
                        .collect();
                    assert!(
                        found.contains(&job_id),
                        "case {case}: the admitted job must be listed under its own name, got \
                         {listed}"
                    );
                    admitted_anything = true;
                    continue;
                };

                assert_eq!(
                    status, 400,
                    "case {case}: expected HTTP 400, got {status} with {answered}"
                );
                let code = answered["__type"]
                    .as_str()
                    .or_else(|| answered["code"].as_str())
                    .unwrap_or_default();
                assert!(
                    code.ends_with(CLIENT_EXCEPTION),
                    "case {case}: expected the modelled {CLIENT_EXCEPTION}, got {answered}"
                );
                assert_eq!(
                    answered["message"].as_str(),
                    Some(
                        format!(
                            "Job Queue is attached to Compute Environment that can not run Jobs \
                             with capability {capability}."
                        )
                        .as_str()
                    ),
                    "case {case}: expected the capability refusal, got {answered}"
                );

                // The refused submit created no job of that name.
                let listed = batch(
                    &router,
                    "/v1/listjobs",
                    json!({
                        "jobQueue": &queue_arn,
                        "filters": [{"name": "JOB_NAME", "values": [&job_name]}],
                    }),
                )
                .await;
                assert_eq!(
                    listed["jobSummaryList"],
                    json!([]),
                    "case {case}: a refused submit creates no job, got {listed}"
                );

                // And nothing of it reached the services that would HOLD the capacity such a
                // job would have run on. Asserted while the queue has admitted nothing at all
                // — the rows of this round run refusal-first — because capacity a job the
                // queue DID admit asks for is the environment's to provision.
                if !admitted_anything {
                    assert_no_residue(&router, &case, &infrastructure.subnet, &cluster).await;
                }
            }
        }
    }

    assert!(
        admitted_anything,
        "case the control job: the MANAGED_INSTANCES definition must have been admitted"
    );
}

/// Assert that nothing of a refused submission reached the services that hold what a job of this
/// queue would run on: no Amazon EC2 instance in the subnet the environment's provider launches
/// into, and no container instance registered in the Amazon ECS cluster the environment reports.
async fn assert_no_residue(
    router: &MultiServiceRouter,
    case: &str,
    subnet: &str,
    cluster: &str,
) {
    let instances = ec2(
        router,
        "DescribeInstances",
        &[("Filter.1.Name", "subnet-id"), ("Filter.1.Value.1", subnet)],
    )
    .await;
    assert_eq!(
        element_count(&instances, "instanceId"),
        0,
        "case {case}: a refused submit launches no machine in the environment's subnet, got \
         {instances}"
    );
    let container_instances = rpc(
        router,
        "ecs",
        "AmazonEC2ContainerServiceV20141113",
        "ListContainerInstances",
        json!({"cluster": cluster}),
    )
    .await;
    assert_eq!(
        container_instances["containerInstanceArns"],
        json!([]),
        "case {case}: a refused submit registers no container instance in the environment's \
         cluster, got {container_instances}"
    );
}
