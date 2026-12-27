// SPDX-License-Identifier: CC0-1.0

//! The two `AWS::Scheduler::*` resource providers, driven end to end: what a stack really
//! sends EventBridge Scheduler, what its schema validation refuses before any provider runs,
//! and where the values a reader of the group reports come from.
//!
//! Three rules, one test each.
//!
//! 1. **A provider carries every property onto the API member it maps to, under the name that
//!    member has on the WIRE.** EventBridge Scheduler's model spells four of a target's nested
//!    members in lowerCamel (`NetworkConfiguration$awsvpcConfiguration`, a
//!    `CapacityProviderStrategyItem`'s three members, a `PlacementConstraint`'s and a
//!    `PlacementStrategy`'s) while the type's property reference spells them upper-camel; a
//!    member sent under the property's own spelling is a member the request does not have, so
//!    the structure under it is dropped and every later read of the schedule reports it empty.
//! 2. **CloudFormation validates each declaration against its type's registry schema before
//!    invoking any provider**, so a property that schema states an `enum` for admits those
//!    values and no other — wherever in the declaration it sits — and a value outside the set
//!    fails the operation with nothing created.
//! 3. **A property the schema marks READ-ONLY is no input**: the deployment ignores it, and
//!    every value a reader of the resource reports for one comes from the provider's own read
//!    of the resource, never from the template's literal — on the create and on an update
//!    whose whole diff is such a property, which is an in-place no-op. A declaration carrying
//!    one therefore DEPLOYS rather than failing the resource, whichever property it is and
//!    whichever path created the stack.
//!
//! Each table's rows differ along what its rule generalises over: which nested structure the
//! declaration states and how deep it sits (1), which property carries the rejected value, how
//! it differs from a value the set admits and which values the set admits (2), and which
//! read-only property the template states, to what value, how many of them at once and which
//! path the stack is created by (3).
//!
//! Two services have to agree for any of it to hold — CloudFormation decides what is sent and
//! what is published, EventBridge Scheduler holds the group and the schedule and answers for
//! them — so that service is mounted beside CloudFormation on the one engine, as the other
//! suites of this target that deploy another service's resource do.
//!
//! Nothing here waits out a span: every stack and every change set is polled until it rests in
//! a terminal status or a generous deadline passes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, physical_resource_id, settled_stack, settled_stack_status,
    xml_blocks, xml_text, REGION,
};
use service_com_amazonaws_cloudformation_cloudformation::state::property_validation::PROPERTY_VALIDATION;
use service_com_amazonaws_cloudformation_cloudformation::state::{change_set_status, status};

/// The validation CloudFormation reports a schema failure under, from the model's `EventType`
/// enum, with the status and failure mode a FAILED validation of a failing operation carries.
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";
const FAILED: &str = "FAILED";
const FAIL: &str = "FAIL";

/// The group every schedule below lands in: "if you omit this, the default schedule group is
/// used" (`CreateSchedule$GroupName`).
const DEFAULT_GROUP: &str = "default";

/// The cluster a templated ECS target names and the task definition its parameters run. Both
/// are values of the caller's: nothing of this suite turns on either resource existing.
const CLUSTER: &str = "arn:aws:ecs:us-east-1:000000000000:cluster/nightly";
const TASK_DEFINITION: &str = "arn:aws:ecs:us-east-1:000000000000:task-definition/roll-up:1";

/// How long a wait for a stack or a change set to reach a terminal status may run before the
/// suite calls it a failure, and how long to wait before looking again. Generous by design:
/// what is asserted is WHICH status is rested in, never how fast the host got there.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(120);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The emulator with the services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them: CloudFormation, the EventBridge Scheduler that owns
/// both `AWS::Scheduler::*` types, the IAM the schedule's execution role is resolved against,
/// and the Amazon EC2 holding the subnet a target's network configuration references.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_scheduler_awschronosservice::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        engine,
    ));
    router
}

