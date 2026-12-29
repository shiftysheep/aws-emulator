// SPDX-License-Identifier: CC0-1.0

//! The identity an Elastic Beanstalk environment runs on, declared by ONE stack: an
//! `AWS::IAM::Role` naming managed policies AWS publishes, and the `AWS::IAM::InstanceProfile`
//! built over it.
//!
//! RULE under test: **a managed policy AWS publishes in its own namespace
//! (`arn:aws:iam::aws:policy<path><name>`) exists in every account, so an `AWS::IAM::Role`
//! declaration naming one has it ATTACHED and reaches `CREATE_COMPLETE`; a deployment fails
//! only the resource whose own declaration is at fault — one naming a `PolicyArn` that resolves
//! to no policy at all, or one AWS files under the path it RESERVES for a service-linked role —
//! so the failed-resource events of a rolled-back stack name THAT resource and no other.**
//!
//! Why it matters: a client diagnoses a rolled-back deployment from the resource that failed and
//! the reason it carries. A published grant refused as an entity that does not exist fails the
//! IDENTITY resource first, so the stack rolls back blaming IAM, every resource the identity was
//! built for is never attempted, and no event about the resource actually at fault is recorded
//! at all — the client is sent to fix a policy ARN that was right.
//!
//! The rows differ along what the rule generalises over: how many published policies one
//! declaration names (one, the four grants an environment's instance profile carries, and an
//! instance-profile grant beside the one its service role carries), the path AWS files each
//! under (the account root and `/service-role/`), how the declaration SPELLS the ARN (written
//! out, and built by `Fn::Sub` over `${AWS::Partition}` as a deployment tool writes it), and —
//! for the failing rows — why the one ARN at fault resolves to nothing: an ARN of this account
//! holding no policy, a name AWS's own namespace publishes none under, and an Elastic Beanstalk
//! policy AWS files under the path it reserves for the service-linked role it was written for.
//!
//! What a failing row expects is read from IAM ITSELF: the suite makes the same attach against
//! IAM directly and composes the reason out of the status and the sentence IT answered, so no
//! message, status or ARN form is restated here.
//!
//! Every assertion is a client's: the stack is read through `DescribeStacks` and
//! `DescribeStackEvents`, and the identity through IAM's own `ListAttachedRolePolicies` and
//! `GetInstanceProfile`, so an attachment the stack reports is one IAM really holds.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

use crate::harness::{
    assert_sdk_diagnostic_with_attempts, create_stack, quoted_and_class, router, xml_text,
    xml_texts,
};
use crate::stack_lifecycle::{
    acknowledging_iam, iam, output_value, resource_event_reason, settled_stack,
    stack_event_members, ACCOUNT_ID,
};

/// The logical ids the identity is declared under, and the one a failing row adds.
const ROLE: &str = "InstanceRole";
const PROFILE: &str = "InstanceProfile";
const ROLE_AT_FAULT: &str = "RoleAtFault";

/// The resource type of the stack's own events, which are not a declared resource's.
const STACK_TYPE: &str = "AWS::CloudFormation::Stack";

/// The name the IAM SDK client of the role's provider reports IAM under, which the relayed
/// diagnostic states.
const IAM_SDK_NAME: &str = "Iam";

/// The `HandlerErrorCode` class a provider files a refusal naming a resource the declaration
/// merely REFERENCES under — the request is what is at fault — and the class it files a refusal
/// about something that is not there under.
const INVALID_REQUEST: &str = "InvalidRequest";
const NOT_FOUND: &str = "NotFound";

/// Managed policies AWS publishes, as the `(path, friendly name)` pair its ARN spells.
///
/// SOURCE: the AWS Managed Policy Reference ("AWS managed policies", IAM User Guide), which
/// files the first four at the account ROOT — the grants a client puts on the instance profile
/// of an Elastic Beanstalk environment before it launches one — and the fifth under
/// `/service-role/`, where it files the grant that environment's SERVICE role carries.
const WEB_TIER: (&str, &str) = ("/", "AWSElasticBeanstalkWebTier");
const WORKER_TIER: (&str, &str) = ("/", "AWSElasticBeanstalkWorkerTier");
const MULTICONTAINER_DOCKER: (&str, &str) = ("/", "AWSElasticBeanstalkMulticontainerDocker");
const MANAGED_UPDATES: (
    &str,
    &str,
) = ("/", "AWSElasticBeanstalkManagedUpdatesCustomerRolePolicy");
const ENHANCED_HEALTH: (&str, &str) = ("/service-role/", "AWSElasticBeanstalkEnhancedHealth");

