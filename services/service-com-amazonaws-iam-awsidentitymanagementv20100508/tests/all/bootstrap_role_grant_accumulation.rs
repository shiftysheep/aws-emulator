// SPDX-License-Identifier: CC0-1.0

//! The SET of AWS-published managed policies ONE role accumulates: the grants a deployment
//! toolkit's bootstrap stack puts on the roles it installs, attached to one role in sequence
//! and read back through the role's own attached-policy listing after every attach.
//!
//! RULE: an ARN in AWS's own managed-policy namespace (`arn:aws:iam::aws:policy<path><name>`)
//! that the namespace publishes resolves to that policy for every operation taking a
//! `PolicyArn`, so `AttachRolePolicy` serves it (HTTP 200) and the role then reports it beside
//! everything else it already carries — one published grant never displaces another, a detach
//! takes off only the policy it named, and the 404 `NoSuchEntity` those operations model stays
//! reserved for an ARN that resolves to NO policy at all.
//!
//! What this emulator answers that namespace from is its catalog
//! (`state::AWS_MANAGED_POLICIES`), so a policy AWS publishes that the catalog is short of
//! would be reported as a MISSING ENTITY by every attach of it. A role a deployment template
//! declares with such a policy can then never be provisioned, and the diagnosis a client is
//! handed says a correct, published ARN names nothing — so the whole bootstrap of an
//! environment fails on one catalog gap.
//!
//! The rows differ along what the rule generalises over: the published path the policy is filed
//! under (the account root, `/service-role/`, `/job-function/`), the access family its name
//! belongs to (a service's read-only and full-access pair, the account-wide read-only and
//! administrator policies, a container-instance role policy), whether AWS publishes the name at
//! all, and — the dimension the neighbouring suites do not turn — HOW MANY published grants the
//! one role carries at once: `tests/all/published_policy_arns_a_toolkit_attaches.rs` asserts one
//! grant per freshly created role and `tests/all/published_catalog_attaches_to_every_identity_kind.rs`
//! crosses the whole catalog with the identity kind, neither of which would catch an attach that
//! resolved its own ARN but dropped the attachments already held.
//!
//! The awsQuery harness is the one `tests/all/user_lifecycle.rs` owns and the other suites in
//! this crate share, so what is under test is the HTTP behaviour (status, awsQuery error code,
//! message, XML members) a client on the socket sees.

use std::collections::BTreeSet;

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state;

use crate::role_permissions_boundary::create_role;
use crate::user_lifecycle::{call, element, elements, error_code, router};

/// The path every fixture role sits at: the account root. What a row varies is the POLICY.
const ROLE_PATH: &str = "/";

/// The published grants a deployment toolkit's bootstrap roles name, as `(path, friendly
/// name)`.
///
/// SOURCE: the AWS Managed Policy Reference, which files each of these at the path named here.
/// They are the `ManagedPolicyArns` a toolkit bootstrap gives its deployment role (the
/// CloudFormation read-only grant), its lookup role (the account-wide read-only grant), its
/// execution role (the administrator grant) and the roles a container-instance fleet and a
/// publishing function run as — so the set spans the path depth and the access family as well
/// as the name.
const PUBLISHED_GRANTS: &[(&str, &str)] = &[
    ("/", "AWSCloudFormationReadOnlyAccess"),
    ("/", "AWSCloudFormationFullAccess"),
    ("/", "ReadOnlyAccess"),
    ("/", "AdministratorAccess"),
    ("/service-role/", "AmazonEC2ContainerServiceforEC2Role"),
    ("/service-role/", "AWSLambdaBasicExecutionRole"),
    ("/job-function/", "ViewOnlyAccess"),
];

/// Friendly names in AWS's namespace that AWS publishes no policy under, for the rows about
/// the refusal that namespace reserves for an ARN naming nothing.
///
/// SOURCE: names chosen to be absent from the AWS Managed Policy Reference — one reading like
/// a member of a published family, one filed under a deeper published path, and one that is
/// plainly nobody's policy.
const UNPUBLISHED_NAMES: &[(&str, &str)] = &[
    ("/", "AWSCloudFormationNeverPublishedAccess"),
    ("/service-role/", "AmazonEC2ContainerServiceforNoSuchRole"),
    ("/job-function/", "Sim2realNotAPublishedPolicy"),
];

/// The ARN AWS publishes a managed policy under: `arn:aws:iam::aws:policy<path><name>`.
fn published_arn(path: &str, policy_name: &str) -> String {
    format!("arn:aws:iam::aws:policy{path}{policy_name}")
}

/// IAM's `NoSuchEntityException` message for a `PolicyArn` that resolves to no policy at all,
/// as the attachment family words it: fixed text `Policy ` and ` does not exist or is not
/// attachable.` around the ARN the request supplied, which is its only variable part.
fn no_such_policy(policy_arn: &str) -> String {
    format!("Policy {policy_arn} does not exist or is not attachable.")
}

