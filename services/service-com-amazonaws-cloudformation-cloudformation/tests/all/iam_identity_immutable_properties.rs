// SPDX-License-Identifier: CC0-1.0

//! What a stack UPDATE does to an IAM identity whose declaration restates a property IAM fixes
//! when it creates the resource, what such an update publishes for the resource afterwards, and
//! what a create the owning service refused leaves behind.
//!
//! Three rules, each asserted over a table whose rows differ along what it generalises over:
//!
//! 1. **A property of a resource type that no call of its owning service changes on a resource
//!    that exists makes an update which states it differently a REPLACEMENT**: CloudFormation
//!    creates a new physical resource, points the logical id at it and deletes the one it
//!    replaced, and the stack settles `UPDATE_COMPLETE`. A property that service DOES change on
//!    an existing resource is the other half: the resource keeps its identity and the change
//!    reaches it in place. The rows span both types whose path IAM fixes at creation
//!    (`AWS::IAM::Role`, `AWS::IAM::ManagedPolicy`), both kinds of value that are fixed (a path
//!    and a description) and both verdicts (replaced, changed in place).
//!
//! 2. **An update that moves a property the resource's ARN is BUILT FROM republishes that
//!    attribute**, so a stack output reading it reports the ARN the owning service resolves. The
//!    rows span setting a path on a resource created without one, moving it, and dropping the
//!    property altogether.
//!
//! 3. **A create the owning service refused leaves nothing behind**: where the entity was
//!    already created and a later call of the same create was refused, the resource handler
//!    withdraws what it made, so the rolled-back stack leaves no IAM entity. The rows span the
//!    four identity types a stack creates and the two shapes of follow-on call that can be
//!    refused (an attachment, a membership).
//!
//! Everything goes over the wire each service speaks — awsQuery for CloudFormation and for IAM —
//! through the router `stack_lifecycle.rs` builds, which mounts IAM beside CloudFormation on one
//! engine, exactly as the production router does.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::iam_identity_resources::{physical_id, policy_document, trust_policy};
use crate::stack_lifecycle::{
    acknowledging_iam, call, create_stack, iam, member, resource_event_reason, router,
    settled_stack, xml_text, xml_texts, ACCOUNT_ID,
};

/// The two IAM identity types whose PATH is fixed when IAM creates the resource, plus the two
/// this suite's other tables drive, spelled once each.
const IAM_ROLE: &str = "AWS::IAM::Role";
const IAM_MANAGED_POLICY: &str = "AWS::IAM::ManagedPolicy";
const IAM_USER: &str = "AWS::IAM::User";
const IAM_INSTANCE_PROFILE: &str = "AWS::IAM::InstanceProfile";

/// Deploy `template` as stack `stack` and answer the status it settles on, with the reason it
/// reported.
///
/// Visible to the sibling suites of this target: driving a stack through a create and an UPDATE
/// is the convention every suite that decides something about an update of an IAM identity needs
/// (`iam_role_in_place_property_updates.rs`), so the three helpers are written once here.
pub(crate) async fn deploy(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    template: &str,
) -> (String, Option<String>) {
    let (status, body) = create_stack(router, stack, template, &acknowledging_iam(&[])).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack({stack}) answered {status}: {body}"
    );
    settled(router, case, stack).await
}

/// Update stack `stack` to `template` and answer the status it settles on, with its reason.
pub(crate) async fn redeploy(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    template: &str,
) -> (String, Option<String>) {
    let mut members = vec![
        member("StackName", stack),
        member("TemplateBody", template),
    ];
    members.extend(acknowledging_iam(&[]));
    let (status, body) = call(router, "UpdateStack", &members).await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateStack({stack}) answered {status}: {body}"
    );
    settled(router, case, stack).await
}

