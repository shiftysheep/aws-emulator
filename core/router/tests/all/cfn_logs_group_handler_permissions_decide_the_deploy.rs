// SPDX-License-Identifier: CC0-1.0

//! What a stack's SERVICE ROLE may do decides whether the resources it declares are created at
//! all.
//!
//! RULE under test: **a stack deployed with a `RoleARN` makes every call that creates, changes
//! or removes a declared resource with that role's credentials (`CreateStackInput$RoleARN`:
//! "The Amazon Resource Name (ARN) of an IAM role that CloudFormation assumes to create the
//! stack. CloudFormation uses the role's credentials to make calls on your behalf"), so a call
//! the role's identity policies do not permit — withheld by IAM's default deny, or by an
//! explicit `Deny` — is not made: the resource takes `CREATE_FAILED` / `UPDATE_FAILED` with the
//! sentence AWS refuses an unauthorized call with, under the `AccessDenied` handler class, the
//! stack does not reach a COMPLETE status, and the owning service holds nothing the denied call
//! would have created.**
//!
//! Three crates have to agree for that to hold, which is why the suite lives here rather than
//! in any one of them: CloudFormation drives the deployment and decides the stack's status, IAM
//! holds the role whose documents decide each call, and Amazon CloudWatch Logs is the service
//! that owns the declared resource and would have served (or refused) the call.
//!
//! The denied rows differ along what the rule generalises over: WHICH of the handler's calls the
//! role is short of — the create itself (`CreateLogGroup`) and the settings call the declaration
//! asks for afterwards (`PutRetentionPolicy`, "Sets the retention of the specified log group") —
//! and WHICH of IAM's rules withheld it (no statement about the action at all, an explicit
//! `Deny` over a role that is otherwise allowed everything the handler calls). The positive
//! control is a second test: the same template under a role holding every one of those calls
//! reaches `CREATE_COMPLETE` and the group is really there, so no row passes against a gate
//! that refuses every deployment call. The third test is the same rule on the UPDATE path,
//! where the stack already holds the resource and the revision's own call is the denied one.
//!
//! Nothing here sleeps on a deployment's behalf: every wait polls for the CONDITION — a stack
//! status no operation is still in flight in — under a deadline far longer than the spans this
//! emulator gives those transitions, and nothing asserts on how long one took.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The ONE awsJson caller and the ONE awsQuery caller of this test crate, with the Region every
// request here is signed for, so this suite adds no second copy of either request builder.
use crate::logs_and_cloudwatch_wire::{
    call as awsjson_call, LOGS_CONTENT_TYPE, LOGS_SIGNING_NAME, LOGS_TARGET_PREFIX, REGION,
};
use crate::query_wire::{element, elements, members_of, opt_element, query};

/// The account every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// The session name CloudFormation opens on a stack's service role, which is the last segment
/// of the principal an authorization refusal names ("CloudFormation uses the role's credentials
/// to make calls on your behalf", so the calls are made as a SESSION of that role).
const SESSION: &str = "AWSCloudFormation";

/// The awsQuery API versions the two control planes publish.
const CLOUDFORMATION_VERSION: &str = "2010-05-15";
const IAM_VERSION: &str = "2010-05-08";

/// The logical id every template below declares its log group under.
const GROUP: &str = "Group";

/// The statuses this suite's stacks settle on, and the suffix of every status an operation is
/// still in flight in.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const CREATE_FAILED: &str = "CREATE_FAILED";
const UPDATE_FAILED: &str = "UPDATE_FAILED";
const UPDATE_ROLLBACK_COMPLETE: &str = "UPDATE_ROLLBACK_COMPLETE";
const IN_PROGRESS: &str = "_IN_PROGRESS";

/// The `HandlerErrorCode` class CloudFormation files an unauthorized handler call under, which
/// is what tells a client the failure is a permissions problem rather than a bad declaration.
const ACCESS_DENIED: &str = "AccessDenied";

