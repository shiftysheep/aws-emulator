// SPDX-License-Identifier: CC0-1.0

//! The `autoscaling/v2` HORIZONTAL POD AUTOSCALERS one cluster's API server holds:
//! the objects a client creates to hand a workload's replica count to the cluster,
//! and what the cluster MEASURES to choose it.
//!
//! A client that drives a cluster through its Kubernetes API does not scale a
//! workload by writing a replica count: it creates a `HorizontalPodAutoscaler`,
//! which "automatically updates a workload resource … with the aim of automatically
//! scaling the workload to match demand". So the group is SERVED — its discovery
//! documents, its collection and the schema a client validates a manifest against
//! ([`super::kubernetes_openapi`]) — rather than answered as a path the server does
//! not have.
//!
//! # What the autoscaler DOES
//!
//! The published algorithm, over the pods the target runs: "desiredReplicas =
//! ceil[currentReplicas * ( currentMetricValue / desiredMetricValue )]", held
//! between the `minReplicas` and the `maxReplicas` the object states. The target is
//! the workload `spec.scaleTargetRef` names, and the count is written to that
//! workload exactly as a client writing its `spec.replicas` would — so the replicas
//! an autoscaled Deployment runs are the pods of this store
//! ([`super::kubernetes_workloads`]), and a client that reads the Deployment back
//! finds the count the autoscaler chose.
//!
//! The decision is the CLUSTER's controller work, owed every
//! [`AUTOSCALER_SYNC_PERIOD`] whether or not anybody called: the instant the next
//! sync falls due is stored on the object, the status a read reports is the one the
//! last sync decided, and nothing sleeps for it. So two callers read the same
//! autoscaler, and a read changes nothing a later caller would not have seen.
//!
//! # What the cluster MEASURES
//!
//! A resource metric is read from the METRICS API, which is not part of the Kubernetes
//! API server at all: "the Metrics API … is only available if the metrics-server add-on
//! is deployed in the cluster", and Amazon EKS publishes that add-on as one a client
//! installs. So a cluster serving no metrics API ([`super::kubernetes_metrics`]) is one
//! the controller can get NO resource metric on, whatever its pods are doing: it reports
//! the metric it could not get and leaves the target's replica count alone, which is
//! exactly what a client observes on a cluster where `kubectl top` reports the API as
//! unavailable. The controller and that API answer off the one reading, so neither can
//! see a figure the other cannot.
//!
//! A resource metric is "the resource usage of the pods of the target", and the
//! usage is compared with what those pods ASKED FOR: "the HPA … uses the pod's
//! requests to compute the utilisation". So the measurement this cluster takes is the
//! ONE reading it takes of a container anywhere ([`super::kubernetes_container_usage`],
//! which the metrics API reports too, so the autoscaler and `kubectl top` cannot
//! disagree): the memory a running container OCCUPIES is the memory its request
//! reserved, and the CPU it CONSUMES is the work the cluster really observed it do inside
//! the window — the commands run inside it and the requests its server answered.
//!
//! Nothing here is sampled or invented, and nothing is claimed for a container nothing
//! performed: every figure is counted off work the cluster recorded, so a client that
//! reads the pods of a workload and their metrics can add the same figures up and get the
//! number the autoscaler acted on. A workload whose containers are doing work therefore
//! measures above a target utilisation and is scaled OUT, and the same workload once that
//! work has stopped — its load ended, its containers idle or terminated — measures
//! nothing inside the window and is scaled back IN: one rule, both directions.
//!
//! A pod whose container declares no request for the resource has no utilisation to
//! compute at all, which is exactly what Kubernetes reports as the autoscaler being
//! unable to compute a replica count: the object carries `ScalingActive` false with
//! the reason the controller words a metric it could not get, and the replica count
//! is left alone.
//!
//! # What the controller ACTS ON
//!
//! A recommendation is not acted on the moment it is computed. "When the metrics
//! indicate that the target should be scaled down the algorithm looks into previously
//! computed desired states, and uses the highest value from the specified interval" —
//! the interval being `behavior.scaleDown.stabilizationWindowSeconds`, which "defaults
//! to 300" (five minutes), while the same member of `behavior.scaleUp` defaults to 0.
//! So a target is scaled OUT as soon as a measurement asks for it and is scaled IN only
//! once every recommendation inside that window agrees, and the count the controller
//! first saw the target running is one of them — which is why a client that creates an
//! autoscaler over a workload reads that workload's own replica count back rather than
//! the lower bound, however idle its pods are.
//!
//! The interval a rule states none of is the CONTROLLER's own, and is held in the units
//! the rest of this controller's work is: the published window counted in the syncs this
//! controller takes ([`CONTROLLER_SCALE_DOWN_STABILIZATION_WINDOW`]), so the algorithm
//! looks over the published number of previously computed states and a client that
//! drives a target's load up and then stops it reads the count come back inside the
//! session it is driving. A window the manifest STATES is a wait that client asked for
//! and is held to exactly what it states.
//!
//! The recommendations are held on the object with the instant each was computed
//! ([`AutoscalerObject::recommendations`]), so the window is read off stored instants
//! and nothing sleeps for it; a manifest that states a window of its own is held to it
//! instead of to the default.

use ::std::collections::BTreeMap;
use ::std::time::{Duration, SystemTime};

use super::kubernetes_lists::{listed, ListRequest};
use super::kubernetes_metadata::ObjectMetadata;
use super::kubernetes_objects::{
    deleted_status_json, manifest_name, new_object_uid, rfc3339_seconds, ApiRefusal,
    ClusterObjects, PodObject,
};
use super::kubernetes_resource_quotas::{object_usage, Quantity};
use super::kubernetes_resource_versions::admits_write;
use super::kubernetes_workloads::{WorkloadResource, MAX_REPLICAS_PER_WORKLOAD};

/// The API group the autoscaler objects live in.
pub const AUTOSCALING_API_GROUP: &str = "autoscaling";

/// The version of that group this API server serves, which is the one every
/// autoscaler object a client sends carries in its `apiVersion`.
pub const AUTOSCALING_GROUP_VERSION: &str = "v2";

/// `<group>/<version>`, the `apiVersion` every object of the group carries.
pub const AUTOSCALING_API_VERSION: &str = "autoscaling/v2";

/// The `apiVersion` a discovery document itself carries, which is the core one
/// whatever group it describes.
const DISCOVERY_API_VERSION: &str = "v1";

/// The one resource the group serves, and the names discovery reports it under.
pub const HORIZONTAL_POD_AUTOSCALERS_RESOURCE: &str = "horizontalpodautoscalers";
pub const HORIZONTAL_POD_AUTOSCALER_KIND: &str = "HorizontalPodAutoscaler";
const HORIZONTAL_POD_AUTOSCALER_LIST_KIND: &str = "HorizontalPodAutoscalerList";
const HORIZONTAL_POD_AUTOSCALER_SINGULAR: &str = "horizontalpodautoscaler";
const HORIZONTAL_POD_AUTOSCALER_SHORT_NAME: &str = "hpa";

/// The kind a validation refusal names, as apimachinery names a kind outside the
/// core group: the kind followed by the group it belongs to.
const QUALIFIED_KIND: &str = "HorizontalPodAutoscaler.autoscaling";

/// How many autoscalers one namespace holds.
///
/// CHOSEN, not published: Kubernetes puts no limit on autoscalers and a caller can
/// create them without end, so the store needs a bound of its own. It is the bound
/// the workloads of a namespace are held to, since an autoscaler scales one of them.
pub const MAX_AUTOSCALERS_PER_NAMESPACE: usize = 64;

/// The number of replicas an autoscaler that names no `minReplicas` is held to:
/// "minReplicas is the lower limit for the number of replicas … It defaults to 1".
pub const DEFAULT_MIN_REPLICAS: u64 = 1;

/// How often the cluster's autoscaler controller decides again.
///
/// This is the PERIOD a controller works on rather than a status a client is waiting
/// to be handed, so it is not the span the moves a client drives a flow through are
/// owed in ([`PROMPT_MOVE_SPAN`]): nothing a caller polls for is owed at the end of one
/// period, and the period is non-zero so a client that reads an autoscaler as soon as
/// it created one still observes the object before any decision has been taken on it.
/// CHOSEN rather than published — the controller's own interval is a flag of the
/// control plane rather than an API fact. The due instant is stored on the object;
/// nothing sleeps for it.
pub const AUTOSCALER_SYNC_PERIOD: Duration = Duration::from_millis(500);

/// How often the controller of a real cluster decides again: the period this one's own
/// ([`AUTOSCALER_SYNC_PERIOD`]) stands in for — "the default is 15 seconds" for the
/// controller's sync period, which is also the resolution the add-on serving the metrics
/// API scrapes at ([`super::kubernetes_container_usage::USAGE_WINDOW`]).
const PUBLISHED_AUTOSCALER_SYNC_PERIOD: Duration = Duration::from_secs(15);