/// One restJson1 call against EventBridge Scheduler's own front door.
async fn scheduler(router: &MultiServiceRouter, uri: &str) -> (u16, Value) {
    let request = http::Request::builder()
        .method("GET")
        .uri(uri)
        .header("host", format!("scheduler.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/scheduler/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .body(bytes::Bytes::new())
        .expect("a well-formed restJson1 request");
    let response = router.dispatch(request).await;
    let code = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (code, parsed)
}

/// `GetSchedule` for the schedule of `name` in the default group.
async fn read_schedule(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    let uri = format!("/schedules/{name}?groupName={DEFAULT_GROUP}");
    let (code, read) = scheduler(router, &uri).await;
    assert_eq!(
        code, 200,
        "case {case:?}: GetSchedule({uri:?}) must answer 200, got {code} {read}"
    );
    read
}

/// `GetScheduleGroup` for the group of `name`: its whole answer, or `None` where that service
/// holds no such group.
async fn read_group(router: &MultiServiceRouter, case: &str, name: &str) -> Option<Value> {
    let (code, read) = scheduler(router, &format!("/schedule-groups/{name}")).await;
    match code {
        200 => Some(read),
        404 => None,
        other => panic!("case {case:?}: GetScheduleGroup({name:?}) answered {other} {read}"),
    }
}

/// The outputs of a settled `DescribeStacks` body, keyed by `OutputKey`.
fn outputs_of(described: &str) -> std::collections::BTreeMap<String, String> {
    let keys = xml_blocks(described, "Outputs");
    let outputs = keys.first().cloned().unwrap_or_default();
    xml_blocks(&outputs, "member")
        .into_iter()
        .filter_map(|entry| {
            Some((
                xml_text(&entry, "OutputKey")?,
                xml_text(&entry, "OutputValue").unwrap_or_default(),
            ))
        })
        .collect()
}

/// The validation RESULTS a stack operation recorded, as the tuple a refusal owes.
async fn validation_results(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<(String, String, String, String, String, String)> {
    let (code, body) = call(router, "DescribeEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the operation's events must be readable, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|event| xml_text(event, "EventType").as_deref() == Some(VALIDATION_ERROR))
        .map(|event| {
            (
                xml_text(event, "LogicalResourceId").unwrap_or_default(),
                xml_text(event, "ValidationName").unwrap_or_default(),
                xml_text(event, "ValidationStatus").unwrap_or_default(),
                xml_text(event, "ValidationFailureMode").unwrap_or_default(),
                xml_text(event, "ValidationStatusReason").unwrap_or_default(),
                xml_text(event, "ValidationPath").unwrap_or_default(),
            )
        })
        .collect()
}

/// How many events `stack` recorded about one of its DECLARED resources, which is how a
/// declaration refused before provisioning is told from one that was deployed: the refused
/// operation asks nothing of any owning service, so no resource of the stack reports an event.
async fn resource_events(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_ids: &[&str],
) -> usize {
    let (code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the stack's events must be readable, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|event| {
            xml_text(event, "LogicalResourceId")
                .is_some_and(|id| logical_ids.contains(&id.as_str()))
        })
        .count()
}

/// The role every schedule below is invoked as: a role trusting EventBridge Scheduler, which
/// that service resolves against IAM on every write that names one.
fn role_declaration() -> Value {
    json!({
        "Type": "AWS::IAM::Role",
        "Properties": {
            "AssumeRolePolicyDocument": {
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": {"Service": "scheduler.amazonaws.com"},
                    "Action": "sts:AssumeRole",
                }],
            },
        },
    })
}

/// A template whose one schedule invokes the ECS cluster through `parameters`, in a VPC with
/// one subnet the parameters may reference.
fn schedule_template(name: &str, parameters: Value) -> String {
    json!({
        "Resources": {
            "TaskVpc": {
                "Type": "AWS::EC2::VPC",
                "Properties": {"CidrBlock": "10.61.0.0/16"},
            },
            "TaskSubnet": {
                "Type": "AWS::EC2::Subnet",
                "Properties": {
                    "VpcId": {"Ref": "TaskVpc"},
                    "CidrBlock": "10.61.4.0/24",
                },
            },
            "LaunchRole": role_declaration(),
            "Launcher": {
                "Type": "AWS::Scheduler::Schedule",
                "Properties": {
                    "Name": name,
                    "ScheduleExpression": "rate(30 days)",
                    "FlexibleTimeWindow": {"Mode": "OFF"},
                    "State": "DISABLED",
                    "Target": {
                        "Arn": CLUSTER,
                        "RoleArn": {"Fn::GetAtt": ["LaunchRole", "Arn"]},
                        "EcsParameters": parameters,
                    },
                },
            },
        },
        "Outputs": {
            "SubnetId": {"Value": {"Ref": "TaskSubnet"}},
        },
    })
    .to_string()
}

/// The role the templates declare has to be acknowledged, as it does for any template naming an
/// IAM resource.
fn capabilities() -> Vec<(String, String)> {
    vec![member("Capabilities.member.1", "CAPABILITY_IAM")]
}

/// Deploy `template` as `stack` and assert it settles `expected`, answering the settled
/// `DescribeStacks` body.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    template: &str,
    expected: &str,
) -> String {
    let (code, created) = create_stack(router, stack, template, &capabilities()).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200 — the request itself is valid — got {code} \
         {created}"
    );
    let described = settled_stack(case, router, REGION, stack).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        settled, expected,
        "case {case:?}: expected the stack to settle {expected}, got {settled:?} ({described})"
    );
    described
}

