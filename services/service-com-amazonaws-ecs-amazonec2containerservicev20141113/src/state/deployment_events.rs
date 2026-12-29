// SPDX-License-Identifier: CC0-1.0

//! The EventBridge events this service publishes as a service DEPLOYMENT moves through its
//! rollout states.
//!
//! # The rule this module implements
//!
//! A service deployment is a state machine with three states
//! (`Deployment$rolloutState`: "When a service deployment is started, it begins in an
//! `IN_PROGRESS` state. When the service reaches a steady state, the deployment transitions
//! to a `COMPLETED` state. If the service fails to reach a steady state and circuit breaker
//! is turned on, the deployment transitions to a `FAILED` state"), and EVERY state it moves
//! into is published onto the account's default event bus ([`DEFAULT_EVENT_BUS`]) under the
//! `source` this service owns ([`EVENT_SOURCE`]) and the `detail-type` of a deployment's
//! state change ([`DEPLOYMENT_STATE_CHANGE_DETAIL_TYPE`]). The `detail` names the state the
//! rollout moved into in `eventName`, how serious that state is in `eventType`, the rollout
//! that moved in `deploymentId`, the instant it moved at in `updatedAt` and why it is in
//! that state in `reason`; the envelope's `resources` names the SERVICE the rollout belongs
//! to. A rule on that bus whose `EventPattern` matches then delivers it to the rule's
//! targets, so a client that reacts to a deployment through EventBridge — alerting on a
//! rollout that failed, gating a pipeline on one that completed — observes the whole rollout
//! without calling Amazon ECS again.
//!
//! WHICH state publishes WHICH event is [`DEPLOYMENT_STATE_EVENTS`], keyed by the rollout
//! state the API itself reports for the deployment, so the event and `DescribeServices`
//! cannot disagree about where a rollout stands. Beside those three a deployment publishes one
//! further event, which is about a LIFECYCLE HOOK of the rollout rather than about the rollout
//! state the API reports: a hook that failed ([`DEPLOYMENT_HOOK_FAILED_EVENT`]).
//!
//! # How a transition becomes an event
//!
//! Nothing here decides WHEN a rollout moves: the pass that materialises the move queues the
//! event under the store's own lock
//! ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::record_deployment_state_change`]),
//! exactly as a service action is queued ([`super::service_action_events`]) — the call that
//! starts a rollout
//! ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::start_service_deployment`], the
//! one door every rollout of every service is recorded through), the clock pass that settles
//! one into its steady state and the deployment circuit breaker that fails one
//! ([`super::circuit_breaker`]). So a transition is published exactly once however it was
//! materialised, dated by the instant it fell due rather than by whoever happened to call.
//! The queue it feeds is bounded ([`MAX_PENDING_DEPLOYMENT_EVENTS`], oldest dropped first)
//! because every transition appends to it.
//!
//! The queue is drained with no lock held, by the same clock pump that publishes a task's
//! moves ([`super::task_events::drive_task_clock`]) and through the same in-process hop, so
//! this crate names no other service's crate and a deployment transition reaches a rule's
//! targets with no further Amazon ECS call. Publication is best effort — an emulator with no
//! EventBridge mounted has nowhere to publish — so a failure is logged and the operation's
//! own answer stands.

use super::*;

/// The `detail-type` of the event published when a service DEPLOYMENT changes state.
pub const DEPLOYMENT_STATE_CHANGE_DETAIL_TYPE: &str = "ECS Deployment State Change";

/// The `detail-type` of the event published when one DEPLOYMENT LIFECYCLE HOOK of a rollout
/// moves into a status.
///
/// A family of its own, beside the rollout's own state changes: what a hook event reports is
/// the HOOK's status rather than the `DeploymentRolloutState` the API reports for the
/// deployment, and a client that drives its release off its validation hooks subscribes to
/// exactly this family.
pub const DEPLOYMENT_HOOK_DETAIL_TYPE: &str = "ECS Hook State Change";

/// The `eventType` of a deployment transition that reports progress — the same severity the
/// scheduler's own actions are reported under ([`SERVICE_ACTION_INFO`]).
pub const DEPLOYMENT_EVENT_INFO: &str = SERVICE_ACTION_INFO;

/// The `eventType` of a deployment transition that reports a FAILURE: the state a rollout
/// reaches instead of the steady state it was rolling out is an error for the client
/// watching it, not progress.
pub const DEPLOYMENT_EVENT_ERROR: &str = "ERROR";

/// The `eventName` of the transition a rollout makes when it STARTS, which is the state
/// `Deployment$rolloutState` reports as [`ROLLOUT_IN_PROGRESS`].
pub const SERVICE_DEPLOYMENT_IN_PROGRESS_EVENT: &str = "SERVICE_DEPLOYMENT_IN_PROGRESS";

