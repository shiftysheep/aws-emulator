// SPDX-License-Identifier: CC0-1.0

//! What the policies in force on a rule target's role have to say before an Amazon ECS
//! TASK TARGET of that rule is run.
//!
//! An Amazon ECS target is one EventBridge invokes ACTING AS the role the target names (the
//! `RoleArn` class, as against the targets whose own resource-based policy decides them), so
//! the documents in force on that role are what decide it — the shared reading every other
//! delivery of this service is decided through ([`super::delivery_refusal`]). What is
//! particular to this target kind is the pair of actions the invocation performs, and the
//! resource each of them is performed ON:
//!
//! * [`RUN_TASK_ACTION`], on the TASK DEFINITION the run names rather than on the cluster —
//!   the resource type Amazon ECS publishes for that action — with the cluster the task is
//!   placed in carried as the condition key [`CLUSTER_CONDITION_KEY`], so a grant scoped to
//!   one cluster authorizes runs into that cluster and no other;
//! * [`pass_role::PASS_ROLE_ACTION`], on each role the run HANDS Amazon ECS: "to pass a role
//!   to a service, a user must have permission to pass the role to the service", and a run
//!   hands over the task role its containers assume and the execution role the agent acts
//!   as. The key [`PASSED_TO_SERVICE_KEY`] carries the service they are handed to
//!   ([`TASKS_SERVICE_PRINCIPAL`]), so a grant scoped by it decides this hand-over and
//!   refuses the same role being handed to another service. A run that hands over no role
//!   performs the action on nothing, so nothing is asked of the role for it.
//!
//! Both are decided against the account's OWN IAM records, through
//! [`::service_common::iam_authorization`] — the tree's one evaluation of policy documents
//! against `(action, resource, condition context)` — and both answer the condition
//! [`NO_PERMISSIONS`], the one every refusal of this service for want of a permission
//! carries.
//!
//! The emulator refuses only what it can SHOW, so each of these is evidence of nothing and
//! lets the run go ahead, exactly as [`super::delivery_refusal`] has it: a target naming no
//! role, an engine with no IAM store, a `RoleArn` the store holds no role for, and a role
//! carrying more documents than [`super::MAX_ROLE_DOCUMENTS`]. Whether the role can be
//! ASSUMED at all is a question about the role alone and is decided once, before any call
//! ([`super::role_assumption`]), so it is not asked again here.

use ::service_common::iam_authorization::{self as iam, Decision};

use super::*;

/// The action EventBridge performs on an Amazon ECS target: it runs the task the target's
/// `EcsParameters` name ("when a rule is triggered ... EventBridge calls `RunTask`").
pub const RUN_TASK_ACTION: &str = "ecs:RunTask";

/// The condition key naming the CLUSTER a run places its task in — the key Amazon ECS
/// publishes for that action, so a grant can be scoped to the clusters the account means a
/// role to run tasks in.
const CLUSTER_CONDITION_KEY: &str = "ecs:cluster";

/// The condition keys a run DECLARES it models: the cluster is known in full, which is what
/// lets a clause written with IAM's `IfExists` suffix, or a negated clause, be answered. A
/// key outside this set leaves its statement undecided, which never grants and never weakens
/// a deny.
const RUN_TASK_CONDITION_KEYS: [&str; 1] = [CLUSTER_CONDITION_KEY];

/// The service principal Amazon ECS assumes a task's roles as, which is the service those
/// roles are handed TO.
pub const TASKS_SERVICE_PRINCIPAL: &str = "ecs-tasks.amazonaws.com";

/// The condition key naming the service a role is being handed to, as the hand-over gate of
/// this service's own writers reads it ([`pass_role`]).
const PASSED_TO_SERVICE_KEY: &str = "iam:PassedToService";

/// The condition keys a hand-over declares it models, for the reason
/// [`RUN_TASK_CONDITION_KEYS`] gives.
const PASS_ROLE_CONDITION_KEYS: [&str; 1] = [PASSED_TO_SERVICE_KEY];