/// Poll the stack until the operation in flight on it has settled, and answer its
/// `StackStatus` and `StackStatusReason`.
///
/// A REPLACEMENT is carried out in more than one pass — the new physical resource is created
/// and the one it supersedes is taken down afterwards — so what this waits for is the CONDITION
/// (a status no operation is still in flight in), never a fixed span.
async fn settled(router: &MultiServiceRouter, case: &str, stack: &str) -> (String, Option<String>) {
    let body = settled_stack(router, case, stack).await;
    (
        xml_text(&body, "StackStatus").unwrap_or_default(),
        xml_text(&body, "StackStatusReason"),
    )
}

/// IAM's own read of the resource `physical_id` names, addressed the way a client addresses
/// that kind of resource: a role and a user by name, a managed policy by its ARN, an instance
/// profile by name.
async fn held(
    router: &MultiServiceRouter,
    resource_type: &str,
    physical_id: &str,
) -> (u16, String) {
    match resource_type {
        IAM_ROLE => iam(router, "GetRole", &[("RoleName", physical_id)]).await,
        IAM_MANAGED_POLICY => iam(router, "GetPolicy", &[("PolicyArn", physical_id)]).await,
        IAM_USER => iam(router, "GetUser", &[("UserName", physical_id)]).await,
        IAM_INSTANCE_PROFILE => {
            iam(
                router,
                "GetInstanceProfile",
                &[("InstanceProfileName", physical_id)],
            )
            .await
        }
        other => panic!("no IAM read is written here for {other}"),
    }
}

/// The base properties a declaration of `resource_type` carries whatever the row under test
/// restates: the members IAM requires of that type.
fn base_properties(resource_type: &str) -> Value {
    match resource_type {
        IAM_ROLE => json!({"AssumeRolePolicyDocument": trust_policy()}),
        IAM_MANAGED_POLICY => json!({"PolicyDocument": policy_document("s3:GetObject")}),
        other => panic!("no base properties are written here for {other}"),
    }
}

/// One row of the replacement table: which type, which property the update restates, and what
/// the restatement does to the resource.
struct ReplacementRow {
    case: &'static str,
    stack: &'static str,
    resource_type: &'static str,
    /// The property the two deployments state differently.
    property: &'static str,
    /// Its value in the first deployment, and in the update.
    before: fn() -> Value,
    after: fn() -> Value,
    /// Whether the update must REPLACE the resource rather than change the one that exists.
    replaced: bool,
    /// The member IAM's own read of the resource reports the change under, and the value it
    /// must then report — so the assertion is on the resource IAM holds, not on the template.
    reported_as: &'static str,
    reported_after: &'static str,
}

/// The one-resource template a [`ReplacementRow`] deploys, carrying `value` for the property
/// under test. The resource is NOT named by the template: CloudFormation generates the name,
/// which is what lets a replacement be created beside the resource it supersedes.
fn subject_template(row: &ReplacementRow, value: Value) -> String {
    let mut properties = base_properties(row.resource_type);
    properties[row.property] = value;
    json!({
        "Resources": {"Subject": {"Type": row.resource_type, "Properties": properties}},
    })
    .to_string()
}

