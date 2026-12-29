// SPDX-License-Identifier: CC0-1.0

//! What a ROLLBACK does with the network an Amazon ECS Fargate service was deployed into, when
//! the create of the stack that declared both fails after the service was already up.
//!
//! RULE: **a rollback deletes every resource the failed create made, in reverse dependency
//! order, and does not treat a resource as gone before the service that owns it has finished
//! removing it — so an Amazon ECS service whose `awsvpc` tasks hold an elastic network interface
//! in the stack's own subnet, under the stack's own security group and with the public address
//! that interface was assigned, is wholly released before those resources are deleted, and the
//! stack settles `ROLLBACK_COMPLETE` with nothing left in `DELETE_FAILED` and nothing of its
//! network left in Amazon VPC.**
//!
//! The grounds. "If a resource cannot be created, CloudFormation rolls the stack back and
//! deletes the resources it created" and "CloudFormation deletes the resources in reverse
//! order", so the service goes before the subnet, the security group and the gateway attachment
//! it was placed behind. "If the network mode is `awsvpc`, the task is allocated an elastic
//! network interface" (`RegisterTaskDefinition$networkMode`), that interface receives a public
//! address exactly when the launch asked for one (`AwsVpcConfiguration$assignPublicIp`: "whether
//! the task's elastic network interface receives a public IP address"), and `DeleteService`
//! only STARTS the removal — "the service status moves from `ACTIVE` to `DRAINING` … After all
//! tasks have transitioned to either `STOPPING` or `STOPPED` status, the service status moves
//! from `DRAINING` to `INACTIVE`" — with the interface released as part of stopping the task.
//! Amazon EC2's own answer for a resource something still holds is `DependencyViolation` ("if
//! you attempt to delete a security group that is associated with an instance or network
//! interface … the operation fails with `DependencyViolation`", `DeleteSecurityGroup`), which is
//! the correct answer while the interface is there; what a rollback owes is not to ask until it
//! is not. `ROLLBACK_COMPLETE` is the status that says the rollback removed what the failed
//! create made, and `DELETE_FAILED` the status of a resource an owning service would not remove.
//!
//! Three services have to agree for that to hold, and this crate's test target mounts all of
//! them on one engine: CloudFormation makes and unmakes every declaration, Amazon EC2 holds the
//! VPC, the subnets, the security groups and the interfaces, and Amazon ECS runs the service
//! whose tasks hold them.
//!
//! The rows differ along what the rule generalises over: how much of the network the service was
//! holding at the instant the create failed — one task's interface, two tasks' interfaces, two
//! tasks' interfaces spread over two subnets — and WHICH later declaration failed, so the rule
//! is not read as one about a single refusal: a subnet whose `CidrBlock` the VPC already holds
//! (`InvalidSubnet.Conflict`) and a security group under a `GroupName` the VPC already holds
//! (`InvalidGroup.Duplicate`). Each row deploys its own stack, on a router of its own, so no
//! row's teardown can free another's network.
//!
//! What the siblings leave open. `tests/all/ecs_alb_task_security_group_decides_the_request.rs`
//! deploys this estate and decides what its security group admits while it is UP, and the
//! router's own `cfn_fargate_alb_estate_teardown_releases_its_resources.rs` drives the teardown a
//! client ASKED for (`DeleteStack`). The teardown nobody asked for — the unwind of a create that
//! failed after the service came up — is the one neither holds.
//!
//! Every clock-owed move is POLLED for until it holds, never slept for, and each deadline is
//! generous: a row asserts that the move HAPPENS, not how fast this host runs. What the rollback
//! has to release only EXISTS while the service is up, so a reader of its own watches Amazon EC2's
//! interface inventory for as long as the stack operation lasts and keeps the fullest reading it
//! took: that reading is what says the row really had interfaces to release, rather than an empty
//! inventory agreeing with an empty one.

use smithy_server_runtime::MultiServiceRouter;