/// How long a recommendation to scale IN is held before the controller acts on it, for
/// an object that states no window of its own, as the member is PUBLISHED.
///
/// PUBLISHED, not chosen: `HPAScalingRules$stabilizationWindowSeconds` "defaults to 300"
/// for `behavior.scaleDown` — "the default stabilization window for scale down is 300
/// seconds (5 minutes)" — so a workload is not taken down to its lower bound by the
/// first measurement that asks for it. It is what a window is published as; the window
/// THIS controller holds a recommendation for is that window counted in this
/// controller's own syncs ([`CONTROLLER_SCALE_DOWN_STABILIZATION_WINDOW`]), which is what
/// a rule stating no window of its own is held to.
pub const PUBLISHED_SCALE_DOWN_STABILIZATION_WINDOW: Duration = Duration::from_secs(300);

/// How many of the controller's own syncs the published scale-in window spans: the
/// published window over the published sync period, which is the number of "previously
/// computed desired states" the algorithm looks over.
const SCALE_DOWN_STABILIZATION_SYNCS: u32 = (PUBLISHED_SCALE_DOWN_STABILIZATION_WINDOW.as_secs()
    / PUBLISHED_AUTOSCALER_SYNC_PERIOD.as_secs())
    as u32;

/// How long THIS cluster's controller holds a recommendation to scale IN for, for an
/// object that states no window of its own.
///
/// The published window is a span of the CONTROLLER's own work rather than one a caller
/// asked for, so it is held in the same units the rest of that work is: this controller
/// decides every [`AUTOSCALER_SYNC_PERIOD`] rather than every
/// [`PUBLISHED_AUTOSCALER_SYNC_PERIOD`], and the window is the same number of its syncs
/// long ([`SCALE_DOWN_STABILIZATION_SYNCS`]) — so the algorithm looks over the published
/// number of previously computed states, and a client that drives a target's load up and
/// then stops it reads the count come back inside the session it is driving rather than
/// five minutes after it has gone. A window the object STATES is a wait that client asked
/// for and is held to exactly what it states ([`stabilization_windows`]).
pub const CONTROLLER_SCALE_DOWN_STABILIZATION_WINDOW: Duration =
    AUTOSCALER_SYNC_PERIOD.saturating_mul(SCALE_DOWN_STABILIZATION_SYNCS);

/// The same for scaling OUT, which the same member "defaults to 0" for on
/// `behavior.scaleUp`: a recommendation to add replicas is acted on at once.
pub const DEFAULT_SCALE_UP_STABILIZATION_WINDOW: Duration = Duration::from_secs(0);

/// The longest window an object may state: `stabilizationWindowSeconds` is "greater than
/// or equal to zero and less than or equal to 3600 (one hour)".
pub const MAX_STABILIZATION_WINDOW_SECONDS: u64 = 3600;

/// How many recommendations ONE autoscaler holds.
///
/// CHOSEN, under the rule every bound of this data plane follows: the controller decides
/// again every [`AUTOSCALER_SYNC_PERIOD`] for as long as a cluster is called on, so the
/// history a window of up to [`MAX_STABILIZATION_WINDOW_SECONDS`] spans has to be bounded
/// by something. A run of syncs that recommend the SAME count is one entry
/// ([`AutoscalerObject::recommend`]), so this is reached only by an autoscaler whose
/// recommendation keeps changing, and the oldest entry is the one dropped.
const MAX_RECOMMENDATIONS_HELD: usize = 256;

/// How far a measurement may sit from the target without the controller acting, as a
/// share of the target in hundredths.
///
/// The published default of the autoscaler's tolerance: "if the ratio is sufficiently
/// close to 1.0 (within a globally-configurable tolerance, 0.1 by default) the
/// controller skips any scaling action".
const SCALING_TOLERANCE_PERCENT: i128 = 10;

/// How many metric sources ONE autoscaler states.
///
/// CHOSEN, under the rule every bound of this data plane follows: the sources are a
/// caller's and each one is measured over the target's pods on every sync, so a
/// manifest past this many is refused rather than stored.
pub const MAX_METRICS_PER_AUTOSCALER: usize = 16;

/// The `type` of the one metric source this cluster measures: "Resource … known to
/// Kubernetes … (for example CPU or memory)", which is what the resource requests of
/// the target's pods are read against.
pub const RESOURCE_METRIC_TYPE: &str = "Resource";

/// Every metric source `type` a `MetricSpec` states, with the member that kind
/// carries its source in — the member the API server requires of a source of that
/// kind, and which `type` a manifest is held to.
///
/// SOURCE: the source kinds the `MetricSourceType` of this group version declares,
/// in the order the validation lists them. Only [`RESOURCE_METRIC_TYPE`] is one this
/// cluster takes a measurement for; the rest are admitted and reported as sources it
/// serves no metrics API for.
pub const METRIC_SOURCE_TYPES: &[(&str, &str)] = &[
    ("ContainerResource", "containerResource"),
    ("External", "external"),
    ("Object", "object"),
    ("Pods", "pods"),
    (RESOURCE_METRIC_TYPE, "resource"),
];

/// The member a metric source of the kind `kind` carries its source in, and `None`
/// for a kind no metric source has.
#[must_use]
fn metric_source_member(kind: &str) -> Option<&'static str> {
    METRIC_SOURCE_TYPES
        .iter()
        .find(|(named, _)| *named == kind)
        .map(|(_, member)| *member)
}

/// The `target.type` values a resource metric is stated with: a share of what the
/// pods requested, and a quantity per pod.
pub const TARGET_TYPE_UTILIZATION: &str = "Utilization";
pub const TARGET_TYPE_AVERAGE_VALUE: &str = "AverageValue";

/// The conditions an autoscaler reports, as `HorizontalPodAutoscalerStatus`
/// carries them: whether the controller can reach the target's scale, whether it
/// can compute a count from the metrics, and whether the count it wants is held
/// back by the bounds the object states.
const CONDITION_ABLE_TO_SCALE: &str = "AbleToScale";
const CONDITION_SCALING_ACTIVE: &str = "ScalingActive";
const CONDITION_SCALING_LIMITED: &str = "ScalingLimited";

/// The reasons the autoscaler controller words those conditions with.
const REASON_READY_FOR_NEW_SCALE: &str = "ReadyForNewScale";
const REASON_SUCCEEDED_RESCALE: &str = "SucceededRescale";
const REASON_FAILED_GET_SCALE: &str = "FailedGetScale";
const REASON_VALID_METRIC_FOUND: &str = "ValidMetricFound";
const REASON_FAILED_GET_RESOURCE_METRIC: &str = "FailedGetResourceMetric";
const REASON_FAILED_GET_PODS_METRIC: &str = "FailedGetPodsMetric";
const REASON_FAILED_GET_OBJECT_METRIC: &str = "FailedGetObjectMetric";
const REASON_FAILED_GET_EXTERNAL_METRIC: &str = "FailedGetExternalMetric";
const REASON_FAILED_GET_CONTAINER_METRIC: &str = "FailedGetContainerResourceMetric";
const REASON_SCALE_DOWN_STABILIZED: &str = "ScaleDownStabilized";
const REASON_SCALE_UP_STABILIZED: &str = "ScaleUpStabilized";
const REASON_DESIRED_WITHIN_RANGE: &str = "DesiredWithinRange";
const REASON_TOO_FEW_REPLICAS: &str = "TooFewReplicas";
const REASON_TOO_MANY_REPLICAS: &str = "TooManyReplicas";

/// One autoscaler object this cluster holds.
#[derive(Debug)]
pub struct AutoscalerObject {
    pub uid: String,
    pub created_at: SystemTime,
    /// The revision the write that last stored this autoscaler was stamped with
    /// ([`super::kubernetes_resource_versions`]).
    pub resource_version: u64,
    /// The labels and annotations the manifest carried.
    pub metadata: ObjectMetadata,
    /// The autoscaler's `spec` AS ADMITTED: the one the manifest carried, with the
    /// lower replica bound the server fills in for a manifest that names none.
    ///
    /// Held whole rather than field by field, because a client reads an autoscaler
    /// back to see what the cluster admitted — the target it scales, its bounds and
    /// the metrics it watches.
    pub spec: ::serde_json::Value,
    /// What the LAST sync of the cluster's autoscaler controller decided, which is
    /// what every read of this object reports.
    pub status: AutoscalerStatus,
    /// The instant the controller's next sync of this autoscaler falls due.
    pub next_sync_at: SystemTime,
    /// The replica counts this autoscaler's controller has RECOMMENDED, oldest first,
    /// each with the instant it recommended it: the "previously computed desired
    /// states" a scale IN is held against — over the window the object states, or the
    /// one this controller holds such a move for where it states none
    /// ([`CONTROLLER_SCALE_DOWN_STABILIZATION_WINDOW`]).
    ///
    /// Empty for an autoscaler no sync has reached yet; the first sync records the count
    /// the target was already running beside its own recommendation, so the window a
    /// scale in is held for runs from the instant the controller first saw the target.
    pub recommendations: Vec<Recommendation>,
}

/// ONE recommendation of the controller: the count it computed and when.
#[derive(Debug, Clone, Copy)]
pub struct Recommendation {
    pub at: SystemTime,
    pub replicas: u64,
}