/// A policy of the same family AWS files under the path it RESERVES for the service-linked role
/// it was written for, so no role of an account's own may carry it. SOURCE: the same reference,
/// which files it at `/aws-service-role/`.
const RESERVED_FOR_A_SERVICE_LINKED_ROLE: (&str, &str) =
    ("/aws-service-role/", "AWSElasticBeanstalkServiceRolePolicy");

/// How a declaration spells a policy ARN.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spelling {
    /// The ARN written out by the template.
    Written,
    /// `{"Fn::Sub": "arn:${AWS::Partition}:iam::aws:policy…"}`, which is how a deployment tool
    /// writes an ARN that has to hold in every partition.
    Substituted,
}

/// One deployment of the identity: the published policies its role declares, and how the
/// declaration spells their ARNs.
struct Row {
    case: &'static str,
    stack: &'static str,
    policies: &'static [(&'static str, &'static str)],
    spelling: Spelling,
}

const ROWS: &[Row] = &[
    Row {
        case: "the web tier grant alone, built over the partition",
        stack: "beanstalk-identity-web-tier",
        policies: &[WEB_TIER],
        spelling: Spelling::Substituted,
    },
    Row {
        case: "the four grants an environment's instance profile carries",
        stack: "beanstalk-identity-instance-profile",
        policies: &[
            WEB_TIER,
            WORKER_TIER,
            MULTICONTAINER_DOCKER,
            MANAGED_UPDATES,
        ],
        spelling: Spelling::Substituted,
    },
    Row {
        case: "an instance-profile grant beside the service role's own, under two paths",
        stack: "beanstalk-identity-service-role-grant",
        policies: &[WEB_TIER, ENHANCED_HEALTH],
        spelling: Spelling::Written,
    },
];

/// WHY the one ARN a failing row names resolves to no policy a role may carry.
#[derive(Debug, Clone, Copy)]
enum Unresolved {
    /// A policy ARN of THIS account under a name it holds no policy at: the account is the
    /// authority on its own policies, so nothing else can resolve it.
    UnheldByThisAccount(&'static str),
    /// A friendly name in AWS's OWN namespace that AWS publishes no policy under — this
    /// corpus's own spelling, so no published entry can ever answer for it.
    UnpublishedInAwssNamespace(&'static str),
    /// A policy AWS DOES publish, at the path it reserves for the service-linked role it was
    /// written for, which no role of an account's own may carry.
    ReservedForAServiceLinkedRole((&'static str, &'static str)),
}

impl Unresolved {
    /// The ARN the failing declaration names, built from the form rather than spelled out.
    fn arn(self) -> String {
        match self {
            Self::UnheldByThisAccount(name) => format!("arn:aws:iam::{ACCOUNT_ID}:policy/{name}"),
            Self::UnpublishedInAwssNamespace(name) => format!("arn:aws:iam::aws:policy/{name}"),
            Self::ReservedForAServiceLinkedRole(policy) => published_arn(policy),
        }
    }
}

/// One deployment whose SECOND role is at fault: the ARN it names, and the class the provider
/// files IAM's refusal of that ARN under.
struct AtFault {
    case: &'static str,
    stack: &'static str,
    unresolved: Unresolved,
    handler_error_code: &'static str,
}

const AT_FAULT_ROWS: &[AtFault] = &[
    AtFault {
        case: "a second role naming an ARN this account holds no policy under",
        stack: "beanstalk-identity-unheld-arn",
        unresolved: Unresolved::UnheldByThisAccount("sim2real-never-created"),
        handler_error_code: NOT_FOUND,
    },
    AtFault {
        case: "a second role naming an AWS-namespace ARN nothing is published under",
        stack: "beanstalk-identity-unpublished-arn",
        unresolved: Unresolved::UnpublishedInAwssNamespace("Sim2realNoSuchManagedPolicy"),
        handler_error_code: NOT_FOUND,
    },
    AtFault {
        case: "a second role naming a policy AWS reserves for its service-linked role",
        stack: "beanstalk-identity-reserved-policy",
        unresolved: Unresolved::ReservedForAServiceLinkedRole(RESERVED_FOR_A_SERVICE_LINKED_ROLE),
        handler_error_code: INVALID_REQUEST,
    },
];

/// The ARN AWS publishes `policy` at.
fn published_arn(policy: (&str, &str)) -> String {
    let (path, name) = policy;
    format!("arn:aws:iam::aws:policy{path}{name}")
}

/// The trust policy every role here carries — `AssumeRolePolicyDocument` is required on the
/// type, and an environment's instances are what assume this one.
fn trust_policy() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": "ec2.amazonaws.com"},
            "Action": "sts:AssumeRole"
        }]
    })
}