/// RULE 1: every member of a schedule's target reaches EventBridge Scheduler, carried under the
/// name that member has on the wire — so a read of the deployed schedule reports the whole
/// structure the template declared, intrinsics inside it resolved to the values the stack's own
/// resources carry.
///
/// The rows differ along what the rule generalises over: WHICH nested structure the declaration
/// states (the network configuration, the capacity-provider strategy, the placement constraints
/// and the placement strategy), how deep it sits (two structures down for the network one, inside
/// a LIST for the placement ones), how many members of it the declaration states, and whether the
/// value is a literal or an intrinsic reading another resource of the same stack.
#[tokio::test]
async fn every_member_of_a_schedules_target_reaches_the_service_under_its_wire_name() {
    /// One row: the declared `EcsParameters`, the member of them the read must report and the
    /// document it must report there — `{subnet}` standing for the subnet id the stack's own
    /// subnet carries, which is a per-run value.
    struct Row {
        case: &'static str,
        stack: &'static str,
        schedule: &'static str,
        parameters: Value,
        member: &'static str,
        reported: Value,
    }

    let rows = vec![
        Row {
            case: "a Fargate task's whole awsvpc configuration, its subnet an intrinsic",
            stack: "scheduler-target-awsvpc",
            schedule: "awsvpc-launcher",
            parameters: json!({
                "TaskDefinitionArn": TASK_DEFINITION,
                "LaunchType": "FARGATE",
                "NetworkConfiguration": {
                    "AwsvpcConfiguration": {
                        "Subnets": [{"Ref": "TaskSubnet"}],
                        "AssignPublicIp": "DISABLED",
                    },
                },
            }),
            member: "NetworkConfiguration",
            reported: json!({
                "awsvpcConfiguration": {
                    "Subnets": ["{subnet}"],
                    "AssignPublicIp": "DISABLED",
                },
            }),
        },
        Row {
            case: "the same configuration stating only the subnets it requires",
            stack: "scheduler-target-subnets-only",
            schedule: "subnets-only-launcher",
            parameters: json!({
                "TaskDefinitionArn": TASK_DEFINITION,
                "LaunchType": "FARGATE",
                "NetworkConfiguration": {
                    "AwsvpcConfiguration": {"Subnets": ["subnet-0a1b2c3d4e5f60718"]},
                },
            }),
            member: "NetworkConfiguration",
            reported: json!({"awsvpcConfiguration": {"Subnets": ["subnet-0a1b2c3d4e5f60718"]}}),
        },
        Row {
            case: "a capacity-provider strategy, each entry three members the wire names \
                   differently",
            stack: "scheduler-target-capacity",
            schedule: "capacity-launcher",
            parameters: json!({
                "TaskDefinitionArn": TASK_DEFINITION,
                "CapacityProviderStrategy": [
                    {"CapacityProvider": "FARGATE_SPOT", "Weight": 2, "Base": 1},
                    {"CapacityProvider": "FARGATE"},
                ],
            }),
            member: "CapacityProviderStrategy",
            reported: json!([
                {"capacityProvider": "FARGATE_SPOT", "weight": 2, "base": 1},
                {"capacityProvider": "FARGATE", "weight": 0, "base": 0},
            ]),
        },
        Row {
            case: "the placement constraints, a list of structures",
            stack: "scheduler-target-placement",
            schedule: "placement-launcher",
            parameters: json!({
                "TaskDefinitionArn": TASK_DEFINITION,
                "LaunchType": "EC2",
                "PlacementConstraints": [
                    {"Type": "memberOf", "Expression": "attribute:ecs.os-type == linux"},
                    {"Type": "distinctInstance"},
                ],
                "PlacementStrategy": [{"Type": "spread", "Field": "instanceId"}],
            }),
            member: "PlacementConstraints",
            reported: json!([
                {"type": "memberOf", "expression": "attribute:ecs.os-type == linux"},
                {"type": "distinctInstance"},
            ]),
        },
    ];

    for row in rows {
        let case = row.case;
        let router = build_router();
        let described = deployed(
            &router,
            case,
            row.stack,
            &schedule_template(row.schedule, row.parameters.clone()),
            status::CREATE_COMPLETE,
        )
        .await;
        let subnet = outputs_of(&described)
            .get("SubnetId")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: no SubnetId output in {described}"));

        let read = read_schedule(&router, case, row.schedule).await;
        let reported = &read["Target"]["EcsParameters"][row.member];
        let expected = with_the_subnet(&row.reported, &subnet);
        assert_eq!(
            reported, &expected,
            "case {case:?}: expected GetSchedule to report EcsParameters.{} as {expected}, got \
             {reported} (the whole schedule: {read})",
            row.member
        );
    }

    // ...and the placement STRATEGY of the row above, which the same rule covers: read from the
    // same deployment rather than given a row of its own, since it is the second list of the one
    // declaration.
    let router = build_router();
    deployed(
        &router,
        "the placement strategy beside those constraints",
        "scheduler-target-strategy",
        &schedule_template(
            "strategy-launcher",
            json!({
                "TaskDefinitionArn": TASK_DEFINITION,
                "LaunchType": "EC2",
                "PlacementStrategy": [
                    {"Type": "spread", "Field": "attribute:ecs.availability-zone"},
                    {"Type": "binpack", "Field": "memory"},
                ],
            }),
        ),
        status::CREATE_COMPLETE,
    )
    .await;
    let read = read_schedule(
        &router,
        "the placement strategy beside those constraints",
        "strategy-launcher",
    )
    .await;
    assert_eq!(
        read["Target"]["EcsParameters"]["PlacementStrategy"],
        json!([
            {"type": "spread", "field": "attribute:ecs.availability-zone"},
            {"type": "binpack", "field": "memory"},
        ]),
        "case \"the placement strategy beside those constraints\": expected the strategy under \
         its wire names, got {read}"
    );
}

