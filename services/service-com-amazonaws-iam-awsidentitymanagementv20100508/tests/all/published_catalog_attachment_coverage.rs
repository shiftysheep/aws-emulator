// SPDX-License-Identifier: CC0-1.0

//! What an account may do with a policy AWS PUBLISHES in its own managed-policy namespace
//! (`arn:aws:iam::aws:policy/...`), read and attached through the operations a client uses.
//!
//! THE RULE UNDER TEST: a `PolicyArn` in AWS's own namespace naming a policy AWS publishes
//! resolves — `GetPolicy` serves its record, and `AttachRolePolicy` puts it on a role (HTTP
//! 200) which `ListAttachedRolePolicies` then reports — for EVERY policy that namespace
//! publishes, whichever path AWS files it under and whichever service's access family it
//! belongs to. `NoSuchEntity` is the answer only for an ARN naming no policy at all
//! (`tests/all/unpublished_aws_managed_policy_arn.rs` is that half of the rule), and the one
//! published policy an identity may NOT take is one AWS reserves for the service-linked role
//! it was written for, which is the separately modelled 400 `PolicyNotAttachable`. So a
//! policy's publication decides whether it resolves, and only AWS's reservation decides
//! whether it attaches — nothing else about the policy does.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, exactly as the production router does, so what is under test is the HTTP
//! behaviour (status, awsQuery error code, XML members) a client on the socket sees. The
//! awsQuery harness is the one `tests/all/user_lifecycle.rs` owns and the other suites in this
//! crate share.
//!
//! The tables span what the rule generalises over: the service whose access family the policy
//! belongs to, which HALF of that family it is (the full-access grant or its read-only
//! counterpart), the spelling AWS gives that half (`…ReadOnlyAccess`, `…_ReadOnlyAccess`,
//! `…ReadOnly`), the path AWS files the policy under, and — in the second suite — every
//! single entry the catalog publishes rather than a chosen handful.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state;

use crate::user_lifecycle::{call, element, elements, error_code, router};

/// A trust policy with a single statement — every role in this suite needs one to exist.
const TRUST_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"cloudformation.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// The per-service access grants a deployment role takes, as `(path, friendly name)`.
///
/// SOURCE: the AWS Managed Policy Reference (the per-service pages of the IAM User Guide),
/// which publishes each of these at the account root. AWS publishes a service's access
/// policies as a FAMILY — a full-access grant and its read-only counterpart — so both halves
/// of each family are rows here, and the services were chosen to span the three spellings AWS
/// gives the read-only half (`…ReadOnlyAccess`, `…_ReadOnlyAccess`, `…ReadOnly`). These are
/// the grants a deployment toolkit puts on the roles it provisions before a stack is deployed
/// through them, the read-only CloudFormation grant of a deployment action role included.
const SERVICE_ACCESS_FAMILIES: &[(&str, &str)] = &[
    ("/", "AWSCloudFormationFullAccess"),
    ("/", "AWSCloudFormationReadOnlyAccess"),
    ("/", "AmazonS3FullAccess"),
    ("/", "AmazonS3ReadOnlyAccess"),
    ("/", "AWSLambda_FullAccess"),
    ("/", "AWSLambda_ReadOnlyAccess"),
    ("/", "AmazonDynamoDBFullAccess"),
    ("/", "AmazonDynamoDBReadOnlyAccess"),
    ("/", "CloudWatchFullAccess"),
    ("/", "CloudWatchReadOnlyAccess"),
    ("/", "AWSStepFunctionsFullAccess"),
    ("/", "AWSStepFunctionsReadOnlyAccess"),
    ("/", "AmazonSNSFullAccess"),
    ("/", "AmazonSNSReadOnlyAccess"),
    ("/", "AmazonBedrockFullAccess"),
    ("/", "AmazonBedrockReadOnly"),
];

/// Create a role at the account root, which every attachment case needs first.
async fn create_role(router: &MultiServiceRouter, role_name: &str) {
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
        "case {role_name:?}: CreateRole must succeed, got {status}: {body}"
    );
}

