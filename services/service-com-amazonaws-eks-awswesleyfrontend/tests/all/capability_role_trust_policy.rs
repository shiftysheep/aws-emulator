// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the trust relationship Amazon EKS requires of the IAM role a
//! managed capability runs as.
//!
//! RULE: a capability's role is assumed by the plane that runs the capability, with
//! the session tags that plane attaches, so its trust policy must let a service
//! principal Amazon EKS publishes for a capability role perform EVERY action of that
//! assume — `sts:AssumeRole` and `sts:TagSession`
//! ([`CAPABILITY_ROLE_TRUST_ACTIONS`]). A role whose trust policy grants fewer than
//! all of them, and a role IAM holds no record of at all, is one Amazon EKS could
//! never assume for the capability: both draw the same `InvalidParameterException`
//! (400) carrying the one fixed sentence this class is refused with
//! ([`capability_role_trust_policy_refusal`]), which echoes nothing of the request.
//!
//! The rows span what the rule generalises over: the two OPERATIONS that carry a
//! `roleArn` onto a capability, each principal Amazon EKS publishes for the purpose
//! (the capability plane's own and the Amazon EKS control plane's), which actions the
//! policy grants that principal (both, each one alone), a policy that grants both to
//! ANOTHER service, and a role IAM does not hold.
//!
//! IAM is mounted beside this service here (`crate::wire::emulator_with_identity`),
//! because a refusal grounded in a trust policy needs an IAM that holds one; the
//! suite that drives this service with no IAM to ask is
//! `peer_resolution_is_grounded`.
//!
//! The wire harness is the crate's one copy in `tests/all/wire.rs`, and the roles are
//! created through IAM's own `CreateRole` by the one helper the crate has for it.

use serde_json::json;
use service_com_amazonaws_eks_awswesleyfrontend::state::{
    capability_role_trust_policy_refusal, CAPABILITY_ROLE_TRUST_ACTIONS,
    CAPABILITY_SERVICE_PRINCIPAL, CAPABILITY_TYPE_ACK, CAPABILITY_TYPE_ARGOCD,
    CAPABILITY_TYPE_KRO, EKS_SERVICE_PRINCIPAL,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::pod_identity_resolves_the_cluster_first::{create_role, role_arn};
use crate::wire::{call, emulator_with_identity, encode_label, error_code, read_until, Answer};

/// The Region every call below is signed for.
const REGION: &str = "us-west-2";

/// The cluster every capability in this suite hangs off.
const CLUSTER: &str = "capability-trust-host";

/// The capability the `UpdateCapability` rows are carried against.
const CAPABILITY: &str = "cap";

/// A trust policy that lets `principal` perform exactly `actions` on the role, in the
/// form AWS publishes for a service principal.
fn trust_policy(principal: &str, actions: &[&str]) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": principal },
            "Action": actions,
        }],
    })
    .to_string()
}

/// The `configuration` a capability of `capability_type` is created with: the
/// structure "varies depending on the capability type", and the Argo CD one carries
/// the members its own type requires.
fn configuration_for(capability_type: &str) -> Option<serde_json::Value> {
    (capability_type == CAPABILITY_TYPE_ARGOCD).then(|| {
        json!({
            "argoCd": {
                "namespace": "argocd",
                "awsIdc": {
                    "idcInstanceArn": "arn:aws:sso:::instance/ssoins-1234567890abcdef",
                    "idcRegion": "us-east-1",
                },
            },
        })
    })
}

async fn create_capability(
    router: &MultiServiceRouter,
    name: &str,
    capability_type: &str,
    role: &str,
) -> Answer {
    let mut body = json!({
        "capabilityName": name,
        "type": capability_type,
        "roleArn": role,
        "deletePropagationPolicy": "RETAIN",
    });
    if let Some(configuration) = configuration_for(capability_type) {
        body["configuration"] = configuration;
    }
    call(
        router,
        REGION,
        "POST",
        &format!("/clusters/{}/capabilities", encode_label(CLUSTER)),
        &body.to_string(),
    )
    .await
}

async fn update_capability(router: &MultiServiceRouter, role: &str) -> Answer {
    call(
        router,
        REGION,
        "POST",
        &format!(
            "/clusters/{}/capabilities/{}",
            encode_label(CLUSTER),
            encode_label(CAPABILITY)
        ),
        &json!({ "roleArn": role }).to_string(),
    )
    .await
}