/// One expected document with every `{subnet}` placeholder replaced by the subnet id the stack
/// really produced — a per-run value, so the row states where it goes rather than what it is.
fn with_the_subnet(expected: &Value, subnet: &str) -> Value {
    match expected {
        Value::String(text) if text == "{subnet}" => Value::String(subnet.to_string()),
        Value::Array(elements) => Value::Array(
            elements
                .iter()
                .map(|element| with_the_subnet(element, subnet))
                .collect(),
        ),
        Value::Object(members) => Value::Object(
            members
                .iter()
                .map(|(name, value)| (name.clone(), with_the_subnet(value, subnet)))
                .collect(),
        ),
        value => value.clone(),
    }
}

/// A template whose one resource is a schedule GROUP carrying `properties`, publishing what
/// `Ref` and `Fn::GetAtt` resolve to for it — every read-only property the type publishes
/// included, since what a reader of one reports is half of rule 3.
fn group_template(properties: Value) -> String {
    json!({
        "Resources": {"Pool": {"Type": "AWS::Scheduler::ScheduleGroup", "Properties": properties}},
        "Outputs": {
            "PoolRef": {"Value": {"Ref": "Pool"}},
            "PoolArn": {"Value": {"Fn::GetAtt": ["Pool", "Arn"]}},
            "PoolState": {"Value": {"Fn::GetAtt": ["Pool", "State"]}},
            "PoolCreated": {"Value": {"Fn::GetAtt": ["Pool", "CreationDate"]}},
            "PoolModified": {"Value": {"Fn::GetAtt": ["Pool", "LastModificationDate"]}},
        },
    })
    .to_string()
}

/// How the schema validator reports a value outside the set its property's schema states.
/// Source: `state::property_validation::enum_properties::enum_failure_reason`.
fn not_a_valid_enum_value(value: &str, values: &[&str]) -> String {
    format!(
        "{value} is not a valid enum value. Supported values: [{}]",
        values.join(", ")
    )
}

