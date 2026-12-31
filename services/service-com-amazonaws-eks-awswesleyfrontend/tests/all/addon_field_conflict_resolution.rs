// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for what becomes of a field a CLIENT changed on the software an
//! Amazon EKS add-on installed.
//!
//! RULE: an installed add-on's workload is Amazon EKS's to reconcile, but the object
//! lives in the cluster where a client can write it too — so a field the client
//! changed from what the install applied is a CONFLICT, and `resolveConflicts` is
//! "how to resolve field value conflicts for an Amazon EKS add-on if you've changed a
//! value from the Amazon EKS default value" (`UpdateAddonRequest$resolveConflicts`):
//! `OVERWRITE` has Amazon EKS write its own value back over the change, while
//! `PRESERVE` ("Amazon EKS preserves the value") and `NONE` ("Amazon EKS doesn't
//! change the value") — and a request naming neither — leave it in place while the
//! rest of what the add-on now specifies is applied around it.
//!
//! Beside it, the second thing an install puts on the add-on's software: the IAM role
//! it was installed with is BOUND to the add-on's service account — "an existing IAM
//! role to bind to the add-on's service account"
//! (`CreateAddonRequest$serviceAccountRoleArn`) — which the account carries in the
//! annotation Amazon EKS keys that binding with, and which moves when an update swaps
//! the role.
//!
//! The rows span what the rule generalises over: every `ResolveConflicts` value and a
//! request naming none, and both `apps/v1` resources an add-on's workload can be (a
//! DaemonSet that runs a pod per node and a Deployment that runs replicas).
//!
//! Nothing here sleeps for a span or asserts on the wall clock: the instant each owed
//! move is due is HELD in the past, so the next call materialises it.
//!
//! The wire and kubeconfig harnesses are the crate's own copies
//! (`tests/all/wire.rs`, `tests/all/kubernetes_api.rs`).

use std::collections::BTreeMap;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_eks_awswesleyfrontend::state::{
    kubernetes_pod_identity::role_arn_annotation, OWED_MOVE_SETTLEMENT_WINDOW,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::addon_lifecycle::{catalog_builds, create_addon, default_cluster_version, describe_addon};
use crate::addon_transitional_state::hold_addon_move;
use crate::addon_update::hold_addon_update;
use crate::certificate_authority::REGION;
use crate::kubernetes_api::{dial, dial_as};
use crate::kubernetes_cluster_resources::published_cluster;
use crate::wire::{call, encode_label, Answer};

/// The namespace Amazon EKS installs these add-ons into, which is where their
/// workloads and service accounts are read.
const KUBE_SYSTEM: &str = "kube-system";

/// The media type a client states when it writes only the members it changes, which
/// is how an out-of-band edit of a running workload is made.
const MERGE_PATCH_MEDIA_TYPE: &str = "application/merge-patch+json";

/// The environment variable a client adds to the add-on's container, and the value it
/// gives it: the edit every row makes out of band.
const EDITED_VARIABLE: &str = "CLIENT_EDITED_SETTING";
/// See [`EDITED_VARIABLE`].
const EDITED_VALUE: &str = "set-by-the-client";

/// The IAM role an add-on is installed with, and the one an update swaps it for.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:role/{name}", engine::emulator_account_id())
}

/// An instant far enough back that the next call materialises the move the clock owes.
fn already_due() -> SystemTime {
    SystemTime::now() - OWED_MOVE_SETTLEMENT_WINDOW
}

/// One row: the add-on, the `apps/v1` resource its workload is and the name it carries,
/// what the update asks for with `resolveConflicts`, and whether the client's edit is
/// still there once that update has completed.
struct Row {
    case: &'static str,
    addon: &'static str,
    resource: &'static str,
    workload: &'static str,
    /// The `resolveConflicts` the update names, and `None` for a request naming none.
    resolve_conflicts: Option<&'static str>,
    keeps_the_edit: bool,
}

fn workload_path(resource: &str, name: &str) -> String {
    format!("/apis/apps/v1/namespaces/{KUBE_SYSTEM}/{resource}/{name}")
}

fn service_account_path(name: &str) -> String {
    format!("/api/v1/namespaces/{KUBE_SYSTEM}/serviceaccounts/{name}")
}

/// `UpdateAddon` over its modelled route.
async fn update_addon(
    router: &MultiServiceRouter,
    cluster: &str,
    addon: &str,
    body: &Value,
) -> Answer {
    call(
        router,
        REGION,
        "POST",
        &format!(
            "/clusters/{}/addons/{}/update",
            encode_label(cluster),
            encode_label(addon)
        ),
        &body.to_string(),
    )
    .await
}

