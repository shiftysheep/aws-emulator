// SPDX-License-Identifier: CC0-1.0

//! What the gate decides, asked of the policy documents this service itself renders.
//!
//! The RULE under test: a profiling group's resource-based policy authorizes the actions it
//! grants on THAT group alone — its statement's `Resource` is the group's own ARN — so the
//! grant decides a call addressed to that group and refuses one addressed to any other,
//! whatever the two groups' names are; a call nothing in force authorizes carries AWS's
//! refusal sentence, naming the principal that signed, the action it asked for and the ARN of
//! the group it addressed.
//!
//! The rows vary what the rule generalises over: the GROUP the decision is taken against (the
//! granted one, another of the same account and Region, the same name in another Region, a
//! name no group is held under), the ACTION (each one the action group grants, and ones of
//! the namespace it does not), the PRINCIPAL a statement names (the session, the role behind
//! it, the account, another role, another account's role), and the documents in force (a
//! resource grant, an identity grant, an explicit deny in either, a permissions boundary).

use super::{action_for, Caller};
use crate::state::{
    profiling_group_arn, ResourcePolicy, ACTION_GROUP_AGENT_PERMISSIONS, ARN_NAMESPACE,
};

/// The Region the groups of these cases live in, and another one, so a row can ask about the
/// same group NAME in a Region the grant does not name.
const REGION: &str = "us-east-1";
const OTHER_REGION: &str = "eu-west-3";

/// The role an agent's credential speaks for, the session it signs with, and a second role
/// that holds nothing.
const ROLE: &str = "profiler-agent";
const SESSION_NAME: &str = "poster";
const OTHER_ROLE: &str = "another-team";

/// The account every ARN here carries — the one this emulator serves.
fn account() -> String {
    ::engine::emulator_account_id().to_string()
}

/// The ARN of an IAM role of this account.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:role/{name}", account())
}

/// The ARN STS reports for a session of `role`, which is what a refusal names as the
/// principal.
fn session_arn(role: &str) -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/{role}/{SESSION_NAME}",
        account()
    )
}

/// The caller every row is decided for: an assumed-role session of [`ROLE`] holding no
/// identity-based policy of its own, which is the position an agent's credential is in.
fn agent_session() -> Caller {
    Caller {
        arn: session_arn(ROLE),
        principals: vec![
            session_arn(ROLE),
            role_arn(ROLE),
            format!("arn:aws:iam::{}:root", account()),
            account(),
        ],
        ..Caller::default()
    }
}

/// The document a `PutPermission` grant of `principals` on the group `group` renders, as this
/// service renders it — the one the gate is handed.
fn granted(group: &str, region: &str, principals: &[&str]) -> String {
    let mut policy = ResourcePolicy::new("00000000-0000-0000-0000-000000000000");
    policy.grant(
        ACTION_GROUP_AGENT_PERMISSIONS,
        principals.iter().map(|arn| (*arn).to_string()).collect(),
    );
    policy.document(&profiling_group_arn(region, group))
}

/// AWS's refusal of a call no document in force authorizes.
fn not_authorized(principal: &str, action: &str, resource: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} \
         because no identity-based policy allows the {action} action"
    )
}

/// RULE: the grant decides the group it was made on and no other, so the SAME document
/// authorizes a call addressed to that group's ARN and refuses one addressed to another group
/// of the same account and Region, to the same name in another Region, and to a name no group
/// is held under.
#[test]
fn a_grant_authorizes_the_group_it_was_made_on_and_no_other() {
    let action = action_for("PostAgentProfile");
    let document = granted("team-a", REGION, &[&role_arn(ROLE)]);
    // (case, the group ARN the decision is taken against, whether the grant covers it)
    let rows: &[(&str, String, bool)] = &[
        (
            "the group the grant was made on",
            profiling_group_arn(REGION, "team-a"),
            true,
        ),
        (
            "another group of the same account and Region",
            profiling_group_arn(REGION, "team-b"),
            false,
        ),
        (
            "a group whose name extends the granted one",
            profiling_group_arn(REGION, "team-a-staging"),
            false,
        ),
        (
            "the same group name in another Region",
            profiling_group_arn(OTHER_REGION, "team-a"),
            false,
        ),
        (
            "a name this account holds no group under",
            profiling_group_arn(REGION, "never-created"),
            false,
        ),
    ];
    for (case, resource, covered) in rows {
        let refusal = agent_session().refusal(&action, resource, Some(&document));
        let expected = (!covered).then(|| not_authorized(&session_arn(ROLE), &action, resource));
        assert_eq!(
            refusal, expected,
            "case {case:?}: expected {expected:?} for {resource}, got {refusal:?}"
        );
    }
}

/// RULE: a grant covers exactly the actions its action group grants — the catalogue
/// [`crate::state::action_group_actions`] reads off the model's `PutPermission$actionGroup`
/// doc — and no other action of this namespace.
#[test]
fn a_grant_covers_the_actions_its_action_group_grants() {
    let group = profiling_group_arn(REGION, "team-a");
    let document = granted("team-a", REGION, &[&role_arn(ROLE)]);
    let granted_actions = crate::state::action_group_actions(ACTION_GROUP_AGENT_PERMISSIONS);
    assert_eq!(
        granted_actions,
        vec![
            format!("{ARN_NAMESPACE}:ConfigureAgent"),
            format!("{ARN_NAMESPACE}:PostAgentProfile"),
        ],
        "case the action group's catalogue: expected the two agent actions, got \
         {granted_actions:?}"
    );
    // (case, the operation asked about, whether the grant covers it)
    let rows: &[(&str, &str, bool)] = &[
        ("an action the group grants", "PostAgentProfile", true),
        ("the group's other action", "ConfigureAgent", true),
        (
            "another action of this namespace",
            "DescribeProfilingGroup",
            false,
        ),
        ("the policy write itself", "PutPermission", false),
    ];
    for (case, operation, covered) in rows {
        let action = action_for(operation);
        let refusal = agent_session().refusal(&action, &group, Some(&document));
        let expected = (!covered).then(|| not_authorized(&session_arn(ROLE), &action, &group));
        assert_eq!(
            refusal, expected,
            "case {case:?}: expected {expected:?} for {action}, got {refusal:?}"
        );
    }
}