async fn describe_capability(router: &MultiServiceRouter) -> Answer {
    call(
        router,
        REGION,
        "GET",
        &format!(
            "/clusters/{}/capabilities/{}",
            encode_label(CLUSTER),
            encode_label(CAPABILITY)
        ),
        "",
    )
    .await
}

/// The emulator the rows drive: this service beside IAM, with the cluster the
/// capabilities hang off already `ACTIVE` and every role of the table below held by
/// IAM.
///
/// The wait for the cluster's clock-owed provisioning is for the CONDITION, looked at
/// again until it holds or a generous deadline passes, so a loaded host only makes it
/// slower rather than failing it.
async fn fixture(roles: &[(&str, String)]) -> MultiServiceRouter {
    let router = emulator_with_identity();
    let created = call(
        &router,
        REGION,
        "POST",
        "/clusters",
        &json!({
            "name": CLUSTER,
            "roleArn": role_arn("eksClusterRole"),
            "resourcesVpcConfig": { "subnetIds": ["subnet-aaaa1111", "subnet-bbbb2222"] },
        })
        .to_string(),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "setup: the fixture cluster must be created, got {created:?}"
    );
    for (name, trust) in roles {
        create_role(&router, name, trust.clone()).await;
    }
    let cluster_path = format!("/clusters/{}", encode_label(CLUSTER));
    read_until(
        "setup",
        "the cluster the capabilities hang off reports ACTIVE",
        || call(&router, REGION, "GET", &cluster_path, ""),
        |answer| answer.cluster()["status"] == json!("ACTIVE"),
    )
    .await;
    router
}

/// One role of the table, by the trust policy IAM holds for it.
struct Role {
    /// What the case is, named in every assertion of the row.
    case: &'static str,
    /// The role's name in IAM, and `None` for a role IAM holds no record of.
    name: Option<&'static str>,
    /// The trust policy IAM holds for it.
    trust: Option<String>,
    /// Whether Amazon EKS can assume it for a capability.
    admitted: bool,
}

/// The table every suite below drives: each principal Amazon EKS publishes for a
/// capability role, which of the assume's actions the policy grants it, a policy that
/// grants both to another service, and a role IAM does not hold.
fn roles() -> Vec<Role> {
    let both = CAPABILITY_ROLE_TRUST_ACTIONS.to_vec();
    vec![
        Role {
            case: "the capability principal, for both actions of the assume",
            name: Some("capTrustBoth"),
            trust: Some(trust_policy(CAPABILITY_SERVICE_PRINCIPAL, &both)),
            admitted: true,
        },
        Role {
            case: "the Amazon EKS control-plane principal, for both actions",
            name: Some("capTrustControlPlane"),
            trust: Some(trust_policy(EKS_SERVICE_PRINCIPAL, &both)),
            admitted: true,
        },
        Role {
            case: "the capability principal, for the assume alone",
            name: Some("capTrustAssumeOnly"),
            trust: Some(trust_policy(CAPABILITY_SERVICE_PRINCIPAL, &both[..1])),
            admitted: false,
        },
        Role {
            case: "the capability principal, for the session tags alone",
            name: Some("capTrustTagOnly"),
            trust: Some(trust_policy(CAPABILITY_SERVICE_PRINCIPAL, &both[1..])),
            admitted: false,
        },
        Role {
            case: "another service entirely, for both actions",
            name: Some("capTrustOtherService"),
            trust: Some(trust_policy("ec2.amazonaws.com", &both)),
            admitted: false,
        },
        Role {
            case: "a role IAM holds no record of",
            name: None,
            trust: None,
            admitted: false,
        },
    ]
}

/// The roles of [`roles`] IAM is to hold, as the fixture creates them.
fn held_roles(table: &[Role]) -> Vec<(&'static str, String)> {
    table
        .iter()
        .filter_map(|role| match (role.name, role.trust.as_ref()) {
            (Some(name), Some(trust)) => Some((name, trust.clone())),
            _ => None,
        })
        .collect()
}

/// The `roleArn` a row names: the role IAM holds, or one of this account IAM does not.
fn arn_of(role: &Role) -> String {
    role_arn(role.name.unwrap_or("capTrustNoSuchRole"))
}

/// The sentence the recorded service answers this class with, written out as it was
/// recorded so the WORDING itself is anchored here rather than only pinned to the
/// handler's own rendering of it.
const RECORDED_TRUST_REFUSAL: &str = "The trust policy for the provided role is invalid. \
     The policy must include sts:AssumeRole and sts:TagSession actions granting access to \
     the AWS service capabilities.eks.amazonaws.com";