/// Why the policies in force on `role_arn` bar the RUN this target's parameters describe, or
/// `None` when they permit it.
///
/// `task_definition_arn` is the resource the action is performed on and `cluster_arn` the
/// cluster the run places into, carried as the condition key above.
#[must_use]
pub fn run_task_refusal(
    role_arn: &str,
    attempt: &DeliveryAttempt<'_>,
    task_definition_arn: &str,
    cluster_arn: &str,
    iam: &IamState,
) -> Option<(String, String)> {
    let context = [(
        CLUSTER_CONDITION_KEY.to_string(),
        cluster_arn.to_string(),
    )];
    action_refusal(
        role_arn,
        attempt,
        iam,
        RUN_TASK_ACTION,
        task_definition_arn,
        &context,
        &RUN_TASK_CONDITION_KEYS,
    )
}

/// Why the policies in force on `role_arn` bar HANDING Amazon ECS one of the roles `passed`
/// names, or `None` when they permit every one of them.
///
/// Asked over the roles in the order the run hands them over, so the first one the policies
/// withhold is what the refusal names — and nothing is run, because a run AWS refuses places
/// no task. A run that hands over no role is permitted by this gate without a document being
/// read.
#[must_use]
pub fn passed_roles_refusal(
    role_arn: &str,
    attempt: &DeliveryAttempt<'_>,
    passed: &[String],
    iam: &IamState,
) -> Option<(String, String)> {
    let context = [(
        PASSED_TO_SERVICE_KEY.to_string(),
        TASKS_SERVICE_PRINCIPAL.to_string(),
    )];
    passed.iter().find_map(|handed| {
        action_refusal(
            role_arn,
            attempt,
            iam,
            pass_role::PASS_ROLE_ACTION,
            handed,
            &context,
            &PASS_ROLE_CONDITION_KEYS,
        )
    })
}

/// Why the documents in force on `role_arn` do not permit `action` on `resource` under
/// `context`, worded the way every authorization refusal of this service is
/// ([`not_authorized`]), or `None` when they do.
///
/// The identity the refusal names is the SESSION the target's role is invoked in
/// ([`target_role_session_name`]), which is the identity the call would have been made as —
/// the same principal spelling [`super::delivery_refusal`] names, so two gates over one
/// delivery cannot word the same refusal two ways.
fn action_refusal(
    role_arn: &str,
    attempt: &DeliveryAttempt<'_>,
    iam: &IamState,
    action: &str,
    resource: &str,
    context: &[(String, String)],
    published: &[&str],
) -> Option<(String, String)> {
    let role = iam.roles.values().find(|role| role.arn == role_arn)?;
    let documents = role_documents(role_arn, iam)?;
    // An identity-based document states no `Principal` element, so the decision rests on the
    // action, the resource and the context.
    let request = iam::Request::new(action, resource, &[])
        .with_context(context)
        .with_published_keys(published);
    let decision = iam::identity_decision(&documents, &request);
    if decision == Decision::Allowed {
        return None;
    }
    // Nothing stated is an implicit deny in IAM, and the documents in force on the role ARE
    // the authority on what it may do. Which of the two it was is what the sentence's closing
    // clause states, because they ask for different remedies.
    let reason = if decision == Decision::Denied {
        iam::IDENTITY_POLICY_EXPLICIT_DENY.to_string()
    } else {
        iam::no_identity_policy_allows(action)
    };
    Some((
        NO_PERMISSIONS.to_string(),
        not_authorized(
            &assumed_role_principal(role_arn, &role.role_name, attempt),
            action,
            resource,
            &reason,
        ),
    ))
}

#[cfg(test)]
mod tests {
    use ::serde_json::json;
    use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role;
    use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;

    use super::*;