/// The container image one workload document reports for its first container.
fn container_image(document: &Value) -> String {
    document["spec"]["template"]["spec"]["containers"][0]["image"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The environment one workload document reports for its first container, as a map.
fn container_env(document: &Value) -> BTreeMap<String, String> {
    document["spec"]["template"]["spec"]["containers"][0]["env"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| {
                    Some((
                        entry["name"].as_str()?.to_string(),
                        entry["value"].as_str().unwrap_or_default().to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The patch a client writes to add [`EDITED_VARIABLE`] to the workload's container:
/// the members it changes and nothing else, built out of the container the cluster
/// reports so the edit adds to what is running rather than replacing it.
fn env_patch(document: &Value) -> Value {
    let mut containers = document["spec"]["template"]["spec"]["containers"].clone();
    containers[0]["env"] = json!([{ "name": EDITED_VARIABLE, "value": EDITED_VALUE }]);
    json!({ "spec": { "template": { "spec": { "containers": containers } } } })
}

/// Two builds the catalog publishes for `addon` on this cluster's Kubernetes version:
/// the one the install pins and another one an update moves it to, which is what makes
/// the add-on's own desired document CHANGE.
async fn two_published_versions(router: &MultiServiceRouter, addon: &str) -> (String, String) {
    let kubernetes_version = default_cluster_version(router).await;
    let builds = catalog_builds(router, addon, &kubernetes_version).await;
    let versions: Vec<String> = builds
        .iter()
        .filter_map(|build| build["addonVersion"].as_str().map(str::to_owned))
        .collect();
    assert!(
        versions.len() >= 2,
        "setup: the catalog must publish at least two builds of {addon:?} for \
         {kubernetes_version:?}, got {versions:?}"
    );
    (versions[0].clone(), versions[1].clone())
}

/// Install `addon` at `version` with the service account role `role`, and let the
/// clock apply it.
async fn install(
    router: &MultiServiceRouter,
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    cluster: &str,
    addon: &str,
    version: &str,
    role: &str,
) {
    let installed = create_addon(
        router,
        cluster,
        &json!({
            "addonName": addon,
            "addonVersion": version,
            "serviceAccountRoleArn": role,
        }),
    )
    .await;
    assert_eq!(
        installed.status, 200,
        "setup: expected 200 from CreateAddon for {addon:?}, got {installed:?}"
    );
    hold_addon_move(engine, cluster, addon, already_due());
    let described = describe_addon(router, cluster, addon).await;
    let status = described.body["addon"]["status"].as_str().unwrap_or_default();
    assert!(
        matches!(status, "ACTIVE" | "DEGRADED"),
        "setup: the applied install of {addon:?} must have settled, got {described:?}"
    );
}

// ---------------------------------------------------------------------------
// RULE: only `OVERWRITE` writes Amazon EKS's value back over a client's change.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn resolve_conflicts_decides_what_becomes_of_a_clients_edit() {
    // SOURCE for which workload each add-on installs: the Deployment or DaemonSet
    // Amazon EKS documents the add-on as installing, which is what this service's own
    // catalogue publishes as its workload.
    let rows = [
        Row {
            case: "a DaemonSet updated with no resolveConflicts at all",
            addon: "vpc-cni",
            resource: "daemonsets",
            workload: "aws-node",
            resolve_conflicts: None,
            keeps_the_edit: true,
        },
        Row {
            case: "a DaemonSet updated with NONE",
            addon: "kube-proxy",
            resource: "daemonsets",
            workload: "kube-proxy",
            resolve_conflicts: Some("NONE"),
            keeps_the_edit: true,
        },
        Row {
            case: "a Deployment updated with PRESERVE",
            addon: "coredns",
            resource: "deployments",
            workload: "coredns",
            resolve_conflicts: Some("PRESERVE"),
            keeps_the_edit: true,
        },
        Row {
            case: "a Deployment updated with OVERWRITE",
            addon: "metrics-server",
            resource: "deployments",
            workload: "metrics-server",
            resolve_conflicts: Some("OVERWRITE"),
            keeps_the_edit: false,
        },
    ];

    let cluster = "addon-conflict-resolution";
    let (router, engine, config) = published_cluster(cluster).await;

    for row in rows {
        let case = row.case;
        let path = workload_path(row.resource, row.workload);
        let (installed_version, updated_version) = two_published_versions(&router, row.addon).await;
        install(
            &router,
            &engine,
            cluster,
            row.addon,
            &installed_version,
            &role_arn("AddonServiceAccountRole"),
        )
        .await;

        // What the install applied, at the build it pinned.
        let applied = dial(&config, case, "GET", &path, None).await;
        assert_eq!(
            applied.status, 200,
            "case {case:?}: the applied install must run its workload, got {applied:?}"
        );
        assert!(
            container_image(&applied.body).ends_with(&format!(":{installed_version}")),
            "case {case:?}: the workload must run the build the install pinned, got {:?}",
            container_image(&applied.body)
        );

        // The client's own edit, written out of band as a patch of the members it
        // changes — and read back, because a client's write to the cluster is not
        // something the control plane reverts behind it.
        let patched = dial_as(
            &config,
            case,
            "PATCH",
            &path,
            MERGE_PATCH_MEDIA_TYPE,
            Some(&env_patch(&applied.body)),
        )
        .await;
        assert_eq!(
            patched.status, 200,
            "case {case:?}: the client's edit must be accepted, got {patched:?}"
        );
        let edited = dial(&config, case, "GET", &path, None).await;
        assert_eq!(
            container_env(&edited.body).get(EDITED_VARIABLE).cloned(),
            Some(EDITED_VALUE.to_string()),
            "case {case:?}: the client's edit must read back, got {:?}",
            container_env(&edited.body)
        );

        // The update: it moves the add-on to another build, so Amazon EKS has a change
        // of its own to apply over the client's.
        let mut request = json!({
            "addonName": row.addon,
            "addonVersion": updated_version,
        });
        if let Some(resolve_conflicts) = row.resolve_conflicts {
            request["resolveConflicts"] = json!(resolve_conflicts);
        }
        let updated = update_addon(&router, cluster, row.addon, &request).await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: expected 200 from UpdateAddon, got {updated:?}"
        );
        let update_id = updated.body["update"]["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the update must carry an id, got {updated:?}"))
            .to_string();
        hold_addon_update(&engine, cluster, row.addon, &update_id, already_due());
        let completed = describe_addon(&router, cluster, row.addon).await;
        assert_eq!(
            completed.body["addon"]["addonVersion"],
            json!(updated_version),
            "case {case:?}: the completed update must leave the add-on at the build it \
             asked for, got {completed:?}"
        );

        let reconciled = dial(&config, case, "GET", &path, None).await;
        assert!(
            container_image(&reconciled.body).ends_with(&format!(":{updated_version}")),
            "case {case:?}: the reconciled workload must run the build the update asked \
             for, got {:?}",
            container_image(&reconciled.body)
        );
        let kept = container_env(&reconciled.body).get(EDITED_VARIABLE).cloned();
        assert_eq!(
            kept.is_some(),
            row.keeps_the_edit,
            "case {case:?}: expected the client's edit to be kept={}, got {kept:?}",
            row.keeps_the_edit
        );
        if row.keeps_the_edit {
            assert_eq!(
                kept,
                Some(EDITED_VALUE.to_string()),
                "case {case:?}: the kept edit must be the value the client wrote, got \
                 {kept:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// RULE: the IAM role an add-on is installed with is bound to its service account.
// ---------------------------------------------------------------------------

/// The annotation that binding is carried in is Amazon EKS's own
/// ([`role_arn_annotation`]), and it MOVES when an update swaps the role.
#[tokio::test]
async fn the_role_an_addon_is_installed_with_is_bound_to_its_service_account() {
    let cluster = "addon-service-account-binding";
    let addon = "vpc-cni";
    let service_account = "aws-node";
    let installed_role = role_arn("AddonIrsaRole");
    let updated_role = role_arn("AddonIrsaRoleTwo");
    let (router, engine, config) = published_cluster(cluster).await;
    let (version, _) = two_published_versions(&router, addon).await;
    install(&router, &engine, cluster, addon, &version, &installed_role).await;

    let annotation = role_arn_annotation();
    let account_path = service_account_path(service_account);
    let bound = dial(&config, "installed", "GET", &account_path, None).await;
    assert_eq!(
        (
            bound.status,
            bound.body["metadata"]["annotations"][&annotation].as_str(),
        ),
        (200, Some(installed_role.as_str())),
        "case installed: the add-on's service account must carry the role it was \
         installed with, got {bound:?}"
    );

    let updated = update_addon(
        &router,
        cluster,
        addon,
        &json!({ "addonName": addon, "serviceAccountRoleArn": updated_role }),
    )
    .await;
    assert_eq!(
        updated.status, 200,
        "case swapped: expected 200 from UpdateAddon, got {updated:?}"
    );
    let update_id = updated.body["update"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case swapped: the update must carry an id, got {updated:?}"))
        .to_string();
    hold_addon_update(&engine, cluster, addon, &update_id, already_due());
    let completed = describe_addon(&router, cluster, addon).await;
    assert_eq!(
        completed.body["addon"]["serviceAccountRoleArn"],
        json!(updated_role),
        "case swapped: the completed update must leave the add-on bound to the new role, \
         got {completed:?}"
    );
    let rebound = dial(&config, "swapped", "GET", &account_path, None).await;
    assert_eq!(
        rebound.body["metadata"]["annotations"][&annotation].as_str(),
        Some(updated_role.as_str()),
        "case swapped: the binding must move to the role the update named, got {rebound:?}"
    );
}
