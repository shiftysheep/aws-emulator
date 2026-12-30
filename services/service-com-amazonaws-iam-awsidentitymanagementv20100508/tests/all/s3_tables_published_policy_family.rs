// SPDX-License-Identifier: CC0-1.0

//! The Amazon S3 Tables family of AWS-managed policies, over the one resolution every
//! `PolicyArn` in AWS's own namespace is read through.
//!
//! THE RULE UNDER TEST: an ARN in AWS's own managed-policy namespace
//! (`arn:aws:iam::aws:policy<path><name>`) names a policy exactly when the published catalog
//! this emulator carries holds an entry for that path AND that friendly name — so every
//! policy AWS publishes in the namespace resolves for every member taking a `PolicyArn`,
//! whichever identity the call addresses, and `NoSuchEntity` is reserved for an ARN that
//! resolves to no published policy. A policy AWS publishes and the catalog does not carry is a
//! gap closed by CARRYING its entry, never by answering an attachment of a policy no read
//! could resolve.
//!
//! Why this family: a deployment that provisions a role for analytics over a table bucket
//! names these grants in `ManagedPolicyArns`, so each one is attached by the role's provider
//! one `AttachRolePolicy` at a time; a published grant refused there fails the whole resource.
//!
//! The rows are the family's own entries, read off the catalog rather than written out here,
//! so every member AWS publishes under this family is driven whatever path AWS files it under:
//! each one's read reports its own publication data, it attaches to a role, a user and a group,
//! every listing of what an identity carries reports it, and detaching it leaves the identity
//! as it was. The contrast rows are names of the same family's SHAPE that AWS publishes
//! nothing under — including a carried policy's name spelled under a path AWS does not publish
//! it at, because the path is part of the published identifier — which every one of those calls
//! refuses as the missing entity.
//!
//! Each identity carries at most one of the family at a time, so no row runs into the quota on
//! how many managed policies an identity may hold.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, exactly as the production router does, so what is under test is the HTTP
//! behaviour (status, awsQuery error code, message, XML members) a client on the socket sees.
//! The awsQuery harness is the one `tests/all/user_lifecycle.rs` owns.

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state;

use crate::user_lifecycle::{call, element, elements, error_code, router};

/// A trust policy with a single statement — the fixture role needs one to exist. It is a
/// resource-based policy, so it puts no service in the role's reach.
const TRUST_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"glue.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// The prefix the friendly name of every policy of this family carries.
///
/// SOURCE: the `policy_name` of the entries of `state::AWS_MANAGED_POLICIES` AWS publishes for
/// Amazon S3 Tables, which is how the rows below are selected out of the catalog rather than
/// written out a second time.
const FAMILY_PREFIX: &str = "AmazonS3Tables";

/// The read-only half of the family, published at the account ROOT path: the grant a role that
/// may read a table bucket and nothing else carries.
///
/// SOURCE: the AWS Managed Policy Reference. Named here so the suite pins that the family the
/// catalog carries includes this member at that path.
const READ_ONLY: &str = "AmazonS3TablesReadOnlyAccess";

/// The full-access half, published beside it at the same path — the member no recorded setup
/// this suite was written for names, so the table reaches further than the cited grant.
///
/// SOURCE: the AWS Managed Policy Reference.
const FULL_ACCESS: &str = "AmazonS3TablesFullAccess";

/// IAM's `NoSuchEntityException` message for a READ of a policy it holds nothing under.
fn not_found(policy_arn: &str) -> String {
    format!("Policy {policy_arn} was not found.")
}

/// IAM's `NoSuchEntityException` message for an ATTACH of a policy it holds nothing under:
/// fixed text `Policy ` and ` does not exist or is not attachable.` around the ARN the request
/// supplied, spelled here rather than read from the crate because the text is what a client
/// branches on.
fn not_attachable(policy_arn: &str) -> String {
    format!("Policy {policy_arn} does not exist or is not attachable.")
}

/// The catalog entries of this family, in catalog order.
fn family() -> Vec<&'static state::AwsManagedPolicy> {
    state::AWS_MANAGED_POLICIES
        .iter()
        .filter(|entry| entry.policy_name.starts_with(FAMILY_PREFIX))
        .collect()
}

/// Every ARN the family carries, for the message of an assertion that reports what the catalog
/// really holds.
fn carried_arns() -> Vec<String> {
    family().iter().map(|entry| entry.arn()).collect()
}