/// Assert `answer` is the one refusal this class earns.
fn assert_trust_refusal(case: &str, operation: &str, answer: &Answer) {
    assert_eq!(
        (answer.status, error_code(answer).as_str()),
        (400, "InvalidParameterException"),
        "case {case:?}: {operation} must refuse a role Amazon EKS cannot assume for the \
         capability, got {answer:?}"
    );
    assert_eq!(
        answer.message(),
        RECORDED_TRUST_REFUSAL,
        "case {case:?}: {operation} must answer the recorded trust-policy sentence, got {}",
        answer.message()
    );
    // ...and that sentence is the one the service states, so the handler and the suite
    // cannot word the same refusal differently.
    assert_eq!(
        capability_role_trust_policy_refusal(),
        RECORDED_TRUST_REFUSAL,
        "case {case:?}: the service's own sentence must be the recorded one, got {}",
        capability_role_trust_policy_refusal()
    );
}

// ---------------------------------------------------------------------------
// RULE: a capability is created only on a role Amazon EKS can assume for it.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn create_capability_resolves_the_roles_trust_policy_against_both_actions() {
    let table = roles();
    let router = fixture(&held_roles(&table)).await;

    // "You can only create one Capability of each type on a given Amazon EKS
    // cluster", so each ACCEPTED row takes a type of its own; a refused row stores
    // nothing, so every one of them names the same type.
    let mut accepted_types = [CAPABILITY_TYPE_ACK, CAPABILITY_TYPE_KRO].into_iter();
    for (index, role) in table.iter().enumerate() {
        let case = role.case;
        let arn = arn_of(role);
        let capability_type = if role.admitted {
            accepted_types
                .next()
                .unwrap_or_else(|| panic!("case {case:?}: the table takes one type per accepted row"))
        } else {
            CAPABILITY_TYPE_ARGOCD
        };
        let name = format!("trust-{index}");
        let answer = create_capability(&router, &name, capability_type, &arn).await;
        if role.admitted {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: a role Amazon EKS can assume for the capability must be \
                 accepted, got {answer:?} ({})",
                answer.message()
            );
            assert_eq!(
                answer.body["capability"]["roleArn"],
                json!(arn),
                "case {case:?}: the stored capability must carry the role it was given, got {}",
                answer.body["capability"]
            );
        } else {
            assert_trust_refusal(case, "CreateCapability", &answer);
            let described = call(
                &router,
                REGION,
                "GET",
                &format!(
                    "/clusters/{}/capabilities/{}",
                    encode_label(CLUSTER),
                    encode_label(&name)
                ),
                "",
            )
            .await;
            assert_eq!(
                described.status, 404,
                "case {case:?}: a refused create writes no capability, got {described:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// RULE: the same reading, for the role an update swaps onto a capability.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn update_capability_resolves_the_roles_trust_policy_against_both_actions() {
    let table = roles();
    let router = fixture(&held_roles(&table)).await;
    let admitted = table
        .iter()
        .find(|role| role.admitted)
        .expect("the table holds a role Amazon EKS can assume");
    let created =
        create_capability(&router, CAPABILITY, CAPABILITY_TYPE_ACK, &arn_of(admitted)).await;
    assert_eq!(
        created.status, 200,
        "setup: the capability the updates are carried against must be created, got {created:?}"
    );
    // A capability takes a change only once it has SETTLED: the wait is for that
    // CONDITION, looked at again until it holds.
    read_until(
        "setup",
        "the capability reports ACTIVE",
        || describe_capability(&router),
        |answer| answer.body["capability"]["status"] == json!("ACTIVE"),
    )
    .await;

    for role in table.iter().filter(|role| !role.admitted) {
        let answer = update_capability(&router, &arn_of(role)).await;
        assert_trust_refusal(role.case, "UpdateCapability", &answer);
        let described = describe_capability(&router).await;
        assert_eq!(
            described.body["capability"]["roleArn"],
            json!(arn_of(admitted)),
            "case {:?}: a refused update swaps no role, got {}",
            role.case,
            described.body["capability"]
        );
    }

    // The control: the other principal Amazon EKS publishes is accepted, so the gate
    // was not simply widened to refuse everything.
    let other = table
        .iter()
        .filter(|role| role.admitted)
        .nth(1)
        .expect("the table holds a second role Amazon EKS can assume");
    let accepted = update_capability(&router, &arn_of(other)).await;
    assert_eq!(
        accepted.status, 200,
        "case {:?}: a role Amazon EKS can assume must be accepted by UpdateCapability, got \
         {accepted:?} ({})",
        other.case,
        accepted.message()
    );
}
