// SPDX-License-Identifier: CC0-1.0

//! WHAT the access request a call to this service is decided against CARRIES, and WHICH calls
//! are decided at all — driven end to end over the real wire path (an `awsJson1_1` request
//! through the multi-service router into the mounted service), so what is asserted is what a
//! client holding those credentials sees.
//!
//! Three rules, each a generalisation of one thing this service used to answer without asking
//! IAM about it:
//!
//! 1. **The tags a request asks Amazon ECS to apply travel with the access request**, under
//!    IAM's global key family `aws:RequestTag/<key>` ("the tag key-value pair that is passed in
//!    the request") and `aws:TagKeys` (every key it names). So a grant NARROWED by a clause
//!    over one of them is decided on the value the request carries for it: the call whose own
//!    tag satisfies the clause is served, and the call whose tag does not is refused with
//!    `AccessDeniedException` having written nothing. Tag-on-create governance is what those
//!    keys are written for, so every operation of this service that carries a `tags` member
//!    determines them.
//! 2. **A REPORTING call is decided the way a mutating one is** — least privilege over a
//!    service is nothing if a caller may read what it may not write. A listing's own action is
//!    one IAM publishes no resource type for, so it is judged against every resource (`*`), and
//!    a grant scoped to ONE resource of this service covers no listing at all.
//! 3. **A call that puts a task-definition revision to work hands Amazon ECS the roles that
//!    revision DECLARES**, so it needs `iam:PassRole` on them and not only the registration
//!    that wrote them does — and that pass is decided with IAM's own condition key for it,
//!    `iam:PassedToService`, carrying the service principal the role is handed to.
//!
//! The role, its inline policy and the session are made the way a client makes them, through
//! the harness [`crate::mutating_request_authorization`] keeps for this service's authorization
//! decision, so the documents under test are the ones IAM stores and the principal a refusal
//! blames is the one `sts:GetCallerIdentity` reports for the credential the call was signed
//! with.

use serde_json::{json, Value};

use crate::ecs_wire::{create_cluster, iam, list, ok, register_capacity, ACCOUNT, SIGNED_REGION};
use crate::mutating_request_authorization::{
    assumed_role, ecs_as, emulator, error_code, Session, ACCESS_DENIED, DENIED_STATUS,
};

/// The status a served call answers.
const OK: u16 = 200;

/// The tag key every conditioned grant below is written over.
const TAG_KEY: &str = "project";

/// The tag value such a grant admits.
const ADMITTED_VALUE: &str = "alpha";

/// The ARN of a cluster of this account in the signed Region, as this service mints one.
fn cluster_arn(name: &str) -> String {
    format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:cluster/{name}")
}

/// The ARN of an IAM role of this account, as that service mints one.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{name}")
}

/// A policy document carrying `statements`.
fn document(statements: Vec<Value>) -> String {
    json!({ "Version": "2012-10-17", "Statement": statements }).to_string()
}

/// The refusal IAM words for a principal nothing granted `action` on `resource` to — the
/// sentence every default deny of this emulator's shared evaluator carries, whichever service
/// publishes the action.
///
/// `pub(crate)`: the sibling suite that drives the SAME hand-over through the role a service
/// names for its load balancer ([`crate::load_balancer_role_hand_over`]) asserts this one
/// sentence, so the two read it from here rather than each spelling it.
pub(crate) fn default_deny(principal: &str, action: &str, resource: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} \
         because no identity-based policy allows the {action} action"
    )
}

/// The `tags` list a request carries for `pairs`.
fn tags(pairs: &[(&str, &str)]) -> Value {
    Value::Array(
        pairs
            .iter()
            .map(|(key, value)| json!({ "key": key, "value": value }))
            .collect(),
    )
}

/// One row of the request-tag table: the tags the request asks for, and whether the grant in
/// force admits the call.
struct TagRow {
    case: &'static str,
    /// The cluster the row creates, one per row so no row's answer depends on another's.
    cluster: &'static str,
    /// The tags the request carries, or `None` for a request that carries no `tags` member.
    requests: Option<&'static [(&'static str, &'static str)]>,
    admitted: bool,
}