/// RULE 2: a value outside the set its type's registry schema states for the property fails the
/// stack operation before any provider is invoked — the validation result naming the resource,
/// the rejected value, the set and the member's own JSON pointer — while a value the set admits
/// is deployed and really created in EventBridge Scheduler.
///
/// The rows differ along what the rule generalises over: which type and which property carry the
/// value, how deep in the declaration it sits (a property of the resource itself, a member two
/// structures down), how the rejected value differs from one the set admits (a name the set does
/// not carry at all, a spelling that differs only in case), and every value each set admits —
/// including the ones the report leading here did not cite.
#[tokio::test]
async fn a_scheduler_value_outside_its_schemas_enum_rolls_the_stack_back() {
    // The sets, spelled out here rather than imported, so a wrong constant in the
    // implementation cannot make this suite pass. Source: that service's own
    // `ScheduleGroupState` and `AssignPublicIp` (`smithy_query(query="shape",
    // shape="ScheduleGroupState,AssignPublicIp")` of the `scheduler` model).
    const GROUP_STATES: &[&str] = &["ACTIVE", "DELETING"];
    const ASSIGN_PUBLIC_IP: &[&str] = &["ENABLED", "DISABLED"];

    // (case, the stack, the group's own name, the template, the (logical id, rejected value,
    // set, pointer) the validation owes — `None` for a declaration that deploys).
    struct Row {
        case: &'static str,
        stack: &'static str,
        group: &'static str,
        template: String,
        refused: Option<(&'static str, &'static str, &'static [&'static str], String)>,
    }

    let ecs_schedule = |assign: &str| {
        schedule_template(
            "enum-launcher",
            json!({
                "TaskDefinitionArn": TASK_DEFINITION,
                "LaunchType": "FARGATE",
                "NetworkConfiguration": {
                    "AwsvpcConfiguration": {
                        "Subnets": [{"Ref": "TaskSubnet"}],
                        "AssignPublicIp": assign,
                    },
                },
            }),
        )
    };
    let assign_public_ip_pointer =
        "/Resources/Launcher/Properties/Target/EcsParameters/NetworkConfiguration\
         /AwsvpcConfiguration/AssignPublicIp"
            .to_string();

    let rows = vec![
        Row {
            case: "a group state the schema does not state at all",
            stack: "scheduler-enum-group-unknown",
            group: "enum-group-unknown",
            template: group_template(json!({"Name": "enum-group-unknown", "State": "PAUSED"})),
            refused: Some((
                "Pool",
                "PAUSED",
                GROUP_STATES,
                "/Resources/Pool/Properties/State".to_string(),
            )),
        },
        Row {
            case: "a group state differing from one it states only in case",
            stack: "scheduler-enum-group-lowercase",
            group: "enum-group-lowercase",
            template: group_template(json!({"Name": "enum-group-lowercase", "State": "active"})),
            refused: Some((
                "Pool",
                "active",
                GROUP_STATES,
                "/Resources/Pool/Properties/State".to_string(),
            )),
        },
        Row {
            case: "the first group state the schema states",
            stack: "scheduler-enum-group-active",
            group: "enum-group-active",
            template: group_template(json!({"Name": "enum-group-active", "State": "ACTIVE"})),
            refused: None,
        },
        Row {
            case: "the second group state the schema states, which the report did not cite",
            stack: "scheduler-enum-group-deleting",
            group: "enum-group-deleting",
            template: group_template(json!({"Name": "enum-group-deleting", "State": "DELETING"})),
            refused: None,
        },
        Row {
            case: "a group stating no state at all, which carries no value to judge",
            stack: "scheduler-enum-group-stateless",
            group: "enum-group-stateless",
            template: group_template(json!({"Name": "enum-group-stateless"})),
            refused: None,
        },
        Row {
            case: "a public-address setting differing from one the schema states only in case",
            stack: "scheduler-enum-assign-lowercase",
            group: DEFAULT_GROUP,
            template: ecs_schedule("enabled"),
            refused: Some((
                "Launcher",
                "enabled",
                ASSIGN_PUBLIC_IP,
                assign_public_ip_pointer.clone(),
            )),
        },
        Row {
            case: "a public-address setting the schema does not state at all",
            stack: "scheduler-enum-assign-unknown",
            group: DEFAULT_GROUP,
            template: ecs_schedule("PUBLIC"),
            refused: Some((
                "Launcher",
                "PUBLIC",
                ASSIGN_PUBLIC_IP,
                assign_public_ip_pointer,
            )),
        },
    ];

    for row in rows {
        let case = row.case;
        let router = build_router();
        let expected_status = match row.refused {
            Some(_) => status::ROLLBACK_COMPLETE,
            None => status::CREATE_COMPLETE,
        };
        deployed(&router, case, row.stack, &row.template, expected_status).await;

        let results = validation_results(&router, case, row.stack).await;
        let expected: Vec<(String, String, String, String, String, String)> = row
            .refused
            .as_ref()
            .map(|(logical_id, rejected, values, path)| {
                vec![(
                    (*logical_id).to_string(),
                    PROPERTY_VALIDATION.to_string(),
                    FAILED.to_string(),
                    FAIL.to_string(),
                    not_a_valid_enum_value(rejected, values),
                    path.clone(),
                )]
            })
            .unwrap_or_default();
        assert_eq!(
            results, expected,
            "case {case:?}: expected the validation results {expected:?}, got {results:?}"
        );

        let declared = ["Pool", "Launcher", "LaunchRole", "TaskVpc", "TaskSubnet"];
        let events = resource_events(&router, case, row.stack, &declared).await;
        match row.refused {
            Some(_) => {
                assert_eq!(
                    events, 0,
                    "case {case:?}: a refusal before provisioning must record no resource \
                     event, got {events} of them"
                );
                // ...and nothing was created: the group the template named is one that
                // service holds none of. (The refused schedule rows name the built-in
                // default group, which exists either way, so only the group rows assert it.)
                if row.group != DEFAULT_GROUP {
                    let held = read_group(&router, case, row.group).await;
                    assert_eq!(
                        held, None,
                        "case {case:?}: nothing is created by a refused operation, so \
                         EventBridge Scheduler must hold no group {:?}, got {held:?}",
                        row.group
                    );
                }
            }
            None => {
                assert!(
                    events > 0,
                    "case {case:?}: a deployed declaration must record resource events, got \
                     {events}"
                );
                let held = read_group(&router, case, row.group)
                    .await
                    .unwrap_or_else(|| panic!("case {case:?}: no group {:?}", row.group));
                assert_eq!(
                    held.get("State").and_then(Value::as_str),
                    Some("ACTIVE"),
                    "case {case:?}: a created group is ACTIVE whatever the template stated, \
                     got {held}"
                );
            }
        }
    }
}

/// RULE 3, half one: a read-only property a template states is ignored, and what the stack
/// publishes for it is the group's own value.
///
/// The rows differ along what the rule generalises over: WHICH value the template states for the
/// read-only `State` (one the group is never in on creation, the one it really is in, and none
/// at all) — the group is ACTIVE and every reader reports ACTIVE in each case.
#[tokio::test]
async fn a_templated_read_only_group_state_is_ignored_and_the_group_reports_its_own() {
    // (case, the stack, the group, the properties declared)
    let rows: &[(&str, &str, &str, Value)] = &[
        (
            "a group declared in the state a deletion puts it in",
            "scheduler-readonly-deleting",
            "readonly-deleting",
            json!({
                "Name": "readonly-deleting",
                "State": "DELETING",
                "Tags": [{"Key": "owner", "Value": "orders"}],
            }),
        ),
        (
            "a group declared in the state it really is in",
            "scheduler-readonly-active",
            "readonly-active",
            json!({"Name": "readonly-active", "State": "ACTIVE"}),
        ),
        (
            "a group declaring no state at all",
            "scheduler-readonly-silent",
            "readonly-silent",
            json!({"Name": "readonly-silent"}),
        ),
    ];

    for (case, stack, group, properties) in rows {
        let router = build_router();
        let described = deployed(
            &router,
            case,
            stack,
            &group_template(properties.clone()),
            status::CREATE_COMPLETE,
        )
        .await;
        let outputs = outputs_of(&described);
        let held = read_group(&router, case, group)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: EventBridge Scheduler holds no {group}"));
        let service_arn = held
            .get("Arn")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();

        assert_eq!(
            held.get("State").and_then(Value::as_str),
            Some("ACTIVE"),
            "case {case:?}: the group a stack creates is ACTIVE, got {held}"
        );
        assert_eq!(
            outputs.get("PoolRef").map(String::as_str),
            Some(*group),
            "case {case:?}: Ref returns the group name, got {outputs:?}"
        );
        assert_eq!(
            outputs.get("PoolArn").map(String::as_str),
            Some(service_arn.as_str()),
            "case {case:?}: the Arn attribute is the one that service minted, got {outputs:?}"
        );
        assert_eq!(
            outputs.get("PoolState").map(String::as_str),
            Some("ACTIVE"),
            "case {case:?}: the read-only State attribute is the group's own, never the \
             template's literal, got {outputs:?}"
        );
    }
}