use crate::cloudwatch_alarm_and_ecs_service_resources::ecs;
use crate::harness::{router, xml_text, REGION};
use crate::stack_lifecycle::{
    acknowledging_iam, create_stack, ec2, settled_stack, stack_event_members,
};

/// The statuses this suite judges by: the one a rolled-back create settles in, the one a
/// resource an owning service would not remove is left in, and the one the failing declaration
/// itself reaches.
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";
const DELETE_FAILED: &str = "DELETE_FAILED";
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";
const CREATE_FAILED: &str = "CREATE_FAILED";
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// `Cluster$status` and `Service$status` of a cluster and a service an account still has, which
/// is what a rolled-back stack must leave neither of behind.
const ACTIVE: &str = "ACTIVE";

/// The image every row's container runs, and the container's own name.
const IMAGE: &str = "public.ecr.aws/docker/library/nginx:alpine";
const CONTAINER: &str = "app";

/// Which later declaration fails the create, after the service is already holding its tasks.
#[derive(Clone, Copy)]
enum Failure {
    /// A second subnet whose `CidrBlock` is the block the task subnet already took.
    ClashingSubnetBlock,
    /// A second security group under the `GroupName` the task group already took in this VPC.
    DuplicateGroupName,
}

/// One row: the network its service is placed across, how many tasks it holds, and which later
/// declaration fails the create.
struct Row {
    case: &'static str,
    /// The stack and the names its resources take, all built off this stem.
    stem: &'static str,
    /// The blocks the row's own VPC and its subnets take.
    vpc_cidr: &'static str,
    subnet_cidr: &'static str,
    /// The second subnet the row places its tasks across, for the row that spreads them.
    second_subnet_cidr: Option<&'static str>,
    /// `DesiredCount`: how many interfaces the service is holding when the create fails.
    tasks: u16,
    failure: Failure,
}

const ROWS: &[Row] = &[
    Row {
        case: "the recorded shape: one task holding one interface, failed by a subnet whose \
               CidrBlock the VPC already holds",
        stem: "rbenione",
        vpc_cidr: "10.91.0.0/16",
        subnet_cidr: "10.91.1.0/24",
        second_subnet_cidr: None,
        tasks: 1,
        failure: Failure::ClashingSubnetBlock,
    },
    Row {
        case: "two tasks, each holding an interface of its own in the one subnet",
        stem: "rbenitwo",
        vpc_cidr: "10.92.0.0/16",
        subnet_cidr: "10.92.1.0/24",
        second_subnet_cidr: None,
        tasks: 2,
        failure: Failure::ClashingSubnetBlock,
    },
    Row {
        case: "two tasks spread over two subnets, failed by a security group under a GroupName \
               the VPC already holds",
        stem: "rbenispread",
        vpc_cidr: "10.93.0.0/16",
        subnet_cidr: "10.93.1.0/24",
        second_subnet_cidr: Some("10.93.2.0/24"),
        tasks: 2,
        failure: Failure::DuplicateGroupName,
    },
];

/// The logical ids this suite reads back: the resources the task's interface HOLDS, which are
/// the ones a rollback that did not release it leaves in `DELETE_FAILED`, plus the service whose
/// removal has to release it and the declaration that fails the create.
const FENCE: &str = "Fence";
const TASK_NET: &str = "TaskNet";
const GATEWAY_LINK: &str = "GwLink";
const VPC: &str = "Vpc";
const SERVICE: &str = "Service";
const CLASH: &str = "Clash";

/// The second subnet a row that spreads its tasks declares, named off the first.
const SECOND_TASK_NET: &str = "TaskNetB";

/// `NetworkInterface$RequesterId` of an interface Amazon ECS created to run a task on, which is
/// what says the interface belongs to the service rather than to the account.
const ECS_INTERFACE_REQUESTER: &str = "amazon-ecs";

