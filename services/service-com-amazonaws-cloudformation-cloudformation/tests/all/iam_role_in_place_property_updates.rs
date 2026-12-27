// SPDX-License-Identifier: CC0-1.0

//! What a stack UPDATE does to the `AWS::IAM::Role` it already deployed when the new revision
//! states the role's NO-INTERRUPTION properties differently.
//!
//! RULE: a property of a declared resource that the owning service's own calls change on a
//! resource that EXISTS is applied through those calls to the resource the stack already has, so
//! the resource keeps the identity that service gave it and the stack settles `UPDATE_COMPLETE`
//! carrying the declared values; only a property no call of that service moves on an existing
//! resource is a REPLACEMENT. For a role those calls are IAM's own — `UpdateAssumeRolePolicy`
//! ("updates the policy that grants an IAM entity permission to assume a role"), `UpdateRole`
//! ("updates the description or maximum session duration setting of a role"),
//! `PutRolePolicy`/`DeleteRolePolicy`, `AttachRolePolicy`/`DetachRolePolicy`,
//! `PutRolePermissionsBoundary`/`DeleteRolePermissionsBoundary` and `TagRole`/`UntagRole` — and
//! the property no call of IAM moves is the role's NAME, which is also the resource's physical
//! id, so a declaration that renames the role replaces it instead.
//!
//! The rows of [`ROWS`] span what the rule generalises over: WHICH in-place property the new
//! revision states differently (every one of them), the KIND of value it carries (a document, a
//! sentence, a whole number, a list of entries, a list of ARNs, a key/value set), and the shape
//! of the change (a value re-stated, one added where the create stated none, one dropped so the
//! role goes back to IAM's documented default, an entry re-documented beside one removed, and
//! more than one property moved in a single deployment). The last test is the other half: a
//! changed `RoleName`, which keeps going down the replacement path.
//!
//! Every value asserted is read back through IAM's own wire — `GetRole`, `ListRolePolicies`,
//! `GetRolePolicy`, `ListAttachedRolePolicies` and `ListRoleTags` — so what each row proves is
//! what the role really is in the service that holds it, not what the template said.
//!
//! Nothing here waits out a span: each stack is polled to a status no operation is in flight in.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

use crate::iam_identity_immutable_properties::{deploy, redeploy};
use crate::iam_identity_resources::{physical_id, xml_policy_document};
use crate::stack_lifecycle::{
    iam, resource_event_reason, router, xml_text, xml_texts, ACCOUNT_ID,
};

/// Two managed policies of AWS's own namespace, used where a row needs a policy ARN IAM
/// resolves: one to attach and one to move to.
///
/// Source: the published AWS managed policies of those names, addressed by the ARN form every
/// IAM call on a managed policy takes (`AttachRolePolicy$PolicyArn`).
const READ_OBJECTS: &str = "arn:aws:iam::aws:policy/AmazonS3ReadOnlyAccess";
const READ_QUEUES: &str = "arn:aws:iam::aws:policy/AmazonSQSReadOnlyAccess";

/// The session length a role goes back to where a deployment stops declaring
/// `MaxSessionDuration`: `UpdateRole`'s own documentation of that member — "If you do not
/// specify a value for this setting, the default value of one hour is applied".
const DEFAULT_MAX_SESSION_DURATION: &str = "3600";

/// The account ROOT principal, the other shape of principal a role is trusted by: the ARN of
/// the account this emulator answers for ([`ACCOUNT_ID`], which
/// [`an_in_place_role_update_applies_every_property_iam_changes_on_an_existing_role`] checks
/// this ARN still carries).
const ACCOUNT_ROOT: &str = "arn:aws:iam::000000000000:root";

/// A trust policy admitting one SERVICE principal, as a template object.
fn service_trust(principal: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": principal},
            "Action": "sts:AssumeRole",
        }],
    })
}

/// A trust policy admitting the account ROOT, so a row changing the document is not read as
/// being about service principals.
fn account_trust() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": ACCOUNT_ROOT},
            "Action": "sts:AssumeRole",
        }],
    })
}

/// An inline policy entry of the `Policies` list, granting one action.
fn inline_policy(name: &str, action: &str) -> Value {
    json!({
        "PolicyName": name,
        "PolicyDocument": {
            "Version": "2012-10-17",
            "Statement": [{"Effect": "Allow", "Action": action, "Resource": "*"}],
        },
    })
}