impl AutoscalerObject {
    /// Record that the controller recommended `replicas` at `at`, and answer the count
    /// it ACTS ON once the recommendations inside the stabilization windows are taken
    /// into account.
    ///
    /// `running` is the count the target's own spec states, which is where every
    /// decision starts: "the algorithm looks into previously computed desired states,
    /// and uses the highest value from the specified interval" for a move DOWN and the
    /// lowest for a move UP, and the count that comes out is the one the target is
    /// written with. The first sync of an autoscaler records the count the target was
    /// already running as well, so the window a scale in is held for runs from the
    /// instant the controller first saw it rather than from the first measurement.
    ///
    /// Answers the count and, where a window held the recommendation back, the reason
    /// the controller words that on `AbleToScale` with.
    fn recommend(
        &mut self,
        replicas: u64,
        running: u64,
        windows: (Duration, Duration),
        at: SystemTime,
    ) -> (u64, Option<&'static str>) {
        if self.recommendations.is_empty() {
            self.recommendations.push(Recommendation {
                at,
                replicas: running,
            });
        }
        match self.recommendations.last_mut() {
            // A run of syncs recommending the same count is ONE recommendation that
            // still stands, which is what keeps the history bounded.
            Some(held) if held.replicas == replicas => held.at = at,
            _ => self.recommendations.push(Recommendation { at, replicas }),
        }
        let (up_window, down_window) = windows;
        let up_cutoff = at.checked_sub(up_window);
        let down_cutoff = at.checked_sub(down_window);
        // Everything older than the longest window is past: it decides nothing and is
        // dropped, and so is the oldest entry of a history at its bound.
        let longest = up_window.max(down_window);
        let keep_from = at.checked_sub(longest);
        self.recommendations
            .retain(|held| keep_from.is_none_or(|from| held.at >= from));
        let over = self
            .recommendations
            .len()
            .saturating_sub(MAX_RECOMMENDATIONS_HELD);
        self.recommendations.drain(..over);
        let mut lowest = replicas;
        let mut highest = replicas;
        for held in &self.recommendations {
            if up_cutoff.is_none_or(|cutoff| held.at >= cutoff) {
                lowest = lowest.min(held.replicas);
            }
            if down_cutoff.is_none_or(|cutoff| held.at >= cutoff) {
                highest = highest.max(held.replicas);
            }
        }
        let mut acted_on = running;
        let mut stabilized = None;
        if acted_on < lowest {
            acted_on = lowest;
            stabilized = Some(REASON_SCALE_UP_STABILIZED);
        }
        if acted_on > highest {
            acted_on = highest;
            stabilized = Some(REASON_SCALE_DOWN_STABILIZED);
        }
        // A window that held the move back is one the count the metrics asked for was
        // not reached by; a decision that reached it is no stabilization.
        (
            acted_on,
            stabilized.filter(|_| acted_on != replicas),
        )
    }
}

/// What one sync of the controller decided about one autoscaler.
#[derive(Debug, Default)]
pub struct AutoscalerStatus {
    /// The instant that sync was owed at, and `None` for an autoscaler no sync has
    /// reached yet.
    pub observed_at: Option<SystemTime>,
    /// The replicas the target was running when the decision was taken.
    pub current_replicas: u64,
    /// The replica count the decision chose.
    pub desired_replicas: u64,
    /// What was MEASURED of each metric the object states that this cluster serves,
    /// which is what the decision was taken on.
    pub measured: Vec<MeasuredResource>,
    /// The conditions the decision reports, each with the instant it last changed.
    pub conditions: Vec<AutoscalerCondition>,
    /// The instant the controller last CHANGED the target's replica count, which is
    /// `status.lastScaleTime`.
    pub last_scale_at: Option<SystemTime>,
}

/// What the cluster measured of ONE resource across the pods the target runs.
#[derive(Debug, Clone)]
pub struct MeasuredResource {
    /// The resource the metric is about, as the metric names it.
    pub resource: String,
    /// The usage one pod of the target averages.
    pub average_usage: Quantity,
    /// That usage as a percentage of what one pod requested, which is what a
    /// `Utilization` target is compared with.
    pub average_utilization: i64,
}

/// One condition of an autoscaler, with the instant it last changed.
#[derive(Debug, Clone)]
pub struct AutoscalerCondition {
    pub condition: &'static str,
    pub holds: bool,
    pub reason: &'static str,
    pub message: String,
    pub since: SystemTime,
}

impl AutoscalerCondition {
    /// This condition as a client reads it.
    #[must_use]
    fn to_json(&self) -> ::serde_json::Value {
        ::serde_json::json!({
            "type": self.condition,
            "status": if self.holds { "True" } else { "False" },
            "lastTransitionTime": rfc3339_seconds(self.since),
            "reason": self.reason,
            "message": self.message,
        })
    }
}

/// The autoscalers of ONE namespace, by name.
pub type AutoscalerScope = BTreeMap<String, AutoscalerObject>;

/// One `GroupVersionForDiscovery` of this group.
fn group_version() -> ::serde_json::Value {
    ::serde_json::json!({
        "groupVersion": AUTOSCALING_API_VERSION,
        "version": AUTOSCALING_GROUP_VERSION,
    })
}

/// The group's entry in the `APIGroupList` served at `/apis`.
#[must_use]
pub fn api_group_entry() -> ::serde_json::Value {
    ::serde_json::json!({
        "name": AUTOSCALING_API_GROUP,
        "versions": [group_version()],
        "preferredVersion": group_version(),
    })
}

/// The `APIGroup` discovery document of the group, which a client reads before it
/// addresses it.
#[must_use]
pub fn api_group_document() -> ::serde_json::Value {
    ::serde_json::json!({
        "kind": "APIGroup",
        "apiVersion": DISCOVERY_API_VERSION,
        "name": AUTOSCALING_API_GROUP,
        "versions": [group_version()],
        "preferredVersion": group_version(),
    })
}

/// The `APIResourceList` of `autoscaling/v2`: the resource this server serves in
/// the group, the verbs it serves on it and the short name a client addresses it by.
///
/// A Kubernetes client resolves the kind it was asked for against THIS document
/// before it addresses anything, so the list names exactly the resource the routing
/// serves and no others.
#[must_use]
pub fn api_resource_list_document() -> ::serde_json::Value {
    ::serde_json::json!({
        "kind": "APIResourceList",
        "apiVersion": DISCOVERY_API_VERSION,
        "groupVersion": AUTOSCALING_API_VERSION,
        "resources": [{
            "name": HORIZONTAL_POD_AUTOSCALERS_RESOURCE,
            "singularName": HORIZONTAL_POD_AUTOSCALER_SINGULAR,
            "namespaced": true,
            "kind": HORIZONTAL_POD_AUTOSCALER_KIND,
            "shortNames": [HORIZONTAL_POD_AUTOSCALER_SHORT_NAME],
            "verbs": ["create", "delete", "get", "list", "update"],
        }],
    })
}

/// The `Status` a manifest this group cannot admit is refused with, in the wording
/// apimachinery words an invalid member in — the kind qualified by its group, the
/// member that was wrong and what it has to be.
fn invalid(name: &str, member: &str, detail: &str) -> ApiRefusal {
    ApiRefusal::invalid(format!(
        "{QUALIFIED_KIND} \"{name}\" is invalid: spec.{member}: {detail}"
    ))
}

/// The whole number `member` of `spec` states, and `None` for a member it does not
/// state. A member holding anything that is not a whole number is refused.
fn stated_count(
    name: &str,
    spec: &::serde_json::Map<String, ::serde_json::Value>,
    member: &str,
) -> Result<Option<u64>, ApiRefusal> {
    match spec.get(member) {
        None | Some(::serde_json::Value::Null) => Ok(None),
        Some(stated) => stated
            .as_u64()
            .map(Some)
            .ok_or_else(|| invalid(name, member, "Invalid value: must be a whole number")),
    }
}

/// The two halves of `spec.behavior` a scaling rule may be stated for, with the window
/// each defaults to: the moves they govern are a scale OUT and a scale IN.
const SCALING_RULES: [(&str, Duration); 2] = [
    ("scaleUp", DEFAULT_SCALE_UP_STABILIZATION_WINDOW),
    ("scaleDown", CONTROLLER_SCALE_DOWN_STABILIZATION_WINDOW),
];

/// How long a recommendation to move the count UP, and how long one to move it DOWN, is
/// held before the controller acts on it: the window the object's own
/// `behavior.<rule>.stabilizationWindowSeconds` states — a wait the client that wrote
/// the manifest asked for, held to exactly what it states — and, for a rule that states
/// none, the window this controller holds that move for in its own syncs
/// ([`CONTROLLER_SCALE_DOWN_STABILIZATION_WINDOW`]).
#[must_use]
fn stabilization_windows(spec: &::serde_json::Value) -> (Duration, Duration) {
    let window = |rule: &str, default: Duration| {
        spec.get("behavior")
            .and_then(|behavior| behavior.get(rule))
            .and_then(|rules| rules.get("stabilizationWindowSeconds"))
            .and_then(::serde_json::Value::as_u64)
            .map_or(default, Duration::from_secs)
    };
    (
        window(SCALING_RULES[0].0, SCALING_RULES[0].1),
        window(SCALING_RULES[1].0, SCALING_RULES[1].1),
    )
}