/// The `eventName` of the transition a rollout makes when the service reaches the steady
/// state it was rolling out ([`ROLLOUT_COMPLETED`]).
pub const SERVICE_DEPLOYMENT_COMPLETED_EVENT: &str = "SERVICE_DEPLOYMENT_COMPLETED";

/// The `eventName` of the transition a rollout makes when it will never reach that steady
/// state ([`ROLLOUT_FAILED`]).
pub const SERVICE_DEPLOYMENT_FAILED_EVENT: &str = "SERVICE_DEPLOYMENT_FAILED";

/// The `eventName` prefix of every DEPLOYMENT LIFECYCLE HOOK event: the hook's own
/// `DeploymentLifecycleHookStatus` behind it is the whole name, so a hook waiting for an
/// action is published as `HOOK_AWAITING_ACTION`, one that failed as `HOOK_FAILED`, and so on
/// for every member of that enum.
///
/// A hook's move is a move of the DEPLOYMENT that is not one of the rollout states the API
/// reports: a rollout standing at a hook has reached none of the three
/// `DeploymentRolloutState` members, so the event is named for the HOOK and carries the
/// hook's own id. It is what a client gating a release on its validation hooks watches for —
/// which hook is waiting for it, and what became of each one — since no rollout-state event
/// reports any of it.
///
/// What is published is a hook's OWN move: the rollout reaching it, the action a caller took
/// on it, the status its function reported, the timeout the clock took. A hook taken off by
/// the END THE ROLLOUT CAME TO — one a stop, a rollback or a replacing deployment leaves
/// `FAILED` because its wait can never complete — reached no verdict of its own, and the end
/// that cancelled it is announced by the rollout's own event
/// ([`DEPLOYMENT_STATE_EVENTS`]) rather than once per hook it took away.
pub const DEPLOYMENT_HOOK_EVENT_PREFIX: &str = "HOOK_";

/// The member of a hook event's `detail` naming the hook the event is about, spelled as
/// `DeploymentLifecycleHookDetail$hookId` spells it — the id `ContinueServiceDeployment` acts
/// on, so a client that reads the event can act on the hook without calling Amazon ECS.
pub const HOOK_EVENT_HOOK_ID: &str = "hookId";

/// The member naming the `ServiceDeploymentLifecycleStage` the rollout stands at while the
/// hook the event is about holds it there.
pub const HOOK_EVENT_LIFECYCLE_STAGE: &str = "lifecycleStage";

/// The member naming the SERVICE DEPLOYMENT the hook belongs to — the ARN
/// `ContinueServiceDeployment` and `DescribeServiceDeployments` address that rollout by, which
/// is the other half of what a client reading the event needs to act on the hook. The hook's
/// own invocation event carries the same member for the same reason
/// ([`super::lifecycle_hook_runs`]).
pub const HOOK_EVENT_SERVICE_DEPLOYMENT_ARN: &str = "serviceDeploymentArn";

/// The member naming the SERVICE the hook's deployment belongs to — the ARN
/// `DescribeServices` addresses it by, and the one a client scopes its hook rule to when it
/// watches the releases of one service rather than of a whole cluster. The hook's own
/// invocation event carries the same member for the same reason
/// ([`super::lifecycle_hook_runs`]).
pub const HOOK_EVENT_SERVICE_ARN: &str = "serviceArn";

/// The member naming the CLUSTER the service being deployed runs in — the member every event
/// this service publishes about a service carries
/// ([`super::service_action_events`]), so a rule scoped to the cluster a client owns selects
/// its hooks too.
pub const HOOK_EVENT_CLUSTER_ARN: &str = "clusterArn";

/// The member naming WHAT KIND of hook moved: its
/// `DeploymentLifecycleHookTargetType` ([`LIFECYCLE_HOOK_TARGET_PAUSE`] or
/// [`LIFECYCLE_HOOK_TARGET_LAMBDA`]), which is what tells a hook a caller has to act on from
/// one that runs a function of its own — the same distinction the hook id's own type segment
/// carries ([`LIFECYCLE_HOOK_ID_FORMAT`]).
pub const HOOK_EVENT_HOOK_TYPE: &str = "hookType";

/// WHICH hook one hook event is about: the hook, what kind of hook it is, the stage it holds
/// the rollout at, and the rollout it belongs to.
#[derive(Debug, Clone, Copy)]
struct HookEventSubject<'held> {
    hook_id: &'held str,
    hook_type: &'held str,
    stage: &'held str,
    deployment_arn: &'held str,
    cluster_arn: &'held str,
}