/// What one row asserts about the role IAM holds once the update has settled.
enum Check {
    /// A member `GetRole` reports on the role itself, and the value it must then carry.
    Member(&'static str, &'static str),
    /// A pointer into the trust policy `GetRole` reports, and the principal it must name.
    Trust(&'static str, &'static str),
    /// The inline policies the role must then carry, each as `(PolicyName, the one action its
    /// document grants)` — exactly these and none besides.
    Inline(&'static [(&'static str, &'static str)]),
    /// The managed policy ARNs attached to the role, exactly these.
    Attached(&'static [&'static str]),
    /// The tags the role must then carry, exactly these.
    Tags(&'static [(&'static str, &'static str)]),
}

/// One row: the property the two revisions state differently, and what IAM must report for the
/// role afterwards.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The `RoleName` both revisions pin, which is what makes the change an in-place one.
    role: &'static str,
    /// The properties beside that name, as the create states them and as the update does.
    before: fn() -> Value,
    after: fn() -> Value,
    checks: &'static [Check],
}

const ROWS: &[Row] = &[
    // The trust policy, the property the type requires: a document, re-pointed from a service
    // principal at the account root.
    Row {
        case: "the trust policy, re-pointed at another kind of principal",
        stack: "cfn-role-inplace-trust",
        role: "cfn-role-inplace-trust",
        before: || json!({"AssumeRolePolicyDocument": service_trust("ec2.amazonaws.com")}),
        after: || json!({"AssumeRolePolicyDocument": account_trust()}),
        checks: &[Check::Trust("/Statement/0/Principal/AWS", ACCOUNT_ROOT)],
    },
    // A sentence, stated where the create stated none.
    Row {
        case: "a description, stated where the create declared none",
        stack: "cfn-role-inplace-described",
        role: "cfn-role-inplace-described",
        before: || json!({"AssumeRolePolicyDocument": service_trust("ec2.amazonaws.com")}),
        after: || {
            json!({
                "AssumeRolePolicyDocument": service_trust("ec2.amazonaws.com"),
                "Description": "the wording the update carries",
            })
        },
        checks: &[Check::Member("Description", "the wording the update carries")],
    },
    // A whole number, raised to the ceiling the member admits.
    Row {
        case: "the maximum session length, raised",
        stack: "cfn-role-inplace-session",
        role: "cfn-role-inplace-session",
        before: || {
            json!({
                "AssumeRolePolicyDocument": service_trust("ec2.amazonaws.com"),
                "MaxSessionDuration": 7200,
            })
        },
        after: || {
            json!({
                "AssumeRolePolicyDocument": service_trust("ec2.amazonaws.com"),
                "MaxSessionDuration": 43200,
            })
        },
        checks: &[Check::Member("MaxSessionDuration", "43200")],
    },
    // ...and the same number DROPPED, which puts the role back on IAM's documented default
    // rather than leaving the value the deployment stopped asking for.
    Row {
        case: "the maximum session length, no longer declared",
        stack: "cfn-role-inplace-session-dropped",
        role: "cfn-role-inplace-session-dropped",
        before: || {
            json!({
                "AssumeRolePolicyDocument": service_trust("ec2.amazonaws.com"),
                "MaxSessionDuration": 7200,
            })
        },
        after: || json!({"AssumeRolePolicyDocument": service_trust("ec2.amazonaws.com")}),
        checks: &[Check::Member(
            "MaxSessionDuration",
            DEFAULT_MAX_SESSION_DURATION,
        )],
    },
    // A list of ENTRIES: one inline policy re-documented and another dropped off the role.
    Row {
        case: "the inline policies, one re-documented and one dropped",
        stack: "cfn-role-inplace-inline",
        role: "cfn-role-inplace-inline",
        before: || {
            json!({
                "AssumeRolePolicyDocument": service_trust("ec2.amazonaws.com"),
                "Policies": [
                    inline_policy("reads", "s3:GetObject"),
                    inline_policy("drains", "sqs:ReceiveMessage"),
                ],
            })
        },
        after: || {
            json!({
                "AssumeRolePolicyDocument": service_trust("ec2.amazonaws.com"),
                "Policies": [inline_policy("reads", "s3:PutObject")],
            })
        },
        checks: &[Check::Inline(&[("reads", "s3:PutObject")])],
    },
    // A list of ARNs: one managed policy attached and the one the create attached detached.
    Row {
        case: "the attached managed policies, one swapped for another",
        stack: "cfn-role-inplace-attached",
        role: "cfn-role-inplace-attached",
        before: || {
            json!({
                "AssumeRolePolicyDocument": service_trust("ec2.amazonaws.com"),
                "ManagedPolicyArns": [READ_OBJECTS],
            })
        },
        after: || {
            json!({
                "AssumeRolePolicyDocument": service_trust("ec2.amazonaws.com"),
                "ManagedPolicyArns": [READ_QUEUES],
            })
        },
        checks: &[Check::Attached(&[READ_QUEUES])],
    },
    // A key/value set: one tag re-valued and one dropped.
    Row {
        case: "the tags, one re-valued and one dropped",
        stack: "cfn-role-inplace-tags",
        role: "cfn-role-inplace-tags",
        before: || {
            json!({
                "AssumeRolePolicyDocument": service_trust("ec2.amazonaws.com"),
                "Tags": [
                    {"Key": "owner", "Value": "platform"},
                    {"Key": "tier", "Value": "gold"},
                ],
            })
        },
        after: || {
            json!({
                "AssumeRolePolicyDocument": service_trust("ec2.amazonaws.com"),
                "Tags": [{"Key": "owner", "Value": "orders"}],
            })
        },
        checks: &[Check::Tags(&[("owner", "orders")])],
    },
    // The CEILING on everything the role's policies grant, moved to another policy.
    Row {
        case: "the permissions boundary, moved to another policy",
        stack: "cfn-role-inplace-boundary",
        role: "cfn-role-inplace-boundary",
        before: || {
            json!({
                "AssumeRolePolicyDocument": service_trust("ec2.amazonaws.com"),
                "PermissionsBoundary": READ_OBJECTS,
            })
        },
        after: || {
            json!({
                "AssumeRolePolicyDocument": service_trust("ec2.amazonaws.com"),
                "PermissionsBoundary": READ_QUEUES,
            })
        },
        checks: &[Check::Member("PermissionsBoundaryArn", READ_QUEUES)],
    },
    // More than one in-place property moved in ONE deployment, which is the shape a client's
    // own edit of a role most often takes.
    Row {
        case: "the trust policy and the description, both moved in one deployment",
        stack: "cfn-role-inplace-pair",
        role: "cfn-role-inplace-pair",
        before: || {
            json!({
                "AssumeRolePolicyDocument": service_trust("ec2.amazonaws.com"),
                "Description": "the wording the create carried",
            })
        },
        after: || {
            json!({
                "AssumeRolePolicyDocument": service_trust("lambda.amazonaws.com"),
                "Description": "the wording the update carries",
            })
        },
        checks: &[
            Check::Trust("/Statement/0/Principal/Service", "lambda.amazonaws.com"),
            Check::Member("Description", "the wording the update carries"),
        ],
    },
];