/// Hold the window each scaling rule of `spec` states to the range that member is
/// declared with, refusing one outside it the way the API server refuses an invalid
/// member.
fn admitted_scaling_rules(
    name: &str,
    spec: &::serde_json::Map<String, ::serde_json::Value>,
) -> Result<(), ApiRefusal> {
    let Some(behavior) = spec.get("behavior") else {
        return Ok(());
    };
    for (rule, _) in SCALING_RULES {
        let Some(stated) = behavior
            .get(rule)
            .and_then(|rules| rules.get("stabilizationWindowSeconds"))
            .filter(|stated| !stated.is_null())
        else {
            continue;
        };
        let member = format!("behavior.{rule}.stabilizationWindowSeconds");
        // "must be greater than or equal to zero": a window is a count of seconds, so a
        // value below none is refused rather than read as a default.
        let Some(seconds) = stated.as_u64() else {
            let detail = match stated.as_i64() {
                Some(negative) => {
                    format!("Invalid value: {negative}: must be greater than or equal to zero")
                }
                None => "Invalid value: must be a whole number".to_string(),
            };
            return Err(invalid(name, &member, &detail));
        };
        if seconds > MAX_STABILIZATION_WINDOW_SECONDS {
            return Err(invalid(
                name,
                &member,
                &format!(
                    "Invalid value: {seconds}: must be less than or equal to \
                     {MAX_STABILIZATION_WINDOW_SECONDS}"
                ),
            ));
        }
    }
    Ok(())
}

/// The `spec` of an autoscaler AS THE API SERVER ADMITS IT: the one the manifest
/// carried, with the replica bounds validated and the lower bound Kubernetes
/// defaults filled in.
///
/// The bounds are what the object is for, so they are the members validated here —
/// a lower bound below the one replica an autoscaler never goes under, an upper
/// bound of none, an upper bound under the lower one, and an upper bound past the
/// replicas one workload of this store runs ([`MAX_REPLICAS_PER_WORKLOAD`], the
/// bound a workload's own create is held to). The target it scales is required,
/// because an autoscaler with no target scales nothing.
///
/// Everything ELSE the manifest stated is kept as it was sent — the metrics it
/// watches and the scaling behaviour it states — because the API server answers a
/// create with the object it stored.
fn admitted_autoscaler_spec(
    name: &str,
    manifest: &::serde_json::Value,
) -> Result<::serde_json::Value, ApiRefusal> {
    let spec = manifest
        .get("spec")
        .and_then(::serde_json::Value::as_object)
        .cloned()
        .unwrap_or_default();
    // The target, which the object cannot be read without: both members of the
    // reference are required, in the order the validation reports them.
    let target = spec.get("scaleTargetRef");
    for member in ["kind", "name"] {
        let stated = target
            .and_then(|target| target.get(member))
            .and_then(::serde_json::Value::as_str)
            .filter(|stated| !stated.is_empty());
        if stated.is_none() {
            return Err(invalid(
                name,
                &format!("scaleTargetRef.{member}"),
                "Required value",
            ));
        }
    }
    let minimum = stated_count(name, &spec, "minReplicas")?;
    if let Some(minimum) = minimum.filter(|minimum| *minimum < DEFAULT_MIN_REPLICAS) {
        return Err(invalid(
            name,
            "minReplicas",
            &format!(
                "Invalid value: {minimum}: must be greater than or equal to \
                 {DEFAULT_MIN_REPLICAS}"
            ),
        ));
    }
    let minimum = minimum.unwrap_or(DEFAULT_MIN_REPLICAS);
    let maximum = stated_count(name, &spec, "maxReplicas")?.unwrap_or(0);
    if maximum < 1 {
        return Err(invalid(
            name,
            "maxReplicas",
            &format!("Invalid value: {maximum}: must be greater than 0"),
        ));
    }
    if maximum < minimum {
        return Err(invalid(
            name,
            "maxReplicas",
            &format!("Invalid value: {maximum}: must be greater than or equal to `minReplicas`"),
        ));
    }
    if maximum > MAX_REPLICAS_PER_WORKLOAD {
        return Err(invalid(
            name,
            "maxReplicas",
            &format!(
                "Invalid value: {maximum}: must be a count of at most \
                 {MAX_REPLICAS_PER_WORKLOAD}"
            ),
        ));
    }
    let mut admitted = spec;
    // The metrics the object watches, each held to the shape a metric source has.
    match admitted.get("metrics") {
        None | Some(::serde_json::Value::Null) => {}
        Some(::serde_json::Value::Array(metrics)) => {
            if metrics.len() > MAX_METRICS_PER_AUTOSCALER {
                return Err(invalid(
                    name,
                    "metrics",
                    &format!(
                        "Too many: {}: must have at most {MAX_METRICS_PER_AUTOSCALER} items",
                        metrics.len()
                    ),
                ));
            }
            for (index, metric) in metrics.iter().enumerate() {
                admitted_metric(name, index, metric)?;
            }
        }
        Some(_) => {
            return Err(invalid(
                name,
                "metrics",
                "Invalid value: must be a list of metric sources",
            ));
        }
    }
    // "minReplicas … defaults to 1": the stored object carries the bound it is held
    // to, so a client reads back the bound the controller acts on.
    admitted.insert("minReplicas".to_string(), ::serde_json::json!(minimum));
    admitted.insert("maxReplicas".to_string(), ::serde_json::json!(maximum));
    admitted_scaling_rules(name, &admitted)?;
    Ok(::serde_json::Value::Object(admitted))
}

/// One metric source of the object, held to the shape a metric source has: it names
/// the kind of source it is, and a resource source names the resource and the target
/// its usage is compared with.
fn admitted_metric(
    name: &str,
    index: usize,
    metric: &::serde_json::Value,
) -> Result<(), ApiRefusal> {
    let member = |member: &str| format!("metrics[{index}]{member}");
    let kind = metric
        .get("type")
        .and_then(::serde_json::Value::as_str)
        .filter(|kind| !kind.is_empty());
    let Some(kind) = kind else {
        return Err(invalid(
            name,
            &member(".type"),
            "Required value: must specify a metric source type",
        ));
    };
    if kind != RESOURCE_METRIC_TYPE {
        // A source of a kind this cluster takes no measurement for still has to be a
        // source: it names the kind it is, and it carries the member that kind states
        // its source in — the API server refuses one that does not, whichever kind it
        // is, and what the cluster can MEASURE is reported on the object's own
        // conditions rather than at admission.
        let Some(source) = metric_source_member(kind) else {
            return Err(invalid(
                name,
                &member(".type"),
                &format!(
                    "Unsupported value: \"{kind}\": supported values: {}",
                    METRIC_SOURCE_TYPES
                        .iter()
                        .map(|(kind, _)| format!("\"{kind}\""))
                        .collect::<Vec<String>>()
                        .join(", ")
                ),
            ));
        };
        if !metric
            .get(source)
            .is_some_and(::serde_json::Value::is_object)
        {
            return Err(invalid(
                name,
                &member(&format!(".{source}")),
                "Required value: must populate information for the given metric source",
            ));
        }
        return Ok(());
    }
    let Some(source) = metric.get("resource").filter(|source| source.is_object()) else {
        return Err(invalid(
            name,
            &member(".resource"),
            "Required value: must populate information for the given metric source",
        ));
    };
    if source
        .get("name")
        .and_then(::serde_json::Value::as_str)
        .filter(|resource| !resource.is_empty())
        .is_none()
    {
        return Err(invalid(name, &member(".resource.name"), "Required value"));
    }
    let target = source.get("target").filter(|target| target.is_object());
    let kind = target
        .and_then(|target| target.get("type"))
        .and_then(::serde_json::Value::as_str)
        .filter(|kind| !kind.is_empty());
    let Some(kind) = kind else {
        return Err(invalid(
            name,
            &member(".resource.target.type"),
            "Required value: must specify a metric target type",
        ));
    };
    match kind {
        TARGET_TYPE_UTILIZATION => {
            let share = target
                .and_then(|target| target.get("averageUtilization"))
                .and_then(::serde_json::Value::as_i64);
            if !share.is_some_and(|share| share > 0) {
                return Err(invalid(
                    name,
                    &member(".resource.target.averageUtilization"),
                    "Invalid value: must be greater than 0",
                ));
            }
        }
        TARGET_TYPE_AVERAGE_VALUE => {
            let value = target
                .and_then(|target| target.get("averageValue"))
                .and_then(::serde_json::Value::as_str)
                .and_then(Quantity::parse);
            if !value.is_some_and(|value| value.milli_units() > 0) {
                return Err(invalid(
                    name,
                    &member(".resource.target.averageValue"),
                    "Invalid value: must be a quantity greater than 0",
                ));
            }
        }
        // Another target type is kept as it was sent, like a source of another kind.
        _ => {}
    }
    Ok(())
}

