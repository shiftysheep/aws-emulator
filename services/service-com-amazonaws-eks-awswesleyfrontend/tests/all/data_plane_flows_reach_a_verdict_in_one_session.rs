// SPDX-License-Identifier: CC0-1.0

//! The FIVE asynchronous flows a client drives on ONE cluster in ONE session: the add-on
//! whose `configurationValues` the cluster runs, the autoscaler its API server admits, the
//! autoscaler that follows its target's load in both directions, the autoscaler over a
//! target it cannot measure, and the certificate authority it rotates.
//!
//! The RULE under test: **every asynchronous move this service owes a cluster and the
//! Kubernetes objects it serves settles into a state the caller that started it can READ,
//! inside the span the service owes it — so a client that drives all five flows one after
//! the other on the same cluster reaches a verdict on each of them rather than on none.**
//! Concretely, inside one session: an add-on install renders its configured replica count
//! into the `kube-system` Deployment the cluster serves, a reconfiguration MOVES it and a
//! removal takes it away; the API server REFUSES an autoscaler whose `minReplicas` exceeds
//! its `maxReplicas` and stores nothing for it, while the corrected manifest is admitted
//! and the controller writes the count its target runs back onto it; an autoscaler over a
//! working target is scaled out to its upper bound and back in to its lower one once that
//! work stops; an autoscaler over a target that declares no request for the resource
//! reports that it could not get the metric and leaves the count alone; and the authority
//! that signs for the cluster cannot be deleted while a successor's append and removal
//! each settle `Successful`.
//!
//! What this adds to the suites beside it — `kubernetes_autoscalers.rs` for the autoscaler
//! arms, `addon_configuration_reaches_the_workload.rs` for the add-on arm,
//! `certificate_authority_delete_positive_control.rs` for the rotation arm, and
//! `cluster_flows_reach_a_verdict_in_one_session.rs` for two of them together — is ALL
//! FIVE on one cluster, in the order a client meets them, with no step of one flow left
//! holding up the next: a flow whose span outlasts the session a client has is one no
//! client reaches the end of, however well each arm answers on a cluster of its own.
//!
//! The rows differ along what the rule generalises over: the replica count the install
//! asks for and the direction the reconfiguration moves it, the bounds the autoscalers
//! state and the share of the request they target, and whether the rotation arm is driven
//! before the data-plane arms or after them.
//!
//! Nothing here waits a span out or asserts on elapsed time: every settled state is
//! reached by LOOKING AGAIN until it holds or a generous deadline passes.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::addon_catalog_publication::{configuration_schema, schema_root};
use crate::addon_deletion::delete_addon;
use crate::addon_lifecycle::{catalog_builds, create_addon, default_cluster_version, describe_addon};
use crate::certificate_authority::{append_authority, describe_update, REGION};
use crate::certificate_authority_deletion::delete_authority;
use crate::certificate_authority_listing::{list_authorities, listed_ids, signer_id};
use crate::kubernetes_api::{dial, ApiAnswer, Kubeconfig};
use crate::kubernetes_cluster_resources::{
    active_nodegroup, instance, published_cluster, register_nodes,
};
use crate::wire::{call, encode_label, error_code, read_until, Answer};

/// The add-on the add-on arm drives: the one whose published configuration document
/// declares a replica count, and whose workload is a Deployment — so that count is the
/// object's own `spec.replicas`.
const ADDON: &str = "metrics-server";

/// The namespace Amazon EKS installs it into, which is where its workload is read.
const KUBE_SYSTEM: &str = "kube-system";

/// The namespace the autoscaler arms' own objects live in.
const NAMESPACE: &str = "default";

/// The image every pod of the autoscaler arms runs: a reference no registry this emulator
/// holds answers for, so nothing is decided about the pull and what is measured is what the
/// container's own program and request say.
const IMAGE: &str = "registry.example.com/web:1";

/// The container those pods declare.
const CONTAINER: &str = "web";