/// One `ManagedPolicyArns` entry as the row's spelling writes it.
fn declared_arn(policy: (&str, &str), spelling: Spelling) -> Value {
    let (path, name) = policy;
    match spelling {
        Spelling::Written => json!(published_arn(policy)),
        Spelling::Substituted => {
            json!({"Fn::Sub": format!("arn:${{AWS::Partition}}:iam::aws:policy{path}{name}")})
        }
    }
}

/// The template a row deploys: the role naming its published policies, the instance profile over
/// it, and — where the row has one — a SECOND role, created after the profile, whose own
/// `ManagedPolicyArns` names the ARN at fault.
fn template(
    policies: &[(&str, &str)],
    spelling: Spelling,
    at_fault: Option<&str>,
) -> String {
    let declared: Vec<Value> = policies
        .iter()
        .map(|policy| declared_arn(*policy, spelling))
        .collect();
    let mut resources = json!({
        ROLE: {
            "Type": "AWS::IAM::Role",
            "Properties": {
                "AssumeRolePolicyDocument": trust_policy(),
                "ManagedPolicyArns": declared,
            },
        },
        PROFILE: {
            "Type": "AWS::IAM::InstanceProfile",
            "Properties": {"Roles": [{"Ref": ROLE}]},
        },
    });
    if let Some(arn) = at_fault {
        // Declared to be provisioned AFTER the identity, so the stack's walk reaches the
        // identity first and what fails is this role rather than the order of the template.
        resources[ROLE_AT_FAULT] = json!({
            "Type": "AWS::IAM::Role",
            "DependsOn": PROFILE,
            "Properties": {
                "AssumeRolePolicyDocument": trust_policy(),
                "ManagedPolicyArns": [arn],
            },
        });
    }
    json!({
        "Resources": resources,
        "Outputs": {
            "RoleName": {"Value": {"Ref": ROLE}},
            "ProfileName": {"Value": {"Ref": PROFILE}},
        },
    })
    .to_string()
}

/// Deploy one row's stack and answer the `DescribeStacks` body it settled with.
async fn deploy(router: &MultiServiceRouter, case: &str, stack: &str, body: &str) -> String {
    let (http_status, created) = create_stack(router, stack, body, &acknowledging_iam(&[])).await;
    assert_eq!(
        http_status, 200,
        "case {case:?}: CreateStack must answer 200, got {http_status} {created}"
    );
    settled_stack(router, case, stack).await
}

/// The logical ids the stack's event stream reports `resource_status` for, the stack's OWN
/// events left out — those are not a declared resource's.
async fn logical_ids_reported(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    resource_status: &str,
) -> BTreeSet<String> {
    stack_event_members(router, case, stack)
        .await
        .iter()
        .filter(|entry| xml_text(entry, "ResourceType").as_deref() != Some(STACK_TYPE))
        .filter(|entry| xml_text(entry, "ResourceStatus").as_deref() == Some(resource_status))
        .filter_map(|entry| xml_text(entry, "LogicalResourceId"))
        .collect()
}

/// The output value the stack published under `key`.
fn published(described: &str, case: &str, key: &str) -> String {
    output_value(described, key)
        .unwrap_or_else(|| panic!("case {case:?}: the stack must publish {key}, got {described}"))
}

/// The policy ARNs IAM reports as attached to the role `name`.
async fn attached_arns(router: &MultiServiceRouter, case: &str, name: &str) -> BTreeSet<String> {
    let (http_status, body) = iam(router, "ListAttachedRolePolicies", &[("RoleName", name)]).await;
    assert_eq!(
        http_status, 200,
        "case {case:?}: ListAttachedRolePolicies must answer 200, got {http_status} {body}"
    );
    xml_texts(&body, "PolicyArn").into_iter().collect()
}

/// The names of the roles IAM reports on the instance profile `name`.
async fn profile_roles(router: &MultiServiceRouter, case: &str, name: &str) -> Vec<String> {
    let (http_status, body) = iam(
        router,
        "GetInstanceProfile",
        &[("InstanceProfileName", name)],
    )
    .await;
    assert_eq!(
        http_status, 200,
        "case {case:?}: GetInstanceProfile must answer 200, got {http_status} {body}"
    );
    xml_texts(&body, "RoleName")
}