/// The one-resource template a row deploys: the role under the name the row pins, carrying
/// `properties`.
fn template(role: &str, mut properties: Value) -> String {
    properties["RoleName"] = json!(role);
    json!({"Resources": {"Role": {"Type": "AWS::IAM::Role", "Properties": properties}}})
        .to_string()
}

/// `GetRole` for one role, answered with the XML body IAM reports.
async fn get_role(router: &MultiServiceRouter, case: &str, role: &str) -> String {
    let (code, body) = iam(router, "GetRole", &[("RoleName", role)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected IAM to hold the role {role:?}, got {code} {body}"
    );
    body
}

/// The `(RoleId, Arn)` pair IAM reports for one role — the identity an in-place change must
/// leave exactly where it was.
async fn identity(router: &MultiServiceRouter, case: &str, role: &str) -> (String, String) {
    let body = get_role(router, case, role).await;
    (
        xml_text(&body, "RoleId").unwrap_or_default(),
        xml_text(&body, "Arn").unwrap_or_default(),
    )
}

/// The one action a policy document IAM reports grants, read through the percent-decode IAM's
/// own documentation prescribes for a reported document.
fn granted_action(body: &str, tag: &str) -> Option<String> {
    let document = xml_policy_document(body, tag)?;
    let parsed: Value = serde_json::from_str(&document).ok()?;
    parsed
        .pointer("/Statement/0/Action")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Assert one [`Check`] against the role IAM holds.
async fn assert_check(router: &MultiServiceRouter, case: &str, role: &str, check: &Check) {
    match check {
        Check::Member(name, expected) => {
            let body = get_role(router, case, role).await;
            let reported = xml_text(&body, name);
            assert_eq!(
                reported.as_deref(),
                Some(*expected),
                "case {case:?}: expected GetRole to report {name} as {expected:?}, got \
                 {reported:?} in {body}"
            );
        }
        Check::Trust(pointer, principal) => {
            let body = get_role(router, case, role).await;
            let document = xml_policy_document(&body, "AssumeRolePolicyDocument")
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected GetRole to report a trust policy, got {body}")
                });
            let parsed: Value = serde_json::from_str(&document).unwrap_or(Value::Null);
            let reported = parsed.pointer(pointer).and_then(Value::as_str);
            assert_eq!(
                reported,
                Some(*principal),
                "case {case:?}: expected the trust policy to name {principal:?} at {pointer}, got \
                 {document:?}"
            );
        }
        Check::Inline(expected) => {
            let (code, body) = iam(router, "ListRolePolicies", &[("RoleName", role)]).await;
            assert_eq!(
                code, 200,
                "case {case:?}: expected ListRolePolicies to answer, got {code} {body}"
            );
            let mut held = xml_texts(&body, "member");
            held.sort();
            let mut wanted: Vec<String> =
                expected.iter().map(|(name, _)| name.to_string()).collect();
            wanted.sort();
            assert_eq!(
                held, wanted,
                "case {case:?}: expected the role to carry exactly the inline policies \
                 {wanted:?}, got {held:?}"
            );
            for (name, action) in *expected {
                let (code, body) = iam(
                    router,
                    "GetRolePolicy",
                    &[("RoleName", role), ("PolicyName", name)],
                )
                .await;
                assert_eq!(
                    code, 200,
                    "case {case:?}: expected GetRolePolicy({name:?}) to answer, got {code} {body}"
                );
                let granted = granted_action(&body, "PolicyDocument");
                assert_eq!(
                    granted.as_deref(),
                    Some(*action),
                    "case {case:?}: expected the inline policy {name:?} to grant {action:?}, got \
                     {granted:?} in {body}"
                );
            }
        }
        Check::Attached(expected) => {
            let (code, body) = iam(router, "ListAttachedRolePolicies", &[("RoleName", role)]).await;
            assert_eq!(
                code, 200,
                "case {case:?}: expected ListAttachedRolePolicies to answer, got {code} {body}"
            );
            let mut held = xml_texts(&body, "PolicyArn");
            held.sort();
            let mut wanted: Vec<String> = expected.iter().map(|arn| arn.to_string()).collect();
            wanted.sort();
            assert_eq!(
                held, wanted,
                "case {case:?}: expected the role to carry exactly the attached policies \
                 {wanted:?}, got {held:?}"
            );
        }
        Check::Tags(expected) => {
            let (code, body) = iam(router, "ListRoleTags", &[("RoleName", role)]).await;
            assert_eq!(
                code, 200,
                "case {case:?}: expected ListRoleTags to answer, got {code} {body}"
            );
            let mut held: Vec<(String, String)> = xml_texts(&body, "Key")
                .into_iter()
                .zip(xml_texts(&body, "Value"))
                .collect();
            held.sort();
            let mut wanted: Vec<(String, String)> = expected
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect();
            wanted.sort();
            assert_eq!(
                held, wanted,
                "case {case:?}: expected the role to carry exactly the tags {wanted:?}, got \
                 {held:?}"
            );
        }
    }
}