/// RULE: every policy of this family resolves through the catalog, so each one's read reports
/// its own publication data and each one can be put on an identity of any kind, listed there
/// and taken off again — whichever path AWS publishes it at.
#[tokio::test]
async fn every_published_s3_tables_policy_resolves_for_reads_and_attachments() {
    let router = router();
    let (user, group, role) = (
        "S3TablesAnalyticsUser",
        "S3TablesAnalysts",
        "S3TablesAnalyticsRole",
    );
    for (action, params) in [
        ("CreateUser", vec![("UserName", user)]),
        ("CreateGroup", vec![("GroupName", group)]),
        (
            "CreateRole",
            vec![
                ("RoleName", role),
                ("AssumeRolePolicyDocument", TRUST_POLICY),
            ],
        ),
    ] {
        let (status, body) = call(&router, action, &params).await;
        assert_eq!(
            status, 200,
            "the fixture {action} must succeed, got {status}: {body}"
        );
    }

    let entries = family();
    assert!(
        entries.len() >= 2,
        "case the family: the catalog must carry more than one of its policies for this table \
         to span anything, got {:?}",
        carried_arns()
    );
    // The two halves AWS publishes at the account root: the grant the recorded deployment names
    // and the one it does not, so the table reaches a member no cited setup asked for.
    for name in [READ_ONLY, FULL_ACCESS] {
        assert!(
            entries
                .iter()
                .any(|entry| entry.path == "/" && entry.policy_name == name),
            "case the family: the catalog must carry {name:?} at the root path, got {:?}",
            carried_arns()
        );
    }

    let mut ids: Vec<&str> = Vec::new();
    for entry in &entries {
        let arn = entry.arn();
        let case = arn.clone();

        // The read: the ARN resolves, and what it reports is this entry's OWN data rather than
        // a value shared by the family.
        let (status, body) = call(&router, "GetPolicy", &[("PolicyArn", arn.as_str())]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetPolicy must resolve a published policy, got {status}: {body}"
        );
        assert_eq!(
            (
                element(&body, "Arn"),
                element(&body, "PolicyName"),
                element(&body, "Path"),
                element(&body, "PolicyId"),
                element(&body, "DefaultVersionId"),
                element(&body, "IsAttachable"),
            ),
            (
                arn.clone(),
                entry.policy_name.to_string(),
                entry.path.to_string(),
                entry.policy_id.to_string(),
                entry.default_version_id.to_string(),
                entry.is_attachable.to_string(),
            ),
            "case {case:?}: the read must report the catalog's own identity and publication \
             data, got {body}"
        );
        assert!(
            !ids.contains(&entry.policy_id),
            "case {case:?}: a PolicyId must identify ONE policy, but {:?} repeats",
            entry.policy_id
        );
        ids.push(entry.policy_id);

        // The version its `DefaultVersionId` names is served, which is what makes the read and
        // the version read agree about one policy.
        let (status, body) = call(
            &router,
            "GetPolicyVersion",
            &[
                ("PolicyArn", arn.as_str()),
                ("VersionId", entry.default_version_id),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetPolicyVersion must serve the default version, got {status}: {body}"
        );

        // The attachment: what a read resolves, an identity of any kind may carry — answered
        // with the operation's empty success envelope rather than any refusal.
        for (action, params) in [
            (
                "AttachRolePolicy",
                vec![("RoleName", role), ("PolicyArn", arn.as_str())],
            ),
            (
                "AttachUserPolicy",
                vec![("UserName", user), ("PolicyArn", arn.as_str())],
            ),
            (
                "AttachGroupPolicy",
                vec![("GroupName", group), ("PolicyArn", arn.as_str())],
            ),
        ] {
            let (status, body) = call(&router, action, &params).await;
            assert_eq!(
                status, 200,
                "case {case:?}: {action} must take a published policy, got {status}: {body}"
            );
            assert!(
                !body.contains("<Error"),
                "case {case:?}: {action} must answer a success envelope, got {body}"
            );
        }
        for (action, params) in [
            ("ListAttachedRolePolicies", vec![("RoleName", role)]),
            ("ListAttachedUserPolicies", vec![("UserName", user)]),
            ("ListAttachedGroupPolicies", vec![("GroupName", group)]),
        ] {
            let (status, body) = call(&router, action, &params).await;
            assert_eq!(
                status, 200,
                "case {case:?}: {action} must answer 200, got {status}: {body}"
            );
            assert!(
                elements(&body, "PolicyArn").contains(&arn),
                "case {case:?}: {action} must report the attachment, got {body}"
            );
            assert!(
                elements(&body, "PolicyName").contains(&entry.policy_name.to_string()),
                "case {case:?}: {action} must report the published friendly name, got {body}"
            );
        }

        // Taking it off again leaves the identities holding none of the family, so the
        // attachment above was a stored one rather than an answer — and the next row starts
        // from identities carrying nothing.
        for (action, params) in [
            (
                "DetachRolePolicy",
                vec![("RoleName", role), ("PolicyArn", arn.as_str())],
            ),
            (
                "DetachUserPolicy",
                vec![("UserName", user), ("PolicyArn", arn.as_str())],
            ),
            (
                "DetachGroupPolicy",
                vec![("GroupName", group), ("PolicyArn", arn.as_str())],
            ),
        ] {
            let (status, body) = call(&router, action, &params).await;
            assert_eq!(
                status, 200,
                "case {case:?}: {action} must succeed, got {status}: {body}"
            );
        }
        for (action, params) in [
            ("ListAttachedRolePolicies", vec![("RoleName", role)]),
            ("ListAttachedUserPolicies", vec![("UserName", user)]),
            ("ListAttachedGroupPolicies", vec![("GroupName", group)]),
        ] {
            let (status, body) = call(&router, action, &params).await;
            let attached = elements(&body, "PolicyArn");
            assert!(
                (status, attached.contains(&arn)) == (200, false),
                "case {case:?}: {action} must report the policy as released, got {status}: {body}"
            );
        }
    }
}

/// RULE's other half: an ARN of this family's SHAPE the catalog carries no entry for resolves
/// to nothing — a name AWS publishes nothing under, and a carried name spelled under a path AWS
/// does not file it at, because a published identifier is the path AND the name — so both the
/// READ of the policy and the attachment of it are refused as the missing entity, each in the
/// wording its own call uses, and the role carries nothing.
#[tokio::test]
async fn an_s3_tables_name_the_catalog_does_not_carry_is_refused() {
    let router = router();
    let role = "S3TablesAbsentPolicyRole";
    let (status, body) = call(
        &router,
        "CreateRole",
        &[
            ("RoleName", role),
            ("AssumeRolePolicyDocument", TRUST_POLICY),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "the fixture CreateRole must succeed, got {status}: {body}"
    );

    // Each row spells a value `policyNameType` admits (1..128 characters of `^[\w+=,.@-]+$`,
    // `smithy_query(query="shape", shape="policyNameType")`) under a path `policyPathType`
    // admits, so what the answers are about is the catalog's reach rather than the input's form.
    let rows = [
        (
            "an access level the family publishes none for",
            "/",
            "AmazonS3TablesWriteOnlyAccess",
        ),
        (
            "a carried name with a suffix",
            "/",
            "AmazonS3TablesReadOnlyAccess2",
        ),
        (
            "the read-only grant under a path AWS does not publish it at",
            "/service-role/",
            READ_ONLY,
        ),
        ("the family prefix alone", "/", FAMILY_PREFIX),
    ];
    for (form, path, name) in rows {
        let arn = format!("arn:aws:iam::aws:policy{path}{name}");
        assert!(
            state::aws_managed_policy(&arn).is_none(),
            "case {form}: the row must name no catalog entry, got {arn:?}"
        );

        // The read of the policy: the catalog holds no policy under it, so there is nothing to
        // report and the read answers the absence its own call words.
        let case = format!("{form} through GetPolicy");
        let (status, body) = call(&router, "GetPolicy", &[("PolicyArn", arn.as_str())]).await;
        assert_eq!(
            status, 404,
            "case {case:?}: a name the catalog does not carry has no content to report, got \
             {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            "NoSuchEntity",
            "case {case:?}: expected NoSuchEntity, got {:?}: {body}",
            error_code(&body)
        );
        assert_eq!(
            element(&body, "Message"),
            not_found(&arn),
            "case {case:?}: expected {:?}, got {:?}",
            not_found(&arn),
            element(&body, "Message")
        );

        // The attachment: the ARN names no policy, so there is nothing to attach.
        let case = format!("{form} through AttachRolePolicy");
        let (status, body) = call(
            &router,
            "AttachRolePolicy",
            &[("RoleName", role), ("PolicyArn", arn.as_str())],
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: an ARN AWS publishes no policy under names nothing to attach, got \
             {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            "NoSuchEntity",
            "case {case:?}: expected NoSuchEntity, got {:?}: {body}",
            error_code(&body)
        );
        assert_eq!(
            element(&body, "Message"),
            not_attachable(&arn),
            "case {case:?}: expected the attachment's own sentence, got {:?}",
            element(&body, "Message")
        );
    }

    let (status, body) = call(&router, "ListAttachedRolePolicies", &[("RoleName", role)]).await;
    assert_eq!(
        status, 200,
        "the refused rows: ListAttachedRolePolicies must answer 200, got {status}: {body}"
    );
    assert!(
        elements(&body, "PolicyArn").is_empty(),
        "the refused rows: the role must carry nothing, got {:?}",
        elements(&body, "PolicyArn")
    );
}