/// RULE: a property of a resource type that no call of its owning service changes on a resource
/// that EXISTS — one the resource reference publishes with "Update requires: `Replacement`" — is
/// not a change that cannot be applied: the update creates a NEW physical resource under the
/// declared value, points the logical id at it and deletes the one it replaced, and the stack
/// settles `UPDATE_COMPLETE`. A property that service DOES change on an existing resource keeps
/// the resource's identity and reaches it in place.
#[tokio::test]
async fn restating_an_immutable_iam_property_replaces_the_resource() {
    let rows = [
        // The path of a ROLE: part of the role's ARN, and `UpdateRole` takes a role's
        // description and its maximum session length and nothing else.
        ReplacementRow {
            case: "a role moved to another path",
            stack: "cfniam-role-path",
            resource_type: IAM_ROLE,
            property: "Path",
            before: || json!("/sim2real/a/"),
            after: || json!("/sim2real/b/"),
            replaced: true,
            reported_as: "Path",
            reported_after: "/sim2real/b/",
        },
        // ...against the one property of the same type `UpdateRole` DOES take, which must not
        // replace anything.
        ReplacementRow {
            case: "a role re-worded",
            stack: "cfniam-role-described",
            resource_type: IAM_ROLE,
            property: "Description",
            before: || json!("the wording the create carried"),
            after: || json!("the wording the update carries"),
            replaced: false,
            reported_as: "Description",
            reported_after: "the wording the update carries",
        },
        // The path of a MANAGED POLICY: part of the policy's ARN, which is the handle every IAM
        // call on a managed policy takes.
        ReplacementRow {
            case: "a managed policy moved to another path",
            stack: "cfniam-policy-path",
            resource_type: IAM_MANAGED_POLICY,
            property: "Path",
            before: || json!("/sim2real/a/"),
            after: || json!("/sim2real/b/"),
            replaced: true,
            reported_as: "Path",
            reported_after: "/sim2real/b/",
        },
        // ...and its description, which only `CreatePolicy` takes: a second KIND of fixed value
        // on the same type, so the rule is not read as being about paths.
        ReplacementRow {
            case: "a managed policy re-worded",
            stack: "cfniam-policy-described",
            resource_type: IAM_MANAGED_POLICY,
            property: "Description",
            before: || json!("the wording the create carried"),
            after: || json!("the wording the update carries"),
            replaced: true,
            reported_as: "Description",
            reported_after: "the wording the update carries",
        },
        // ...against the property of that type IAM does change on a policy that exists: a new
        // document is a new VERSION of the same policy, set as the default one, so the policy
        // keeps its ARN and `GetPolicy` reports the second version in force.
        ReplacementRow {
            case: "a managed policy whose document the update rewrites",
            stack: "cfniam-policy-document",
            resource_type: IAM_MANAGED_POLICY,
            property: "PolicyDocument",
            before: || policy_document("s3:GetObject"),
            after: || policy_document("s3:PutObject"),
            replaced: false,
            reported_as: "DefaultVersionId",
            reported_after: "v2",
        },
    ];

    for row in rows {
        let case = row.case;
        let router = router();
        let (status, reason) = deploy(
            &router,
            case,
            row.stack,
            &subject_template(&row, (row.before)()),
        )
        .await;
        assert_eq!(
            status, "CREATE_COMPLETE",
            "case {case:?}: expected the create to complete, got {status:?} ({reason:?})"
        );
        let created = physical_id(&router, row.stack, "Subject").await;

        let (status, reason) = redeploy(
            &router,
            case,
            row.stack,
            &subject_template(&row, (row.after)()),
        )
        .await;
        assert_eq!(
            status, "UPDATE_COMPLETE",
            "case {case:?}: expected the update to complete, got {status:?} ({reason:?}); \
             the resource reported {:?}",
            resource_event_reason(
                &router,
                row.stack,
                "Subject",
                service_com_amazonaws_cloudformation_cloudformation::state::resource_status::UPDATE_FAILED,
            )
            .await
        );
        let in_force = physical_id(&router, row.stack, "Subject").await;
        if row.replaced {
            assert_ne!(
                in_force, created,
                "case {case:?}: expected the update to replace the resource, \
                 got the same physical id {in_force:?}"
            );
            let (code, body) = held(&router, row.resource_type, &created).await;
            assert_eq!(
                code, 404,
                "case {case:?}: expected the resource the update replaced to be gone from IAM, \
                 got {code}: {body}"
            );
        } else {
            assert_eq!(
                in_force, created,
                "case {case:?}: expected the change to reach the resource that exists, \
                 got a new physical id"
            );
        }
        let (code, body) = held(&router, row.resource_type, &in_force).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected IAM to hold the resource the stack reports, got {code}: \
             {body}"
        );
        assert_eq!(
            xml_text(&body, row.reported_as).as_deref(),
            Some(row.reported_after),
            "case {case:?}: expected IAM to report {} as {:?}, got {body}",
            row.reported_as,
            row.reported_after
        );
    }
}