/// RULE 1: a grant narrowed by `aws:RequestTag/<key>` is decided on the value the REQUEST
/// carries under that key — so the create whose tag satisfies the clause happens and the one
/// whose tag does not is refused and creates nothing.
#[tokio::test]
async fn a_grant_narrowed_by_a_request_tag_is_decided_on_the_tag_the_request_carries() {
    let rows: &[TagRow] = &[
        TagRow {
            case: "the tag the clause names",
            cluster: "tagadmitted",
            requests: Some(&[(TAG_KEY, ADMITTED_VALUE)]),
            admitted: true,
        },
        TagRow {
            case: "the same key carrying another value",
            cluster: "tagrefused",
            requests: Some(&[(TAG_KEY, "beta")]),
            admitted: false,
        },
        TagRow {
            case: "the admitted value under another key entirely",
            cluster: "tagotherkey",
            requests: Some(&[("team", ADMITTED_VALUE)]),
            admitted: false,
        },
        TagRow {
            case: "a request that carries no tag at all",
            cluster: "taguntagged",
            requests: None,
            admitted: false,
        },
        TagRow {
            case: "the tag the clause names beside another tag",
            cluster: "tagbeside",
            requests: Some(&[(TAG_KEY, ADMITTED_VALUE), ("team", "platform")]),
            admitted: true,
        },
    ];

    let case = "a grant conditioned on a request tag";
    let router = emulator();
    let session: Session = assumed_role(
        &router,
        "ecs-tagged",
        Some(&document(vec![json!({
            "Effect": "Allow",
            "Action": ["ecs:CreateCluster", "ecs:RegisterTaskDefinition"],
            "Resource": "*",
            "Condition": {
                "StringEquals": { format!("aws:RequestTag/{TAG_KEY}"): ADMITTED_VALUE },
            },
        })])),
        case,
    )
    .await;

    for row in rows {
        let row_case = row.case;
        let mut body = json!({ "clusterName": row.cluster });
        if let Some(pairs) = row.requests {
            body["tags"] = tags(pairs);
        }
        let (status, answered) =
            ecs_as(&router, &session.access_key_id, "CreateCluster", body).await;
        if row.admitted {
            assert_eq!(
                status, OK,
                "case {row_case:?}: expected the create the clause admits to be served, got \
                 {status} with {answered}"
            );
        } else {
            assert_eq!(
                status, DENIED_STATUS,
                "case {row_case:?}: expected the create the clause withholds to be refused, got \
                 {status} with {answered}"
            );
            assert_eq!(
                error_code(&answered),
                ACCESS_DENIED,
                "case {row_case:?}: expected {ACCESS_DENIED}, got {answered}"
            );
            assert_eq!(
                answered["message"].as_str().unwrap_or_default(),
                default_deny(
                    &session.session_arn,
                    "ecs:CreateCluster",
                    &cluster_arn(row.cluster)
                ),
                "case {row_case:?}: expected IAM's default-deny wording, got {answered}"
            );
        }
        // What the account HOLDS decides it: a refused create wrote no cluster, and an
        // admitted one wrote exactly the cluster it named.
        let listed = ok(&router, "ListClusters", json!({}), row_case).await;
        let holds = list(&listed, "clusterArns", row_case)
            .iter()
            .any(|arn| arn.as_str() == Some(cluster_arn(row.cluster).as_str()));
        assert_eq!(
            holds, row.admitted,
            "case {row_case:?}: expected the account to hold the cluster: {}, got {listed}",
            row.admitted
        );
    }

    // The SAME clause decides another operation that carries tags, which is what makes the key
    // a fact of the REQUEST rather than of one operation.
    let case = "a registration under the same clause";
    let (status, answered) = ecs_as(
        &router,
        &session.access_key_id,
        "RegisterTaskDefinition",
        json!({
            "family": "taggedfamily",
            "containerDefinitions": [{ "name": "web", "image": "nginx", "memory": 128 }],
            "tags": tags(&[(TAG_KEY, ADMITTED_VALUE)]),
        }),
    )
    .await;
    assert_eq!(
        status, OK,
        "case {case:?}: expected the registration the clause admits to be served, got {status} \
         with {answered}"
    );
    let (status, answered) = ecs_as(
        &router,
        &session.access_key_id,
        "RegisterTaskDefinition",
        json!({
            "family": "refusedfamily",
            "containerDefinitions": [{ "name": "web", "image": "nginx", "memory": 128 }],
            "tags": tags(&[(TAG_KEY, "beta")]),
        }),
    )
    .await;
    assert_eq!(
        status, DENIED_STATUS,
        "case {case:?}: expected the registration the clause withholds to be refused, got \
         {status} with {answered}"
    );
}