/// The policy ARNs IAM reports as attached to `role_name`, as a set: what the role CARRIES is
/// a membership, so the assertions are about the set rather than the order the listing walks
/// it in (`tests/all/attached_policy_report_order.rs` owns the order).
async fn attached_arns(
    router: &MultiServiceRouter,
    case: &str,
    role_name: &str,
) -> BTreeSet<String> {
    let (status, body) = call(router, "ListAttachedRolePolicies", &[("RoleName", role_name)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListAttachedRolePolicies must answer 200, got {status}: {body}"
    );
    elements(&body, "PolicyArn").into_iter().collect()
}

/// RULE: every published grant resolves, and a role accumulates them — after each attach the
/// role reports exactly the grants attached so far, so no published ARN is reported as a
/// missing entity and no attach displaces the attachments already held.
#[tokio::test]
async fn a_role_accumulates_every_published_grant_it_is_given() {
    let router = router();
    let role_name = "bootstrap-deployment-role";
    create_role(&router, role_name, ROLE_PATH).await;

    let mut expected: BTreeSet<String> = BTreeSet::new();
    for (path, policy_name) in PUBLISHED_GRANTS {
        let arn = published_arn(path, policy_name);
        let case = arn.clone();

        // The catalog is this emulator's statement of the namespace's membership, and it is
        // what every resolution of a `PolicyArn` answers from: a published policy it is short
        // of is what the attach below would report as nonexistent.
        assert!(
            state::aws_managed_policy(&arn).is_some(),
            "case {case:?}: the published catalog must carry this policy"
        );

        let (status, body) = call(
            &router,
            "AttachRolePolicy",
            &[("RoleName", role_name), ("PolicyArn", arn.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: AttachRolePolicy must serve a published policy, got {status}: {body}"
        );

        expected.insert(arn.clone());
        let reported = attached_arns(&router, &case, role_name).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the role to carry {expected:?}, got {reported:?}"
        );

        // The policy the attachment resolved to is the one the ARN spells, which is what the
        // listing reports the friendly name of and what `GetPolicy` serves.
        let (status, fetched) = call(&router, "GetPolicy", &[("PolicyArn", arn.as_str())]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetPolicy must serve a published policy, got {status}: {fetched}"
        );
        let reported_name = element(&fetched, "PolicyName");
        assert_eq!(
            &reported_name, policy_name,
            "case {case:?}: expected <PolicyName> {policy_name:?}, got {reported_name:?}"
        );
    }
}

/// RULE, as an invariant: a detach takes off only the policy it named — whichever grant of a
/// carried set is detached, the rest stay attached and the detached one can be put back.
#[tokio::test]
async fn detaching_one_published_grant_leaves_the_rest() {
    for (index, (path, policy_name)) in PUBLISHED_GRANTS.iter().enumerate() {
        let router = router();
        let role_name = "bootstrap-detach-role";
        create_role(&router, role_name, ROLE_PATH).await;

        let held: BTreeSet<String> = PUBLISHED_GRANTS
            .iter()
            .map(|(path, name)| published_arn(path, name))
            .collect();
        for arn in &held {
            let (status, body) = call(
                &router,
                "AttachRolePolicy",
                &[("RoleName", role_name), ("PolicyArn", arn.as_str())],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {arn:?}: the fixture AttachRolePolicy must succeed, got {status}: {body}"
            );
        }

        let detached = published_arn(path, policy_name);
        let case = format!("{index}: detaching {detached}");
        let (status, body) = call(
            &router,
            "DetachRolePolicy",
            &[("RoleName", role_name), ("PolicyArn", detached.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DetachRolePolicy must serve a published policy, got {status}: {body}"
        );

        let mut expected = held.clone();
        expected.remove(&detached);
        let reported = attached_arns(&router, &case, role_name).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the role to carry {expected:?}, got {reported:?}"
        );

        // And the grant just taken off resolves exactly as it did before, so it goes back on.
        let (status, body) = call(
            &router,
            "AttachRolePolicy",
            &[("RoleName", role_name), ("PolicyArn", detached.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: re-attaching must succeed, got {status}: {body}"
        );
        let reported = attached_arns(&router, &case, role_name).await;
        assert_eq!(
            reported, held,
            "case {case:?}: expected the role to carry {held:?} again, got {reported:?}"
        );
    }
}

/// RULE: the 404 the attachment family models is reserved for an ARN that resolves to no policy
/// at all — an ARN of AWS's namespace the catalog carries no entry for draws it, in the
/// attachment family's own wording, and the refused attach leaves the carried set untouched.
#[tokio::test]
async fn an_arn_naming_no_published_policy_is_refused_and_changes_nothing() {
    let router = router();
    let role_name = "bootstrap-refusal-role";
    create_role(&router, role_name, ROLE_PATH).await;

    // One published grant is already held, so the assertion below is that the refusal changed
    // nothing rather than that the role carries nothing.
    let held = published_arn(PUBLISHED_GRANTS[0].0, PUBLISHED_GRANTS[0].1);
    let (status, body) = call(
        &router,
        "AttachRolePolicy",
        &[("RoleName", role_name), ("PolicyArn", held.as_str())],
    )
    .await;
    assert_eq!(
        status, 200,
        "the fixture AttachRolePolicy must succeed, got {status}: {body}"
    );
    let expected: BTreeSet<String> = [held].into_iter().collect();

    for (path, policy_name) in UNPUBLISHED_NAMES {
        let arn = published_arn(path, policy_name);
        let case = arn.clone();
        assert!(
            state::aws_managed_policy(&arn).is_none(),
            "case {case:?}: this row is about an ARN the catalog carries no entry for"
        );

        let (status, body) = call(
            &router,
            "AttachRolePolicy",
            &[("RoleName", role_name), ("PolicyArn", arn.as_str())],
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: an ARN naming no policy must be refused, got {status}: {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, "NoSuchEntity",
            "case {case:?}: expected the code NoSuchEntity, got {code:?}: {body}"
        );
        let message = element(&body, "Message");
        assert_eq!(
            message,
            no_such_policy(&arn),
            "case {case:?}: expected the message {:?}, got {message:?}",
            no_such_policy(&arn)
        );

        let reported = attached_arns(&router, &case, role_name).await;
        assert_eq!(
            reported, expected,
            "case {case:?}: the refused attach must leave {expected:?}, got {reported:?}"
        );
    }
}
