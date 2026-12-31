// SPDX-License-Identifier: CC0-1.0

//! What the cluster serves BECAUSE of an add-on while a change to that add-on is in
//! flight.
//!
//! The RULE under test: **the Kubernetes resources an Amazon EKS add-on installs are on
//! its cluster from the instant its install is applied until a removal takes them off, so
//! a CHANGE to an applied add-on reconciles them where they stand — the object keeps its
//! identity and reports the configuration that IS applied for the whole span the change
//! runs in, and moves to what the change asked for when the clock completes it — while an
//! install the clock has not applied yet has put nothing in the cluster at all.**
//!
//! That is what a client driving the install/reconfigure/remove flow depends on: it
//! reconfigures a running add-on and reads its workload back, and a workload that
//! disappears for the span of the change tells that client the add-on took its software
//! off the cluster. Everything the cluster serves because the add-on is installed is
//! decided by the same reading, so the aggregated API the metrics add-on registers is
//! asserted beside the workload object.
//!
//! The rows differ along what the rule generalises over: which `apps/v1` resource the
//! add-on's workload is (a Deployment that runs replicas and a DaemonSet that runs one
//! pod per node), what the change asks for (the configuration the workload renders — its
//! replica count — and a member no workload field renders), and whether the add-on also
//! registers an aggregated API the cluster serves only while it is installed.
//!
//! Nothing here sleeps for a span or asserts on the wall clock: the instant each owed
//! move is due is HELD — past the settlement window while the move is in flight, in the
//! past once it is to be completed — so every read lands where the case means it to.

use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_eks_awswesleyfrontend::state::OWED_MOVE_SETTLEMENT_WINDOW;
use smithy_server_runtime::MultiServiceRouter;

use crate::addon_deletion::delete_addon;
use crate::addon_lifecycle::{create_addon, describe_addon};
use crate::addon_transitional_state::hold_addon_move;
use crate::addon_update::hold_addon_update;
use crate::certificate_authority::REGION;
use crate::kubernetes_api::{dial, ApiAnswer, Kubeconfig};
use crate::kubernetes_cluster_resources::{
    active_nodegroup, instance, published_cluster, register_nodes,
};
use crate::wire::{call, encode_label, read_until, Answer};

/// The namespace Amazon EKS installs these add-ons into, which is where their workloads
/// are read.
const KUBE_SYSTEM: &str = "kube-system";

/// The node group the cluster of this suite runs on, and the nodes it registered — the
/// compute the add-ons' pods are placed on.
const NODEGROUP: &str = "reconciled-workers";

/// The IAM role a change that asks for a service account role names.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/AddonReconcileRole";

/// The aggregated API the metrics add-on registers, read as a client reads whether that
/// API works at all.
const METRICS_PATH: &str = "/apis/metrics.k8s.io/v1beta1/nodes";

/// One row: the add-on, the `apps/v1` resource its workload is, the name that workload
/// carries, what the change asks for, and whether the cluster serves the aggregated
/// metrics API because this add-on is installed.
struct Reconciled {
    case: &'static str,
    addon: &'static str,
    resource: &'static str,
    workload: &'static str,
    /// The replica count the install asks for, for an add-on whose workload runs
    /// replicas, and `None` for one that runs a pod per node and renders no count.
    installed_replicas: Option<u64>,
    /// The replica count the CHANGE asks for, where it asks for one.
    changed_replicas: Option<u64>,
    /// Whether the change asks for the add-on's service account role, which no field of
    /// its workload renders.
    changes_the_role: bool,
    serves_metrics: bool,
}