/// Why the role failed to update, as the stack's own event for it says — which is where a
/// refusal of this path is reported, the stack-level reason carrying only which resources
/// failed.
async fn update_failure(router: &MultiServiceRouter, stack: &str) -> String {
    resource_event_reason(router, stack, "Role", resource_status::UPDATE_FAILED).await
}

/// RULE: every property of `AWS::IAM::Role` that IAM's own calls change on a role that EXISTS is
/// applied to the role the stack already has — the stack settles `UPDATE_COMPLETE`, the role
/// keeps its name, its unique id and its ARN, and IAM reports the values the new revision
/// declared.
#[tokio::test]
async fn an_in_place_role_update_applies_every_property_iam_changes_on_an_existing_role() {
    assert!(
        ACCOUNT_ROOT.contains(ACCOUNT_ID),
        "the root principal {ACCOUNT_ROOT:?} must name the account this emulator answers for \
         ({ACCOUNT_ID})"
    );
    for row in ROWS {
        let case = row.case;
        let router = router();

        let (created, reason) = deploy(
            &router,
            case,
            row.stack,
            &template(row.role, (row.before)()),
        )
        .await;
        assert_eq!(
            created,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the create to complete, got {created:?} ({reason:?})"
        );
        let deployed_id = physical_id(&router, row.stack, "Role").await;
        assert_eq!(
            deployed_id, row.role,
            "case {case:?}: expected the stack to report the declared role name, got \
             {deployed_id:?}"
        );
        let before = identity(&router, case, row.role).await;

        let (updated, reason) =
            redeploy(&router, case, row.stack, &template(row.role, (row.after)())).await;
        assert_eq!(
            updated,
            status::UPDATE_COMPLETE,
            "case {case:?}: expected the in-place update to complete, got {updated:?} ({reason:?}) \
             because {:?}",
            update_failure(&router, row.stack).await
        );

        let in_force = physical_id(&router, row.stack, "Role").await;
        assert_eq!(
            in_force, deployed_id,
            "case {case:?}: expected the change to reach the role that exists, got the physical \
             id {in_force:?}"
        );
        let after = identity(&router, case, row.role).await;
        assert_eq!(
            after, before,
            "case {case:?}: expected the role to keep the identity IAM gave it, got {after:?}"
        );

        for check in row.checks {
            assert_check(&router, case, row.role, check).await;
        }
    }
}