/// The instant the rows below state for a read-only date: a value nothing of the deployment may
/// report, since both dates of a group are the owning service's own.
const TEMPLATED_INSTANT: &str = "2020-01-01T00:00:00Z";

/// How far apart two readings of ONE instant may be: an attribute publishes an instant as text
/// whose fraction is rounded, so the published value is compared against the number the owning
/// service answered at the width that rounding keeps.
const INSTANT_TOLERANCE_SECONDS: f64 = 0.002;

/// The instants a declaration states for the group's two read-only dates, in the order the type
/// publishes them — empty for a declaration that states neither.
fn stated_dates(properties: &Value) -> Vec<String> {
    ["CreationDate", "LastModificationDate"]
        .iter()
        .filter_map(|member| {
            properties
                .get(*member)
                .and_then(Value::as_str)
                .map(ToString::to_string)
        })
        .collect()
}

/// One timestamp a `GetScheduleGroup` answer carries, in seconds since the epoch: a `@timestamp`
/// member travels on a JSON protocol as a number.
fn wire_instant(case: &str, group: &Value, member: &str) -> f64 {
    group
        .get(member)
        .and_then(Value::as_f64)
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected GetScheduleGroup to answer a {member}, got {group}")
        })
}

/// The instant an ISO-8601 date-time text denotes, in seconds since the epoch.
fn instant_seconds(case: &str, text: &str) -> f64 {
    aws_smithy_types::DateTime::from_str(text, aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_else(|error| {
            panic!("case {case:?}: expected {text:?} to be an ISO-8601 instant, got {error}")
        })
        .as_secs_f64()
}

/// Deploy `template` as `stack` through a CREATING change set — planned, asserted planned, then
/// executed — and assert the stack settles `CREATE_COMPLETE`, answering the settled
/// `DescribeStacks` body. The second path a stack is created by: the providers run when the
/// change set is EXECUTED rather than when the call is answered.
async fn deployed_through_a_change_set(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    template: &str,
) -> String {
    let mut members = vec![
        member("StackName", stack),
        member("ChangeSetName", "initial"),
        member("ChangeSetType", "CREATE"),
        member("TemplateBody", template),
    ];
    members.extend(capabilities());
    let (code, created) = call(router, "CreateChangeSet", &members).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateChangeSet must answer 200, got {code} {created}"
    );
    let change_set_id = xml_text(&created, "Id").unwrap_or_default();
    let planned = settled_change_set(router, case, &change_set_id).await;
    assert_eq!(
        xml_text(&planned, "Status").as_deref(),
        Some(change_set_status::CREATE_COMPLETE),
        "case {case:?}: the change set must be planned, got {planned}"
    );
    let (code, executed) = call(
        router,
        "ExecuteChangeSet",
        &[member("ChangeSetName", &change_set_id)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: ExecuteChangeSet must answer 200, got {code} {executed}"
    );
    let described = settled_stack(case, router, REGION, stack).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {case:?}: expected the stack to settle CREATE_COMPLETE, got {settled:?} \
         ({described})"
    );
    described
}