/// The program a target's container runs while it is UNDER LOAD: a loop with no end of its
/// own, which is work the cluster observes.
const LOADED_PROGRAM: [&str; 3] = ["sh", "-c", "while true; do : ; done"];

/// The program it runs while it is IDLE: one line, and it ends.
const IDLE_PROGRAM: [&str; 3] = ["sh", "-c", "echo served"];

/// The CPU and memory one container of a measurable target asks for.
const CPU_REQUEST: &str = "100m";
const MEMORY_REQUEST: &str = "64Mi";

/// The reason the controller words a resource metric it could not get with, as
/// `HorizontalPodAutoscalerStatus` carries it.
const FAILED_GET_RESOURCE_METRIC: &str = "FailedGetResourceMetric";

/// The condition that says whether the controller can compute a count from the metrics.
const SCALING_ACTIVE: &str = "ScalingActive";

/// The sentence `DeleteCertificateAuthority` refuses the cluster's signer with.
const IN_USE_MESSAGE: &str =
    "Cannot delete the active certificate authority. Activate a different CA first.";

/// How long a polled Kubernetes read is given before a case fails. Generous: what is waited
/// for is the service's own span, and nothing here measures elapsed time.
const DEADLINE: Duration = Duration::from_secs(60);

/// How often such a read looks again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// One row of the table.
struct Session {
    case: &'static str,
    cluster: &'static str,
    /// How far past the count the build ships the add-on install asks for.
    installed_above_shipped: u64,
    /// How far past it the reconfiguration then asks for.
    reconfigured_above_shipped: u64,
    /// The bounds the autoscaler arms state.
    minimum: u64,
    maximum: u64,
    /// The share of the request the autoscaler arms target.
    targeted_share: i64,
    /// Whether the rotation arm runs before the data-plane arms.
    rotation_first: bool,
}

/// The path the add-on's workload is addressed at on the cluster's own API server.
fn deployment_path() -> String {
    format!("/apis/apps/v1/namespaces/{KUBE_SYSTEM}/deployments/{ADDON}")
}

/// The autoscaler collection of the arms' own namespace, and the workload collection their
/// targets live in.
fn autoscalers_path() -> String {
    format!("/apis/autoscaling/v2/namespaces/{NAMESPACE}/horizontalpodautoscalers")
}

fn deployments_path() -> String {
    format!("/apis/apps/v1/namespaces/{NAMESPACE}/deployments")
}

/// `UpdateAddon` over its modelled route.
async fn update_addon(router: &MultiServiceRouter, cluster: &str, body: &Value) -> Answer {
    call(
        router,
        REGION,
        "POST",
        &format!(
            "/clusters/{}/addons/{}/update",
            encode_label(cluster),
            encode_label(ADDON)
        ),
        &body.to_string(),
    )
    .await
}

/// A Deployment of `replicas` replicas whose container runs `program`, declaring a CPU and
/// memory request only when `asks_for_cpu`.
fn deployment(
    name: &str,
    replicas: u64,
    keeps_running: bool,
    asks_for_cpu: bool,
    program: [&str; 3],
) -> Value {
    let mut container = json!({
        "name": CONTAINER,
        "image": IMAGE,
        "command": program,
    });
    if asks_for_cpu {
        container["resources"] =
            json!({ "requests": { "cpu": CPU_REQUEST, "memory": MEMORY_REQUEST } });
    }
    json!({
        "apiVersion": "apps/v1",
        "kind": "Deployment",
        "metadata": { "name": name },
        "spec": {
            "replicas": replicas,
            "selector": { "matchLabels": { "app": name } },
            "template": {
                "metadata": { "labels": { "app": name } },
                "spec": {
                    "restartPolicy": if keeps_running { "Always" } else { "Never" },
                    "containers": [container],
                },
            },
        },
    })
}