/// The `GroupName` the row's task security group takes, which the duplicate-name row's failing
/// declaration asks for again.
fn fence_name(row: &Row) -> String {
    format!("{}-fence", row.stem)
}

/// The declaration that FAILS the create, declared after the service so the create reaches it
/// only once the service is holding its tasks.
fn failing_resource(row: &Row) -> String {
    match row.failure {
        // "The CIDR '<block>' conflicts with another subnet" is what Amazon EC2 answers a
        // second subnet asking for a block the VPC already holds.
        Failure::ClashingSubnetBlock => format!(
            "  {CLASH}:
    Type: AWS::EC2::Subnet
    DependsOn: {SERVICE}
    Properties:
      VpcId: !Ref {VPC}
      CidrBlock: {}
      AvailabilityZone: {REGION}a
",
            row.subnet_cidr
        ),
        // A `GroupName` is unique within its VPC, so a second group asking for one the VPC
        // already holds is refused.
        Failure::DuplicateGroupName => format!(
            "  {CLASH}:
    Type: AWS::EC2::SecurityGroup
    DependsOn: {SERVICE}
    Properties:
      GroupName: {}
      GroupDescription: a second group under a name this VPC already holds
      VpcId: !Ref {VPC}
",
            fence_name(row)
        ),
    }
}

/// The subnets of the row the service is placed across, as the YAML list its
/// `AwsVpcConfiguration` carries, plus the declarations of any subnet beyond the first.
fn subnets(row: &Row) -> (String, String) {
    match row.second_subnet_cidr {
        None => (format!("            - !Ref {TASK_NET}\n"), String::new()),
        Some(cidr) => (
            format!("            - !Ref {TASK_NET}\n            - !Ref {SECOND_TASK_NET}\n"),
            format!(
                "  {SECOND_TASK_NET}:
    Type: AWS::EC2::Subnet
    Properties:
      VpcId: !Ref {VPC}
      CidrBlock: {cidr}
      AvailabilityZone: {REGION}b
  {SECOND_TASK_NET}Routes:
    Type: AWS::EC2::SubnetRouteTableAssociation
    Properties:
      SubnetId: !Ref {SECOND_TASK_NET}
      RouteTableId: !Ref Routes
"
            ),
        ),
    }
}

/// The whole template one row deploys: the network its tasks run in, the group they are placed
/// under, the cluster, the Fargate revision and the service that holds them — and, declared
/// after the service, the one declaration that fails.
fn template(row: &Row) -> String {
    let stem = row.stem;
    let fence = fence_name(row);
    let (placed_in, extra_subnets) = subnets(row);
    let failing = failing_resource(row);
    format!(
        "Resources:
  {VPC}:
    Type: AWS::EC2::VPC
    Properties:
      CidrBlock: {vpc_cidr}
  Gw:
    Type: AWS::EC2::InternetGateway
  {GATEWAY_LINK}:
    Type: AWS::EC2::VPCGatewayAttachment
    Properties:
      VpcId: !Ref {VPC}
      InternetGatewayId: !Ref Gw
  Routes:
    Type: AWS::EC2::RouteTable
    Properties:
      VpcId: !Ref {VPC}
  DefaultRoute:
    Type: AWS::EC2::Route
    DependsOn: {GATEWAY_LINK}
    Properties:
      RouteTableId: !Ref Routes
      DestinationCidrBlock: 0.0.0.0/0
      GatewayId: !Ref Gw
  {TASK_NET}:
    Type: AWS::EC2::Subnet
    Properties:
      VpcId: !Ref {VPC}
      CidrBlock: {subnet_cidr}
      AvailabilityZone: {REGION}a
  {TASK_NET}Routes:
    Type: AWS::EC2::SubnetRouteTableAssociation
    Properties:
      SubnetId: !Ref {TASK_NET}
      RouteTableId: !Ref Routes
{extra_subnets}  {FENCE}:
    Type: AWS::EC2::SecurityGroup
    Properties:
      GroupName: {fence}
      GroupDescription: the group this stack places its tasks under
      VpcId: !Ref {VPC}
  ExecutionRole:
    Type: AWS::IAM::Role
    Properties:
      AssumeRolePolicyDocument:
        Version: \"2012-10-17\"
        Statement:
          - Effect: Allow
            Action: sts:AssumeRole
            Principal:
              Service: ecs-tasks.amazonaws.com
  Cluster:
    Type: AWS::ECS::Cluster
    Properties:
      ClusterName: {stem}cluster
  Task:
    Type: AWS::ECS::TaskDefinition
    Properties:
      Family: {stem}task
      Cpu: \"256\"
      Memory: \"512\"
      NetworkMode: awsvpc
      RequiresCompatibilities:
        - FARGATE
      ExecutionRoleArn: !GetAtt ExecutionRole.Arn
      ContainerDefinitions:
        - Name: {CONTAINER}
          Essential: true
          Image: {IMAGE}
          Command:
            - sh
            - -c
            - sleep 3600
  {SERVICE}:
    Type: AWS::ECS::Service
    Properties:
      ServiceName: {stem}svc
      Cluster: !Ref Cluster
      TaskDefinition: !Ref Task
      DesiredCount: {tasks}
      LaunchType: FARGATE
      NetworkConfiguration:
        AwsvpcConfiguration:
          AssignPublicIp: ENABLED
          SecurityGroups:
            - !GetAtt {FENCE}.GroupId
          Subnets:
{placed_in}{failing}",
        vpc_cidr = row.vpc_cidr,
        subnet_cidr = row.subnet_cidr,
        tasks = row.tasks,
    )
}

