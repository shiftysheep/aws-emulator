// SPDX-License-Identifier: CC0-1.0

//! The managed-policy ARNs a deploying toolkit's roles name, end to end over the awsQuery
//! wire.
//!
//! RULE: an ARN in AWS's own managed-policy namespace (`arn:aws:iam::aws:policy<path><name>`)
//! that AWS PUBLISHES resolves to that policy, so `GetPolicy` reports it and every operation
//! taking a `PolicyArn` accepts it — `AttachRolePolicy`, `AttachUserPolicy` and
//! `PutRolePermissionsBoundary` answer 200 and the identity then lists the attachment — while
//! `NoSuchEntityException` (404, `NoSuchEntity`) is reserved for an ARN that resolves to NO
//! policy at all. The published namespace this emulator answers from is its catalog of
//! AWS-managed policies (`state::AWS_MANAGED_POLICIES`), so a policy AWS publishes and the
//! catalog is short of would be reported absent by every one of those calls: the names below
//! are the ones a deployment toolkit's bootstrap roles carry, so the catalog has to publish
//! each of them.
//!
//! A published policy is identified by its path AND its friendly name — the two its ARN spells
//! — so an ARN naming nothing is either a name AWS publishes no policy under at all or a name it
//! publishes under some OTHER path, and both resolve to no policy.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: the path AWS
//! files the policy under (the account root, `/service-role/`, `/job-function/`), the access
//! family the name belongs to (full access, read-only, account-wide, the per-event-source
//! execution grants), which identity kind the policy is attached to, which operation names the
//! ARN, whether AWS publishes the name at all, and — for a name it does publish — whether the
//! ARN spells the path it files it under.
//!
//! What this adds to its siblings: the per-service families each state the catalog's membership
//! for one family's names, and `tests/all/toolkit_bootstrap_grants_in_every_region.rs` states the
//! same rule across the Region a request is signed for. This one states it for the WHOLE grant
//! set one deployment toolkit names in one account — the bootstrap roles' grants beside the
//! execution grants the applications it deploys carry — and over EVERY identity kind and member
//! an ARN of that set is named by, so an entry resolved for a role but not for a user, or for an
//! attach but not for a permissions boundary, is caught here. The rows about a name spelled under
//! another path are the path half of the published identity.
//!
//! The awsQuery harness is the one `tests/all/user_lifecycle.rs` owns and the other suites in
//! this crate share.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state;

use crate::account_authorization_details::without_request_metadata;
use crate::detach_success_response_envelope::{reports_no_output_member, wrapper_content};
use crate::error_envelope_request_id::is_request_id;
use crate::user_lifecycle::{call, element, elements, error_code, router};

/// A trust policy with a single statement — every role here needs one to exist at all.
const TRUST_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"cloudformation.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// The policies a deploying toolkit names on the roles its bootstrap stack creates, as
/// `(path, friendly name)`.
///
/// SOURCE: the AWS Managed Policy Reference, which files each of these at the path named here;
/// the names are the `ManagedPolicyArns` a CDK-style bootstrap gives its deployment, lookup and
/// execution roles (the CloudFormation read-only and full-access pair, the account-wide
/// read-only and administrator policies), the `/service-role/` execution grants such a
/// toolkit's own deployed application roles carry (the plain one, and the two an event source
/// on a queue and on a table stream add), plus one `/job-function/` entry, so the rows span the
/// path depth as well as the name.
const TOOLKIT_POLICIES: &[(&str, &str)] = &[
    ("/", "AWSCloudFormationReadOnlyAccess"),
    ("/", "AWSCloudFormationFullAccess"),
    ("/", "ReadOnlyAccess"),
    ("/", "AdministratorAccess"),
    ("/service-role/", "AWSLambdaBasicExecutionRole"),
    ("/service-role/", "AWSLambdaSQSQueueExecutionRole"),
    ("/service-role/", "AWSLambdaDynamoDBExecutionRole"),
    ("/job-function/", "ViewOnlyAccess"),
];