/// RULE: a statement decides the call only where its `Principal` names the principal that
/// signed — by the session ARN, by the role behind it, or by the account it belongs to — and
/// a grant to any other principal authorizes nothing.
#[test]
fn a_grant_authorizes_the_principals_it_names() {
    let action = action_for("PostAgentProfile");
    let group = profiling_group_arn(REGION, "team-a");
    let account_root = format!("arn:aws:iam::{}:root", account());
    // (case, the principals the statement names, whether they cover this caller)
    let rows: &[(&str, Vec<String>, bool)] = &[
        (
            "the role the session speaks for",
            vec![role_arn(ROLE)],
            true,
        ),
        ("the session itself", vec![session_arn(ROLE)], true),
        ("the account the role belongs to", vec![account_root], true),
        (
            "the caller beside another role",
            vec![role_arn(OTHER_ROLE), role_arn(ROLE)],
            true,
        ),
        (
            "another role of the account",
            vec![role_arn(OTHER_ROLE)],
            false,
        ),
        (
            "a session of another role",
            vec![session_arn(OTHER_ROLE)],
            false,
        ),
        (
            "a role of another account",
            vec![format!("arn:aws:iam::210987654321:role/{ROLE}")],
            false,
        ),
    ];
    for (case, principals, covered) in rows {
        let named: Vec<&str> = principals.iter().map(String::as_str).collect();
        let document = granted("team-a", REGION, &named);
        let refusal = agent_session().refusal(&action, &group, Some(&document));
        let expected = (!covered).then(|| not_authorized(&session_arn(ROLE), &action, &group));
        assert_eq!(
            refusal, expected,
            "case {case:?}: expected {expected:?} for {principals:?}, got {refusal:?}"
        );
    }
}

/// RULE: the group's own policy is one half of the decision — the caller's identity-based
/// documents grant on their own within the account, an explicit `Deny` in either refuses
/// whatever the other allows, a permissions boundary caps the grant, and the account's own
/// credential, which holds no IAM policy at all, is not bounded by this gate.
#[test]
fn either_half_of_the_decision_grants_and_either_deny_refuses() {
    let action = action_for("PostAgentProfile");
    let group = profiling_group_arn(REGION, "team-a");
    let allow_identity = format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow",
         "Action":"{ARN_NAMESPACE}:*","Resource":"{group}"}}]}}"#
    );
    let deny_identity = format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Deny",
         "Action":"{ARN_NAMESPACE}:PostAgentProfile","Resource":"*"}}]}}"#
    );
    let deny_resource = format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Deny",
         "Action":"{ARN_NAMESPACE}:PostAgentProfile","Principal":{{"AWS":"{}"}},
         "Resource":"{group}"}}]}}"#,
        role_arn(ROLE)
    );
    let resource_grant = granted("team-a", REGION, &[&role_arn(ROLE)]);
    // (case, the caller, the group's policy, the clause the refusal closes with — `None`
    // where the call is authorized)
    let rows: &[(&str, Caller, Option<String>, Option<String>)] = &[
        (
            "no document in force at all",
            agent_session(),
            None,
            Some(format!(
                "because no identity-based policy allows the {action} action"
            )),
        ),
        (
            "the group's own grant alone",
            agent_session(),
            Some(resource_grant.clone()),
            None,
        ),
        (
            "an identity-based grant alone",
            Caller {
                documents: vec![allow_identity.clone()],
                ..agent_session()
            },
            None,
            None,
        ),
        (
            "an identity-based deny beside the group's grant",
            Caller {
                documents: vec![deny_identity],
                ..agent_session()
            },
            Some(resource_grant.clone()),
            Some("with an explicit deny in an identity-based policy".to_string()),
        ),
        (
            "a deny in the group's own policy beside an identity grant",
            Caller {
                documents: vec![allow_identity.clone()],
                ..agent_session()
            },
            Some(deny_resource),
            Some("with an explicit deny in a resource-based policy".to_string()),
        ),
        (
            "a permissions boundary allowing nothing of this service",
            Caller {
                documents: vec![allow_identity],
                boundary: Some(
                    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow",
                     "Action":"logs:PutLogEvents","Resource":"*"}]}"#
                        .to_string(),
                ),
                ..agent_session()
            },
            Some(resource_grant),
            Some(format!(
                "because no permissions boundary allows the {action} action"
            )),
        ),
        (
            "the account's own published credential, which holds no policy",
            Caller {
                arn: "the account".to_string(),
                account_credential: true,
                ..Caller::default()
            },
            None,
            None,
        ),
    ];
    for (case, caller, policy, clause) in rows {
        let refusal = caller.refusal(&action, &group, policy.as_deref());
        let expected = clause.as_ref().map(|clause| {
            format!(
                "User: {} is not authorized to perform: {action} on resource: {group} {clause}",
                caller.arn
            )
        });
        assert_eq!(
            refusal, expected,
            "case {case:?}: expected {expected:?}, got {refusal:?}"
        );
    }
}