/// The `ResourceStatus` values the event stream carries for one logical id.
fn statuses_of(events: &[String], logical_id: &str) -> Vec<String> {
    events
        .iter()
        .filter(|entry| xml_text(entry, "LogicalResourceId").as_deref() == Some(logical_id))
        .filter_map(|entry| xml_text(entry, "ResourceStatus"))
        .collect()
}

/// The physical resource the stack minted for one logical id, as its own events report it — the
/// id Amazon EC2 is then asked about.
fn physical_id_of(events: &[String], case: &str, logical_id: &str) -> String {
    events
        .iter()
        .filter(|entry| xml_text(entry, "LogicalResourceId").as_deref() == Some(logical_id))
        .filter_map(|entry| xml_text(entry, "PhysicalResourceId"))
        .find(|id| !id.is_empty())
        .unwrap_or_else(|| {
            panic!("case {case:?}: the stack reported no physical resource for {logical_id}")
        })
}

/// What the stack's event stream says BECAME of each of its resources: the logical id, the
/// status and the reason of every event, for the message of a row that did not go as its
/// declaration said.
fn reported(events: &[String]) -> Vec<(String, String, String)> {
    events
        .iter()
        .map(|entry| {
            (
                xml_text(entry, "LogicalResourceId").unwrap_or_default(),
                xml_text(entry, "ResourceStatus").unwrap_or_default(),
                xml_text(entry, "ResourceStatusReason").unwrap_or_default(),
            )
        })
        .collect()
}

/// Every logical id the stack's events report in `DELETE_FAILED`, with the reason each carries —
/// which is what a rollback that asked an owning service too early leaves behind.
fn delete_failures(events: &[String]) -> Vec<(String, String)> {
    events
        .iter()
        .filter(|entry| xml_text(entry, "ResourceStatus").as_deref() == Some(DELETE_FAILED))
        .map(|entry| {
            (
                xml_text(entry, "LogicalResourceId").unwrap_or_default(),
                xml_text(entry, "ResourceStatusReason").unwrap_or_default(),
            )
        })
        .collect()
}