/// ONE move of one lifecycle hook, as the pass that WROTE that move saw it: which hook moved,
/// what kind of hook it is, the stage it was configured at, the
/// `DeploymentLifecycleHookStatus` it moved into, and why.
#[derive(Debug, Clone, Copy)]
pub(super) struct LifecycleHookMove<'held> {
    pub(super) hook_id: &'held str,
    pub(super) hook_type: &'held str,
    pub(super) stage: &'held str,
    pub(super) status: &'held str,
    pub(super) reason: &'held str,
}

/// The `(eventName, eventType)` the lifecycle-hook status `status` is published as: the
/// status behind [`DEPLOYMENT_HOOK_EVENT_PREFIX`], with the severity the status carries — a
/// hook that FAILED or TIMED OUT is an error for the client watching the release, and every
/// other status is progress.
#[must_use]
pub fn deployment_hook_event(status: &str) -> (String, &'static str) {
    let event_type = if status == LIFECYCLE_HOOK_FAILED || status == LIFECYCLE_HOOK_TIMED_OUT {
        DEPLOYMENT_EVENT_ERROR
    } else {
        DEPLOYMENT_EVENT_INFO
    };
    (format!("{DEPLOYMENT_HOOK_EVENT_PREFIX}{status}"), event_type)
}

/// Which event each rollout state is published as: the `eventName` of the transition INTO
/// that state and the `eventType` that goes with it, as the Amazon ECS Developer Guide's
/// service deployment state change events record the pair.
///
/// Keyed by the rollout state the API reports ([`ROLLOUT_IN_PROGRESS`],
/// [`ROLLOUT_COMPLETED`], [`ROLLOUT_FAILED`] — every member of `DeploymentRolloutState`), so
/// a pass that materialises a transition names the state it moved the rollout to and the
/// event it publishes follows from that, rather than each pass choosing a name of its own.
pub const DEPLOYMENT_STATE_EVENTS: [(&str, &str, &str); 3] = [
    (
        ROLLOUT_IN_PROGRESS,
        SERVICE_DEPLOYMENT_IN_PROGRESS_EVENT,
        DEPLOYMENT_EVENT_INFO,
    ),
    (
        ROLLOUT_COMPLETED,
        SERVICE_DEPLOYMENT_COMPLETED_EVENT,
        DEPLOYMENT_EVENT_INFO,
    ),
    (
        ROLLOUT_FAILED,
        SERVICE_DEPLOYMENT_FAILED_EVENT,
        DEPLOYMENT_EVENT_ERROR,
    ),
];

/// The `(eventName, eventType)` the rollout state `rollout_state` is published as, or `None`
/// for a state this service publishes no deployment event for.
#[must_use]
pub fn deployment_state_event(rollout_state: &str) -> Option<(&'static str, &'static str)> {
    DEPLOYMENT_STATE_EVENTS
        .iter()
        .find(|(state, _, _)| *state == rollout_state)
        .map(|(_, event_name, event_type)| (*event_name, *event_type))
}

/// How many deployment transitions the queue holds at once.
///
/// This module's OWN ceiling, not an AWS quota, for the reason the task queue has one
/// ([`super::task_events::MAX_PENDING_EVENTS`]): the queue lives in memory and every
/// transition appends to it. The oldest transition is dropped first, so the moves the live
/// rollouts just made are the ones that survive. It is far above what a realistic burst
/// produces — a rollout contributes two transitions, its start and its end.
pub const MAX_PENDING_DEPLOYMENT_EVENTS: usize = 1_000;