/// The two calls of the owning service the rows withhold, as IAM names them.
const CREATE_LOG_GROUP: &str = "logs:CreateLogGroup";
const PUT_RETENTION_POLICY: &str = "logs:PutRetentionPolicy";

/// Every Amazon CloudWatch Logs action the `AWS::Logs::LogGroup` handler calls while creating,
/// updating and removing a group: the create itself, the removal that undoes it, the three
/// settings calls that service applies with a call of its own (`PutRetentionPolicy` and its
/// delete), and the tag calls CloudFormation keeps a resource's tags in step with. A role
/// holding all of them is a role the handler is short of nothing, which is what makes the one
/// action a row withholds the only thing that can decide its outcome.
const HANDLER_ACTIONS: [&str; 7] = [
    CREATE_LOG_GROUP,
    "logs:DeleteLogGroup",
    PUT_RETENTION_POLICY,
    "logs:DeleteRetentionPolicy",
    "logs:TagResource",
    "logs:UntagResource",
    "logs:ListTagsForResource",
];

/// How long a status the clock owes is waited for, and how often it is looked at.
const SETTLE_DEADLINE: Duration = Duration::from_secs(240);
const POLL: Duration = Duration::from_millis(100);

/// The emulator as it is ASSEMBLED, on one engine: the service that owns the declared resource
/// is the one CloudFormation's in-process call reaches, and IAM is where the role the
/// deployment acts as lives, so every read below is of what those services persisted.
fn build_router() -> MultiServiceRouter {
    let mut router = aws_emulator_router::build_router(aws_emulator_router::new_engine());
    // The signature is never checked here, as in every other suite of this crate; the
    // credential scope is what routes a request.
    router.set_request_authentication(false);
    router
}

/// Call one CloudFormation operation over its awsQuery wire, requiring it to be accepted.
async fn cloudformation(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    members: &[(&str, &str)],
) -> String {
    let (status, body) = query(
        router,
        "cloudformation",
        REGION,
        CLOUDFORMATION_VERSION,
        action,
        members,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CloudFormation {action} to be accepted, got {status} with {body}"
    );
    body
}

/// Call one IAM operation over its awsQuery wire, requiring it to be accepted.
async fn iam(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    members: &[(&str, &str)],
) -> String {
    let (status, body) = query(router, "iam", REGION, IAM_VERSION, action, members).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected IAM {action} to be accepted, got {status} with {body}"
    );
    body
}

/// The trust policy a stack's service role has to carry before its PERMISSIONS decide anything:
/// CloudFormation must be able to assume it at all.
fn trust_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": "cloudformation.amazonaws.com"},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// The identity policy a row's role carries: every call the handler makes, with `withheld`
/// either left OUT of the grant (IAM's default deny) or allowed and then explicitly denied.
///
/// `withheld` is `None` for the control role, which is allowed all of them.
fn identity_policy(withheld: Option<&str>, explicit: bool) -> String {
    let allowed: Vec<&str> = HANDLER_ACTIONS
        .iter()
        .copied()
        .filter(|action| explicit || withheld != Some(*action))
        .collect();
    let mut statements = vec![json!({
        "Effect": "Allow",
        "Action": allowed,
        "Resource": "*",
    })];
    if let (Some(withheld), true) = (withheld, explicit) {
        statements.push(json!({
            "Effect": "Deny",
            "Action": withheld,
            "Resource": "*",
        }));
    }
    json!({"Version": "2012-10-17", "Statement": statements}).to_string()
}

