// SPDX-License-Identifier: CC0-1.0

//! Whether the caller may HAND Amazon ECS the IAM role a service lets it call a load balancer
//! with — driven end to end over the real wire path (an `awsJson1_1` request through the
//! multi-service router into the mounted service), so what is asserted is what a client holding
//! those credentials sees, and the answer is one the call PRODUCES rather than one it never
//! reaches.
//!
//! THE RULE UNDER TEST: a request that names an IAM role for Amazon ECS to act under hands that
//! role over, which is its own IAM action (`iam:PassRole`) granted on the role being handed
//! over, so a caller whose policies allow this service's own action but not that one is refused
//! `AccessDeniedException` naming the principal, `iam:PassRole` and that role's ARN, and nothing
//! it asked for is created. The decision is taken before anything the request names is resolved,
//! so a refused call is answered whatever else is wrong with it.
//!
//! `CreateService$role` is the member this suite drives it through — "The name or full Amazon
//! Resource Name (ARN) of the IAM role that allows Amazon ECS to make calls to your load
//! balancer on your behalf"
//! (`smithy_query(query="doc",shape="CreateServiceRequest",member="role")`) — which is the one
//! role a service hands over for its own `loadBalancers` bindings; the roles its task-definition
//! revision declares are the sibling suite's
//! ([`crate::request_context_authorization`]).
//!
//! The rows span what the rule generalises over: whether a pass grant is in force at all, the
//! role it names, the service it is narrowed to, and the form the request spells the role in (a
//! bare name and a full ARN, both of which that member accepts) — and the last test crosses it
//! with the binding's own validation, which the hand-over is decided AHEAD of.
//!
//! The role, its inline policy and the session are made the way a client makes them, through the
//! harness [`crate::mutating_request_authorization`] keeps for this service's authorization
//! decision, and the target group the service binds is created through the Elastic Load
//! Balancing v2 API on the same engine ([`crate::load_balancer_target_groups`]), so nothing here
//! is written into a store by hand.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{ok, ACCOUNT};
use crate::load_balancer_target_groups::{create_target_group, register_definition, service_exists};
use crate::mutating_request_authorization::{
    assumed_role, ecs_as, error_code, Session, ACCESS_DENIED, DENIED_STATUS,
};
use crate::request_context_authorization::default_deny;

/// The status a served call answers.
const OK: u16 = 200;

/// The error this service models for a request whose parameters it will not serve, which is
/// what a binding Amazon ECS could not validate earns — the refusal the hand-over is decided
/// ahead of.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The cluster every service below is created in.
const CLUSTER: &str = "lbrolecluster";

/// The family every service below runs: one container, `web`, publishing port 80, in the
/// `bridge` network mode — the mode whose tasks are registered as the container INSTANCE that
/// runs them, which is what a role handed over for a load balancer registers.
const FAMILY: &str = "lbrolefamily";

/// The one container that family declares.
const CONTAINER: &str = "web";

/// The port it declares.
const PORT: i64 = 80;

/// The service principal Amazon ECS calls a load balancer AS, which is the value
/// `iam:PassedToService` carries for a role handed over for one: the role is handed to Amazon
/// ECS itself rather than to the principal it assumes a task's own roles as.
const ECS_SERVICE: &str = "ecs.amazonaws.com";

/// The principal a role a TASK runs under is handed to, which a grant narrowed to it does not
/// cover the hand-over under test.
const ECS_TASKS: &str = "ecs-tasks.amazonaws.com";

/// The IAM action that hands one of the caller's roles to a service.
const PASS_ROLE: &str = "iam:PassRole";

/// A router carrying this service beside the three stores this rule reads across — IAM, which
/// holds the policies in force on the caller and on the role it hands over; STS, which holds the
/// session a credential speaks for; and Elastic Load Balancing v2, which owns the target group a
/// binding names — over ONE shared engine, mounted the way the production router mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    // The load balancer this suite's target groups are reached through is created in the subnets
    // the harness puts in the account's Amazon VPC records.
    crate::ecs_wire::seed_awsvpc_subnets(&engine);
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(engine),
    );
    router
}

/// The ARN of an IAM role of this account, as that service mints one.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{name}")
}

/// A policy document carrying `statements`.
fn document(statements: Vec<Value>) -> String {
    json!({ "Version": "2012-10-17", "Statement": statements }).to_string()
}