/// One deployment state change waiting to be published, rendered against the records as they
/// stood when the rollout moved.
#[derive(Debug, Clone)]
pub struct DeploymentStateChange {
    /// Every resource the event is ABOUT, as the envelope's `resources` carries them: the
    /// SERVICE the rollout belongs to, and — for a LIFECYCLE HOOK's own move — the SERVICE
    /// DEPLOYMENT that hook belongs to, so a rule scoped to either of them delivers it.
    pub resources: Vec<String>,
    /// The `detail-type` this change is published under: the rollout's own
    /// ([`DEPLOYMENT_STATE_CHANGE_DETAIL_TYPE`]), or the one a LIFECYCLE HOOK's move carries
    /// ([`DEPLOYMENT_HOOK_DETAIL_TYPE`]).
    pub detail_type: &'static str,
    /// WHEN the rollout moved — the instant the transition fell due at, not the instant some
    /// later call materialised or published it.
    pub at: SystemTime,
    /// The rendered `detail`: the transition, as Amazon ECS reports it.
    pub detail: ::serde_json::Value,
}

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// Queue the transition of the rollout `deployment_id` of the service `service_arn` INTO
    /// `rollout_state`, which fell due at `at` for the reason `reason`.
    ///
    /// Called by the pass that MATERIALISES the transition, under the store's own lock, so
    /// the event is queued exactly where the rollout moved and no second comparison has to
    /// guess at it. A state this service publishes no event for is not queued: the
    /// `eventName` and `eventType` of an event are the state's own
    /// ([`DEPLOYMENT_STATE_EVENTS`]), so a state that table does not carry would have to
    /// invent them.
    pub(super) fn record_deployment_state_change(
        &mut self,
        service_arn: &str,
        deployment_id: &str,
        rollout_state: &str,
        reason: &str,
        at: SystemTime,
    ) {
        let Some((event_name, event_type)) = deployment_state_event(rollout_state) else {
            ::tracing::warn!(
                "no event is published for the ECS deployment rollout state {rollout_state}, \
                 so the transition of {deployment_id} was not published to EventBridge"
            );
            return;
        };
        self.record_deployment_event(
            service_arn,
            deployment_id,
            DEPLOYMENT_STATE_CHANGE_DETAIL_TYPE,
            event_name,
            event_type,
            reason,
            None,
            at,
        );
    }

    /// Queue the event of ONE LIFECYCLE HOOK of the rollout `arn` records moving into a
    /// `DeploymentLifecycleHookStatus`, as `moved` states the move, at `at`.
    ///
    /// The `eventName` is the status' own ([`deployment_hook_event`]) and the `detail` names
    /// the hook and the stage it holds the rollout at, so a client watching the bus can tell
    /// WHICH hook moved — the one thing that matters at a stage carrying more than one.
    ///
    /// Called where the hook's status is WRITTEN, under the store's own lock, so the event is
    /// queued exactly once per move however it was reached: the rollout reaching the hook, the
    /// action a caller took on a paused one, the status a hook's function reported, or the
    /// timeout the clock took.
    pub(super) fn record_lifecycle_hook_event(
        &mut self,
        arn: &str,
        moved: LifecycleHookMove<'_>,
        at: SystemTime,
    ) {
        let Some(record) = self.service_deployments.get(arn) else {
            return;
        };
        let service_arn = record.service_arn.clone();
        let deployment_id = record.deployment_id.clone();
        let deployment_arn = record.arn.clone();
        let cluster_arn = record.cluster_arn.clone();
        let (event_name, event_type) = deployment_hook_event(moved.status);
        self.record_deployment_event(
            &service_arn,
            &deployment_id,
            DEPLOYMENT_HOOK_DETAIL_TYPE,
            &event_name,
            event_type,
            moved.reason,
            Some(HookEventSubject {
                hook_id: moved.hook_id,
                hook_type: moved.hook_type,
                // The stage the hook's own configuration put it at, as
                // `DeploymentLifecycleHook$lifecycleStages` named it: the event is about the
                // HOOK, so it names the stage the hook runs at rather than the
                // `ServiceDeploymentLifecycleStage` the deployment reports standing at
                // ([`reported_lifecycle_stage`], which is the API's own reading).
                stage: moved.stage,
                deployment_arn: &deployment_arn,
                cluster_arn: &cluster_arn,
            }),
            at,
        );
    }

    /// Queue ONE deployment event of the rollout `deployment_id` of the service `service_arn`:
    /// the `detail` every deployment event carries, with the hook members a hook event adds to
    /// it, rendered against the records as they stand now and behind the bound the queue
    /// holds.
    #[allow(clippy::too_many_arguments)]
    fn record_deployment_event(
        &mut self,
        service_arn: &str,
        deployment_id: &str,
        detail_type: &'static str,
        event_name: &str,
        event_type: &str,
        reason: &str,
        hook: Option<HookEventSubject<'_>>,
        at: SystemTime,
    ) {
        let mut detail = ::serde_json::Map::new();
        detail.insert(
            "eventType".to_string(),
            ::serde_json::Value::String(event_type.to_string()),
        );
        detail.insert(
            "eventName".to_string(),
            ::serde_json::Value::String(event_name.to_string()),
        );
        detail.insert(
            "deploymentId".to_string(),
            ::serde_json::Value::String(deployment_id.to_string()),
        );
        // The instant the rollout moved at, in the date-time text every AWS event body
        // carries an instant in — the same rendering a task's own event uses.
        if let Some(updated_at) = super::task_events::date_time_text(reported_instant(at)) {
            detail.insert(
                "updatedAt".to_string(),
                ::serde_json::Value::String(updated_at),
            );
        }
        // Why the rollout is in that state: the same sentence the API reports as the
        // deployment's `rolloutStateReason`, so the event and a read of the deployment
        // cannot disagree about it.
        detail.insert(
            "reason".to_string(),
            ::serde_json::Value::String(reason.to_string()),
        );
        // And, for a hook's own move, WHICH hook moved, where it holds the rollout, and which
        // rollout, service and cluster that is: a hook event is acted on by calling
        // `ContinueServiceDeployment`, so every resource that call and a rule selecting the
        // hook name is in the `detail` rather than only in the envelope's `resources`.
        if let Some(hook) = hook {
            detail.insert(
                HOOK_EVENT_SERVICE_ARN.to_string(),
                ::serde_json::Value::String(service_arn.to_string()),
            );
            detail.insert(
                HOOK_EVENT_HOOK_ID.to_string(),
                ::serde_json::Value::String(hook.hook_id.to_string()),
            );
            detail.insert(
                HOOK_EVENT_HOOK_TYPE.to_string(),
                ::serde_json::Value::String(hook.hook_type.to_string()),
            );
            detail.insert(
                HOOK_EVENT_LIFECYCLE_STAGE.to_string(),
                ::serde_json::Value::String(hook.stage.to_string()),
            );
            detail.insert(
                HOOK_EVENT_SERVICE_DEPLOYMENT_ARN.to_string(),
                ::serde_json::Value::String(hook.deployment_arn.to_string()),
            );
            detail.insert(
                HOOK_EVENT_CLUSTER_ARN.to_string(),
                ::serde_json::Value::String(hook.cluster_arn.to_string()),
            );
        }
        while self.pending_deployment_state_changes.len() >= MAX_PENDING_DEPLOYMENT_EVENTS {
            self.pending_deployment_state_changes.pop_front();
            ::tracing::warn!(
                "the queue of ECS deployment state changes waiting to be published to \
                 EventBridge is full at {MAX_PENDING_DEPLOYMENT_EVENTS}; the oldest change \
                 was dropped"
            );
        }
        // The resources the event is about: the service always, and the ROLLOUT too for a
        // hook's own move — the hook belongs to that service deployment, and it is the
        // `serviceDeploymentArn` a client acts on the hook by, so a rule a client scoped to
        // the rollout it is driving receives the hook's moves.
        let mut resources = vec![service_arn.to_string()];
        if let Some(hook) = hook {
            resources.push(hook.deployment_arn.to_string());
        }
        self.pending_deployment_state_changes
            .push_back(DeploymentStateChange {
                resources,
                detail_type,
                at,
                detail: ::serde_json::Value::Object(detail),
            });
    }

    /// Take at most `limit` of the transitions not yet published, oldest first.
    ///
    /// Taking them out under the lock is what stops two concurrent calls from publishing one
    /// transition twice.
    pub(super) fn take_deployment_state_changes(
        &mut self,
        limit: usize,
    ) -> Vec<DeploymentStateChange> {
        let taking = limit.min(self.pending_deployment_state_changes.len());
        self.pending_deployment_state_changes
            .drain(..taking)
            .collect()
    }

    /// Whether any deployment transition is still waiting to be published — what keeps the
    /// clock pump awake until the bus has them.
    pub(super) fn has_pending_deployment_state_changes(&self) -> bool {
        !self.pending_deployment_state_changes.is_empty()
    }
}

/// Publish one drain of deployment state changes onto the bus.
///
/// The hop itself is the one a task's own moves travel
/// ([`super::task_events::publish_events`]): one `PutEvents` per window of entries, best
/// effort, with nothing about an operation's own answer depending on it.
pub(super) async fn publish_deployment_state_changes(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    changes: &[DeploymentStateChange],
) {
    // One publication per `detail-type`: a LIFECYCLE HOOK's own move is an event family of its
    // own ([`DEPLOYMENT_HOOK_DETAIL_TYPE`]), so one drain holding both goes out as one
    // publication each rather than all of it under one name.
    let mut detail_types: Vec<&'static str> = Vec::new();
    for change in changes {
        if !detail_types.contains(&change.detail_type) {
            detail_types.push(change.detail_type);
        }
    }
    for detail_type in detail_types {
        let entries: Vec<(Vec<&str>, SystemTime, &::serde_json::Value)> = changes
            .iter()
            .filter(|change| change.detail_type == detail_type)
            .map(|change| {
                (
                    change.resources.iter().map(String::as_str).collect(),
                    change.at,
                    &change.detail,
                )
            })
            .collect();
        super::task_events::publish_events(callback, region, detail_type, &entries).await;
    }
}