/// RULE: a role declaration naming managed policies AWS publishes completes, and IAM holds
/// exactly those attachments on the role the instance profile carries.
#[tokio::test]
async fn a_declared_role_carries_every_published_grant_it_named() {
    let router = router();
    for row in ROWS {
        let case = row.case;
        let body = template(row.policies, row.spelling, None);
        let described = deploy(&router, case, row.stack, &body).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::CREATE_COMPLETE),
            "case {case:?}: the identity must be provisioned, got {described}; failed resources \
             {:?}",
            logical_ids_reported(&router, case, row.stack, resource_status::CREATE_FAILED).await,
        );
        let failed =
            logical_ids_reported(&router, case, row.stack, resource_status::CREATE_FAILED).await;
        assert!(
            failed.is_empty(),
            "case {case:?}: no resource of this deployment may fail, got {failed:?}"
        );

        // What IAM really holds, read by the handles the stack published.
        let role = published(&described, case, "RoleName");
        let expected: BTreeSet<String> = row.policies.iter().map(|p| published_arn(*p)).collect();
        let attached = attached_arns(&router, case, &role).await;
        assert_eq!(
            attached, expected,
            "case {case:?}: IAM must hold the grants the declaration named, got {attached:?}"
        );

        let profile = published(&described, case, "ProfileName");
        let carried = profile_roles(&router, case, &profile).await;
        assert_eq!(
            carried,
            vec![role.clone()],
            "case {case:?}: the profile must carry the role the declaration named, got {carried:?}"
        );
    }
}

/// RULE: the resource a deployment fails is the one whose own `PolicyArn` resolves to no policy
/// — the identity naming published grants beside it completes — and that resource's reason is
/// IAM's own refusal of the ARN it named, relayed with the diagnostic IAM's SDK appends.
#[tokio::test]
async fn the_resource_that_fails_is_the_one_whose_policy_arn_resolves_to_nothing() {
    let router = router();
    // One role to probe IAM with: every attach below is refused, so nothing accumulates on it.
    let probe = "beanstalk-identity-probe-role";
    let (http_status, created) = iam(
        &router,
        "CreateRole",
        &[
            ("RoleName", probe),
            ("AssumeRolePolicyDocument", &trust_policy().to_string()),
        ],
    )
    .await;
    assert_eq!(
        http_status, 200,
        "the probe role must be created, got {http_status} {created}"
    );

    for row in AT_FAULT_ROWS {
        let case = row.case;
        let arn = row.unresolved.arn();
        // What IAM answers for the very attach the role's provider makes, read from IAM rather
        // than restated here.
        let (refused_status, refusal) = iam(
            &router,
            "AttachRolePolicy",
            &[("RoleName", probe), ("PolicyArn", arn.as_str())],
        )
        .await;
        assert!(
            !(200..300).contains(&refused_status),
            "case {case:?}: IAM must refuse this ARN for the row to have anything to relay, got \
             {refused_status} {refusal}"
        );
        let sentence = xml_text(&refusal, "Message").unwrap_or_else(|| {
            panic!("case {case:?}: IAM's refusal must word a message, got {refusal}")
        });

        let body = template(&[WEB_TIER], Spelling::Substituted, Some(arn.as_str()));
        let described = deploy(&router, case, row.stack, &body).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::ROLLBACK_COMPLETE),
            "case {case:?}: the deployment must roll back, got {described}"
        );

        // The identity reached CREATE_COMPLETE, and the ONLY failed resource is the one at
        // fault: this is what a client reads to find what in the template to fix.
        let completed =
            logical_ids_reported(&router, case, row.stack, resource_status::CREATE_COMPLETE).await;
        for expected in [ROLE, PROFILE] {
            assert!(
                completed.contains(expected),
                "case {case:?}: {expected} must be provisioned before anything fails, got \
                 {completed:?}"
            );
        }
        let failed =
            logical_ids_reported(&router, case, row.stack, resource_status::CREATE_FAILED).await;
        assert_eq!(
            failed,
            BTreeSet::from([ROLE_AT_FAULT.to_string()]),
            "case {case:?}: only the resource at fault may fail, got {failed:?}"
        );

        // And its reason is IAM's own sentence, with the diagnostic IAM's SDK appends.
        let reason = resource_event_reason(
            &router,
            row.stack,
            ROLE_AT_FAULT,
            resource_status::CREATE_FAILED,
        )
        .await;
        let (quoted, class) = quoted_and_class(case, &reason);
        assert!(
            quoted.starts_with(&sentence),
            "case {case:?}: expected the reason to quote IAM's own sentence {sentence:?}, got \
             {quoted:?}"
        );
        assert_sdk_diagnostic_with_attempts(case, &quoted, IAM_SDK_NAME, refused_status);
        assert_eq!(
            class, row.handler_error_code,
            "case {case:?}: expected the {} class, got {class:?} in {reason:?}",
            row.handler_error_code
        );
    }
}