/// An autoscaler manifest over the Deployment `target`, with the bounds stated as given.
///
/// It states a scale-down stabilization window of zero, which is what a client that wants
/// its workload to follow a falling measurement writes: a rule that states no
/// `stabilizationWindowSeconds` of its own is held to the window the CONTROLLER holds such
/// a move for, against the highest count recommended inside it. What a client that states
/// none of it observes is `autoscaler_window_a_client_states_none_of.rs`.
fn autoscaler(name: &str, target: &str, minimum: u64, maximum: u64, targeted_share: i64) -> Value {
    json!({
        "apiVersion": "autoscaling/v2",
        "kind": "HorizontalPodAutoscaler",
        "metadata": { "name": name },
        "spec": {
            "scaleTargetRef": { "apiVersion": "apps/v1", "kind": "Deployment", "name": target },
            "minReplicas": minimum,
            "maxReplicas": maximum,
            "behavior": { "scaleDown": { "stabilizationWindowSeconds": 0 } },
            "metrics": [{
                "type": "Resource",
                "resource": {
                    "name": "cpu",
                    "target": { "type": "Utilization", "averageUtilization": targeted_share },
                },
            }],
        },
    })
}

/// Read one object of the cluster until `holds` is true of what the read answered, or the
/// deadline passes.
async fn read_object_until<Holds>(
    config: &Kubeconfig,
    case: &str,
    what: &str,
    path: &str,
    holds: Holds,
) -> ApiAnswer
where
    Holds: Fn(&ApiAnswer) -> bool,
{
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = dial(config, case, "GET", path, None).await;
        if holds(&read) {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {what} never held, last read {read:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The condition `condition` of the autoscaler `read` reports, and `None` for one it does
/// not report at all.
fn condition(read: &ApiAnswer, condition: &str) -> Option<Value> {
    read.body["status"]["conditions"]
        .as_array()?
        .iter()
        .find(|held| held["type"] == json!(condition))
        .cloned()
}

/// The replica count the published document declares as the one the build SHIPS, read the
/// way a client reads it: the one integer key of the schema carrying a `default`.
fn shipped_replicas(case: &str, document: &Value) -> (String, u64) {
    let properties = schema_root(document)["properties"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    let carrying: Vec<(String, u64)> = properties
        .iter()
        .filter(|(_, declared)| declared["type"] == json!("integer"))
        .filter_map(|(key, declared)| {
            declared["default"]
                .as_u64()
                .map(|default| (key.clone(), default))
        })
        .collect();
    assert_eq!(
        carrying.len(),
        1,
        "case {case:?}: expected exactly one integer key declaring a default, got {carrying:?}"
    );
    carrying
        .first()
        .cloned()
        .unwrap_or_else(|| unreachable!("the assertion above holds one entry"))
}

/// ARM 1 — the add-on's `configurationValues` reach the workload the cluster runs, a
/// reconfiguration moves it, and a removal takes it away.
async fn drive_addon_configuration(
    router: &MultiServiceRouter,
    config: &Kubeconfig,
    case: &str,
    cluster: &str,
    installed: u64,
    reconfigured: u64,
    replica_key: &str,
) {
    let request = json!({
        "addonName": ADDON,
        "configurationValues": json!({ replica_key: installed }).to_string(),
        "resolveConflicts": "OVERWRITE",
    });
    let created = create_addon(router, cluster, &request).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected 200 from CreateAddon, got {created:?}"
    );
    let active = read_until(
        case,
        "the install to settle ACTIVE",
        || describe_addon(router, cluster, ADDON),
        |answer| answer.addon()["status"] == json!("ACTIVE"),
    )
    .await;
    assert_eq!(
        active.addon()["configurationValues"],
        request["configurationValues"],
        "case {case:?}: the add-on reports the configuration it was installed with, got {active:?}"
    );
    let workload = read_object_until(
        config,
        case,
        "the installed add-on's workload to run the configured replicas",
        &deployment_path(),
        |read| {
            read.status == 200
                && read.body["spec"]["replicas"] == json!(installed)
                && read.body["status"]["readyReplicas"] == json!(installed)
        },
    )
    .await;
    assert_eq!(
        workload.body["status"]["availableReplicas"],
        json!(installed),
        "case {case:?}: every ready replica is available, got {workload:?}"
    );

    let updated = update_addon(
        router,
        cluster,
        &json!({
            "configurationValues": json!({ replica_key: reconfigured }).to_string(),
            "resolveConflicts": "OVERWRITE",
        }),
    )
    .await;
    assert_eq!(
        updated.status, 200,
        "case {case:?}: expected 200 from UpdateAddon, got {updated:?}"
    );
    let moved = read_object_until(
        config,
        case,
        "the reconfigured count to reach the workload",
        &deployment_path(),
        |read| {
            read.status == 200
                && read.body["spec"]["replicas"] == json!(reconfigured)
                && read.body["status"]["readyReplicas"] == json!(reconfigured)
        },
    )
    .await;
    assert_eq!(
        moved.body["spec"]["replicas"],
        json!(reconfigured),
        "case {case:?}: the reconfiguration moves the live workload, got {moved:?}"
    );

    let deleted = delete_addon(router, cluster, ADDON, Some(false)).await;
    assert_eq!(
        deleted.status, 200,
        "case {case:?}: expected 200 from DeleteAddon, got {deleted:?}"
    );
    read_until(
        case,
        "the add-on to leave the cluster",
        || describe_addon(router, cluster, ADDON),
        |answer| answer.status == 404,
    )
    .await;
    let gone = read_object_until(
        config,
        case,
        "the removed add-on's workload to leave the cluster",
        &deployment_path(),
        |read| read.status == 404,
    )
    .await;
    assert_eq!(
        gone.status, 404,
        "case {case:?}: the removal takes the workload with it, got {gone:?}"
    );
    let refused = update_addon(
        router,
        cluster,
        &json!({ "configurationValues": json!({ replica_key: installed }).to_string() }),
    )
    .await;
    assert_eq!(
        (refused.status, error_code(&refused).as_str()),
        (404, "ResourceNotFoundException"),
        "case {case:?}: expected the modelled refusal of a removed add-on, got {refused:?}"
    );
}

/// ARM 2 — an autoscaler whose lower bound sits above its upper one is refused, nothing is
/// stored for it, and the corrected manifest is admitted and decided.
async fn drive_autoscaler_admission(
    config: &Kubeconfig,
    case: &str,
    minimum: u64,
    maximum: u64,
    targeted_share: i64,
) {
    let created = dial(
        config,
        case,
        "POST",
        &deployments_path(),
        Some(&deployment("admitted", minimum, true, true, IDLE_PROGRAM)),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: the target Deployment must be created, got {created:?}"
    );

    // The bound the manifest states the wrong way round: the lower one above the upper one.
    let refused = dial(
        config,
        case,
        "POST",
        &autoscalers_path(),
        Some(&autoscaler(
            "admitted-hpa",
            "admitted",
            maximum,
            minimum,
            targeted_share,
        )),
    )
    .await;
    assert_eq!(
        refused.status, 422,
        "case {case:?}: a count range nothing fits is refused, got {refused:?}"
    );
    let message = refused.body["message"].as_str().unwrap_or_default();
    assert!(
        message.contains("is invalid:") && message.contains("spec.maxReplicas"),
        "case {case:?}: the refusal names the field the bounds could not be read from, got \
         {refused:?}"
    );
    let absent = dial(
        config,
        case,
        "GET",
        &format!("{}/admitted-hpa", autoscalers_path()),
        None,
    )
    .await;
    assert_eq!(
        absent.status, 404,
        "case {case:?}: a refused manifest stores nothing, got {absent:?}"
    );

    // And the corrected manifest is taken, and the controller writes back the count its
    // target runs.
    let admitted = dial(
        config,
        case,
        "POST",
        &autoscalers_path(),
        Some(&autoscaler(
            "admitted-hpa",
            "admitted",
            minimum,
            maximum,
            targeted_share,
        )),
    )
    .await;
    assert_eq!(
        admitted.status, 201,
        "case {case:?}: the corrected manifest is admitted, got {admitted:?}"
    );
    let decided = read_object_until(
        config,
        case,
        "the controller to report the count the admitted autoscaler's target runs",
        &format!("{}/admitted-hpa", autoscalers_path()),
        |read| read.status == 200 && read.body["status"]["currentReplicas"] == json!(minimum),
    )
    .await;
    assert_eq!(
        decided.body["status"]["currentReplicas"],
        json!(minimum),
        "case {case:?}: an idle target is held at the lower bound it states, got {decided:?}"
    );
}

/// ARM 3 — an autoscaler follows its target's load out to the upper bound and back in to
/// the lower one when that load stops.
async fn drive_autoscaler_load(
    config: &Kubeconfig,
    case: &str,
    minimum: u64,
    maximum: u64,
    targeted_share: i64,
) {
    let created = dial(
        config,
        case,
        "POST",
        &deployments_path(),
        Some(&deployment("loaded", minimum, true, true, LOADED_PROGRAM)),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: the loaded target must be created, got {created:?}"
    );
    let created = dial(
        config,
        case,
        "POST",
        &autoscalers_path(),
        Some(&autoscaler(
            "loaded-hpa",
            "loaded",
            minimum,
            maximum,
            targeted_share,
        )),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: the autoscaler must be created, got {created:?}"
    );
    let out = read_object_until(
        config,
        case,
        "the autoscaler to scale a working target out to its upper bound",
        &format!("{}/loaded-hpa", autoscalers_path()),
        |read| read.status == 200 && read.body["status"]["currentReplicas"] == json!(maximum),
    )
    .await;
    let measured = out.body["status"]["currentMetrics"][0]["resource"]["current"]
        ["averageUtilization"]
        .as_i64()
        .unwrap_or_default();
    assert!(
        measured > targeted_share,
        "case {case:?}: the measurement that scaled the target out sits above the share it \
         targets, got {out:?}"
    );

    // THE LOAD STOPS: the target's containers end rather than going on working.
    let replaced = dial(
        config,
        case,
        "PUT",
        &format!("{}/loaded", deployments_path()),
        Some(&deployment("loaded", minimum, false, true, LOADED_PROGRAM)),
    )
    .await;
    assert_eq!(
        replaced.status, 200,
        "case {case:?}: the replacement must be served, got {replaced:?}"
    );
    let back = read_object_until(
        config,
        case,
        "the autoscaler to measure nothing and ask for its lower bound again",
        &format!("{}/loaded-hpa", autoscalers_path()),
        |read| {
            read.status == 200
                && read.body["status"]["currentMetrics"][0]["resource"]["current"]
                    ["averageUtilization"]
                    == json!(0)
                && read.body["status"]["desiredReplicas"] == json!(minimum)
        },
    )
    .await;
    assert_eq!(
        back.body["status"]["currentMetrics"][0]["resource"]["current"]["averageValue"],
        json!("0"),
        "case {case:?}: pods that do nothing measure nothing, got {back:?}"
    );
    // And the count the decision chose is WRITTEN to the target, which is the consequence a
    // client reads: the workload runs the lower bound again.
    let target = read_object_until(
        config,
        case,
        "the lower bound to reach the target the autoscaler scales",
        &format!("{}/loaded", deployments_path()),
        |read| read.status == 200 && read.body["spec"]["replicas"] == json!(minimum),
    )
    .await;
    assert_eq!(
        target.body["spec"]["replicas"],
        json!(minimum),
        "case {case:?}: the count is written back to the target, got {target:?}"
    );
}

/// ARM 4 — an autoscaler over a target that declares no request for the resource reports
/// that it could not get the metric and leaves the count alone.
async fn drive_autoscaler_without_a_request(
    config: &Kubeconfig,
    case: &str,
    minimum: u64,
    maximum: u64,
    targeted_share: i64,
) {
    let created = dial(
        config,
        case,
        "POST",
        &deployments_path(),
        Some(&deployment(
            "unmeasured",
            minimum,
            true,
            false,
            LOADED_PROGRAM,
        )),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: the target without a request must be created, got {created:?}"
    );
    let created = dial(
        config,
        case,
        "POST",
        &autoscalers_path(),
        Some(&autoscaler(
            "unmeasured-hpa",
            "unmeasured",
            minimum,
            maximum,
            targeted_share,
        )),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: the autoscaler must be created, got {created:?}"
    );
    let blocked = read_object_until(
        config,
        case,
        "the autoscaler to report the metric it could not get",
        &format!("{}/unmeasured-hpa", autoscalers_path()),
        |read| {
            condition(read, SCALING_ACTIVE).is_some_and(|held| {
                held["status"] == json!("False")
                    && held["reason"] == json!(FAILED_GET_RESOURCE_METRIC)
            })
        },
    )
    .await;
    let reported = condition(&blocked, SCALING_ACTIVE)
        .unwrap_or_else(|| panic!("case {case:?}: the condition the wait above found"));
    assert_eq!(
        (
            reported["status"].clone(),
            reported["reason"].clone(),
            blocked.body["status"]["currentReplicas"].clone()
        ),
        (
            json!("False"),
            json!(FAILED_GET_RESOURCE_METRIC),
            json!(minimum)
        ),
        "case {case:?}: a target with no request is reported, not scaled, got {blocked:?}"
    );
    let target = dial(
        config,
        case,
        "GET",
        &format!("{}/unmeasured", deployments_path()),
        None,
    )
    .await;
    assert_eq!(
        target.body["spec"]["replicas"],
        json!(minimum),
        "case {case:?}: the count the target was created with is left alone, got {target:?}"
    );
}

/// ARM 5 — the authority that signs for the cluster cannot be deleted, and a successor's
/// append and removal each settle `Successful`.
async fn drive_certificate_authority(router: &MultiServiceRouter, case: &str, cluster: &str) {
    let signer = signer_id(router, case, cluster).await;
    let refused = delete_authority(router, REGION, cluster, &signer, None).await;
    assert_eq!(
        (refused.status, error_code(&refused).as_str()),
        (409, "ResourceInUseException"),
        "case {case:?}: the signing authority cannot be deleted, got {refused:?}"
    );
    assert_eq!(
        refused.body["message"].as_str(),
        Some(IN_USE_MESSAGE),
        "case {case:?}: expected the sentence the refusal carries, got {refused:?}"
    );

    let appended = append_authority(router, REGION, cluster, None).await;
    assert_eq!(
        appended.status, 200,
        "case {case:?}: expected 200 from CreateCertificateAuthority, got {appended:?}"
    );
    let successor = appended.body["certificateAuthority"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the append reports the successor's id"))
        .to_string();
    let append_update = appended.body["update"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the append reports its update's id"))
        .to_string();
    let settled = read_until(
        case,
        "the append's update to reach a terminal status",
        || describe_update(router, REGION, cluster, &append_update),
        |answer| answer.body["update"]["status"] == json!("Successful"),
    )
    .await;
    assert_eq!(
        settled.body["update"]["status"],
        json!("Successful"),
        "case {case:?}: the append's update settles Successful, got {settled:?}"
    );

    let deleted = delete_authority(router, REGION, cluster, &successor, None).await;
    assert_eq!(
        deleted.status, 200,
        "case {case:?}: the NOT_USED successor takes the delete, got {deleted:?}"
    );
    let delete_update = deleted.body["update"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the delete reports its update's id"))
        .to_string();
    let completed = read_until(
        case,
        "the delete's update to reach a terminal status",
        || describe_update(router, REGION, cluster, &delete_update),
        |answer| answer.body["update"]["status"] == json!("Successful"),
    )
    .await;
    assert_eq!(
        completed.body["update"]["status"],
        json!("Successful"),
        "case {case:?}: the delete's update settles Successful, got {completed:?}"
    );
    let unlisted = read_until(
        case,
        "the deleted certificate authority to leave the listing",
        || list_authorities(router, cluster, ""),
        |answer| !listed_ids(answer).contains(&successor),
    )
    .await;
    assert_eq!(
        listed_ids(&unlisted),
        vec![signer],
        "case {case:?}: the cluster is left with its signer alone, got {unlisted:?}"
    );
}

/// RULE: see the module docs — all five flows reach a verdict on one cluster in one
/// session, whichever order the rotation arm is driven in.
#[tokio::test]
async fn every_flow_of_a_cluster_settles_for_the_client_that_drives_them() {
    let rows: &[Session] = &[
        Session {
            case: "the rotation first, installing one past the shipped count, bounds 1..4",
            cluster: "session-rotation-first",
            installed_above_shipped: 1,
            reconfigured_above_shipped: 0,
            minimum: 1,
            maximum: 4,
            targeted_share: 60,
            rotation_first: true,
        },
        Session {
            case: "the data plane first, installing two past the shipped count, bounds 2..3",
            cluster: "session-data-plane-first",
            installed_above_shipped: 2,
            reconfigured_above_shipped: 1,
            minimum: 2,
            maximum: 3,
            targeted_share: 50,
            rotation_first: false,
        },
    ];

    for row in rows {
        let (case, cluster) = (row.case, row.cluster);
        let (router, engine, published) = published_cluster(cluster).await;
        active_nodegroup(&router, cluster, "workers").await;
        register_nodes(
            &engine,
            cluster,
            "workers",
            &[
                instance("i-0aaa1111aaa1111aa", "us-west-2a", "t3.medium", "10.0.1.11"),
                instance("i-0bbb2222bbb2222bb", "us-west-2b", "m5.large", "10.0.2.22"),
            ],
        );

        // The count the build ships, read out of the document published for the build the
        // catalogue offers THIS cluster — the same way a client reads it.
        let kubernetes_version = default_cluster_version(&router).await;
        let build = catalog_builds(&router, ADDON, &kubernetes_version)
            .await
            .iter()
            .filter_map(|build| build["addonVersion"].as_str().map(str::to_string))
            .next()
            .unwrap_or_else(|| panic!("case {case:?}: the catalogue publishes a build of {ADDON}"));
        let document = configuration_schema(&router, ADDON, &build).await;
        let (replica_key, shipped) = shipped_replicas(case, &document);

        if row.rotation_first {
            drive_certificate_authority(&router, case, cluster).await;
        }
        drive_addon_configuration(
            &router,
            &published,
            case,
            cluster,
            shipped + row.installed_above_shipped,
            shipped + row.reconfigured_above_shipped,
            &replica_key,
        )
        .await;
        // The add-on arm above ends by REMOVING the add-on, and the arms below drive
        // autoscalers, whose controller reads the usage of a target's pods from the
        // metrics API that add-on serves — so a client that drives both installs it again
        // before it autoscales ([`crate::kubernetes_metrics_api::serving_metrics_api`]).
        crate::kubernetes_metrics_api::serving_metrics_api(&router, cluster).await;
        drive_autoscaler_admission(
            &published,
            case,
            row.minimum,
            row.maximum,
            row.targeted_share,
        )
        .await;
        drive_autoscaler_load(
            &published,
            case,
            row.minimum,
            row.maximum,
            row.targeted_share,
        )
        .await;
        drive_autoscaler_without_a_request(
            &published,
            case,
            row.minimum,
            row.maximum,
            row.targeted_share,
        )
        .await;
        if !row.rotation_first {
            drive_certificate_authority(&router, case, cluster).await;
        }
    }
}