/// One row of the tag-key table: the case, the cluster it creates, the tags the request
/// carries, and whether the bound admits them.
type TagKeyRow = (&'static str, &'static str, &'static [(&'static str, &'static str)], bool);

/// RULE 1, the other key of the family: a grant bounded by WHICH tag keys may be passed is
/// decided on the set of keys the request names (`aws:TagKeys`, under IAM's set qualifier).
#[tokio::test]
async fn a_grant_bounded_by_the_tag_keys_it_admits_is_decided_on_the_keys_the_request_names() {
    let case = "a grant bounded by its tag keys";
    let router = emulator();
    let session: Session = assumed_role(
        &router,
        "ecs-tagkeys",
        Some(&document(vec![json!({
            "Effect": "Allow",
            "Action": "ecs:CreateCluster",
            "Resource": "*",
            "Condition": { "ForAllValues:StringEquals": { "aws:TagKeys": [TAG_KEY] } },
        })])),
        case,
    )
    .await;

    // (case, the cluster it creates, the tags the request carries, whether the bound admits
    // them)
    let rows: &[TagKeyRow] = &[
        ("only the key the bound names", "keysadmitted", &[(TAG_KEY, ADMITTED_VALUE)], true),
        ("no tag at all, which names no key outside the bound", "keysnone", &[], true),
        (
            "a key the bound does not name",
            "keysrefused",
            &[(TAG_KEY, ADMITTED_VALUE), ("team", "platform")],
            false,
        ),
    ];
    for (row_case, cluster, pairs, admitted) in rows {
        let mut body = json!({ "clusterName": cluster });
        if !pairs.is_empty() {
            body["tags"] = tags(pairs);
        }
        let (status, answered) =
            ecs_as(&router, &session.access_key_id, "CreateCluster", body).await;
        let expected = if *admitted { OK } else { DENIED_STATUS };
        assert_eq!(
            status, expected, "case {row_case:?}: expected {expected}, got {status} with {answered}"
        );
    }
}

/// RULE 2: a reporting call is decided too, against the resource its action is taken on — `*`
/// for a listing, whose action IAM publishes no resource type for — so a grant scoped to one
/// cluster covers no listing of this service, and a grant that names every resource covers
/// them all.
#[tokio::test]
async fn a_reporting_call_is_decided_on_the_resource_its_action_names() {
    let case = "the account's own records";
    let router = emulator();
    let cluster = "readscoped";
    create_cluster(&router, cluster, case).await;

    // Every reporting call under test, with the body it carries.
    let listings: &[(&str, Value)] = &[
        ("ListClusters", json!({})),
        ("ListTaskDefinitionFamilies", json!({})),
        ("ListAccountSettings", json!({ "effectiveSettings": false })),
        ("ListTasks", json!({ "cluster": cluster })),
    ];

    // A grant of every action of this service on ONE cluster: the listings are taken on every
    // resource, so none of them is covered.
    let scoped: Session = assumed_role(
        &router,
        "ecs-read-scoped",
        Some(&document(vec![json!({
            "Effect": "Allow",
            "Action": "ecs:*",
            "Resource": cluster_arn(cluster),
        })])),
        case,
    )
    .await;
    for (operation, body) in listings {
        let (status, answered) =
            ecs_as(&router, &scoped.access_key_id, operation, body.clone()).await;
        assert_eq!(
            status, DENIED_STATUS,
            "case {operation:?}: expected a listing outside the grant refused {DENIED_STATUS}, \
             got {status} with {answered}"
        );
        assert_eq!(
            error_code(&answered),
            ACCESS_DENIED,
            "case {operation:?}: expected {ACCESS_DENIED}, got {answered}"
        );
        assert_eq!(
            answered["message"].as_str().unwrap_or_default(),
            default_deny(&scoped.session_arn, &format!("ecs:{operation}"), "*"),
            "case {operation:?}: expected the refusal to name the resource the action is taken \
             on, got {answered}"
        );
    }

    // The same actions granted on every resource cover every one of them.
    let unscoped: Session = assumed_role(
        &router,
        "ecs-read-everything",
        Some(&document(vec![json!({
            "Effect": "Allow",
            "Action": "ecs:*",
            "Resource": "*",
        })])),
        case,
    )
    .await;
    for (operation, body) in listings {
        let (status, answered) =
            ecs_as(&router, &unscoped.access_key_id, operation, body.clone()).await;
        assert_eq!(
            status, OK,
            "case {operation:?}: expected a listing the grant covers to be served, got {status} \
             with {answered}"
        );
    }
}

/// One row of the pass-role table: the `iam:PassRole` statement the session carries beside its
/// Amazon ECS grant, and whether the launch it makes is served.
struct PassRow {
    case: &'static str,
    role_name: &'static str,
    /// The pass statement, built from the ARN of the role the revision declares — `None` for a
    /// session granted no pass at all.
    pass: fn(&str) -> Option<Value>,
    served: bool,
}

/// The service principal Amazon ECS assumes a task's roles as, which is the value
/// `iam:PassedToService` carries for them.
const ECS_TASKS: &str = "ecs-tasks.amazonaws.com";

/// RULE 3: a launch hands Amazon ECS the roles the revision it runs DECLARES, so it is refused
/// without `iam:PassRole` on them — and that pass is decided with `iam:PassedToService`
/// carrying the service the role is handed to.
#[tokio::test]
async fn a_launch_hands_over_the_roles_the_revision_it_runs_declares() {
    let rows: &[PassRow] = &[
        PassRow {
            case: "no pass grant at all",
            role_name: "ecs-launch-nopass",
            pass: |_| None,
            served: false,
        },
        PassRow {
            case: "a pass grant naming the role",
            role_name: "ecs-launch-pass",
            pass: |role| {
                Some(json!({ "Effect": "Allow", "Action": "iam:PassRole", "Resource": role }))
            },
            served: true,
        },
        PassRow {
            case: "a pass grant conditioned on the service the role is handed to",
            role_name: "ecs-launch-pass-service",
            pass: |role| {
                Some(json!({
                    "Effect": "Allow",
                    "Action": "iam:PassRole",
                    "Resource": role,
                    "Condition": { "StringEquals": { "iam:PassedToService": ECS_TASKS } },
                }))
            },
            served: true,
        },
        PassRow {
            case: "a pass grant conditioned on another service entirely",
            role_name: "ecs-launch-pass-elsewhere",
            pass: |role| {
                Some(json!({
                    "Effect": "Allow",
                    "Action": "iam:PassRole",
                    "Resource": role,
                    "Condition": {
                        "StringEquals": { "iam:PassedToService": "lambda.amazonaws.com" },
                    },
                }))
            },
            served: false,
        },
    ];

    let case = "a revision declaring a task role";
    let router = emulator();
    let cluster = "launchpass";
    create_cluster(&router, cluster, case).await;
    register_capacity(&router, cluster, case).await;
    // The role the revision declares, created through IAM's own API, and a revision that
    // declares it — both with the account's own credential, which this gate does not bound.
    let task_role = "ecsLaunchedTaskRole";
    iam(
        &router,
        "CreateRole",
        &[
            ("RoleName", task_role.to_string()),
            (
                "AssumeRolePolicyDocument",
                document(vec![json!({
                    "Effect": "Allow",
                    "Principal": { "Service": ECS_TASKS },
                    "Action": "sts:AssumeRole",
                })]),
            ),
        ],
        case,
    )
    .await;
    let family = "launchpassapp";
    ok(
        &router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "taskRoleArn": role_arn(task_role),
            "containerDefinitions": [{ "name": "web", "image": "nginx", "memory": 128 }],
        }),
        case,
    )
    .await;

    for row in rows {
        let row_case = row.case;
        let mut statements = vec![json!({
            "Effect": "Allow",
            "Action": ["ecs:RunTask", "ecs:StartTask", "ecs:CreateService"],
            "Resource": "*",
        })];
        if let Some(pass) = (row.pass)(&role_arn(task_role)) {
            statements.push(pass);
        }
        let session: Session = assumed_role(
            &router,
            row.role_name,
            Some(&document(statements)),
            row_case,
        )
        .await;
        let (status, answered) = ecs_as(
            &router,
            &session.access_key_id,
            "RunTask",
            json!({
                "cluster": cluster,
                "taskDefinition": family,
                "launchType": "EC2",
                "count": 1,
            }),
        )
        .await;
        if row.served {
            assert_eq!(
                status, OK,
                "case {row_case:?}: expected the launch whose pass IAM allows to be served, got \
                 {status} with {answered}"
            );
            assert_eq!(
                list(&answered, "tasks", row_case).len(),
                1,
                "case {row_case:?}: expected the one task the launch placed, got {answered}"
            );
        } else {
            assert_eq!(
                status, DENIED_STATUS,
                "case {row_case:?}: expected the launch whose pass IAM withholds to be refused, \
                 got {status} with {answered}"
            );
            assert_eq!(
                error_code(&answered),
                ACCESS_DENIED,
                "case {row_case:?}: expected {ACCESS_DENIED}, got {answered}"
            );
            assert_eq!(
                answered["message"].as_str().unwrap_or_default(),
                default_deny(&session.session_arn, "iam:PassRole", &role_arn(task_role)),
                "case {row_case:?}: expected the refusal to name the hand-over and the role, got \
                 {answered}"
            );
            // The same caller is refused the SERVICE that would run that revision too: the
            // rule is about putting the revision to work, not about one operation.
            let (status, refused) = ecs_as(
                &router,
                &session.access_key_id,
                "CreateService",
                json!({
                    "cluster": cluster,
                    "serviceName": "launchpasssvc",
                    "taskDefinition": family,
                    "desiredCount": 0,
                }),
            )
            .await;
            assert_eq!(
                status, DENIED_STATUS,
                "case {row_case:?}: expected the service that runs the revision to be refused \
                 too, got {status} with {refused}"
            );
        }
    }
}