/// The managed policy ARNs the role reports attached.
async fn attached_arns(router: &MultiServiceRouter, role_name: &str) -> Vec<String> {
    let (status, body) = call(
        router,
        "ListAttachedRolePolicies",
        &[("RoleName", role_name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {role_name:?}: ListAttachedRolePolicies must succeed, got {status}: {body}"
    );
    elements(&body, "PolicyArn")
}

/// Every policy ARN `ListPolicies` reports for `Scope=AWS`, walked over ALL its pages by
/// following the `Marker` the service hands out.
async fn listed_aws_scope_arns(router: &MultiServiceRouter) -> Vec<String> {
    let mut reported: Vec<String> = Vec::new();
    let mut marker: Option<String> = None;
    // The namespace is finite, so the walk terminates; the cap only keeps a broken `Marker`
    // from looping forever.
    for page in 0..10_000 {
        let mut params = vec![("Scope", "AWS"), ("MaxItems", "100")];
        if let Some(token) = marker.as_deref() {
            params.push(("Marker", token));
        }
        let (status, body) = call(router, "ListPolicies", &params).await;
        assert_eq!(
            status, 200,
            "page {page}: ListPolicies(Scope=AWS) must succeed, got {status}: {body}"
        );
        reported.extend(elements(&body, "Arn"));
        if element(&body, "IsTruncated") == "true" {
            marker = Some(element(&body, "Marker"));
        } else {
            marker = None;
            break;
        }
    }
    assert!(
        marker.is_none(),
        "the Scope=AWS walk must terminate, got a Marker that never ran out"
    );
    reported
}

/// RULE: both halves of a service's published access family resolve and attach — `GetPolicy`
/// reports the record AWS publishes at that ARN, `AttachRolePolicy` answers 200, and the role
/// reports the grant afterwards. A published grant is never answered as a policy that does
/// not exist.
#[tokio::test]
async fn each_half_of_a_published_service_access_family_resolves_and_attaches() {
    let router = router();

    for (index, (path, policy_name)) in SERVICE_ACCESS_FAMILIES.iter().enumerate() {
        let arn = format!("arn:aws:iam::aws:policy{path}{policy_name}");
        let case = format!("{policy_name} at {path}");

        // The policy AWS publishes is readable at the ARN that spells its path and name.
        let (status, read) = call(&router, "GetPolicy", &[("PolicyArn", arn.as_str())]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a published policy must be readable, got {status}: {read}"
        );
        assert_eq!(
            element(&read, "PolicyName"),
            *policy_name,
            "case {case:?}: expected the policy asked for, got {:?}",
            element(&read, "PolicyName")
        );
        assert_eq!(
            element(&read, "Arn"),
            arn,
            "case {case:?}: expected the published ARN, got {:?}",
            element(&read, "Arn")
        );
        assert_eq!(
            element(&read, "Path"),
            *path,
            "case {case:?}: expected the published path, got {:?}",
            element(&read, "Path")
        );

        // And it attaches to a role, which is what a deployment role carrying it needs.
        let role_name = format!("family-{index}");
        create_role(&router, &role_name).await;
        let (status, body) = call(
            &router,
            "AttachRolePolicy",
            &[("RoleName", role_name.as_str()), ("PolicyArn", arn.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: attaching a published grant must succeed, got {status} \
             (code {:?}): {body}",
            error_code(&body)
        );

        let attached = attached_arns(&router, &role_name).await;
        assert_eq!(
            attached,
            vec![arn.clone()],
            "case {case:?}: the role must report the grant it was given, got {attached:?}"
        );
    }
}

/// RULE (the same resolution over the whole namespace): what decides the answer is the
/// policy's PUBLICATION and AWS's reservation, and nothing else about the entry — so every
/// policy the catalog publishes is readable at its published ARN, and attaches to a role
/// unless AWS reserves it for the service-linked role it was written for, in which case the
/// refusal is the modelled 400 `PolicyNotAttachable` rather than a missing entity's 404.
#[tokio::test]
async fn every_policy_the_namespace_publishes_attaches_unless_aws_reserves_it() {
    let router = router();
    assert!(
        state::AWS_MANAGED_POLICIES.len() > SERVICE_ACCESS_FAMILIES.len(),
        "the namespace must publish more than the families named above for this table to \
         generalise, got {} entries",
        state::AWS_MANAGED_POLICIES.len()
    );

    // A role carries a bounded number of managed policies, so the walk takes a fresh role
    // once the one it is filling has taken its quota: what is under test is the attachment,
    // not the quota (`tests/all/role_attached_policies.rs` owns that bound).
    let mut role_index = 0usize;
    let mut role_name = format!("catalog-{role_index}");
    let mut held: Vec<String> = Vec::new();
    create_role(&router, &role_name).await;

    for entry in state::AWS_MANAGED_POLICIES {
        let arn = entry.arn();
        let case = arn.clone();

        let (status, read) = call(&router, "GetPolicy", &[("PolicyArn", arn.as_str())]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: every published policy must be readable, got {status}: {read}"
        );
        assert_eq!(
            element(&read, "PolicyName"),
            entry.policy_name,
            "case {case:?}: expected the policy the ARN names, got {:?}",
            element(&read, "PolicyName")
        );

        if entry.is_reserved_for_service_linked_role() {
            let (status, body) = call(
                &router,
                "AttachRolePolicy",
                &[("RoleName", role_name.as_str()), ("PolicyArn", arn.as_str())],
            )
            .await;
            assert_eq!(
                status, 400,
                "case {case:?}: a policy AWS reserves exists and may not be attached, so the \
                 refusal is 400 rather than a missing entity's 404, got {status}: {body}"
            );
            assert_eq!(
                error_code(&body),
                "PolicyNotAttachable",
                "case {case:?}: expected the modelled awsQuery code, got {:?}: {body}",
                error_code(&body)
            );
            continue;
        }

        if held.len() == state::MAX_MANAGED_POLICIES_PER_ROLE {
            role_index += 1;
            role_name = format!("catalog-{role_index}");
            held.clear();
            create_role(&router, &role_name).await;
        }

        let (status, body) = call(
            &router,
            "AttachRolePolicy",
            &[("RoleName", role_name.as_str()), ("PolicyArn", arn.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a published policy AWS does not reserve must attach, got {status} \
             (code {:?}): {body}",
            error_code(&body)
        );
        held.push(arn.clone());

        let attached = attached_arns(&router, &role_name).await;
        assert!(
            attached.contains(&arn),
            "case {case:?}: the role must report the policy it was given, got {attached:?}"
        );
    }

    assert!(
        role_index > 0 || !held.is_empty(),
        "the walk must have attached at least one published policy"
    );
}

/// RULE: the `Scope=AWS` enumeration is the namespace's own membership, so it reports EVERY
/// policy that namespace publishes — a client resolving a grant by enumerating the scope and
/// one resolving it by its published ARN find the same set, and neither can resolve a policy
/// the other cannot.
#[tokio::test]
async fn the_aws_scope_enumeration_reports_every_policy_the_namespace_publishes() {
    let router = router();

    let mut listed = listed_aws_scope_arns(&router).await;
    listed.sort();
    let mut published: Vec<String> = state::AWS_MANAGED_POLICIES
        .iter()
        .map(state::AwsManagedPolicy::arn)
        .collect();
    published.sort();

    // Reported in full: an ARN a read serves is one the enumeration offers, so a client that
    // only enumerates can reach every published grant — the families above included.
    let missing: Vec<&String> = published
        .iter()
        .filter(|arn| !listed.contains(arn))
        .collect();
    assert!(
        missing.is_empty(),
        "case Scope=AWS: the enumeration must report every published policy, missing \
         {missing:?}"
    );

    // And nothing else: an ARN the enumeration reports is one every other reader resolves.
    assert_eq!(
        listed, published,
        "case Scope=AWS: the enumeration and the published namespace must be one set, got \
         {} entries listed against {} published",
        listed.len(),
        published.len()
    );

    for (path, policy_name) in SERVICE_ACCESS_FAMILIES {
        let arn = format!("arn:aws:iam::aws:policy{path}{policy_name}");
        assert!(
            listed.contains(&arn),
            "case {arn:?}: a grant a deployment role takes must be discoverable by \
             enumerating the scope"
        );
    }
}