/// RULE 3, half three: the group's read-only DATES are no input either — a declaration that
/// states one still DEPLOYS, the group is really created, and the instants every reader of the
/// resource reports are the ones the owning service stamped the group with rather than the
/// literal the template carried.
///
/// The rows differ along what the rule generalises over: WHICH read-only property the
/// declaration states (the creation date, the modification date, all four at once, none at all),
/// how many of them it states, what it states them to (an instant in the past, one in the future
/// at millisecond precision, an ARN of another group, a state a fresh group is never in), what
/// else the declaration carries beside them (tags), and which path the stack is created by
/// (`CreateStack`, or a creating change set executed afterwards) — a read-only property is
/// ignored the same way on both.
#[tokio::test]
async fn a_templated_read_only_group_date_is_ignored_and_the_group_reports_its_own() {
    /// Which path the row's stack is created by.
    #[derive(Clone, Copy, Debug)]
    enum Path {
        /// `CreateStack`, which provisions the declaration the call carried.
        OneCall,
        /// `CreateChangeSet(ChangeSetType=CREATE)` planned, then `ExecuteChangeSet`.
        ChangeSet,
    }

    struct Row {
        case: &'static str,
        stack: &'static str,
        group: &'static str,
        properties: Value,
        path: Path,
    }

    let rows = vec![
        Row {
            case: "the creation date alone, deployed in one call",
            stack: "scheduler-readonly-created",
            group: "readonly-created",
            properties: json!({
                "Name": "readonly-created",
                "CreationDate": TEMPLATED_INSTANT,
            }),
            path: Path::OneCall,
        },
        Row {
            case: "the modification date beside tags, deployed through a creating change set",
            stack: "scheduler-readonly-modified",
            group: "readonly-modified",
            properties: json!({
                "Name": "readonly-modified",
                "Tags": [{"Key": "owner", "Value": "orders"}],
                "LastModificationDate": TEMPLATED_INSTANT,
            }),
            path: Path::ChangeSet,
        },
        Row {
            case: "every read-only property at once, as a template round-tripped out of a read \
                   carries them",
            stack: "scheduler-readonly-roundtripped",
            group: "readonly-roundtripped",
            properties: json!({
                "Name": "readonly-roundtripped",
                "Arn": "arn:aws:scheduler:us-east-1:000000000000:schedule-group/another-group",
                "State": "DELETING",
                "CreationDate": TEMPLATED_INSTANT,
                "LastModificationDate": TEMPLATED_INSTANT,
            }),
            path: Path::OneCall,
        },
        Row {
            case: "a creation date in the future, stated at millisecond precision",
            stack: "scheduler-readonly-future",
            group: "readonly-future",
            properties: json!({
                "Name": "readonly-future",
                "CreationDate": "2035-06-30T12:34:56.789Z",
            }),
            path: Path::ChangeSet,
        },
        Row {
            case: "a declaration stating no read-only property at all",
            stack: "scheduler-readonly-dateless",
            group: "readonly-dateless",
            properties: json!({"Name": "readonly-dateless"}),
            path: Path::OneCall,
        },
    ];

    for row in rows {
        let case = row.case;
        let router = build_router();
        let template = group_template(row.properties.clone());
        let described = match row.path {
            Path::OneCall => {
                deployed(&router, case, row.stack, &template, status::CREATE_COMPLETE).await
            }
            Path::ChangeSet => {
                deployed_through_a_change_set(&router, case, row.stack, &template).await
            }
        };

        // The resource really is the group, published under the name the declaration asked for.
        let physical = physical_resource_id(&router, case, row.stack, "Pool").await;
        assert_eq!(
            physical, row.group,
            "case {case:?}: the physical id of a schedule group is its name, got {physical:?}"
        );

        let held = read_group(&router, case, row.group)
            .await
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: EventBridge Scheduler must hold the group {:?}",
                    row.group
                )
            });
        assert_eq!(
            held.get("State").and_then(Value::as_str),
            Some("ACTIVE"),
            "case {case:?}: the group a stack creates is ACTIVE whatever the template stated, \
             got {held}"
        );
        let arn = held
            .get("Arn")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let minted = format!(":schedule-group/{}", row.group);
        assert!(
            arn.ends_with(&minted),
            "case {case:?}: expected the group's own ARN to end {minted:?}, got {arn:?} ({held})"
        );

        let created_at = wire_instant(case, &held, "CreationDate");
        let modified_at = wire_instant(case, &held, "LastModificationDate");
        assert!(
            (created_at - modified_at).abs() <= INSTANT_TOLERANCE_SECONDS,
            "case {case:?}: a group nothing has changed since its create carries one instant \
             twice, got {created_at} and {modified_at} ({held})"
        );
        // ...and neither of them is an instant the declaration stated, whichever of the two the
        // declaration stated it for.
        for stated in stated_dates(&row.properties) {
            let literal = instant_seconds(case, &stated);
            for (property, reported) in [
                ("CreationDate", created_at),
                ("LastModificationDate", modified_at),
            ] {
                assert!(
                    (reported - literal).abs() > INSTANT_TOLERANCE_SECONDS,
                    "case {case:?}: expected the group's own {property} rather than the \
                     templated {stated:?} ({literal}), got {reported} ({held})"
                );
            }
        }

        // Every reader of the resource publishes those same values: the stack's outputs read
        // each of the four read-only properties through `Fn::GetAtt`.
        let outputs = outputs_of(&described);
        assert_eq!(
            outputs.get("PoolRef").map(String::as_str),
            Some(row.group),
            "case {case:?}: Ref returns the group name, got {outputs:?}"
        );
        assert_eq!(
            outputs.get("PoolArn").map(String::as_str),
            Some(arn.as_str()),
            "case {case:?}: the Arn attribute is the one that service minted, never the \
             template's literal, got {outputs:?}"
        );
        assert_eq!(
            outputs.get("PoolState").map(String::as_str),
            Some("ACTIVE"),
            "case {case:?}: the State attribute is the group's own, got {outputs:?}"
        );
        for (output, reported, property) in [
            ("PoolCreated", created_at, "CreationDate"),
            ("PoolModified", modified_at, "LastModificationDate"),
        ] {
            let published = outputs.get(output).cloned().unwrap_or_default();
            let published_at = instant_seconds(case, &published);
            assert!(
                (published_at - reported).abs() <= INSTANT_TOLERANCE_SECONDS,
                "case {case:?}: expected the published {property} to denote the group's own \
                 instant {reported}, got {published:?} ({published_at}) in {outputs:?}"
            );
        }
    }
}