/// `(path, friendly name)` pairs in AWS's namespace that resolve to NO policy, for the rows
/// about the refusal the namespace reserves for an ARN naming nothing.
///
/// SOURCE: names chosen to be absent from the AWS Managed Policy Reference — one reading like a
/// published family member and one that is plainly nobody's policy — followed by a name the
/// Reference DOES publish, spelled under a path it does not file it under: a published policy's
/// identity is its path AND its friendly name, the two its ARN spells, so that third form names
/// no policy either even though its name alone would.
const ARNS_THAT_RESOLVE_TO_NO_POLICY: &[(&str, &str)] = &[
    ("/", "AWSCloudFormationNoSuchAccess"),
    ("/service-role/", "Sim2realNotAPublishedPolicy"),
    ("/service-role/", "AWSCloudFormationReadOnlyAccess"),
];

/// The ARN AWS publishes a managed policy under: `arn:aws:iam::aws:policy<path><name>`.
fn published_arn(path: &str, policy_name: &str) -> String {
    format!("arn:aws:iam::aws:policy{path}{policy_name}")
}

/// Create the role `role_name`, which every attachment row needs.
async fn create_role(router: &MultiServiceRouter, case: &str, role_name: &str) {
    let (status, body) = call(
        router,
        "CreateRole",
        &[
            ("RoleName", role_name),
            ("AssumeRolePolicyDocument", TRUST_POLICY),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the fixture CreateRole must succeed, got {status}: {body}"
    );
}

/// Create the user `user_name`, which every user-attachment row needs.
async fn create_user(router: &MultiServiceRouter, case: &str, user_name: &str) {
    let (status, body) = call(router, "CreateUser", &[("UserName", user_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the fixture CreateUser must succeed, got {status}: {body}"
    );
}

/// The `(PolicyName, PolicyArn)` pairs an attached-policy listing reports, in document order.
fn attached(body: &str) -> Vec<(String, String)> {
    let names = elements(body, "PolicyName");
    let arns = elements(body, "PolicyArn");
    assert_eq!(
        names.len(),
        arns.len(),
        "every attached policy must carry both members: {body}"
    );
    names.into_iter().zip(arns).collect()
}

/// RULE: every ARN in the published namespace a toolkit names resolves to the policy AWS
/// publishes at that path, and `GetPolicy` reports it under the name and path its ARN spells.
#[tokio::test]
async fn each_toolkit_policy_arn_resolves_to_the_published_policy() {
    let router = router();

    for (path, policy_name) in TOOLKIT_POLICIES {
        let arn = published_arn(path, policy_name);
        let case = arn.clone();

        // The catalog is this emulator's statement of the namespace's membership, and it is
        // what every resolution of a `PolicyArn` answers from.
        assert!(
            state::aws_managed_policy(&arn).is_some(),
            "case {case:?}: the published catalog must carry this policy"
        );

        let (status, body) = call(&router, "GetPolicy", &[("PolicyArn", arn.as_str())]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetPolicy must serve a published policy, got {status}: {body}"
        );
        for (member, expected) in [
            ("Arn", arn.as_str()),
            ("PolicyName", policy_name),
            ("Path", path),
            ("IsAttachable", "true"),
        ] {
            let reported = element(&body, member);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected <{member}> {expected:?}, got {reported:?}"
            );
        }
    }
}

/// RULE: an operation taking a `PolicyArn` accepts every ARN the published namespace resolves,
/// whichever identity kind it addresses — the attachment is then listed on that identity, and a
/// role's permissions boundary reports the policy the put named.
#[tokio::test]
async fn a_published_policy_attaches_to_every_identity_kind() {
    let router = router();

    for (index, (path, policy_name)) in TOOLKIT_POLICIES.iter().enumerate() {
        let arn = published_arn(path, policy_name);
        let case = arn.clone();
        let role_name = format!("toolkit-role-{index}");
        let user_name = format!("toolkit-user-{index}");
        create_role(&router, &case, &role_name).await;
        create_user(&router, &case, &user_name).await;

        for (operation, identity_member, identity, listing) in [
            (
                "AttachRolePolicy",
                "RoleName",
                role_name.as_str(),
                "ListAttachedRolePolicies",
            ),
            (
                "AttachUserPolicy",
                "UserName",
                user_name.as_str(),
                "ListAttachedUserPolicies",
            ),
        ] {
            let (status, body) = call(
                &router,
                operation,
                &[(identity_member, identity), ("PolicyArn", arn.as_str())],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: {operation} must accept a published policy, got {status}: {body}"
            );
            // The operation's modelled output is `Unit`, so the success envelope carries the
            // request's metadata and NO output member: a success that reported the policy back
            // would be a member no client reads for this call. The three readings of that
            // envelope are the crate's own: the wrapper's content and the empty-output question
            // from `tests/all/detach_success_response_envelope.rs`, which states this rule for
            // the mirror family, and the metadata cut from
            // `tests/all/account_authorization_details.rs`.
            let request_id = element(&body, "RequestId");
            assert!(
                is_request_id(&request_id),
                "case {case:?}: {operation} must name the request in the envelope, got \
                 {request_id:?} in {body}"
            );
            let content = wrapper_content(&body, &format!("{operation}Response"), &case);
            assert!(
                reports_no_output_member(
                    &without_request_metadata(content),
                    &format!("{operation}Result")
                ),
                "case {case:?}: {operation} answers an empty output, got {body}"
            );
            let (status, listed) =
                call(&router, listing, &[(identity_member, identity)]).await;
            assert_eq!(
                status, 200,
                "case {case:?}: {listing} must succeed, got {status}: {listed}"
            );
            let expected = vec![((*policy_name).to_string(), arn.clone())];
            let reported = attached(&listed);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {listing} to report {expected:?}, got {reported:?}"
            );
        }

        // The same resolution a permissions-boundary put goes through: the ceiling it sets is
        // the policy the published ARN names.
        let (status, body) = call(
            &router,
            "PutRolePermissionsBoundary",
            &[
                ("RoleName", role_name.as_str()),
                ("PermissionsBoundary", arn.as_str()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: PutRolePermissionsBoundary must accept a published policy, got \
             {status}: {body}"
        );
        let (status, fetched) = call(&router, "GetRole", &[("RoleName", role_name.as_str())]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetRole must succeed, got {status}: {fetched}"
        );
        let reported = elements(&fetched, "PermissionsBoundaryArn");
        assert_eq!(
            reported,
            vec![arn.clone()],
            "case {case:?}: expected the role to carry the boundary {arn:?}, got {reported:?}"
        );
    }
}

/// RULE: the catalog is what this emulator knows AWS's namespace holds, so an ARN it carries
/// no entry for resolves to nothing: `GetPolicy` has no policy to report (404 `NoSuchEntity`)
/// and the attach of it is refused with the same code in the attachment family's own wording,
/// leaving the role carrying nothing.
#[tokio::test]
async fn an_arn_the_catalog_does_not_carry_is_neither_readable_nor_attachable() {
    let router = router();
    let role_name = "unpublished-arn-role";
    create_role(&router, role_name, role_name).await;

    for (path, policy_name) in ARNS_THAT_RESOLVE_TO_NO_POLICY {
        let arn = published_arn(path, policy_name);
        let case = arn.clone();
        assert!(
            state::aws_managed_policy(&arn).is_none(),
            "case {case:?}: this row is about an ARN the catalog carries no entry for"
        );

        let (status, body) = call(&router, "GetPolicy", &[("PolicyArn", arn.as_str())]).await;
        assert_eq!(
            status, 404,
            "case {case:?}: GetPolicy has no content to report for this policy, got {status}: \
             {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, "NoSuchEntity",
            "case {case:?}: the read must refuse with NoSuchEntity, got {code:?}: {body}"
        );

        let (status, body) = call(
            &router,
            "AttachRolePolicy",
            &[("RoleName", role_name), ("PolicyArn", arn.as_str())],
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: an ARN that resolves to no policy names nothing to attach, got \
             {status}: {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, "NoSuchEntity",
            "case {case:?}: the attach must refuse with NoSuchEntity, got {code:?}: {body}"
        );

        // And the refused attach wrote nothing.
        let (status, listed) = call(
            &router,
            "ListAttachedRolePolicies",
            &[("RoleName", role_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListAttachedRolePolicies must succeed, got {status}: {listed}"
        );
        let reported = attached(&listed);
        assert!(
            reported.is_empty(),
            "case {case:?}: the role must carry nothing, got {reported:?}"
        );
    }
}
