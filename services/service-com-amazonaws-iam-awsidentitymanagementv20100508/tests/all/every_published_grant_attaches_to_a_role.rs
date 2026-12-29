// SPDX-License-Identifier: CC0-1.0

//! A role carrying SEVERAL of AWS's own managed policies at once, with an ARN of that same
//! namespace that resolves to nothing named between them, end to end over the awsQuery wire.
//!
//! RULE: an ARN in AWS's own managed-policy namespace (`arn:aws:iam::aws:policy<path><name>`)
//! names a policy AWS publishes for every account, and `AttachRolePolicy` resolves and decides
//! THAT ARN alone: every ARN the published catalog carries is attached (HTTP 200, the operation's
//! empty `Unit` output) and joins the policies the role already carries, while an ARN of the same
//! namespace the catalog publishes nothing under is refused as the missing entity
//! (`NoSuchEntityException` — HTTP 404, awsQuery code `NoSuchEntity`, the sentence
//! `Policy <PolicyArn> does not exist or is not attachable.`) without adding to or taking away
//! from what the role already holds.
//!
//! Why it matters: a deployment's role declaration is a SEQUENCE of such ARNs attached one by one
//! — a toolkit bootstrap gives its deployment, execution and lookup roles a grant each, and one of
//! those roles more than one — so the grants a role ends up carrying are the ones each separate
//! attach resolved. A published policy refused there stops the whole environment, and a refusal
//! that disturbed the attachments already made would leave a half-granted role behind it.
//!
//! What this suite holds that its siblings do not is the COMBINATION: a role carrying one
//! published policy from each path AWS files them under, built up one attach at a time with a
//! refusal between every two, and read back after each step.
//! `aws_managed_policy_arn_resolution.rs` — whose fixtures this suite imports rather than
//! repeating — sweeps every catalog entry through an attach and every entry's name under every
//! other published path through a refusal, each on a role of its own;
//! `role_attached_policies.rs` fills one role to the `PoliciesPerRole` quota from the head of the
//! catalog; `aws_managed_policy_attachability.rs` covers the reservation AWS puts on the policies
//! it files for service-linked roles; `published_policy_arns_a_toolkit_attaches.rs` and
//! `published_cloudformation_read_only_grants.rs` cover the membership of the grants a toolkit
//! names. None of them attaches a mixed set to ONE role, and none asserts that a refused ARN
//! leaves a partly built set exactly as it was.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, exactly as the production router does, so what is under test is the HTTP
//! behaviour (status, awsQuery code, message, XML members) a client on the socket sees. The
//! awsQuery harness is the one `tests/all/user_lifecycle.rs` owns and every suite in this crate
//! shares.

use std::collections::BTreeSet;

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state;

use crate::aws_managed_policy_arn_resolution::{attach_role_policy, create_role, not_attachable};
use crate::user_lifecycle::{call, element, elements, error_code, router};

/// The published policy the first row names, by the friendly name AWS publishes it under: the
/// read-only half of the AWS CloudFormation access family, which is the grant a deployment
/// toolkit's action role carries and the one this suite's issue was filed on.
///
/// Named rather than taken off the head of the catalog, so the row is that policy whatever else
/// the catalog grows.
const CLOUDFORMATION_READ_ONLY: &str = "AWSCloudFormationReadOnlyAccess";

/// The other paths this suite takes a published policy from, so the set the role ends up carrying
/// spans the path depth as well as the name.
///
/// SOURCE: the paths the AWS Managed Policy Reference files managed policies under that an
/// identity may hold a policy from. The path AWS reserves for service-linked roles is left out: a
/// policy filed there is refused on that reservation rather than on its resolution
/// (`tests/all/aws_managed_policy_attachability.rs`), which is a different rule.
const OTHER_PATHS_A_ROLE_COMBINES: &[&str] = &["/service-role/", "/job-function/"];

/// A friendly name AWS publishes no policy under, for the ARN of the published namespace that
/// resolves to nothing. SOURCE: chosen to be absent from the AWS Managed Policy Reference.
const UNPUBLISHED_NAME: &str = "SimparityNeverPublishedGrant";

/// The first catalog entry published at `path` that AWS reserves for nothing, so a row is
/// whatever the catalog publishes at that path rather than a name written out here.
fn first_published_at(path: &str) -> &'static state::AwsManagedPolicy {
    state::AWS_MANAGED_POLICIES
        .iter()
        .find(|entry| entry.path == path && !entry.is_reserved_for_service_linked_role())
        .unwrap_or_else(|| panic!("the catalog must publish an attachable policy at {path:?}"))
}