/// The change set `ChangeSetName` names, polled until it rests in a terminal status.
async fn settled_change_set(router: &MultiServiceRouter, case: &str, change_set: &str) -> String {
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (code, described) = call(
            router,
            "DescribeChangeSet",
            &[member("ChangeSetName", change_set)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeChangeSet must answer 200, got {code} {described}"
        );
        let reported = xml_text(&described, "Status").unwrap_or_default();
        if reported != change_set_status::CREATE_PENDING
            && reported != change_set_status::CREATE_IN_PROGRESS
        {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {change_set} to rest in a terminal status within \
             {TERMINAL_DEADLINE:?}, last read {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE 3, half two: an update whose whole diff is a read-only property is planned as an
/// in-place `Modify` that recreates nothing and applied as a no-op — the stack completes and
/// the group is left exactly as it was, every value it carries included.
#[tokio::test]
async fn an_update_confined_to_the_read_only_group_state_completes_as_a_no_op() {
    let case = "a change set that changes only the read-only State";
    let router = build_router();
    let stack = "scheduler-readonly-update";
    let group = "readonly-update";

    let described = deployed(
        &router,
        case,
        stack,
        &group_template(json!({"Name": group, "State": "ACTIVE"})),
        status::CREATE_COMPLETE,
    )
    .await;
    let before = read_group(&router, case, group)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: EventBridge Scheduler holds no {group}"));
    assert_eq!(
        outputs_of(&described).get("PoolState").map(String::as_str),
        Some("ACTIVE"),
        "case {case:?}: the created group publishes its own state"
    );

    let mut members = vec![
        member("StackName", stack),
        member("ChangeSetName", "claim-deleting"),
        member("ChangeSetType", "UPDATE"),
        member(
            "TemplateBody",
            &group_template(json!({"Name": group, "State": "DELETING"})),
        ),
    ];
    members.extend(capabilities());
    let (code, created) = call(&router, "CreateChangeSet", &members).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateChangeSet must answer 200, got {code} {created}"
    );
    let change_set_id = xml_text(&created, "Id").unwrap_or_default();

    let planned = settled_change_set(&router, case, &change_set_id).await;
    assert_eq!(
        xml_text(&planned, "Status").as_deref(),
        Some(change_set_status::CREATE_COMPLETE),
        "case {case:?}: a diff confined to a read-only property is still a diff, so the change \
         set is planned, got {planned}"
    );
    // One change: the group modified in place, recreating nothing.
    let changes = xml_blocks(&planned, "ResourceChange");
    assert_eq!(
        changes.len(),
        1,
        "case {case:?}: expected exactly one planned change, got {planned}"
    );
    let change = &changes[0];
    assert_eq!(
        (
            xml_text(change, "Action").as_deref(),
            xml_text(change, "LogicalResourceId").as_deref(),
            xml_text(change, "Replacement").as_deref(),
        ),
        (Some("Modify"), Some("Pool"), Some("False")),
        "case {case:?}: expected an in-place Modify of the group, got {planned}"
    );
    let details: Vec<(String, String, String)> = xml_blocks(change, "Details")
        .first()
        .map(|details| {
            xml_blocks(details, "member")
                .iter()
                .map(|detail| {
                    (
                        xml_text(detail, "Attribute").unwrap_or_default(),
                        xml_text(detail, "Name").unwrap_or_default(),
                        xml_text(detail, "RequiresRecreation").unwrap_or_default(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        details,
        vec![(
            "Properties".to_string(),
            "State".to_string(),
            "Never".to_string()
        )],
        "case {case:?}: a read-only property recreates nothing, got {planned}"
    );

    let (code, executed) = call(
        &router,
        "ExecuteChangeSet",
        &[member("ChangeSetName", &change_set_id)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: ExecuteChangeSet must answer 200, got {code} {executed}"
    );
    let settled = settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        settled,
        status::UPDATE_COMPLETE,
        "case {case:?}: a change confined to a read-only property is a no-op the stack \
         completes, got {settled:?}"
    );

    // Nothing was asked of EventBridge Scheduler about the group: every value it carries is
    // the one the create left on it.
    let after = read_group(&router, case, group)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: EventBridge Scheduler holds no {group}"));
    assert_eq!(
        after, before,
        "case {case:?}: expected the group to be untouched by the update, got {after} (was \
         {before})"
    );
    let described = settled_stack(case, &router, REGION, stack).await;
    assert_eq!(
        outputs_of(&described).get("PoolState").map(String::as_str),
        Some("ACTIVE"),
        "case {case:?}: the output still reports the group's own state ({described})"
    );
}
