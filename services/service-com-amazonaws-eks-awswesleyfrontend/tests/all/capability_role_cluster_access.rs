// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the cluster access Amazon EKS grants the IAM role a managed
//! capability RUNS AS.
//!
//! RULE: a capability's `roleArn` is "the IAM role that the capability uses to
//! interact with Amazon Web Services services"
//! (`CreateCapabilityRequest$roleArn`), and the capability's software works against
//! the cluster's own Kubernetes API as that role — so Amazon EKS files a cluster
//! access entry for it as the capability is created, and the grant FOLLOWS the
//! capability: a capability whose role is swapped moves the grant to the new role
//! once the clock completes that update, and a capability that is deleted takes its
//! grant with it. The entry is an access entry like any other — `STANDARD`, named by
//! the principal, with no Kubernetes group — carrying one cluster-scoped association
//! of the access policy Amazon EKS publishes for that capability type
//! ([`capability_access_policy`]), and the ordinary readers report it beside the
//! entry the cluster's creator holds.
//!
//! The rows span what the rule generalises over: every member of `CapabilityType`
//! (each with the configuration its own type takes), each stage of the capability's
//! life (created, role swapped, deleted), and a role a CALLER filed its own entry for
//! — which is the caller's, so the grant neither re-files nor takes it away.
//!
//! The clock is DRIVEN rather than waited out: the due instants this service stores
//! are moved into the past and the next call materialises what they owe, so nothing
//! here depends on how fast the host runs.
//!
//! The wire harness is the crate's one copy in `tests/all/wire.rs`.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use service_com_amazonaws_eks_awswesleyfrontend::state::{
    access_policy_arn, capability_access_policy, default_username,
    ComAmazonawsEksAwswesleyfrontendState, ACCESS_ENTRY_TYPE_STANDARD, ACCESS_SCOPE_TYPE_CLUSTER,
    CAPABILITY_TYPE_ACK, CAPABILITY_TYPE_ARGOCD, CAPABILITY_TYPE_KRO,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator_with_engine, encode_label, Answer};

/// The Region every call below is signed for.
const REGION: &str = "us-west-2";

/// The role a capability is created with, and the one an update swaps it for: both
/// well-formed role ARNs of the account this emulator serves, so the pass-role
/// authorization never answers a row.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:role/{name}", engine::emulator_account_id())
}

/// The cluster body every row creates its cluster with: a cluster that SERVES the
/// access-entry API, since that is the API this rule is read through.
fn cluster_body(name: &str) -> serde_json::Value {
    serde_json::json!({
        "name": name,
        "roleArn": role_arn("eksClusterRole"),
        "resourcesVpcConfig": { "subnetIds": ["subnet-aaaa1111", "subnet-bbbb2222"] },
        "accessConfig": { "authenticationMode": "API_AND_CONFIG_MAP" },
    })
}