/// The ids of every element of `tag` Amazon EC2 reports in an unfiltered listing — read without
/// naming the resource, so the absence asserted is the inventory's and not a not-found refusal's.
async fn ec2_inventory(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    tag: &str,
) -> Vec<String> {
    let (code, body) = ec2(router, action, &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected 200 from {action}, got {code} with {body}"
    );
    crate::harness::xml_texts(&body, tag)
}

/// What Amazon EC2's whole interface inventory holds at one instant: the id, the subnet, the
/// security group, the requester and the public address of every interface the account has.
///
/// Each row drives a router of its own, so everything this reports was created by the row's own
/// service: one list per member, in the order the service reports its interfaces, which is how a
/// member that is reported for every interface (the id, the subnet, the group, the requester) is
/// read beside one reported only for an interface that HAS it (the public address).
#[derive(Default)]
struct Inventory {
    ids: Vec<String>,
    subnets: Vec<String>,
    groups: Vec<String>,
    requesters: Vec<String>,
    public_addresses: Vec<String>,
}

/// Read that inventory once.
async fn interface_inventory(router: &MultiServiceRouter, case: &str) -> Inventory {
    let (code, body) = ec2(router, "DescribeNetworkInterfaces", &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected 200 from DescribeNetworkInterfaces, got {code} with {body}"
    );
    Inventory {
        ids: crate::harness::xml_texts(&body, "networkInterfaceId"),
        subnets: crate::harness::xml_texts(&body, "subnetId"),
        groups: crate::harness::xml_texts(&body, "groupId"),
        requesters: crate::harness::xml_texts(&body, "requesterId"),
        // An interface's public address is reported both on its own association and on that of
        // the private address it is mapped to, so the ADDRESSES are what this holds: the
        // distinct ones, which is one per interface that has one.
        public_addresses: distinct(crate::harness::xml_texts(&body, "publicIp")),
    }
}

/// `values` with its duplicates removed, in the order the service reported them.
fn distinct(values: Vec<String>) -> Vec<String> {
    let mut seen: Vec<String> = Vec::with_capacity(values.len());
    for value in values {
        if !seen.contains(&value) {
            seen.push(value);
        }
    }
    seen
}

/// The longest the watcher below keeps looking before it gives up on its own — the backstop that
/// stops the task if the body it watches never finishes, rather than a span anything waits for, so
/// it is generous: the watcher normally stops the moment the operation it watches settles.
const GIVE_UP_AFTER: std::time::Duration = std::time::Duration::from_secs(300);