    /// The rule and the target id the deliveries below are made for, which together name the
    /// SESSION the invocation role is acted as through — the identity a refusal is about.
    const RULE: &str = "ecs-launch";
    const TARGET_ID: &str = "task";

    /// The role the targets below name, and the two roles a run of the revision HANDS Amazon
    /// ECS: the task role its containers assume and the execution role its agent acts as.
    const INVOCATION_ROLE: &str = "events-ecs-invoke";
    const TASK_ROLE: &str = "ecs-task";
    const EXECUTION_ROLE: &str = "ecs-task-execution";

    /// The Region the estate below lives in, and the cluster a run places its task in.
    const REGION: &str = "eu-west-2";
    const CLUSTER: &str = "batch";

    /// The two actions one delivery to an Amazon ECS task target performs, and the condition keys
    /// Amazon ECS and IAM publish for them — spelled out here rather than read from the module
    /// under test, so a row answers the question AWS's own documents are written against.
    const RUN_TASK: &str = "ecs:RunTask";
    const PASS_ROLE: &str = "iam:PassRole";
    const CLUSTER_KEY: &str = "ecs:cluster";
    const PASSED_TO_SERVICE: &str = "iam:PassedToService";

    /// The service principal Amazon ECS assumes a task's roles as, which is the service a run
    /// hands them to.
    const TASKS_SERVICE: &str = "ecs-tasks.amazonaws.com";

    /// The ARN IAM holds the role `name` under.
    fn role_arn(name: &str) -> String {
        format!("arn:aws:iam::{}:role/{name}", account_id())
    }

    /// The ARN of the cluster `name`, as Amazon ECS publishes one.
    fn cluster_arn(name: &str) -> String {
        format!("arn:aws:ecs:{REGION}:{}:cluster/{name}", account_id())
    }

    /// The ARN of one REVISION of the family `family`, which is the resource the run's own
    /// `ecs:RunTask` is performed on.
    fn revision_arn(family: &str, revision: u32) -> String {
        format!(
            "arn:aws:ecs:{REGION}:{}:task-definition/{family}:{revision}",
            account_id()
        )
    }

    /// The ARN naming EVERY revision of the family `family`, the form a grant for a family is
    /// written on.
    fn every_revision_arn(family: &str) -> String {
        format!(
            "arn:aws:ecs:{REGION}:{}:task-definition/{family}:*",
            account_id()
        )
    }