/// A service role named `name` trusting CloudFormation and carrying [`identity_policy`] as its
/// one inline permissions policy, answered by the ARN IAM persisted for it.
async fn service_role(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    withheld: Option<&str>,
    explicit: bool,
) -> String {
    let created = iam(
        router,
        case,
        "CreateRole",
        &[
            ("RoleName", name),
            ("AssumeRolePolicyDocument", &trust_policy()),
        ],
    )
    .await;
    let arn = element(&created, "Arn");
    assert_eq!(
        arn,
        format!("arn:aws:iam::{ACCOUNT}:role/{name}"),
        "case {case:?}: expected CreateRole to answer the role's own ARN, got {created}"
    );
    iam(
        router,
        case,
        "PutRolePolicy",
        &[
            ("RoleName", name),
            ("PolicyName", "what-the-deployment-may-do"),
            ("PolicyDocument", &identity_policy(withheld, explicit)),
        ],
    )
    .await;
    arn
}

/// The template one row deploys: one log group under the name the row names, with the
/// retention the row declares where it declares one.
fn template(group: &str, retention: Option<i64>) -> String {
    let mut properties = json!({"LogGroupName": group});
    if let Some(days) = retention {
        properties["RetentionInDays"] = json!(days);
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {GROUP: {"Type": "AWS::Logs::LogGroup", "Properties": properties}},
    })
    .to_string()
}

/// The stack's status once its operation has reached a terminal one, polled rather than slept
/// for: how long a deployment takes is the deployment's to decide.
async fn settled_status(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = cloudformation(router, case, "DescribeStacks", &[("StackName", stack)]).await;
        let reported = opt_element(&described, "StackStatus").unwrap_or_default();
        if (!reported.is_empty() && !reported.ends_with(IN_PROGRESS)) || Instant::now() >= deadline {
            return reported;
        }
        tokio::time::sleep(POLL).await;
    }
}