/// Watch Amazon EC2's interface inventory until `until` is set, and answer the FULLEST reading it
/// ever took.
///
/// What the rollback has to release only exists while the service holds its tasks, so the reading
/// that shows it is one taken WHILE the stack operation runs: this looks again for as long as that
/// operation lasts — yielding between readings rather than sleeping between them, so how long a
/// loaded host takes to fire a timer cannot decide how many readings land inside the window — and
/// keeps the reading holding the most interfaces, which is what the service held at its fullest.
/// It stops as soon as `expected` of them are in place, so the reading a row asserts is the one
/// taken while the whole set was there.
async fn widest_inventory(
    router: std::sync::Arc<MultiServiceRouter>,
    case: &'static str,
    expected: usize,
    until: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> Inventory {
    let mut widest = Inventory::default();
    let give_up_at = std::time::Instant::now() + GIVE_UP_AFTER;
    while std::time::Instant::now() < give_up_at {
        if widest.ids.len() >= expected || until.load(std::sync::atomic::Ordering::Relaxed) {
            break;
        }
        let reading = interface_inventory(&router, case).await;
        if reading.ids.len() > widest.ids.len() {
            widest = reading;
        }
        tokio::task::yield_now().await;
    }
    widest
}

/// Deploy one row and assert the rule over everything its rollback had to release.
async fn the_rollback_releases_the_task_network(row: &Row) {
    let case = row.case;
    let stack = row.stem;
    let router = std::sync::Arc::new(router());

    // What the rollback will have to release is only there while the service holds its tasks, so
    // a reader watches Amazon EC2's interface inventory for as long as the operation runs.
    let settled_at_last = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let watching = tokio::spawn(widest_inventory(
        std::sync::Arc::clone(&router),
        case,
        usize::from(row.tasks),
        std::sync::Arc::clone(&settled_at_last),
    ));

    let (code, body) = create_stack(&router, stack, &template(row), &acknowledging_iam(&[])).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected 200 from CreateStack, got {code} with {body}"
    );

    // The create fails at the declaration the row made fail, so the stack rolls back — and the
    // rollback is what has to take the service's interfaces away before the network they are in.
    let described = settled_stack(&router, case, stack).await;
    settled_at_last.store(true, std::sync::atomic::Ordering::Relaxed);
    let held = watching.await.expect("the interface reader finishes");
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    let reason = xml_text(&described, "StackStatusReason").unwrap_or_default();
    assert_eq!(
        settled, ROLLBACK_COMPLETE,
        "case {case:?}: expected the failed create to settle at {ROLLBACK_COMPLETE}, got \
         {settled:?} with reason {reason:?}"
    );

    let events = stack_event_members(&router, case, stack).await;

    // The intended trigger, and only it, failed to be created.
    let trigger = statuses_of(&events, CLASH);
    assert!(
        trigger.iter().any(|status| status == CREATE_FAILED),
        "case {case:?}: expected the later declaration {CLASH} to be the create's failure, got \
         {trigger:?} out of {:?}",
        reported(&events)
    );

    // The service was UP when that happened — CloudFormation does not report an `AWS::ECS::Service`
    // created before Amazon ECS has rolled its deployment out, and a rollout is out only once the
    // tasks are running, so the rollback below really had this row's interfaces to release.
    let service_statuses = statuses_of(&events, SERVICE);
    assert!(
        service_statuses
            .iter()
            .any(|status| status == CREATE_COMPLETE),
        "case {case:?}: expected the service to be holding its tasks when the create failed, got \
         {service_statuses:?} out of {:?}",
        reported(&events)
    );

    // Nothing the rollback asked an owning service about was refused: a resource the task's
    // interface still held would be left here, carrying that service's own refusal.
    let failures = delete_failures(&events);
    assert!(
        failures.is_empty(),
        "case {case:?}: expected the rollback to leave nothing in {DELETE_FAILED}, got {failures:?}"
    );

    // ...and each resource the interface HELD was really removed, service first.
    for logical_id in [SERVICE, FENCE, TASK_NET, GATEWAY_LINK, VPC] {
        let statuses = statuses_of(&events, logical_id);
        assert!(
            statuses.iter().any(|status| status == DELETE_COMPLETE),
            "case {case:?}: expected the rollback to report {logical_id} {DELETE_COMPLETE}, got \
             {statuses:?}"
        );
    }

    // What the service WAS holding in Amazon VPC while it was up: one interface per task, each in
    // a subnet this stack declared, each under the group it declared, each managed by Amazon ECS
    // rather than by the account, and each carrying the public address `AssignPublicIp` asked for
    // — which together are every dependency the deletes below would be refused for.
    let vpc_id = physical_id_of(&events, case, VPC);
    let fence_id = physical_id_of(&events, case, FENCE);
    let declared_subnets: Vec<String> = [
        Some(TASK_NET),
        row.second_subnet_cidr.map(|_| SECOND_TASK_NET),
    ]
    .into_iter()
    .flatten()
    .map(|logical_id| physical_id_of(&events, case, logical_id))
    .collect();
    let tasks = usize::from(row.tasks);
    assert_eq!(
        held.ids.len(),
        tasks,
        "case {case:?}: expected Amazon VPC to hold one interface per task while the service was \
         up, got {:?}",
        held.ids
    );
    assert!(
        held.subnets.len() == tasks
            && held.subnets.iter().all(|net| declared_subnets.contains(net)),
        "case {case:?}: expected every held interface to sit in a subnet this stack declared \
         ({declared_subnets:?}), got {:?}",
        held.subnets
    );
    assert!(
        held.groups.len() == tasks && held.groups.iter().all(|group| *group == fence_id),
        "case {case:?}: expected every held interface to be governed by {fence_id}, got {:?}",
        held.groups
    );
    assert!(
        held.requesters.len() == tasks
            && held
                .requesters
                .iter()
                .all(|requester| requester == ECS_INTERFACE_REQUESTER),
        "case {case:?}: expected every held interface to be one Amazon ECS created for a task, got \
         {:?}",
        held.requesters
    );
    assert_eq!(
        held.public_addresses.len(),
        tasks,
        "case {case:?}: expected every held interface to carry the public address AssignPublicIp \
         asked for, got {:?}",
        held.public_addresses
    );

    // What Amazon EC2 holds afterwards, read the same way: no interface of the gone tasks at all,
    // and none of the resources those interfaces would have kept undeletable.
    let left = interface_inventory(&router, case).await;
    assert!(
        left.ids.is_empty(),
        "case {case:?}: expected Amazon VPC to hold no interface of the rolled-back tasks, got \
         {:?}",
        left.ids
    );
    let groups = ec2_inventory(&router, case, "DescribeSecurityGroups", "groupId").await;
    assert!(
        !groups.contains(&fence_id),
        "case {case:?}: expected Amazon EC2 to hold no security group {fence_id} once its tasks \
         are gone, got {groups:?}"
    );
    let subnet_id = physical_id_of(&events, case, TASK_NET);
    let nets = ec2_inventory(&router, case, "DescribeSubnets", "subnetId").await;
    assert!(
        !nets.contains(&subnet_id),
        "case {case:?}: expected Amazon EC2 to hold no subnet {subnet_id} once its tasks are \
         gone, got {nets:?}"
    );
    let vpcs = ec2_inventory(&router, case, "DescribeVpcs", "vpcId").await;
    assert!(
        !vpcs.contains(&vpc_id),
        "case {case:?}: expected Amazon EC2 to hold no VPC {vpc_id} after the rollback, got \
         {vpcs:?}"
    );

    // And Amazon ECS holds neither the service nor the cluster it ran in as anything an account
    // still has: `Service$status` and `Cluster$status` are `ACTIVE` while the resource is there,
    // so nothing of the workload the rollback unwound is left to hold a network resource.
    let cluster = format!("{stack}cluster");
    for (operation, request, collection) in [
        (
            "DescribeClusters",
            serde_json::json!({ "clusters": [cluster.clone()] }),
            "clusters",
        ),
        (
            "DescribeServices",
            serde_json::json!({ "cluster": cluster.clone(), "services": [format!("{stack}svc")] }),
            "services",
        ),
    ] {
        let (code, answered) = ecs(&router, operation, &request).await;
        let active: Vec<&serde_json::Value> = answered[collection]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .filter(|entry| entry["status"] == serde_json::json!(ACTIVE))
            .collect();
        assert!(
            active.is_empty(),
            "case {case:?}: expected Amazon ECS to report nothing {ACTIVE} from {operation} after \
             the rollback, got {code} with {answered}"
        );
    }
}

/// RULE: see the module docs. One task's interface, the recorded shape.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_rollback_releases_the_one_interface_its_service_held() {
    the_rollback_releases_the_task_network(&ROWS[0]).await;
}

/// RULE: see the module docs. Two tasks in one subnet, so the rollback releases two interfaces.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_rollback_releases_every_interface_its_service_held() {
    the_rollback_releases_the_task_network(&ROWS[1]).await;
}

/// RULE: see the module docs. Two tasks across two subnets, failed by another declaration
/// entirely — the rule is about the release, not about one refusal.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_rollback_releases_the_interfaces_spread_over_its_subnets() {
    the_rollback_releases_the_task_network(&ROWS[2]).await;
}