/// The workload resource the kind `kind` of a `scaleTargetRef` addresses, and `None`
/// for a kind this cluster has no scale for.
///
/// The two workload resources that run a NUMBER of replicas are the ones an
/// autoscaler can scale ([`WorkloadResource::runs_on_every_node`] is what the third
/// one does instead, and a count means nothing for it).
#[must_use]
fn scalable_resource(kind: &str) -> Option<WorkloadResource> {
    WorkloadResource::all()
        .into_iter()
        .find(|resource| resource.kind() == kind && !resource.runs_on_every_node())
}

/// What one sync of the controller DECIDED, before it is written down.
#[derive(Debug)]
struct AutoscalerVerdict {
    /// The workload the autoscaler scales, and `None` when it could not be reached.
    target: Option<(WorkloadResource, String)>,
    current_replicas: u64,
    desired_replicas: u64,
    measured: Vec<MeasuredResource>,
    /// The sentence `AbleToScale` carries when the target's scale could not be read.
    scale_failure: Option<String>,
    /// The reason and the sentence `ScalingActive` carries when no metric the object
    /// states could be measured.
    metric_failure: Option<(&'static str, String)>,
    /// The reason `ScalingLimited` carries, and `None` for a count inside the bounds.
    limited: Option<&'static str>,
    /// The reason `AbleToScale` carries when the count the metrics recommended was NOT
    /// the count acted on because the recommendations inside the stabilization window
    /// disagreed with it, and `None` for a decision no window held back.
    stabilized: Option<&'static str>,
}

/// What a resource metric could not be measured for, as the controller words it.
#[derive(Debug)]
enum MetricFailure {
    /// The cluster serves no METRICS API for the controller to read the usage of the
    /// target's pods from ([`super::kubernetes_metrics`]), so there is no measurement
    /// to take at all.
    NoMetricsApi,
    /// The target runs no pod this cluster has a measurement for.
    NoPods,
    /// One container of one pod of the target declares no request for the resource,
    /// so there is no utilisation to compute for it.
    MissingRequest { container: String, pod: String },
}

impl MetricFailure {
    /// The sentence the controller words this failure in, naming the resource it
    /// could not compute a utilisation for.
    #[must_use]
    fn message(&self, resource: &str) -> String {
        match self {
            // The sentence the controller words a resource metric whose API answered
            // no such resource in: the aggregated group is discoverable, and the
            // collection under it is what a cluster running no metrics server holds
            // none of ([`super::kubernetes_metrics`]).
            Self::NoMetricsApi => format!(
                "failed to get {resource} utilization: unable to get metrics for resource \
                 {resource}: unable to fetch metrics from resource metrics API: the server \
                 could not find the requested resource (get pods.metrics.k8s.io)"
            ),
            Self::NoPods => format!(
                "failed to get {resource} utilization: did not receive metrics for any ready pods"
            ),
            Self::MissingRequest { container, pod } => format!(
                "failed to get {resource} utilization: missing request for {resource} in \
                 container {container} of Pod {pod}"
            ),
        }
    }
}

/// One metric source MEASURED: what the cluster read off the target's pods, the
/// figure the target value is compared with, and that target value.
///
/// The figure and the target value are in the same units — a percentage of the
/// request for a `Utilization` target, and thousandths of the resource's unit for an
/// `AverageValue` one — because the algorithm divides one by the other.
#[derive(Debug)]
struct MeasuredMetric {
    taken: MeasuredResource,
    measured: i128,
    wanted: i128,
}

impl ClusterObjects {
    /// `POST /apis/autoscaling/v2/namespaces/{namespace}/horizontalpodautoscalers`:
    /// create the autoscaler the manifest names.
    ///
    /// The object is answered with no decision taken on it yet: the controller's
    /// first sync of it is owed [`AUTOSCALER_SYNC_PERIOD`] after the create, exactly
    /// as every other clock-owed move of this service is, so the status a client
    /// reads is one the controller really decided rather than one the create
    /// invented.
    pub fn create_autoscaler(
        &mut self,
        namespace: &str,
        manifest: &::serde_json::Value,
        now: SystemTime,
    ) -> Result<::serde_json::Value, ApiRefusal> {
        let name = manifest_name(manifest, HORIZONTAL_POD_AUTOSCALER_KIND)?;
        self.namespace(namespace)?;
        let spec = admitted_autoscaler_spec(&name, manifest)?;
        let metadata =
            ObjectMetadata::from_manifest(HORIZONTAL_POD_AUTOSCALER_KIND, &name, manifest)?;
        self.admit_into_quotas(
            namespace,
            HORIZONTAL_POD_AUTOSCALERS_RESOURCE,
            Some(AUTOSCALING_API_GROUP),
            &name,
            &object_usage(HORIZONTAL_POD_AUTOSCALERS_RESOURCE, AUTOSCALING_API_GROUP),
        )?;
        let resource_version = self.versions.next();
        let held =
            self.namespace_for_create(namespace, HORIZONTAL_POD_AUTOSCALERS_RESOURCE, &name)?;
        if held.autoscalers.contains_key(&name) {
            return Err(ApiRefusal::already_exists(
                HORIZONTAL_POD_AUTOSCALERS_RESOURCE,
                &name,
            ));
        }
        if held.autoscalers.len() >= MAX_AUTOSCALERS_PER_NAMESPACE {
            return Err(ApiRefusal::too_many(
                HORIZONTAL_POD_AUTOSCALERS_RESOURCE,
                MAX_AUTOSCALERS_PER_NAMESPACE,
            ));
        }
        held.autoscalers.insert(
            name.clone(),
            AutoscalerObject {
                uid: new_object_uid(),
                created_at: now,
                resource_version,
                metadata,
                spec,
                status: AutoscalerStatus::default(),
                next_sync_at: now + AUTOSCALER_SYNC_PERIOD,
                recommendations: Vec::new(),
            },
        );
        self.autoscaler_json(namespace, &name)
    }

    /// `PUT /apis/autoscaling/v2/namespaces/{namespace}/horizontalpodautoscalers/{name}`:
    /// replace the autoscaler's spec, which is how a client changes its bounds or
    /// the metrics it watches. The decision on the new spec is the controller's next
    /// sync, which the replacement makes due at once.
    ///
    /// A manifest carrying a `metadata.resourceVersion` asks for the write to be
    /// made only while the object still stands at that revision
    /// ([`super::kubernetes_resource_versions`]), so one carrying a revision it has
    /// moved on from is refused and nothing of the autoscaler changes.
    pub fn replace_autoscaler(
        &mut self,
        namespace: &str,
        name: &str,
        manifest: &::serde_json::Value,
        now: SystemTime,
    ) -> Result<::serde_json::Value, ApiRefusal> {
        let named = manifest_name(manifest, HORIZONTAL_POD_AUTOSCALER_KIND)?;
        if named != name {
            return Err(ApiRefusal::bad_request(format!(
                "the name of the object ({named}) does not match the name on the URL ({name})"
            )));
        }
        let spec = admitted_autoscaler_spec(name, manifest)?;
        let metadata =
            ObjectMetadata::from_manifest(HORIZONTAL_POD_AUTOSCALER_KIND, name, manifest)?;
        let resource_version = self.versions.next();
        let held = self
            .namespaces
            .get_mut(namespace)
            .ok_or_else(|| ApiRefusal::not_found("namespaces", namespace))?;
        let autoscaler = held
            .autoscalers
            .get_mut(name)
            .ok_or_else(|| {
                ApiRefusal::not_found_in(
                    HORIZONTAL_POD_AUTOSCALERS_RESOURCE,
                    Some(AUTOSCALING_API_GROUP),
                    name,
                )
            })?;
        admits_write(
            HORIZONTAL_POD_AUTOSCALERS_RESOURCE,
            Some(AUTOSCALING_API_GROUP),
            name,
            autoscaler.resource_version,
            manifest,
        )?;
        autoscaler.resource_version = resource_version;
        autoscaler.metadata = metadata;
        autoscaler.spec = spec;
        autoscaler.next_sync_at = now;
        self.autoscaler_json(namespace, name)
    }

    /// `GET /apis/autoscaling/v2/namespaces/{namespace}/horizontalpodautoscalers/{name}`.
    pub fn autoscaler_json(
        &self,
        namespace: &str,
        name: &str,
    ) -> Result<::serde_json::Value, ApiRefusal> {
        let autoscaler = self
            .namespace(namespace)?
            .autoscalers
            .get(name)
            .ok_or_else(|| {
                ApiRefusal::not_found_in(
                    HORIZONTAL_POD_AUTOSCALERS_RESOURCE,
                    Some(AUTOSCALING_API_GROUP),
                    name,
                )
            })?;
        Ok(::serde_json::json!({
            "kind": HORIZONTAL_POD_AUTOSCALER_KIND,
            "apiVersion": AUTOSCALING_API_VERSION,
            "metadata": autoscaler.metadata.render(
                name,
                Some(namespace),
                &autoscaler.uid,
                autoscaler.created_at,
                autoscaler.resource_version,
            ),
            "spec": autoscaler.spec,
            "status": status_json(&autoscaler.status),
        }))
    }