/// RULE (the other half): the one property of the type no IAM call moves on an existing role is
/// the NAME that is also the resource's physical id, so a declaration that renames the role
/// REPLACES it — a new role is created under the declared name, the logical id is pointed at it,
/// and the role it superseded is left standing where the declaration says to retain it.
#[tokio::test]
async fn renaming_a_role_replaces_it_and_retains_the_role_it_superseded() {
    let case = "a stack update that renames the role it deployed, retaining what it replaces";
    let router = router();
    let stack = "cfn-role-renamed";
    let first = "cfn-role-renamed-first";
    let second = "cfn-role-renamed-second";
    let body = |role: &str| {
        json!({"Resources": {"Role": {
            "Type": "AWS::IAM::Role",
            "UpdateReplacePolicy": "Retain",
            "Properties": {
                "RoleName": role,
                "AssumeRolePolicyDocument": service_trust("ec2.amazonaws.com"),
            },
        }}})
        .to_string()
    };

    let (created, reason) = deploy(&router, case, stack, &body(first)).await;
    assert_eq!(
        created,
        status::CREATE_COMPLETE,
        "case {case:?}: expected the create to complete, got {created:?} ({reason:?})"
    );
    let deployed_id = physical_id(&router, stack, "Role").await;
    assert_eq!(
        deployed_id, first,
        "case {case:?}: expected the stack to report the declared role name, got {deployed_id:?}"
    );
    let before = identity(&router, case, first).await;

    let (updated, reason) = redeploy(&router, case, stack, &body(second)).await;
    assert_eq!(
        updated,
        status::UPDATE_COMPLETE,
        "case {case:?}: expected the renaming update to complete, got {updated:?} ({reason:?}) \
         because {:?}",
        update_failure(&router, stack).await
    );
    let in_force = physical_id(&router, stack, "Role").await;
    assert_eq!(
        in_force, second,
        "case {case:?}: expected the logical id to point at the role the update declared, got \
         {in_force:?}"
    );
    let after = identity(&router, case, second).await;
    assert_ne!(
        after.0, before.0,
        "case {case:?}: expected the replacement to be another role, got the unique id \
         {:?} again",
        after.0
    );

    // The role the update replaced is retained, so IAM still holds it under its own name.
    let (code, held) = iam(&router, "GetRole", &[("RoleName", first)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected the retained role {first:?} to be left standing, got {code} \
         {held}"
    );
}