/// Every event the stack recorded for the declared log group, as the pairs of status and reason
/// a client reads them.
async fn group_events(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<(String, String)> {
    let body = cloudformation(router, case, "DescribeStackEvents", &[("StackName", stack)]).await;
    members_of(&body)
        .into_iter()
        .filter(|member| {
            elements(member, "LogicalResourceId")
                .first()
                .is_some_and(|logical| logical == GROUP)
        })
        .map(|member| {
            (
                elements(member, "ResourceStatus")
                    .into_iter()
                    .next()
                    .unwrap_or_default(),
                elements(member, "ResourceStatusReason")
                    .into_iter()
                    .next()
                    .unwrap_or_default(),
            )
        })
        .collect()
}

/// The group `name` as Amazon CloudWatch Logs itself reports it, or `None` where that service
/// holds no group under that name — the reading that says whether anything was really created.
async fn described_group(router: &MultiServiceRouter, case: &str, name: &str) -> Option<Value> {
    let (status, answered) = awsjson_call(
        router,
        LOGS_SIGNING_NAME,
        LOGS_TARGET_PREFIX,
        LOGS_CONTENT_TYPE,
        "DescribeLogGroups",
        &json!({"logGroupNamePrefix": name}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeLogGroups to be served, got {status} with {answered}"
    );
    answered["logGroups"]
        .as_array()
        .and_then(|groups| {
            groups
                .iter()
                .find(|group| group["logGroupName"] == json!(name))
        })
        .cloned()
}

/// The sentence AWS refuses an unauthorized call with, up to the resource it names: the session
/// of the stack's service role, and the action the handler's call asked for.
fn not_authorized(role: &str, action: &str) -> String {
    format!(
        "User: arn:aws:sts::{ACCOUNT}:assumed-role/{role}/{SESSION} is not authorized to \
         perform: {action} on resource: "
    )
}

/// The clause naming which of IAM's rules withheld the call.
fn withheld_clause(action: &str, explicit: bool) -> String {
    if explicit {
        "with an explicit deny in an identity-based policy".to_string()
    } else {
        format!("because no identity-based policy allows the {action} action")
    }
}

/// One deployment whose service role is short of exactly one of the handler's calls.
struct Denied {
    /// What the row is, named in every assertion it drives.
    case: &'static str,
    /// The stack it deploys, which is also the name of the role it deploys under.
    stack: &'static str,
    /// The group the template declares.
    group: &'static str,
    /// The retention the template declares, where the row needs the handler's settings call to
    /// be made at all.
    retention: Option<i64>,
    /// The action the role is short of, and so the one the refusal must name.
    withheld: &'static str,
    /// Whether it is withheld by an explicit `Deny` rather than by IAM's default deny.
    explicit: bool,
}

const DENIED: &[Denied] = &[
    Denied {
        case: "the create call is in no statement of the role",
        stack: "cfn-logs-gate-create-unstated",
        group: "/cfn-logs-gate/create-unstated",
        retention: None,
        withheld: CREATE_LOG_GROUP,
        explicit: false,
    },
    Denied {
        case: "the create call is explicitly denied",
        stack: "cfn-logs-gate-create-denied",
        group: "/cfn-logs-gate/create-denied",
        retention: None,
        withheld: CREATE_LOG_GROUP,
        explicit: true,
    },
    Denied {
        case: "the retention the declaration asks for is in no statement of the role",
        stack: "cfn-logs-gate-retention-unstated",
        group: "/cfn-logs-gate/retention-unstated",
        retention: Some(14),
        withheld: PUT_RETENTION_POLICY,
        explicit: false,
    },
    Denied {
        case: "the retention the declaration asks for is explicitly denied",
        stack: "cfn-logs-gate-retention-denied",
        group: "/cfn-logs-gate/retention-denied",
        retention: Some(1),
        withheld: PUT_RETENTION_POLICY,
        explicit: true,
    },
];

#[tokio::test]
async fn a_declared_resource_whose_call_the_stacks_role_is_denied_fails_and_creates_nothing() {
    for row in DENIED {
        let case = row.case;
        let router = build_router();
        let role_arn = service_role(&router, case, row.stack, Some(row.withheld), row.explicit).await;
        let body = template(row.group, row.retention);
        let submitted = cloudformation(
            &router,
            case,
            "CreateStack",
            &[
                ("StackName", row.stack),
                ("TemplateBody", &body),
                ("RoleARN", &role_arn),
                // The failed create is left where it failed rather than rolled back, so the
                // status the stack settles on is the one the resource's own failure decided.
                ("DisableRollback", "true"),
            ],
        )
        .await;
        assert!(
            submitted.contains("<StackId>"),
            "case {case:?}: expected CreateStack to answer a stack id, got {submitted}"
        );

        let settled = settled_status(&router, case, row.stack).await;
        // What the resource's own event reports is the call that was never made: the session it
        // would have been made as, the action the owning service would have authorized it under,
        // which of IAM's rules withheld it, and the class CloudFormation files it under.
        let events = group_events(&router, case, row.stack).await;
        assert_eq!(
            settled, CREATE_FAILED,
            "case {case:?}: expected the stack to settle at {CREATE_FAILED}, got {settled:?}; the \
             group recorded {events:?}"
        );

        let expected = not_authorized(row.stack, row.withheld);
        let clause = withheld_clause(row.withheld, row.explicit);
        assert!(
            events.iter().any(|(status, reason)| status == CREATE_FAILED
                && reason.contains(&expected)
                && reason.contains(&clause)
                && reason.contains(ACCESS_DENIED)),
            "case {case:?}: expected a {CREATE_FAILED} event reporting {expected:?} {clause:?} \
             under {ACCESS_DENIED}, got {events:?}"
        );

        // ...and the owning service holds nothing: a create the role was denied created no
        // group, and a group created on the way to a denied SETTINGS call is taken away again
        // rather than left behind configured differently from the declaration.
        let held = described_group(&router, case, row.group).await;
        assert!(
            held.is_none(),
            "case {case:?}: expected CloudWatch Logs to hold no group {:?}, got {held:?}",
            row.group
        );
    }
}

#[tokio::test]
async fn a_role_holding_every_handler_permission_creates_the_group_it_declares() {
    let case = "a role allowed every call the handler makes";
    let stack = "cfn-logs-gate-permitted";
    let group = "/cfn-logs-gate/permitted";
    let retention = 7;
    let router = build_router();
    let role_arn = service_role(&router, case, stack, None, false).await;
    let body = template(group, Some(retention));
    cloudformation(
        &router,
        case,
        "CreateStack",
        &[
            ("StackName", stack),
            ("TemplateBody", &body),
            ("RoleARN", &role_arn),
        ],
    )
    .await;

    let settled = settled_status(&router, case, stack).await;
    assert_eq!(
        settled,
        CREATE_COMPLETE,
        "case {case:?}: expected the stack to reach {CREATE_COMPLETE}, got {settled:?}; the group \
         recorded {:?}",
        group_events(&router, case, stack).await
    );

    // The group is really there, configured as the declaration asked — read back through the
    // owning service's own API rather than from anything CloudFormation reports.
    let held = described_group(&router, case, group).await;
    let held = held.unwrap_or_else(|| {
        panic!("case {case:?}: expected CloudWatch Logs to hold the group {group:?}")
    });
    assert_eq!(
        held["retentionInDays"],
        json!(retention),
        "case {case:?}: expected the group's retention to be {retention}, got {held}"
    );
}

#[tokio::test]
async fn an_update_whose_call_the_stacks_role_is_denied_fails_and_changes_nothing() {
    let case = "the revision's retention call is in no statement of the role";
    let stack = "cfn-logs-gate-update-denied";
    let group = "/cfn-logs-gate/update-denied";
    let router = build_router();
    let role_arn = service_role(&router, case, stack, Some(PUT_RETENTION_POLICY), false).await;

    // The create the role IS allowed: the declaration asks for no retention, so the handler
    // makes only the call its policies admit and the stack completes.
    cloudformation(
        &router,
        case,
        "CreateStack",
        &[
            ("StackName", stack),
            ("TemplateBody", &template(group, None)),
            ("RoleARN", &role_arn),
        ],
    )
    .await;
    let settled = settled_status(&router, case, stack).await;
    assert_eq!(
        settled,
        CREATE_COMPLETE,
        "case {case:?}: expected the create to reach {CREATE_COMPLETE}, got {settled:?}; the group \
         recorded {:?}",
        group_events(&router, case, stack).await
    );

    // ...and the revision that needs the call it is short of: the resource fails, the stack
    // rolls the update back, and the group is left as the create made it.
    cloudformation(
        &router,
        case,
        "UpdateStack",
        &[
            ("StackName", stack),
            ("TemplateBody", &template(group, Some(30))),
            ("RoleARN", &role_arn),
        ],
    )
    .await;
    let settled = settled_status(&router, case, stack).await;
    let events = group_events(&router, case, stack).await;
    assert_eq!(
        settled, UPDATE_ROLLBACK_COMPLETE,
        "case {case:?}: expected the update to settle at {UPDATE_ROLLBACK_COMPLETE}, got \
         {settled:?}; the group recorded {events:?}"
    );
    let expected = not_authorized(stack, PUT_RETENTION_POLICY);
    let clause = withheld_clause(PUT_RETENTION_POLICY, false);
    assert!(
        events.iter().any(|(status, reason)| status == UPDATE_FAILED
            && reason.contains(&expected)
            && reason.contains(&clause)
            && reason.contains(ACCESS_DENIED)),
        "case {case:?}: expected an {UPDATE_FAILED} event reporting {expected:?} {clause:?} under \
         {ACCESS_DENIED}, got {events:?}"
    );
    let held = described_group(&router, case, group).await;
    let held = held.unwrap_or_else(|| {
        panic!("case {case:?}: expected CloudWatch Logs to still hold the group {group:?}")
    });
    assert_eq!(
        held["retentionInDays"],
        Value::Null,
        "case {case:?}: expected the denied retention to have been applied to nothing, got {held}"
    );
}