    /// `GET /apis/autoscaling/v2/namespaces/{namespace}/horizontalpodautoscalers`:
    /// the namespace's autoscalers, as the `HorizontalPodAutoscalerList` a client
    /// reads — one chunk of it ([`super::kubernetes_lists`]).
    pub fn autoscaler_list_json(
        &self,
        namespace: &str,
        request: &ListRequest,
    ) -> Result<::serde_json::Value, ApiRefusal> {
        let names: Vec<String> = self
            .namespace(namespace)?
            .autoscalers
            .keys()
            .cloned()
            .collect();
        Ok(listed(
            HORIZONTAL_POD_AUTOSCALER_LIST_KIND,
            &names,
            request,
            |name| self.autoscaler_json(namespace, name).ok(),
        ))
    }

    /// `DELETE /apis/autoscaling/v2/namespaces/{namespace}/horizontalpodautoscalers/{name}`:
    /// give the autoscaler up. The workload it scaled keeps the replica count it
    /// stands at: an autoscaler that is gone decides nothing from then on.
    pub fn delete_autoscaler(
        &mut self,
        namespace: &str,
        name: &str,
    ) -> Result<::serde_json::Value, ApiRefusal> {
        let held = self
            .namespaces
            .get_mut(namespace)
            .ok_or_else(|| ApiRefusal::not_found("namespaces", namespace))?;
        held.autoscalers
            .remove(name)
            .ok_or_else(|| {
                ApiRefusal::not_found_in(
                    HORIZONTAL_POD_AUTOSCALERS_RESOURCE,
                    Some(AUTOSCALING_API_GROUP),
                    name,
                )
            })?;
        Ok(deleted_status_json(
            HORIZONTAL_POD_AUTOSCALERS_RESOURCE,
            name,
            Some(AUTOSCALING_API_GROUP),
        ))
    }

    /// Take every sync of this cluster's autoscaler controller the clock already
    /// owes: decide each autoscaler whose next sync has fallen due, write the
    /// replica count it chose to the workload it scales, and record what it decided.
    ///
    /// This is controller work the cluster owes continuously rather than a write a
    /// request makes — the decision was owed at the stored instant whether or not
    /// anybody called — so it runs before any object of the cluster is reported and
    /// leaves every caller reading the same cluster. The pods the chosen count needs
    /// are created by the convergence that runs after it
    /// ([`ClusterObjects::reconcile_workloads`]), like every other workload's.
    ///
    /// `metrics_api` is whether this cluster SERVES the metrics API the controller
    /// reads a resource metric from ([`super::kubernetes_metrics`]): a cluster that
    /// serves none is one no resource metric can be got on at all, which is the state
    /// the controller reports and leaves the target's count alone in.
    pub fn reconcile_autoscalers(&mut self, now: SystemTime, metrics_api: bool) {
        let due: Vec<(String, String, SystemTime)> = self
            .namespaces
            .iter()
            .flat_map(|(namespace, held)| {
                held.autoscalers
                    .iter()
                    .filter(|(_, autoscaler)| autoscaler.next_sync_at <= now)
                    .map(move |(name, autoscaler)| {
                        (namespace.clone(), name.clone(), autoscaler.next_sync_at)
                    })
            })
            .collect();
        for (namespace, name, due_at) in due {
            self.sync_autoscaler(&namespace, &name, due_at, now, metrics_api);
        }
    }

    /// ONE sync of ONE autoscaler, as of the instant `due_at` it was owed at.
    fn sync_autoscaler(
        &mut self,
        namespace: &str,
        name: &str,
        due_at: SystemTime,
        now: SystemTime,
        metrics_api: bool,
    ) {
        let Some(spec) = self
            .namespaces
            .get(namespace)
            .and_then(|held| held.autoscalers.get(name))
            .map(|autoscaler| autoscaler.spec.clone())
        else {
            return;
        };
        let verdict = self.decide_autoscaler(namespace, &spec, due_at, metrics_api);
        // The count the decision chose, written to the workload it scales exactly as
        // a client writing that workload's `spec.replicas` would — and written ONLY
        // where it differs from the count that spec already states, which is what such
        // a write would change. The count the controller OBSERVED is what the status
        // reports ([`AutoscalerVerdict::current_replicas`]) and is not what decides
        // whether the target is written: a target running fewer pods than it asked for
        // is a target nothing is owed a write for, so polling the cluster leaves its
        // revision, its generation and the autoscaler's last-scale time exactly where
        // they stood.
        let stated = verdict.target.as_ref().and_then(|(resource, target)| {
            self.stated_replica_count(namespace, *resource, target)
        });
        // What the controller ACTS ON: the recommendation held against the ones inside
        // the stabilization windows, which is what keeps a scale IN from being taken on
        // the first measurement that asks for it. A target the controller could not
        // reach is recommended nothing, so nothing is recorded for it either.
        let verdict = match verdict.target.is_some() {
            false => verdict,
            true => {
                let windows = stabilization_windows(&spec);
                let running = stated.unwrap_or(verdict.current_replicas);
                let Some(autoscaler) = self
                    .namespaces
                    .get_mut(namespace)
                    .and_then(|held| held.autoscalers.get_mut(name))
                else {
                    return;
                };
                let (acted_on, stabilized) =
                    autoscaler.recommend(verdict.desired_replicas, running, windows, due_at);
                AutoscalerVerdict {
                    desired_replicas: acted_on,
                    stabilized,
                    ..verdict
                }
            }
        };
        let scaled = match verdict.target.as_ref() {
            Some((resource, target)) if stated != Some(verdict.desired_replicas) => {
                self.scale_workload(*resource, namespace, target, verdict.desired_replicas, due_at)
            }
            _ => false,
        };
        let conditions = decided_conditions(&verdict, due_at);
        let Some(autoscaler) = self
            .namespaces
            .get_mut(namespace)
            .and_then(|held| held.autoscalers.get_mut(name))
        else {
            return;
        };
        // A condition that still says what it said keeps the instant it last
        // changed, which is what `lastTransitionTime` is.
        let conditions = conditions
            .into_iter()
            .map(|decided| {
                let held = autoscaler
                    .status
                    .conditions
                    .iter()
                    .find(|held| held.condition == decided.condition);
                match held {
                    Some(held) if held.holds == decided.holds && held.reason == decided.reason => {
                        AutoscalerCondition {
                            since: held.since,
                            ..decided
                        }
                    }
                    _ => decided,
                }
            })
            .collect();
        autoscaler.status = AutoscalerStatus {
            observed_at: Some(due_at),
            current_replicas: verdict.current_replicas,
            desired_replicas: verdict.desired_replicas,
            measured: verdict.measured,
            conditions,
            last_scale_at: match scaled {
                true => Some(due_at),
                false => autoscaler.status.last_scale_at,
            },
        };
        // The next sync is owed a period after THIS instant, so a cluster nobody
        // called on for a while is decided once rather than once per call until the
        // clock catches up.
        autoscaler.next_sync_at = now + AUTOSCALER_SYNC_PERIOD;
    }

    /// Write `replicas` to the workload `name` of `namespace`, as the autoscaler
    /// scaling it does — answering whether the workload really moved.
    ///
    /// The write is stamped with a revision of its own, because a client that reads
    /// the workload back is reading an object the cluster changed.
    fn scale_workload(
        &mut self,
        resource: WorkloadResource,
        namespace: &str,
        name: &str,
        replicas: u64,
        at: SystemTime,
    ) -> bool {
        let resource_version = self.versions.next();
        let Some(workload) = self
            .namespaces
            .get_mut(namespace)
            .and_then(|held| held.workloads.get_mut(&(resource, name.to_string())))
        else {
            return false;
        };
        workload.set_replicas(replicas);
        workload.resource_version = resource_version;
        // The count this sync chose is applied as of the instant the sync was owed, so
        // a replica it adds is owed its start from there
        // ([`super::kubernetes_workloads::WorkloadObject::applied_at`]).
        workload.applied_at = at;
        // The count is part of the workload's spec, so a scale the autoscaler took is
        // a new generation of its desired state
        // ([`super::kubernetes_workloads::WorkloadObject::generation`]).
        workload.generation = workload.generation.saturating_add(1);
        true
    }