    /// A document granting `ecs:RunTask` on `resource`, scoped to the cluster `cluster` by the
    /// condition key Amazon ECS publishes for that action.
    fn run_grant(resource: &str, cluster: &str) -> String {
        json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Action": RUN_TASK,
                "Resource": resource,
                "Condition": { "ArnEquals": { CLUSTER_KEY: cluster } },
            }],
        })
        .to_string()
    }

    /// A document granting the hand-over of `resource` to the service a run hands a task's
    /// roles to.
    fn pass_grant(resource: &str) -> String {
        json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Action": PASS_ROLE,
                "Resource": resource,
                "Condition": { "StringLike": { PASSED_TO_SERVICE: TASKS_SERVICE } },
            }],
        })
        .to_string()
    }

    /// A document DENYING the hand-over of `resource` outright, whatever another grants.
    fn pass_deny(resource: &str) -> String {
        json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Deny",
                "Action": PASS_ROLE,
                "Resource": resource,
            }],
        })
        .to_string()
    }

    /// The IAM store the invocation role is held in, carrying `documents` as its inline
    /// policies — the records `CreateRole` and `PutRolePolicy` leave behind.
    fn given_invocation_role(documents: &[String]) -> IamState {
        let mut iam = IamState::default();
        let key = iam_store::name_key(INVOCATION_ROLE);
        iam.roles.insert(
            key.clone(),
            Role {
                path: "/".to_string(),
                role_name: INVOCATION_ROLE.to_string(),
                role_id: "AROAEVENTSECSINVOKE00".to_string(),
                arn: role_arn(INVOCATION_ROLE),
                create_date: ::aws_smithy_types::DateTime::from_secs(0),
                assume_role_policy_document: None,
                description: None,
                max_session_duration: None,
                max_signin_session_duration: None,
                permissions_boundary: None,
                tags: None,
                role_last_used: None,
                source_role_template: None,
            },
        );
        for (index, document) in documents.iter().enumerate() {
            let name = format!("invoke-{index}");
            iam.role_inline_policies
                .entry(key.clone())
                .or_default()
                .insert(
                    iam_store::name_key(&name),
                    iam_store::InlinePolicy {
                        policy_name: name,
                        policy_document: document.clone(),
                    },
                );
        }
        iam
    }

    /// The delivery a row's decision is asked about.
    ///
    /// Both gates below supply the action they decide and the resource they decide it on
    /// themselves, so what the attempt is read for is the rule and the target id — the pair that
    /// spells the SESSION the invocation role is acted as through, which is the identity the
    /// refusal names. Its own `action`/`resource` members decide nothing here.
    fn attempt() -> DeliveryAttempt<'static> {
        DeliveryAttempt {
            rule: RULE,
            target_id: TARGET_ID,
            action: RUN_TASK,
            resource: "",
        }
    }

    /// The sentence AWS refuses an unauthorized call with, written out here rather than read
    /// back from the code under test: the session the invocation role is acted as through, the
    /// action, the resource it was taken on, and the clause naming what withheld the grant.
    fn refused(action: &str, resource: &str, reason: &str) -> String {
        format!(
            "User: arn:aws:sts::{}:assumed-role/{INVOCATION_ROLE}/AWSEvents_{RULE}_{TARGET_ID} \
             is not authorized to perform: {action} on resource: {resource} {reason}",
            account_id()
        )
    }

    /// The closing clause of a refusal nothing granted, which is IAM's implicit deny, and the one
    /// a document states outright.
    fn nothing_allows(action: &str) -> String {
        format!("because no identity-based policy allows the {action} action")
    }
    const EXPLICIT_DENY: &str = "with an explicit deny in an identity-based policy";

    /// The code every refusal of this service for want of a permission carries, as the delivery's
    /// own dead-letter attribute spells it.
    const NO_PERMISSIONS_CODE: &str = "NO_PERMISSIONS";

    /// RULE: running a task HANDS Amazon ECS EVERY role that task assumes — the task role its
    /// containers assume and then the execution role its agent acts as — so the invocation needs
    /// `iam:PassRole` on each of them, and a run whose role may hand over only some of them is
    /// refused naming the FIRST one the documents withhold, in the order the run hands them over.
    ///
    /// The same rule is driven end to end by the wire suites
    /// `tests/all/ecs_target_handed_role_provenance.rs` (which roles a run hands over, and the
    /// order the refusal names them in) and `tests/all/ecs_target_pass_role_gate.rs` (how the
    /// grant may be written); what this asks is the decision ITSELF, at the layer that owns it and
    /// with no estate to stand up — over a hand-over list the delivery composes, including the
    /// empty one — so a change to this gate is answered here before any cluster, revision or
    /// network exists. The rows differ in how many roles the run hands over and in which of them
    /// the documents name.
    #[test]
    fn the_refusal_names_the_first_handed_role_the_documents_withhold() {
        let task_role = role_arn(TASK_ROLE);
        let execution_role = role_arn(EXECUTION_ROLE);
        let run = run_grant(&every_revision_arn("work"), &cluster_arn(CLUSTER));

        // One row: the documents in force on the invocation role, the roles the run hands over,
        // and the refusal the gate answers — `None` when the hand-over is permitted.
        struct Row {
            case: &'static str,
            documents: Vec<String>,
            passed: Vec<String>,
            refusal: Option<String>,
        }
        let rows = vec![
            Row {
                case: "a role carrying no document at all",
                documents: Vec::new(),
                passed: vec![execution_role.clone()],
                refusal: Some(refused(PASS_ROLE, &execution_role, &nothing_allows(PASS_ROLE))),
            },
            Row {
                case: "a role granted the run and not the hand-over",
                documents: vec![run.clone()],
                passed: vec![execution_role.clone()],
                refusal: Some(refused(PASS_ROLE, &execution_role, &nothing_allows(PASS_ROLE))),
            },
            Row {
                case: "a role granted the hand-over of the role the run passes",
                documents: vec![run.clone(), pass_grant(&execution_role)],
                passed: vec![execution_role.clone()],
                refusal: None,
            },
            Row {
                case: "two roles handed over, only the first of them granted",
                documents: vec![run.clone(), pass_grant(&task_role)],
                passed: vec![task_role.clone(), execution_role.clone()],
                refusal: Some(refused(PASS_ROLE, &execution_role, &nothing_allows(PASS_ROLE))),
            },
            Row {
                case: "two roles handed over, only the second of them granted",
                documents: vec![run.clone(), pass_grant(&execution_role)],
                passed: vec![task_role.clone(), execution_role.clone()],
                refusal: Some(refused(PASS_ROLE, &task_role, &nothing_allows(PASS_ROLE))),
            },
            Row {
                case: "two roles handed over, both of them granted",
                documents: vec![
                    run.clone(),
                    pass_grant(&task_role),
                    pass_grant(&execution_role),
                ],
                passed: vec![task_role.clone(), execution_role.clone()],
                refusal: None,
            },
            Row {
                case: "a hand-over granted by one document and denied outright by another",
                documents: vec![
                    run.clone(),
                    pass_grant(&execution_role),
                    pass_deny(&execution_role),
                ],
                passed: vec![execution_role.clone()],
                refusal: Some(refused(PASS_ROLE, &execution_role, EXPLICIT_DENY)),
            },
            Row {
                case: "a run that hands no role over at all",
                documents: Vec::new(),
                passed: Vec::new(),
                refusal: None,
            },
        ];

        for row in &rows {
            let case = row.case;
            let iam = given_invocation_role(&row.documents);
            let attempt = attempt();
            let actual =
                passed_roles_refusal(&role_arn(INVOCATION_ROLE), &attempt, &row.passed, &iam);
            let expected = row
                .refusal
                .as_ref()
                .map(|message| (NO_PERMISSIONS_CODE.to_string(), message.clone()));
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the emulator refuses only what it can SHOW, so a `RoleArn` the account's IAM holds
    /// no role for is evidence of nothing and bars neither half of the invocation — neither the
    /// run nor the hand-over, which is the convention this module's header states and which the
    /// wire suites, whose targets all name a role the account holds, do not reach.
    ///
    /// This is about the GATE alone: whether a role can be assumed for the invoking rule at all
    /// is asked once before any call is made ([`super::role_assumption`]), which is where a
    /// `RoleArn` naming no role of the account is answered.
    #[test]
    fn a_role_the_store_does_not_hold_bars_nothing() {
        let unheld = role_arn("nobody-created-this");
        let revision = revision_arn("work", 7);
        let cluster = cluster_arn(CLUSTER);
        let iam = given_invocation_role(&[]);
        let attempt = attempt();

        let run = run_task_refusal(&unheld, &attempt, &revision, &cluster, &iam);
        assert_eq!(
            run, None,
            "case {:?}: expected the run to be barred by nothing, got {run:?}",
            "an unheld role making the run"
        );
        let handed = vec![role_arn(EXECUTION_ROLE)];
        let pass = passed_roles_refusal(&unheld, &attempt, &handed, &iam);
        assert_eq!(
            pass, None,
            "case {:?}: expected the hand-over to be barred by nothing, got {pass:?}",
            "an unheld role handing a role over"
        );
    }
}