/// The `configuration` a capability of `capability_type` is created with: the
/// structure "varies depending on the capability type", and the Argo CD one carries
/// the members its own type requires.
fn configuration_for(capability_type: &str) -> Option<serde_json::Value> {
    (capability_type == CAPABILITY_TYPE_ARGOCD).then(|| {
        serde_json::json!({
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

/// Move every instant this store owes a move at into the past, so the NEXT call
/// materialises what the clock already owes.
///
/// The suite drives the clock instead of waiting a span out: what it asserts is the
/// state a call reaches, never how fast the host reaches it.
fn drive_the_clock(engine: &Arc<engine::InMemoryEngine>) {
    let store = engine.state::<ComAmazonawsEksAwswesleyfrontendState>();
    let mut guard = store.lock();
    let already_due = SystemTime::now() - Duration::from_secs(1);
    for cluster in guard.clusters.values_mut() {
        if cluster.active_at.is_some() {
            cluster.active_at = Some(already_due);
        }
        for update in cluster.updates.values_mut() {
            if update.succeeds_at.is_some() {
                update.succeeds_at = Some(already_due);
            }
        }
    }
    for capability in guard.capabilities.values_mut() {
        if capability.active_at.is_some() {
            capability.active_at = Some(already_due);
        }
    }
}

async fn create_cluster(router: &MultiServiceRouter, engine: &Arc<engine::InMemoryEngine>, name: &str) {
    let created = call(
        router,
        REGION,
        "POST",
        "/clusters",
        &cluster_body(name).to_string(),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "setup: expected 200 from CreateCluster for {name:?}, got {created:?}"
    );
    // A capability is only created on a cluster whose control plane is serving, and a
    // new cluster is `CREATING` until the clock owes it `ACTIVE`.
    drive_the_clock(engine);
}

async fn create_capability(
    router: &MultiServiceRouter,
    cluster: &str,
    name: &str,
    capability_type: &str,
    role: &str,
) -> Answer {
    let mut body = serde_json::json!({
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
        &format!("/clusters/{}/capabilities", encode_label(cluster)),
        &body.to_string(),
    )
    .await
}

async fn update_capability(
    router: &MultiServiceRouter,
    cluster: &str,
    name: &str,
    body: &serde_json::Value,
) -> Answer {
    call(
        router,
        REGION,
        "POST",
        &format!(
            "/clusters/{}/capabilities/{}",
            encode_label(cluster),
            encode_label(name)
        ),
        &body.to_string(),
    )
    .await
}

async fn delete_capability(router: &MultiServiceRouter, cluster: &str, name: &str) -> Answer {
    call(
        router,
        REGION,
        "DELETE",
        &format!(
            "/clusters/{}/capabilities/{}",
            encode_label(cluster),
            encode_label(name)
        ),
        "",
    )
    .await
}

/// The principal ARNs `ListAccessEntries` reports for `cluster`.
async fn listed_principals(router: &MultiServiceRouter, cluster: &str) -> Vec<String> {
    let answer = call(
        router,
        REGION,
        "GET",
        &format!("/clusters/{}/access-entries", encode_label(cluster)),
        "",
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "expected 200 from ListAccessEntries on {cluster:?}, got {answer:?}"
    );
    answer.body["accessEntries"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn entry_path(cluster: &str, principal: &str) -> String {
    format!(
        "/clusters/{}/access-entries/{}",
        encode_label(cluster),
        encode_label(principal)
    )
}

async fn describe_entry(router: &MultiServiceRouter, cluster: &str, principal: &str) -> Answer {
    call(router, REGION, "GET", &entry_path(cluster, principal), "").await
}

async fn list_associated(router: &MultiServiceRouter, cluster: &str, principal: &str) -> Answer {
    call(
        router,
        REGION,
        "GET",
        &format!("{}/access-policies", entry_path(cluster, principal)),
        "",
    )
    .await
}

// ---------------------------------------------------------------------------
// RULE: creating a capability grants its role cluster access; swapping the role
// moves the grant; deleting the capability takes it back.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_role_a_capability_runs_as_is_granted_cluster_access() {
    let (router, engine) = emulator_with_engine();

    for capability_type in [CAPABILITY_TYPE_ACK, CAPABILITY_TYPE_ARGOCD, CAPABILITY_TYPE_KRO] {
        let case = capability_type;
        let cluster = format!("capability-access-{}", capability_type.to_ascii_lowercase());
        let capability = "cap";
        let role = role_arn(&format!("{capability_type}CapabilityRole"));
        let swapped = role_arn(&format!("{capability_type}CapabilityRoleTwo"));
        create_cluster(&router, &engine, &cluster).await;

        // Before the capability exists the cluster grants its role nothing.
        let before = listed_principals(&router, &cluster).await;
        assert!(
            !before.contains(&role),
            "case {case:?}: no capability holds the role yet, so the cluster must grant it \
             nothing, got {before:?}"
        );

        let created = create_capability(&router, &cluster, capability, capability_type, &role).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from CreateCapability, got {created:?}"
        );

        // The grant is owed by the call that created the capability, not a span later.
        let granted = listed_principals(&router, &cluster).await;
        assert!(
            granted.contains(&role),
            "case {case:?}: the capability's role must be among the cluster's access \
             entries, got {granted:?}"
        );

        let described = describe_entry(&router, &cluster, &role).await;
        let entry = &described.body["accessEntry"];
        // The `username` is the one Amazon EKS fills in for a `STANDARD` entry of
        // this principal, read from the service's own one definition of it rather
        // than written out again.
        let username = default_username(ACCESS_ENTRY_TYPE_STANDARD, &role);
        assert_eq!(
            (
                described.status,
                entry["principalArn"].as_str(),
                entry["username"].as_str(),
                entry["type"].as_str(),
                entry["kubernetesGroups"].as_array().map(Vec::len),
            ),
            (
                200,
                Some(role.as_str()),
                Some(username.as_str()),
                Some(ACCESS_ENTRY_TYPE_STANDARD),
                Some(0),
            ),
            "case {case:?}: expected the capability role's STANDARD entry named by its \
             principal and given no group, got {described:?}"
        );

        // The one association it carries: the policy this service publishes for the
        // capability's own type, scoped to the whole cluster.
        let associated = list_associated(&router, &cluster, &role).await;
        let policy = capability_access_policy(capability_type)
            .unwrap_or_else(|| panic!("case {case:?}: every capability type publishes a policy"));
        let reported = associated.body["associatedAccessPolicies"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            reported.len(),
            1,
            "case {case:?}: expected exactly one association, got {associated:?}"
        );
        assert_eq!(
            (
                reported[0]["policyArn"].as_str(),
                reported[0]["accessScope"]["type"].as_str(),
            ),
            (
                Some(access_policy_arn(policy).as_str()),
                Some(ACCESS_SCOPE_TYPE_CLUSTER),
            ),
            "case {case:?}: expected the cluster-scoped {policy} association, got \
             {associated:?}"
        );

        // A SWAP: the capability must have SETTLED to take an update, so the clock is
        // driven to the instant it is owed `ACTIVE`. The update itself is
        // asynchronous, so the grant moves when the clock completes it — and then the
        // new role holds it and the old one does not.
        drive_the_clock(&engine);
        let updated = update_capability(
            &router,
            &cluster,
            capability,
            &serde_json::json!({ "roleArn": swapped }),
        )
        .await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: expected 200 from UpdateCapability, got {updated:?}"
        );
        drive_the_clock(&engine);
        let swapped_grants = listed_principals(&router, &cluster).await;
        assert!(
            swapped_grants.contains(&swapped) && !swapped_grants.contains(&role),
            "case {case:?}: the new role must replace the old one among the cluster's \
             access entries, got {swapped_grants:?}"
        );

        // And a delete takes the grant with it.
        let deleted = delete_capability(&router, &cluster, capability).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: expected 200 from DeleteCapability, got {deleted:?}"
        );
        let after = listed_principals(&router, &cluster).await;
        assert!(
            !after.contains(&swapped) && !after.contains(&role),
            "case {case:?}: a deleted capability grants its role nothing, got {after:?}"
        );
        assert!(
            !after.is_empty(),
            "case {case:?}: the entry the cluster's creator holds is not a capability's, so \
             it must still be there, got {after:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// RULE: only the entries Amazon EKS filed for a capability follow the capability.
// ---------------------------------------------------------------------------

/// An entry a CALLER filed for the same principal is the caller's: the grant neither
/// re-files it nor takes it away when the capability stops running as that role.
#[tokio::test]
async fn an_entry_a_caller_filed_is_not_a_capabilitys_to_take_away() {
    let (router, engine) = emulator_with_engine();
    let cluster = "capability-access-callers-own";
    let capability = "cap";
    let role = role_arn("callersOwnCapabilityRole");
    create_cluster(&router, &engine, cluster).await;

    let filed = call(
        &router,
        REGION,
        "POST",
        &format!("/clusters/{}/access-entries", encode_label(cluster)),
        &serde_json::json!({
            "principalArn": role,
            "kubernetesGroups": ["view"],
        })
        .to_string(),
    )
    .await;
    assert_eq!(
        filed.status, 200,
        "setup: the caller's own access entry must be created, got {filed:?}"
    );

    let created =
        create_capability(&router, cluster, capability, CAPABILITY_TYPE_ACK, &role).await;
    assert_eq!(
        created.status, 200,
        "case caller's own entry: expected 200 from CreateCapability, got {created:?}"
    );
    let described = describe_entry(&router, cluster, &role).await;
    assert_eq!(
        described.body["accessEntry"]["kubernetesGroups"],
        serde_json::json!(["view"]),
        "case caller's own entry: the entry the caller filed must be left exactly as it \
         stands, got {described:?}"
    );

    let deleted = delete_capability(&router, cluster, capability).await;
    assert_eq!(
        deleted.status, 200,
        "case caller's own entry: expected 200 from DeleteCapability, got {deleted:?}"
    );
    let after = listed_principals(&router, cluster).await;
    assert!(
        after.contains(&role),
        "case caller's own entry: a deleted capability takes away only the grant Amazon EKS \
         filed, got {after:?}"
    );
}