/// The grants the role is given, in the order it is given them: the named CloudFormation read-only
/// policy, then one published policy from each of the other paths.
fn grants() -> Vec<&'static state::AwsManagedPolicy> {
    let mut rows = vec![state::aws_managed_policy_named(CLOUDFORMATION_READ_ONLY)
        .unwrap_or_else(|| {
            panic!("the published catalog must carry {CLOUDFORMATION_READ_ONLY:?}")
        })];
    rows.extend(OTHER_PATHS_A_ROLE_COMBINES.iter().map(|path| first_published_at(path)));
    rows
}

/// The `(PolicyName, PolicyArn)` pairs `ListAttachedRolePolicies` reports for `role_name`, sorted,
/// because what this suite asserts is the SET the role carries rather than the order it is
/// reported in (`tests/all/attached_policy_report_order.rs` owns the order).
async fn attached(router: &MultiServiceRouter, role_name: &str) -> Vec<(String, String)> {
    let (status, body) = call(
        router,
        "ListAttachedRolePolicies",
        &[("RoleName", role_name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {role_name:?}: ListAttachedRolePolicies must answer for a held role, got {status}: \
         {body}"
    );
    let names = elements(&body, "PolicyName");
    let arns = elements(&body, "PolicyArn");
    assert_eq!(
        names.len(),
        arns.len(),
        "case {role_name:?}: every AttachedPolicy must carry both members: {body}"
    );
    let mut pairs: Vec<(String, String)> = names.into_iter().zip(arns).collect();
    pairs.sort();
    pairs
}

/// The path segment of a managed policy's ARN, as a reader of the reported ARN alone takes it:
/// everything between the `:policy` the namespace ends with and the friendly name it ends in.
fn path_of_reported(policy_arn: &str) -> String {
    let (_, after) = policy_arn
        .split_once(":policy")
        .unwrap_or_else(|| panic!("case {policy_arn:?}: a managed policy's ARN names the type"));
    let name_at = after
        .rfind('/')
        .unwrap_or_else(|| panic!("case {policy_arn:?}: a managed policy's ARN carries a path"));
    after[..=name_at].to_string()
}

/// RULE: every ARN the published catalog carries attaches and JOINS what the role already holds,
/// one published policy per path AWS files them under; an ARN of the same namespace that resolves
/// to no policy, named between two that do, is refused on its own account (404 `NoSuchEntity`,
/// IAM's sentence around the ARN supplied) and the set the role carries is exactly what the
/// resolved attaches put there.
#[tokio::test]
async fn a_role_carries_a_published_grant_per_path_and_an_unresolvable_arn_changes_none() {
    let router = router();
    let role = "CombinedPublishedGrantsRole";
    create_role(&router, role).await;

    // The ARN of AWS's own namespace that resolves to nothing, named between the grants.
    let unresolvable = format!("arn:aws:iam::aws:policy/{UNPUBLISHED_NAME}");
    assert!(
        state::is_aws_managed_policy_arn(&unresolvable),
        "the interleaved ARN must be one of AWS's own namespace"
    );
    assert!(
        state::aws_managed_policy(&unresolvable).is_none(),
        "the interleaved ARN must be one the published catalog carries no entry for"
    );

    let mut held: Vec<(String, String)> = Vec::new();
    for entry in grants() {
        let arn = entry.arn();
        let case = arn.clone();

        let (status, body) = attach_role_policy(&router, role, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a published policy joins the grants the role already carries, got \
             {status}: {body}"
        );
        assert!(
            !body.contains("<Error"),
            "case {case:?}: expected a success envelope, got {body}"
        );
        held.push((entry.policy_name.to_string(), arn));
        held.sort();

        let (status, body) = attach_role_policy(&router, role, &unresolvable).await;
        assert_eq!(
            status, 404,
            "case {case:?}: an ARN resolving to no published policy names nothing to attach, got \
             {status}: {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, "NoSuchEntity",
            "case {case:?}: expected the modelled awsQuery code, got {code:?}: {body}"
        );
        let message = element(&body, "Message");
        assert_eq!(
            message,
            not_attachable(&unresolvable),
            "case {case:?}: expected IAM's sentence around the ARN supplied, got {message:?}"
        );

        // The refusal added nothing and took nothing away: the role carries exactly the published
        // grants the resolved attaches put there, each under its published name and ARN.
        let reported = attached(&router, role).await;
        assert_eq!(
            reported, held,
            "case {case:?}: expected the role to carry {held:?}, got {reported:?}"
        );
    }

    // The set the role ended up carrying really does span the paths AWS files these policies
    // under, read off the ARNs the service itself reported.
    let reported = attached(&router, role).await;
    let paths: BTreeSet<String> = reported
        .iter()
        .map(|(_, arn)| path_of_reported(arn))
        .collect();
    assert_eq!(
        paths.len(),
        reported.len(),
        "expected the reported grants to come from as many published paths as there are grants, \
         got {paths:?} for {reported:?}"
    );
}