/// The `Fn::GetAtt`-published ARN of the user a stack declares, and the ARN IAM reports for the
/// same user right now.
async fn published_and_held_arn(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> (String, String) {
    let body = settled_stack(router, case, stack).await;
    let published = xml_texts(&body, "OutputKey")
        .into_iter()
        .zip(xml_texts(&body, "OutputValue"))
        .find(|(key, _)| key == "UserArn")
        .map(|(_, value)| value)
        .unwrap_or_else(|| panic!("case {case:?}: expected the stack to publish UserArn, {body}"));
    let user_name = physical_id(router, stack, "User").await;
    let (code, body) = iam(router, "GetUser", &[("UserName", &user_name)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected IAM to hold the user the stack created, got {code}: {body}"
    );
    let reported = xml_text(&body, "Arn")
        .unwrap_or_else(|| panic!("case {case:?}: expected GetUser to report an Arn, {body}"));
    (published, reported)
}

/// RULE: an update that moves a property the resource's ARN is BUILT FROM republishes that
/// attribute, so what the stack publishes for `Fn::GetAtt <resource>.Arn` is the ARN the owning
/// service resolves rather than the one computed when the resource was created.
#[tokio::test]
async fn moving_a_user_republishes_the_arn_its_outputs_carry() {
    /// The template the row deploys: a user whose name CloudFormation generates, at `path`
    /// where the row states one, publishing its ARN.
    fn user_template(path: Option<&str>) -> String {
        let mut properties = json!({});
        if let Some(path) = path {
            properties["Path"] = json!(path);
        }
        json!({
            "Resources": {"User": {"Type": IAM_USER, "Properties": properties}},
            "Outputs": {"UserArn": {"Value": {"Fn::GetAtt": ["User", "Arn"]}}},
        })
        .to_string()
    }

    let stack = "cfniam-user-path";
    let router = router();
    let (status, reason) = deploy(&router, "the create", stack, &user_template(None)).await;
    assert_eq!(
        status, "CREATE_COMPLETE",
        "expected the create to complete, got {status:?} ({reason:?})"
    );
    let (published, reported) = published_and_held_arn(&router, "the create", stack).await;
    assert_eq!(
        published, reported,
        "expected the created user's output to be the ARN IAM reports"
    );

    // The three moves one path property admits, each from where the deployment before it left
    // the user: a path given to a user created without one, a path moved to another, and the
    // property dropped so the user goes back to IAM's own default.
    let rows: [(&str, Option<&str>, &str); 3] = [
        ("a path given to a user created without one", Some("/sim2real/a/"), "/sim2real/a/"),
        ("a path moved to another", Some("/sim2real/b/"), "/sim2real/b/"),
        ("the path dropped", None, "/"),
    ];
    for (case, declared, expected_path) in rows {
        let (status, reason) = redeploy(&router, case, stack, &user_template(declared)).await;
        assert_eq!(
            status, "UPDATE_COMPLETE",
            "case {case:?}: expected the update to complete, got {status:?} ({reason:?})"
        );
        let (published, reported) = published_and_held_arn(&router, case, stack).await;
        assert_eq!(
            published, reported,
            "case {case:?}: expected the stack output to be the ARN IAM reports for the user"
        );
        let user_name = physical_id(&router, stack, "User").await;
        assert_eq!(
            published,
            format!("arn:aws:iam::{ACCOUNT_ID}:user{expected_path}{user_name}"),
            "case {case:?}: expected the published ARN to carry the declared path"
        );
    }
}

/// One row of the rolled-back-create table: a declaration whose entity IAM creates and whose
/// NEXT call IAM refuses, so the create fails with the resource already made.
struct RefusedCreateRow {
    case: &'static str,
    stack: &'static str,
    resource_type: &'static str,
    /// The name the template gives the resource, which is how IAM is asked about it afterwards.
    name: &'static str,
    /// The whole `Properties` of the one declared resource, including the member that makes the
    /// follow-on call fail.
    properties: fn() -> Value,
    /// The physical id IAM is addressed by, derived from the declared name.
    addressed_by: fn(&'static str) -> String,
}

/// RULE: a create the owning service refused leaves NOTHING behind — where the entity was
/// already created and a later call of the same create was refused, the resource handler
/// withdraws what it made — so after the stack reports `ROLLBACK_COMPLETE` the owning service
/// no longer holds the entity.
#[tokio::test]
async fn a_rolled_back_create_leaves_no_iam_entity_behind() {
    /// An ARN in AWS's own managed-policy namespace that names no published policy, which is
    /// what an attach of it is refused for.
    const UNKNOWN_POLICY: &str = "arn:aws:iam::aws:policy/Sim2realNoSuchManagedPolicy";
    /// A role name the account does not hold, which is what a call naming it is refused for.
    const UNKNOWN_ROLE: &str = "sim2real-no-such-role";

    let rows = [
        // A USER whose create succeeds and whose policy ATTACHMENT is refused.
        RefusedCreateRow {
            case: "a user whose managed-policy attachment is refused",
            stack: "cfniam-rb-user-attach",
            resource_type: IAM_USER,
            name: "cfniam-rb-attach-user",
            properties: || {
                json!({
                    "UserName": "cfniam-rb-attach-user",
                    "ManagedPolicyArns": [UNKNOWN_POLICY],
                })
            },
            addressed_by: |name| name.to_string(),
        },
        // ...and one whose MEMBERSHIP is refused: a second shape of follow-on call on the same
        // type, so the rule is not read as being about attachments.
        RefusedCreateRow {
            case: "a user whose group membership is refused",
            stack: "cfniam-rb-user-group",
            resource_type: IAM_USER,
            name: "cfniam-rb-group-user",
            properties: || {
                json!({
                    "UserName": "cfniam-rb-group-user",
                    "Groups": ["sim2real-no-such-group"],
                })
            },
            addressed_by: |name| name.to_string(),
        },
        // A ROLE in the same position.
        RefusedCreateRow {
            case: "a role whose managed-policy attachment is refused",
            stack: "cfniam-rb-role",
            resource_type: IAM_ROLE,
            name: "cfniam-rb-role",
            properties: || {
                json!({
                    "RoleName": "cfniam-rb-role",
                    "AssumeRolePolicyDocument": trust_policy(),
                    "ManagedPolicyArns": [UNKNOWN_POLICY],
                })
            },
            addressed_by: |name| name.to_string(),
        },
        // A MANAGED POLICY whose attachment to an identity the account does not hold is
        // refused; IAM is asked about it by the ARN its name and default path spell.
        RefusedCreateRow {
            case: "a managed policy whose attachment is refused",
            stack: "cfniam-rb-policy",
            resource_type: IAM_MANAGED_POLICY,
            name: "cfniam-rb-policy",
            properties: || {
                json!({
                    "ManagedPolicyName": "cfniam-rb-policy",
                    "PolicyDocument": policy_document("s3:GetObject"),
                    "Roles": [UNKNOWN_ROLE],
                })
            },
            addressed_by: |name| format!("arn:aws:iam::{ACCOUNT_ID}:policy/{name}"),
        },
        // An INSTANCE PROFILE whose role IAM will not put in it.
        RefusedCreateRow {
            case: "an instance profile whose role cannot be added",
            stack: "cfniam-rb-profile",
            resource_type: IAM_INSTANCE_PROFILE,
            name: "cfniam-rb-profile",
            properties: || {
                json!({
                    "InstanceProfileName": "cfniam-rb-profile",
                    "Roles": [UNKNOWN_ROLE],
                })
            },
            addressed_by: |name| name.to_string(),
        },
    ];

    for row in rows {
        let case = row.case;
        let router = router();
        let template = json!({
            "Resources": {"Subject": {
                "Type": row.resource_type,
                "Properties": (row.properties)(),
            }},
        })
        .to_string();
        let (status, reason) = deploy(&router, case, row.stack, &template).await;
        assert_eq!(
            status, "ROLLBACK_COMPLETE",
            "case {case:?}: expected the refused create to roll the stack back, got {status:?} \
             ({reason:?})"
        );
        let (code, body) = held(&router, row.resource_type, &(row.addressed_by)(row.name)).await;
        assert_eq!(
            code, 404,
            "case {case:?}: expected the rolled-back stack to leave no entity in IAM, got \
             {code}: {body}"
        );
    }
}