    /// Decide ONE autoscaler: the count the published algorithm chooses for the
    /// target it names, and what the cluster measured to choose it.
    ///
    /// `measured_at` is the instant the measurement is taken as of, which is the instant
    /// the sync was OWED rather than the instant of the call that noticed it: the usage a
    /// container is measured to have is the work the cluster observed inside the window
    /// ending there ([`super::kubernetes_container_usage`]), so two callers that find the
    /// same sync due read the same decision.
    fn decide_autoscaler(
        &self,
        namespace: &str,
        spec: &::serde_json::Value,
        measured_at: SystemTime,
        metrics_api: bool,
    ) -> AutoscalerVerdict {
        let minimum = spec
            .get("minReplicas")
            .and_then(::serde_json::Value::as_u64)
            .unwrap_or(DEFAULT_MIN_REPLICAS);
        let maximum = spec
            .get("maxReplicas")
            .and_then(::serde_json::Value::as_u64)
            .unwrap_or(minimum)
            .max(minimum);
        let kind = spec
            .get("scaleTargetRef")
            .and_then(|target| target.get("kind"))
            .and_then(::serde_json::Value::as_str)
            .unwrap_or_default();
        let target_name = spec
            .get("scaleTargetRef")
            .and_then(|target| target.get("name"))
            .and_then(::serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string();
        let resource = scalable_resource(kind);
        let held = resource.filter(|resource| {
            self.namespaces
                .get(namespace)
                .is_some_and(|held| held.workloads.contains_key(&(*resource, target_name.clone())))
        });
        // The target's CURRENT scale, which every decision starts from. A target
        // this cluster cannot reach is reported rather than scaled.
        let Some(resource) = held else {
            let detail = match resource {
                Some(resource) => format!(
                    "{} \"{target_name}\" not found",
                    super::kubernetes_objects::qualified_resource(
                        &format!("{}/scale", resource.resource()),
                        Some(super::kubernetes_workloads::APPS_API_GROUP)
                    )
                ),
                None => format!("no matches for kind \"{kind}\" in group \"apps\""),
            };
            return AutoscalerVerdict {
                target: None,
                current_replicas: 0,
                desired_replicas: 0,
                measured: Vec::new(),
                scale_failure: Some(format!(
                    "the HPA controller was unable to get the target's current scale: {detail}"
                )),
                metric_failure: None,
                limited: None,
                stabilized: None,
            };
        };
        // The count the controller READ OFF the target: the replicas the workload is
        // RUNNING ([`super::kubernetes_workloads::ClusterObjects::running_replica_count`],
        // the same reading `Scale$status.replicas` reports) rather than the count its spec
        // asks for — a workload whose replicas the namespace could not all take runs fewer
        // than it asked for, and what the autoscaler observes is what it runs.
        //
        // Never MORE than the count the target states, though: the replicas this autoscaler
        // manages are the ones the target asks for, so a pod a rollout runs beyond that
        // count — the surge replica of the revision being replaced
        // ([`super::kubernetes_deployment_rollout`]) — is not one of them, and a decision
        // taken while a rollout surges is taken over the count the target was asked to run.
        let stated = self
            .stated_replica_count(namespace, resource, &target_name)
            .unwrap_or(minimum);
        let current = u64::try_from(self.running_replica_count(namespace, resource, &target_name))
            .unwrap_or(minimum)
            .min(stated);
        // What the cluster measured of each metric the object states, and the count
        // each of them recommends.
        let mut measured: Vec<MeasuredResource> = Vec::new();
        let mut recommended: Option<u64> = None;
        let mut failure: Option<(&'static str, String)> = None;
        for metric in spec
            .get("metrics")
            .and_then(::serde_json::Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
        {
            match self.measured_metric(
                namespace,
                resource,
                &target_name,
                metric,
                measured_at,
                metrics_api,
            ) {
                Some(Ok(metric)) => {
                    let proposal = scaled_count(current, metric.measured, metric.wanted);
                    recommended = Some(recommended.unwrap_or(0).max(proposal));
                    measured.push(metric.taken);
                }
                Some(Err(stated)) => failure = failure.or(Some(stated)),
                None => {}
            }
        }
        // An autoscaler that measured nothing keeps the count the target runs: the
        // controller does not scale on a metric it could not get, and the bounds the
        // object states are still enforced.
        let desired = recommended.unwrap_or(current).clamp(minimum, maximum);
        let limited = match (desired, recommended.unwrap_or(current)) {
            (desired, wanted) if wanted < desired => Some(REASON_TOO_FEW_REPLICAS),
            (desired, wanted) if wanted > desired => Some(REASON_TOO_MANY_REPLICAS),
            _ => None,
        };
        AutoscalerVerdict {
            target: Some((resource, target_name)),
            current_replicas: current,
            desired_replicas: desired,
            measured,
            scale_failure: None,
            metric_failure: match recommended {
                Some(_) => None,
                None => failure.or_else(|| {
                    spec.get("metrics")
                        .and_then(::serde_json::Value::as_array)
                        .is_none_or(Vec::is_empty)
                        .then(|| {
                            (
                                REASON_FAILED_GET_RESOURCE_METRIC,
                                "the HPA was unable to compute the replica count: no metric \
                                 source was stated"
                                    .to_string(),
                            )
                        })
                }),
            },
            limited,
            stabilized: None,
        }
    }

    /// What ONE metric source of an autoscaler measures over the pods of its target
    /// — `None` for a source stated in a shape this cluster reads no metric out of,
    /// and the reason and sentence the controller words a measurement it could not
    /// take in.
    fn measured_metric(
        &self,
        namespace: &str,
        resource: WorkloadResource,
        target_name: &str,
        metric: &::serde_json::Value,
        measured_at: SystemTime,
        metrics_api: bool,
    ) -> Option<Result<MeasuredMetric, (&'static str, String)>> {
        let kind = metric
            .get("type")
            .and_then(::serde_json::Value::as_str)
            .unwrap_or_default();
        if kind != RESOURCE_METRIC_TYPE {
            // A source of a kind this cluster serves no metrics API for is reported
            // as one the controller could not get, under the reason it words that
            // kind with.
            let reason = match kind {
                "Pods" => REASON_FAILED_GET_PODS_METRIC,
                "Object" => REASON_FAILED_GET_OBJECT_METRIC,
                "External" => REASON_FAILED_GET_EXTERNAL_METRIC,
                "ContainerResource" => REASON_FAILED_GET_CONTAINER_METRIC,
                _ => REASON_FAILED_GET_RESOURCE_METRIC,
            };
            return Some(Err((
                reason,
                format!(
                    "the HPA was unable to compute the replica count: no source for the \
                     {kind} metric is served by this cluster"
                ),
            )));
        }
        let source = metric.get("resource")?;
        let measured_resource = source.get("name").and_then(::serde_json::Value::as_str)?;
        let target = source.get("target")?;
        // WHERE the controller reads a resource metric: the metrics API, which this
        // cluster serves only while the add-on that serves it runs
        // ([`super::kubernetes_metrics`]). A cluster serving none answers that API's
        // collections with no such resource, so the controller gets no metric for any
        // pod of the target — the same answer a client reading those collections is
        // given, rather than a figure only the controller can see.
        if !metrics_api {
            return Some(Err((
                REASON_FAILED_GET_RESOURCE_METRIC,
                format!(
                    "the HPA was unable to compute the replica count: {}",
                    MetricFailure::NoMetricsApi.message(measured_resource)
                ),
            )));
        }
        let taken = match self.measured_resource(
            namespace,
            resource,
            target_name,
            measured_resource,
            measured_at,
        ) {
                Ok(taken) => taken,
                Err(failure) => {
                    return Some(Err((
                        REASON_FAILED_GET_RESOURCE_METRIC,
                        format!(
                            "the HPA was unable to compute the replica count: {}",
                            failure.message(measured_resource)
                        ),
                    )));
                }
            };
        // Which figure of the measurement the target is compared with: the share of
        // the request for a `Utilization` target, and the usage one pod averages for
        // an `AverageValue` one.
        let (measured, wanted) = match target
            .get("type")
            .and_then(::serde_json::Value::as_str)
            .unwrap_or_default()
        {
            TARGET_TYPE_UTILIZATION => (
                i128::from(taken.average_utilization),
                i128::from(
                    target
                        .get("averageUtilization")
                        .and_then(::serde_json::Value::as_i64)?,
                ),
            ),
            TARGET_TYPE_AVERAGE_VALUE => (
                taken.average_usage.milli_units(),
                target
                    .get("averageValue")
                    .and_then(::serde_json::Value::as_str)
                    .and_then(Quantity::parse)?
                    .milli_units(),
            ),
            _ => return None,
        };
        Some(Ok(MeasuredMetric {
            taken,
            measured,
            wanted,
        }))
    }

    /// What the cluster measures of the resource `resource` across the pods the
    /// workload `name` of `namespace` runs: the usage one of its pods averages, and
    /// the share of its request that is.
    ///
    /// The usage of one pod is the ONE reading this cluster takes of each of its
    /// containers ([`super::kubernetes_container_usage`], which the metrics API reports
    /// too): the memory a running container occupies, and the CPU the work the cluster
    /// observed it do amounts to — nothing for a pod whose containers have not been
    /// started or have terminated.
    fn measured_resource(
        &self,
        namespace: &str,
        workload: WorkloadResource,
        name: &str,
        resource: &str,
        measured_at: SystemTime,
    ) -> Result<MeasuredResource, MetricFailure> {
        let pods = self.workload_pod_names(namespace, workload, name);
        let held = self
            .namespaces
            .get(namespace)
            .ok_or(MetricFailure::NoPods)?;
        let mut usage = Quantity::ZERO;
        let mut requested = Quantity::ZERO;
        let mut counted = 0usize;
        for pod_name in pods {
            let Some(pod) = held.pods.get(&pod_name) else {
                continue;
            };
            let (held_usage, held_request) =
                pod_resource_usage(pod, &pod_name, resource, measured_at)?;
            usage = usage.sum(&held_usage);
            requested = requested.sum(&held_request);
            counted = counted.saturating_add(1);
        }
        if counted == 0 {
            return Err(MetricFailure::NoPods);
        }
        Ok(MeasuredResource {
            resource: resource.to_string(),
            average_usage: usage.averaged(counted),
            average_utilization: usage.percentage_of(&requested).unwrap_or_default(),
        })
    }
}

/// What one pod USES of `resource` at `measured_at`, and what it asked for: the ONE
/// reading of each of its containers ([`super::kubernetes_container_usage`]) beside the
/// request each of them declared.
///
/// A container that declares no request for the resource has no utilisation to
/// compute at all, which is the failure the controller reports.
fn pod_resource_usage(
    pod: &PodObject,
    pod_name: &str,
    resource: &str,
    measured_at: SystemTime,
) -> Result<(Quantity, Quantity), MetricFailure> {
    let mut usage = Quantity::ZERO;
    let mut requested = Quantity::ZERO;
    for (index, container) in pod
        .spec
        .get("containers")
        .and_then(::serde_json::Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .enumerate()
    {
        let request = container
            .get("resources")
            .and_then(|resources| resources.get("requests"))
            .and_then(|requests| requests.get(resource))
            .and_then(::serde_json::Value::as_str)
            .and_then(Quantity::parse)
            // A request of none, and one below none, reserve nothing: there is no
            // share of them to compute a utilisation as.
            .filter(|request| request.milli_units() > 0);
        let Some(request) = request else {
            // The container as the pod names it, and its position in the list for one
            // the manifest left unnamed.
            let container = container
                .get("name")
                .and_then(::serde_json::Value::as_str)
                .filter(|name| !name.is_empty())
                .map_or_else(|| index.to_string(), str::to_string);
            return Err(MetricFailure::MissingRequest {
                container,
                pod: pod_name.to_string(),
            });
        };
        requested = requested.sum(&request);
        usage = usage.sum(&super::kubernetes_container_usage::container_usage(
            pod,
            container,
            resource,
            measured_at,
        ));
    }
    Ok((usage, requested))
}

/// The count the published algorithm chooses: "desiredReplicas = ceil[
/// currentReplicas * ( currentMetricValue / desiredMetricValue )]".
///
/// A measurement sufficiently close to the target asks for no move at all
/// ([`SCALING_TOLERANCE_PERCENT`]), and a target value of none chooses the count the
/// target already runs, since nothing can be divided by it — which is also what keeps
/// the division total.
#[must_use]
fn scaled_count(current: u64, measured: i128, wanted: i128) -> u64 {
    if wanted <= 0 {
        return current;
    }
    let measured = measured.max(0);
    // Within the tolerance of the target, no move is asked for: the ratio is within
    // `SCALING_TOLERANCE_PERCENT` hundredths of one.
    if measured
        .saturating_sub(wanted)
        .saturating_abs()
        .saturating_mul(100)
        <= wanted.saturating_mul(SCALING_TOLERANCE_PERCENT)
    {
        return current;
    }
    let scaled = measured
        .saturating_mul(i128::from(current))
        .saturating_add(wanted.saturating_sub(1))
        .checked_div(wanted);
    scaled
        .and_then(|scaled| u64::try_from(scaled).ok())
        .unwrap_or(current)
}

/// The conditions one decision reports, in the order `HorizontalPodAutoscalerStatus`
/// carries them.
fn decided_conditions(verdict: &AutoscalerVerdict, at: SystemTime) -> Vec<AutoscalerCondition> {
    let mut conditions = Vec::new();
    match verdict.scale_failure.as_ref() {
        Some(failure) => {
            conditions.push(AutoscalerCondition {
                condition: CONDITION_ABLE_TO_SCALE,
                holds: false,
                reason: REASON_FAILED_GET_SCALE,
                message: failure.clone(),
                since: at,
            });
            return conditions;
        }
        None if verdict.desired_replicas == verdict.current_replicas
            || verdict.stabilized.is_some() =>
        {
            conditions.push(AutoscalerCondition {
                condition: CONDITION_ABLE_TO_SCALE,
                holds: true,
                // A move the stabilization window held back is what the controller
                // reports about its own ability to scale: the count it acted on is the
                // one the recommendations inside that window agree on, not the one this
                // measurement asked for.
                reason: verdict.stabilized.unwrap_or(REASON_READY_FOR_NEW_SCALE),
                message: match verdict.stabilized {
                    Some(REASON_SCALE_DOWN_STABILIZED) => {
                        "recent recommendations were higher than current one, applying the \
                         highest recent recommendation"
                            .to_string()
                    }
                    Some(_) => "recent recommendations were lower than current one, applying \
                                the lowest recent recommendation"
                        .to_string(),
                    None => "recommended size matches current size".to_string(),
                },
                since: at,
            });
        }
        None => conditions.push(AutoscalerCondition {
            condition: CONDITION_ABLE_TO_SCALE,
            holds: true,
            reason: REASON_SUCCEEDED_RESCALE,
            message: format!(
                "the HPA controller was able to update the target scale to {}",
                verdict.desired_replicas
            ),
            since: at,
        }),
    }
    match verdict.metric_failure.as_ref() {
        Some((reason, message)) => conditions.push(AutoscalerCondition {
            condition: CONDITION_SCALING_ACTIVE,
            holds: false,
            reason,
            message: message.clone(),
            since: at,
        }),
        None => conditions.push(AutoscalerCondition {
            condition: CONDITION_SCALING_ACTIVE,
            holds: true,
            reason: REASON_VALID_METRIC_FOUND,
            message: match verdict.measured.first() {
                Some(measured) => format!(
                    "the HPA was able to successfully calculate a replica count from {} \
                     resource utilization (percentage of request)",
                    measured.resource
                ),
                None => "the HPA was able to successfully calculate a replica count".to_string(),
            },
            since: at,
        }),
    }
    conditions.push(match verdict.limited {
        Some(REASON_TOO_FEW_REPLICAS) => AutoscalerCondition {
            condition: CONDITION_SCALING_LIMITED,
            holds: true,
            reason: REASON_TOO_FEW_REPLICAS,
            message: "the desired replica count is less than the minimum replica count"
                .to_string(),
            since: at,
        },
        Some(reason) => AutoscalerCondition {
            condition: CONDITION_SCALING_LIMITED,
            holds: true,
            reason,
            message: "the desired replica count is more than the maximum replica count"
                .to_string(),
            since: at,
        },
        None => AutoscalerCondition {
            condition: CONDITION_SCALING_LIMITED,
            holds: false,
            reason: REASON_DESIRED_WITHIN_RANGE,
            message: "the desired count is within the acceptable range".to_string(),
            since: at,
        },
    });
    conditions
}

/// One autoscaler's `status` as a client reads it: what the last decision chose,
/// what it measured, and the conditions it reported.
///
/// `currentReplicas` is "current number of replicas of pods managed by this
/// autoscaler, as last seen by the autoscaler", and the group version declares it
/// OPTIONAL while `desiredReplicas` is required — so a count of none is LEFT OUT of
/// the document, exactly as that member serialises, and the required one is reported
/// whatever it stands at. An autoscaler no decision has reached yet therefore reports
/// the required count alone and no conditions at all, which is what Kubernetes answers
/// a create with, and a client polling for the observed count waits for the controller
/// rather than reading a zero as one.
#[must_use]
fn status_json(status: &AutoscalerStatus) -> ::serde_json::Value {
    let mut rendered = ::serde_json::Map::new();
    // Omitted at none, which is the member's own serialisation and not a test of
    // whether a sync has run.
    if status.current_replicas > 0 {
        rendered.insert(
            "currentReplicas".to_string(),
            ::serde_json::json!(status.current_replicas),
        );
    }
    rendered.insert(
        "desiredReplicas".to_string(),
        ::serde_json::json!(status.desired_replicas),
    );
    if let Some(last_scale_at) = status.last_scale_at {
        rendered.insert(
            "lastScaleTime".to_string(),
            ::serde_json::json!(rfc3339_seconds(last_scale_at)),
        );
    }
    if !status.measured.is_empty() {
        rendered.insert(
            "currentMetrics".to_string(),
            ::serde_json::Value::Array(
                status
                    .measured
                    .iter()
                    .map(|measured| {
                        ::serde_json::json!({
                            "type": RESOURCE_METRIC_TYPE,
                            "resource": {
                                "name": measured.resource,
                                "current": {
                                    "averageUtilization": measured.average_utilization,
                                    "averageValue": measured.average_usage.rendered(),
                                },
                            },
                        })
                    })
                    .collect(),
            ),
        );
    }
    if !status.conditions.is_empty() {
        rendered.insert(
            "conditions".to_string(),
            ::serde_json::Value::Array(
                status
                    .conditions
                    .iter()
                    .map(AutoscalerCondition::to_json)
                    .collect(),
            ),
        );
    }
    ::serde_json::Value::Object(rendered)
}