/// Create the role a service hands Amazon ECS, carrying `document` as its inline policy, with a
/// trust policy naming the service principal it is handed to — through IAM's own API.
async fn passed_role(
    router: &MultiServiceRouter,
    name: &str,
    policy: Option<&str>,
    case: &str,
) -> String {
    let trust = document(vec![json!({
        "Effect": "Allow",
        "Principal": { "Service": ECS_SERVICE },
        "Action": "sts:AssumeRole",
    })]);
    crate::ecs_wire::iam(
        router,
        "CreateRole",
        &[
            ("RoleName", name.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
        case,
    )
    .await;
    if let Some(policy) = policy {
        crate::ecs_wire::iam(
            router,
            "PutRolePolicy",
            &[
                ("RoleName", name.to_string()),
                ("PolicyName", "inline".to_string()),
                ("PolicyDocument", policy.to_string()),
            ],
            case,
        )
        .await;
    }
    role_arn(name)
}

/// The policy an Amazon ECS load-balancer role carries: the actions the registration it is
/// handed over for performs on the target group, which are the Elastic Load Balancing v2
/// service's own.
fn load_balancer_policy() -> String {
    document(vec![json!({
        "Effect": "Allow",
        "Action": "elasticloadbalancing:*",
        "Resource": "*",
    })])
}

/// A session allowed every Amazon ECS action, carrying `pass` as its pass statement when one is
/// given — the caller every row below calls as.
async fn caller(
    router: &MultiServiceRouter,
    role_name: &str,
    pass: Option<Value>,
    case: &str,
) -> Session {
    let mut statements = vec![json!({
        "Effect": "Allow",
        "Action": "ecs:*",
        "Resource": "*",
    })];
    if let Some(pass) = pass {
        statements.push(pass);
    }
    assumed_role(router, role_name, Some(&document(statements)), case).await
}

/// The `CreateService` request `name` is created by: one binding onto `target_group`, handed the
/// role `role` as the request spells it.
fn create(name: &str, target_group: &str, role: &str) -> Value {
    json!({
        "cluster": CLUSTER,
        "serviceName": name,
        "taskDefinition": FAMILY,
        "desiredCount": 0,
        "role": role,
        "loadBalancers": [{
            "targetGroupArn": target_group,
            "containerName": CONTAINER,
            "containerPort": PORT,
        }],
    })
}

/// The cluster, the revision and one `instance` target group a load balancer forwards to — the
/// group a `bridge` service may bind.
async fn fixture(group_name: &str) -> (MultiServiceRouter, String) {
    let case = "the fixture every row binds";
    let router = emulator();
    ok(
        &router,
        "CreateCluster",
        json!({ "clusterName": CLUSTER }),
        case,
    )
    .await;
    register_definition(&router, FAMILY, "bridge", case).await;
    let group = create_target_group(&router, group_name, "instance", case).await;
    (router, group)
}

/// One row of the pass-grant table: the statement the caller carries beside its Amazon ECS
/// grant, built from the ARN of the role the create hands over, and whether the create it makes
/// is served.
struct PassRow {
    case: &'static str,
    /// The IAM role the row's caller assumes, one per row so no row's answer depends on
    /// another's.
    caller_role: &'static str,
    /// The service the row creates, one per row for the same reason.
    service: &'static str,
    /// The pass statement — `None` for a caller granted no pass at all.
    pass: fn(&str) -> Option<Value>,
    served: bool,
}

/// RULE: handing Amazon ECS the role it calls a load balancer with needs `iam:PassRole` on that
/// role, so a caller allowed every Amazon ECS action and not that one is refused — naming the
/// principal, the hand-over and the role — and no service is created.
#[tokio::test]
async fn a_service_hands_over_the_load_balancer_role_it_names() {
    let rows: &[PassRow] = &[
        PassRow {
            case: "no pass grant at all",
            caller_role: "ecs-lbrole-nopass",
            service: "lbrolenopass",
            pass: |_| None,
            served: false,
        },
        PassRow {
            case: "a pass grant naming the role",
            caller_role: "ecs-lbrole-pass",
            service: "lbrolepass",
            pass: |role| Some(json!({ "Effect": "Allow", "Action": PASS_ROLE, "Resource": role })),
            served: true,
        },
        PassRow {
            case: "a pass grant narrowed to the service the role is handed to",
            caller_role: "ecs-lbrole-pass-service",
            service: "lbrolepassservice",
            pass: |role| {
                Some(json!({
                    "Effect": "Allow",
                    "Action": PASS_ROLE,
                    "Resource": role,
                    "Condition": { "StringEquals": { "iam:PassedToService": ECS_SERVICE } },
                }))
            },
            served: true,
        },
        PassRow {
            case: "a pass grant narrowed to the principal a task's own roles go to",
            caller_role: "ecs-lbrole-pass-tasks",
            service: "lbrolepasstasks",
            pass: |role| {
                Some(json!({
                    "Effect": "Allow",
                    "Action": PASS_ROLE,
                    "Resource": role,
                    "Condition": { "StringEquals": { "iam:PassedToService": ECS_TASKS } },
                }))
            },
            served: false,
        },
        PassRow {
            case: "a pass grant naming another role entirely",
            caller_role: "ecs-lbrole-pass-elsewhere",
            service: "lbrolepasselsewhere",
            pass: |_| {
                Some(json!({
                    "Effect": "Allow",
                    "Action": PASS_ROLE,
                    "Resource": role_arn("someOtherRole"),
                }))
            },
            served: false,
        },
    ];

    let (router, group) = fixture("lbrole-group").await;
    let handed = passed_role(
        &router,
        "ecsLoadBalancerRole",
        Some(&load_balancer_policy()),
        "the role every row hands over",
    )
    .await;

    for row in rows {
        let case = row.case;
        let session = caller(&router, row.caller_role, (row.pass)(&handed), case).await;
        let (status, answered) = ecs_as(
            &router,
            &session.access_key_id,
            "CreateService",
            create(row.service, &group, &handed),
        )
        .await;
        if row.served {
            assert_eq!(
                status, OK,
                "case {case:?}: expected the create whose hand-over IAM allows to be served, got \
                 {status} with {answered}"
            );
            assert_eq!(
                answered["service"]["roleArn"].as_str(),
                Some(handed.as_str()),
                "case {case:?}: expected the created service to report the role it was handed, \
                 got {answered}"
            );
        } else {
            assert_eq!(
                status, DENIED_STATUS,
                "case {case:?}: expected the create whose hand-over IAM withholds to be refused, \
                 got {status} with {answered}"
            );
            assert_eq!(
                error_code(&answered),
                ACCESS_DENIED,
                "case {case:?}: expected {ACCESS_DENIED}, got {answered}"
            );
            assert_eq!(
                answered["message"].as_str().unwrap_or_default(),
                default_deny(&session.session_arn, PASS_ROLE, &handed),
                "case {case:?}: expected the refusal to name the hand-over and the role, got \
                 {answered}"
            );
        }
        // What the account HOLDS decides it: a refused create wrote no service, and a served
        // one wrote exactly the service it named.
        let holds = service_exists(&router, CLUSTER, row.service, case).await;
        assert_eq!(
            holds, row.served,
            "case {case:?}: expected the cluster to hold the service: {}, got {holds}",
            row.served
        );
    }
}

/// One row of the other-members table: the member of the same request that names a role Amazon
/// ECS acts under, the role it names, and the request that carries it.
struct MemberRow {
    case: &'static str,
    /// The role this member hands over, one per row so the refusal names the row's own role.
    role_name: &'static str,
    /// The service the row's refused create names, one per row.
    service: &'static str,
    /// The request that carries the member, built from the service name, the target group and
    /// the ARN of the role the member names.
    request: fn(&str, &str, &str) -> Value,
}

/// RULE, the member half: EVERY role a request names for Amazon ECS to act under is handed over,
/// not only the one `CreateService$role` carries — the role its blue/green configuration lets
/// Amazon ECS shift traffic with and the role its deployment lifecycle hook lets Amazon ECS
/// invoke a function with are Amazon ECS's to act under too, so each needs `iam:PassRole` on the
/// role it names and the refusal names THAT role.
#[tokio::test]
async fn a_service_hands_over_every_role_its_deployment_settings_name() {
    let rows: &[MemberRow] = &[
        MemberRow {
            case: "the traffic-shift role a blue/green binding names",
            role_name: "ecsTrafficShiftRole",
            service: "lbroleshift",
            request: |service, group, role| {
                json!({
                    "cluster": CLUSTER,
                    "serviceName": service,
                    "taskDefinition": FAMILY,
                    "desiredCount": 0,
                    "loadBalancers": [{
                        "targetGroupArn": group,
                        "containerName": CONTAINER,
                        "containerPort": PORT,
                        "advancedConfiguration": {
                            "alternateTargetGroupArn": group,
                            "productionListenerRule": group,
                            "roleArn": role,
                        },
                    }],
                })
            },
        },
        MemberRow {
            case: "the role a deployment lifecycle hook runs under",
            role_name: "ecsLifecycleHookRole",
            service: "lbrolehook",
            request: |service, group, role| {
                json!({
                    "cluster": CLUSTER,
                    "serviceName": service,
                    "taskDefinition": FAMILY,
                    "desiredCount": 0,
                    "loadBalancers": [{
                        "targetGroupArn": group,
                        "containerName": CONTAINER,
                        "containerPort": PORT,
                    }],
                    "deploymentConfiguration": {
                        "lifecycleHooks": [{
                            "targetType": "AWS_LAMBDA",
                            "hookTargetArn": format!(
                                "arn:aws:lambda:us-west-2:{ACCOUNT}:function:ecs-hook"
                            ),
                            "roleArn": role,
                            "lifecycleStages": ["PRE_SCALE_UP"],
                        }],
                    },
                })
            },
        },
    ];

    let (router, group) = fixture("lbrole-member-group").await;
    let without = caller(&router, "ecs-lbmember-nopass", None, "no pass grant").await;

    for row in rows {
        let case = row.case;
        let handed = passed_role(&router, row.role_name, None, case).await;
        let (status, answered) = ecs_as(
            &router,
            &without.access_key_id,
            "CreateService",
            (row.request)(row.service, &group, &handed),
        )
        .await;
        assert_eq!(
            status, DENIED_STATUS,
            "case {case:?}: expected the create to be refused for the role the member names, got \
             {status} with {answered}"
        );
        assert_eq!(
            error_code(&answered),
            ACCESS_DENIED,
            "case {case:?}: expected {ACCESS_DENIED}, got {answered}"
        );
        assert_eq!(
            answered["message"].as_str().unwrap_or_default(),
            default_deny(&without.session_arn, PASS_ROLE, &handed),
            "case {case:?}: expected the refusal to name the role THIS member hands over, got \
             {answered}"
        );
        assert!(
            !service_exists(&router, CLUSTER, row.service, case).await,
            "case {case:?}: expected the refused create to have written no service"
        );
        // And the grant on that role is what decides it: with `iam:PassRole` on the role the
        // member names, the call is no longer refused the hand-over, whatever the settings
        // themselves then earn.
        let with = caller(
            &router,
            &format!("ecs-lbmember-pass-{}", row.service),
            Some(json!({ "Effect": "Allow", "Action": PASS_ROLE, "Resource": handed })),
            case,
        )
        .await;
        let (_, answered) = ecs_as(
            &router,
            &with.access_key_id,
            "CreateService",
            (row.request)(&format!("{}ok", row.service), &group, &handed),
        )
        .await;
        assert_ne!(
            answered["message"].as_str().unwrap_or_default(),
            default_deny(&with.session_arn, PASS_ROLE, &handed),
            "case {case:?}: expected the hand-over the grant covers not to be refused, got \
             {answered}"
        );
    }
}

/// One row of the reference table: how the request spells the role it hands over.
type ReferenceRow = (&'static str, fn(&str, &str) -> String, &'static str, &'static str);

/// RULE, the resource half: the hand-over is judged on the ARN of the role, whichever of the
/// forms that member accepts the request spells it in — "the name or full Amazon Resource Name
/// (ARN) of the IAM role" — so the refusal names that ARN and a grant written on it covers
/// both spellings.
#[tokio::test]
async fn the_hand_over_is_judged_on_the_roles_arn_however_the_request_spells_it() {
    // (case, how the request spells the role, the service the refused create names, the service
    // the served one names)
    let rows: &[ReferenceRow] = &[
        (
            "a bare role name",
            |name, _| name.to_string(),
            "lbrolebyname",
            "lbrolebynameok",
        ),
        (
            "the role's full ARN",
            |_, arn| arn.to_string(),
            "lbrolebyarn",
            "lbrolebyarnok",
        ),
    ];

    let (router, group) = fixture("lbrole-form-group").await;
    let role_name = "ecsLoadBalancerRoleForm";
    let handed = passed_role(
        &router,
        role_name,
        Some(&load_balancer_policy()),
        "the role every row hands over",
    )
    .await;
    let without = caller(&router, "ecs-lbform-nopass", None, "no pass grant").await;
    let with = caller(
        &router,
        "ecs-lbform-pass",
        Some(json!({ "Effect": "Allow", "Action": PASS_ROLE, "Resource": handed })),
        "a pass grant on the role's ARN",
    )
    .await;

    for (case, spelling, refused_service, served_service) in rows {
        let reference = spelling(role_name, &handed);
        let (status, answered) = ecs_as(
            &router,
            &without.access_key_id,
            "CreateService",
            create(refused_service, &group, &reference),
        )
        .await;
        assert_eq!(
            status, DENIED_STATUS,
            "case {case:?}: expected the create to be refused, got {status} with {answered}"
        );
        assert_eq!(
            answered["message"].as_str().unwrap_or_default(),
            default_deny(&without.session_arn, PASS_ROLE, &handed),
            "case {case:?}: expected the refusal to name the role's own ARN, got {answered}"
        );
        assert!(
            !service_exists(&router, CLUSTER, refused_service, case).await,
            "case {case:?}: expected the refused create to have written no service"
        );
        // The grant written on that ARN covers the same spelling, which is the other half of
        // judging the hand-over on the role rather than on the text the request carried.
        let (status, answered) = ecs_as(
            &router,
            &with.access_key_id,
            "CreateService",
            create(served_service, &group, &reference),
        )
        .await;
        assert_eq!(
            status, OK,
            "case {case:?}: expected the create the grant covers to be served, got {status} with \
             {answered}"
        );
        assert_eq!(
            answered["service"]["roleArn"].as_str(),
            Some(handed.as_str()),
            "case {case:?}: expected the service to report the role's ARN, got {answered}"
        );
    }
}

/// RULE, the order half: the hand-over is decided before anything the request names is resolved,
/// so a create whose binding Amazon ECS could ALSO not validate — because the role it hands over
/// may not read the group back and register a target into it — is still refused for the
/// hand-over when the caller may not make it, and reaches the binding's own refusal only when it
/// may.
#[tokio::test]
async fn the_hand_over_is_decided_before_the_binding_it_names_is_validated() {
    let case = "a role the registration's own actions are withheld from";
    let (router, group) = fixture("lbrole-order-group").await;
    // A role this account holds whose policy grants nothing of the Elastic Load Balancing v2
    // service, so the registration Amazon ECS would make under it is withheld.
    let handed = passed_role(
        &router,
        "ecsLoadBalancerRoleUnprivileged",
        Some(&document(vec![json!({
            "Effect": "Allow",
            "Action": "ec2:Describe*",
            "Resource": "*",
        })])),
        case,
    )
    .await;

    let without = caller(&router, "ecs-lborder-nopass", None, case).await;
    let (status, answered) = ecs_as(
        &router,
        &without.access_key_id,
        "CreateService",
        create("lbroleorderdenied", &group, &handed),
    )
    .await;
    assert_eq!(
        status, DENIED_STATUS,
        "case {case:?}: expected the hand-over to be refused ahead of the binding, got {status} \
         with {answered}"
    );
    assert_eq!(
        error_code(&answered),
        ACCESS_DENIED,
        "case {case:?}: expected {ACCESS_DENIED} rather than the binding's own refusal, got \
         {answered}"
    );

    let with = caller(
        &router,
        "ecs-lborder-pass",
        Some(json!({ "Effect": "Allow", "Action": PASS_ROLE, "Resource": handed })),
        case,
    )
    .await;
    let (status, answered) = ecs_as(
        &router,
        &with.access_key_id,
        "CreateService",
        create("lbroleorderinvalid", &group, &handed),
    )
    .await;
    assert_eq!(
        status, DENIED_STATUS,
        "case {case:?}: expected the binding's own refusal once the hand-over is allowed, got \
         {status} with {answered}"
    );
    assert_eq!(
        error_code(&answered),
        INVALID_PARAMETER,
        "case {case:?}: expected {INVALID_PARAMETER} once the hand-over is allowed, got {answered}"
    );
    for service in ["lbroleorderdenied", "lbroleorderinvalid"] {
        assert!(
            !service_exists(&router, CLUSTER, service, case).await,
            "case {case:?}: expected {service} never to have been created"
        );
    }
}