/// The path one workload of the add-on namespace is addressed at.
fn workload_path(resource: &str, name: &str) -> String {
    format!("/apis/apps/v1/namespaces/{KUBE_SYSTEM}/{resource}/{name}")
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

/// An instant far enough out that the move the clock owes an add-on is in flight for
/// every call a case makes, and one far enough back that the next call materialises it —
/// what [`hold_addon_move`] and [`hold_addon_update`] are held at, so no case races a
/// span.
fn in_flight() -> SystemTime {
    SystemTime::now() + OWED_MOVE_SETTLEMENT_WINDOW * 100
}

/// See [`in_flight`].
fn already_due() -> SystemTime {
    SystemTime::now() - OWED_MOVE_SETTLEMENT_WINDOW
}

/// The add-on's own workload, read back over the published address.
async fn read_workload(config: &Kubeconfig, case: &str, row: &Reconciled) -> ApiAnswer {
    dial(
        config,
        case,
        "GET",
        &workload_path(row.resource, row.workload),
        None,
    )
    .await
}

/// The identity of an object a client reads: what it is, which never changes while the
/// object stands — so a workload reconciled in place carries the same pair and one
/// removed and written again does not.
fn identity(document: &Value) -> (Value, Value) {
    (
        document["metadata"]["uid"].clone(),
        document["metadata"]["creationTimestamp"].clone(),
    )
}

/// The replica count a workload's spec reports, which is `None` for one that runs a pod
/// per node and declares none.
fn spec_replicas(document: &Value) -> Option<u64> {
    document["spec"]["replicas"].as_u64()
}

/// The `configurationValues` document a row installs or changes an add-on with.
fn configuration(replicas: Option<u64>) -> Option<String> {
    replicas.map(|replicas| json!({ "replicas": replicas }).to_string())
}

/// RULE: see the module docs — an applied add-on's resources stay in the cluster through
/// a change to it, carrying the applied configuration until the clock completes that
/// change.
#[tokio::test]
async fn a_change_to_an_applied_add_on_reconciles_its_workload_in_place() {
    // SOURCE for which workload each add-on installs: the Deployment or DaemonSet Amazon
    // EKS documents the add-on as installing, which is what the catalogue publishes as its
    // workload kind.
    let rows: [Reconciled; 3] = [
        Reconciled {
            case: "a Deployment reconfigured to another replica count",
            addon: "metrics-server",
            resource: "deployments",
            workload: "metrics-server",
            installed_replicas: Some(2),
            changed_replicas: Some(1),
            changes_the_role: false,
            serves_metrics: true,
        },
        Reconciled {
            case: "a Deployment whose change names no field its workload renders",
            addon: "metrics-server",
            resource: "deployments",
            workload: "metrics-server",
            installed_replicas: Some(2),
            changed_replicas: None,
            changes_the_role: true,
            serves_metrics: true,
        },
        Reconciled {
            case: "a DaemonSet whose add-on takes a change",
            addon: "eks-pod-identity-agent",
            resource: "daemonsets",
            workload: "eks-pod-identity-agent",
            installed_replicas: None,
            changed_replicas: None,
            changes_the_role: true,
            serves_metrics: false,
        },
    ];

    let cluster = "addon-software-reconciled";
    let (router, engine, config) = published_cluster(cluster).await;
    active_nodegroup(&router, cluster, NODEGROUP).await;
    register_nodes(
        &engine,
        cluster,
        NODEGROUP,
        &[
            instance("i-0ddd6666ddd6666dd", "us-west-2a", "t3.medium", "10.0.6.11"),
            instance("i-0eee7777eee7777ee", "us-west-2b", "t3.medium", "10.0.7.12"),
        ],
    );

    for row in rows {
        let case = row.case;
        let mut request = json!({
            "addonName": row.addon,
            // What a client asks for when the add-on's resources may already be in the
            // cluster.
            "resolveConflicts": "OVERWRITE",
        });
        if let Some(values) = configuration(row.installed_replicas) {
            request["configurationValues"] = json!(values);
        }
        let installed = create_addon(&router, cluster, &request).await;
        assert_eq!(
            installed.status, 200,
            "case {case:?}: expected 200 from CreateAddon, got {installed:?}"
        );

        // An install the clock has NOT applied yet has put nothing in the cluster: the
        // path answers, with the not-found every Kubernetes client reads a missing object
        // as, and the API the add-on registers is not served either.
        hold_addon_move(&engine, cluster, row.addon, in_flight());
        let creating = describe_addon(&router, cluster, row.addon).await;
        assert_eq!(
            creating.body["addon"]["status"],
            json!("CREATING"),
            "case {case:?}: the held install must still be in flight, got {creating:?}"
        );
        let before = read_workload(&config, case, &row).await;
        assert_eq!(
            before.status, 404,
            "case {case:?}: an install that has not been applied runs no workload, got \
             {before:?}"
        );
        if row.serves_metrics {
            let unserved = dial(&config, case, "GET", METRICS_PATH, None).await;
            assert_eq!(
                unserved.status, 404,
                "case {case:?}: the aggregated API is the add-on's own, so an install that \
                 has not been applied does not serve it, got {unserved:?}"
            );
        }

        // Applied, the workload is in the cluster, running what the install asked for.
        hold_addon_move(&engine, cluster, row.addon, already_due());
        let active = describe_addon(&router, cluster, row.addon).await;
        assert_eq!(
            active.body["addon"]["status"],
            json!("ACTIVE"),
            "case {case:?}: the applied install must report ACTIVE, got {active:?}"
        );
        let applied = read_workload(&config, case, &row).await;
        assert_eq!(
            (applied.status, spec_replicas(&applied.body)),
            (200, row.installed_replicas),
            "case {case:?}: an applied install runs the workload it asked for, got {applied:?}"
        );
        let applied_identity = identity(&applied.body);
        assert!(
            applied_identity.0.is_string() && applied_identity.1.is_string(),
            "case {case:?}: the workload must carry the identity every object carries, got \
             {applied:?}"
        );

        // The CHANGE, held in flight: the workload stays exactly as the applied install
        // left it — same object, same configuration — for the whole span.
        let mut change = json!({ "resolveConflicts": "OVERWRITE" });
        if let Some(values) = configuration(row.changed_replicas) {
            change["configurationValues"] = json!(values);
        }
        if row.changes_the_role {
            change["serviceAccountRoleArn"] = json!(ROLE_ARN);
        }
        let changed = update_addon(&router, cluster, row.addon, &change).await;
        assert_eq!(
            changed.status, 200,
            "case {case:?}: expected 200 from UpdateAddon, got {changed:?}"
        );
        let update_id = changed.body["update"]["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the accepted change reports its update's id"))
            .to_string();
        hold_addon_update(&engine, cluster, row.addon, &update_id, in_flight());
        let updating = describe_addon(&router, cluster, row.addon).await;
        assert_eq!(
            updating.body["addon"]["status"],
            json!("UPDATING"),
            "case {case:?}: the held change must still be in flight, got {updating:?}"
        );
        let during = read_workload(&config, case, &row).await;
        assert_eq!(
            (during.status, spec_replicas(&during.body)),
            (200, row.installed_replicas),
            "case {case:?}: a change reconciles the workload rather than withdrawing it, so \
             it still runs the applied configuration, got {during:?}"
        );
        assert_eq!(
            identity(&during.body),
            applied_identity,
            "case {case:?}: the reconciled workload is the same object, got {during:?}"
        );
        if row.serves_metrics {
            let served = dial(&config, case, "GET", METRICS_PATH, None).await;
            assert_eq!(
                served.status, 200,
                "case {case:?}: the add-on's aggregated API stays served while a change to it \
                 runs, got {served:?}"
            );
        }

        // Completed, the change MOVES the workload — and moves the same object.
        hold_addon_update(&engine, cluster, row.addon, &update_id, already_due());
        let settled = describe_addon(&router, cluster, row.addon).await;
        assert_eq!(
            settled.body["addon"]["status"],
            json!("ACTIVE"),
            "case {case:?}: the completed change leaves the add-on ACTIVE, got {settled:?}"
        );
        let after = read_workload(&config, case, &row).await;
        let expected = row.changed_replicas.or(row.installed_replicas);
        assert_eq!(
            (after.status, spec_replicas(&after.body)),
            (200, expected),
            "case {case:?}: the completed change is what the workload runs, got {after:?}"
        );
        assert_eq!(
            identity(&after.body),
            applied_identity,
            "case {case:?}: the moved workload is still the same object, got {after:?}"
        );

        // And the removal takes it off the cluster, so the next row starts from a cluster
        // this add-on has nothing in.
        let removed = delete_addon(&router, cluster, row.addon, Some(false)).await;
        assert_eq!(
            removed.status, 200,
            "case {case:?}: expected 200 from DeleteAddon, got {removed:?}"
        );
        let gone = read_workload(&config, case, &row).await;
        assert_eq!(
            gone.status, 404,
            "case {case:?}: a removal that preserves nothing takes the workload with it, got \
             {gone:?}"
        );
        // The removal the delete accepted is owed at an instant the calls above are past,
        // so the add-on it took off the cluster is reached by LOOKING AGAIN rather than by
        // holding its due instant.
        let unheld = read_until(
            case,
            "the accepted removal to leave no add-on behind",
            || describe_addon(&router, cluster, row.addon),
            |answer| answer.status == 404,
        )
        .await;
        assert_eq!(
            unheld.status, 404,
            "case {case:?}: the completed removal leaves no add-on behind, got {unheld:?}"
        );
    }
}
