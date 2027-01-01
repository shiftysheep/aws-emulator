// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-arcregionswitch-arcregionswitch service.
//!
//! Everything a handler persists about a Region switch plan and its executions lives
//! here, behind the engine lock, together with the projections that turn a stored
//! record into the modelled shapes (`Plan`, `AbbreviatedPlan`) the API reports. Handlers
//! never build those shapes from the request: they build them from the record.
//!
//! # Every store here is bounded
//!
//! This process is a developer's emulator that authenticates nobody, so a caller that
//! can reach it must not be able to grow its memory without limit. Each of the stores
//! below has an explicit ceiling and a stated release path, and every insert goes
//! through the method that enforces it:
//!
//! | store | ceiling | release |
//! |---|---|---|
//! | [`ComAmazonawsArcregionswitchArcregionswitchState::plans`] | [`MAX_PLANS`] | `DeletePlan`, or the request is refused |
//! | [`ComAmazonawsArcregionswitchArcregionswitchState::executions`] | [`MAX_EXECUTIONS_PER_PLAN`] per plan | the oldest terminal execution is evicted; deleting the plan drops them all |
//! | [`StoredExecution::events`] | [`MAX_EVENTS_PER_EXECUTION`] per execution | the oldest event is evicted (FIFO) |
//! | [`ComAmazonawsArcregionswitchArcregionswitchState::client_tokens`] | [`MAX_CLIENT_TOKENS`] | the oldest record is evicted (FIFO) |
//! | [`StoredPlan::tags`] | [`MAX_TAGS_PER_PLAN`] | `UntagResource`, or the request is refused |
//! | [`ComAmazonawsArcregionswitchArcregionswitchState::pending_lambda_steps`] | one per execution | drained by the [`settle_due`] pass that queued it |
//!
//! Per-request cost is independent of how much is stored, too: [`settle`] walks only the
//! transitions whose deadline has passed, through the
//! [`ComAmazonawsArcregionswitchArcregionswitchState::due_transitions`] index, never the
//! whole execution map.
//!
//! [`settle`]: ComAmazonawsArcregionswitchArcregionswitchState::settle

/// The CloudWatch state of the alarms a plan associates, which the report of a finished
/// execution carries.
pub mod alarm_states;
/// The `CustomActionLambda` execution block of a workflow step, performed.
pub mod custom_action_lambda;
/// The EventBridge event a plan execution publishes when it starts.
pub mod execution_events;
/// The report a finished plan execution generates, and its delivery into the bucket the
/// plan's `reportConfiguration` names.
pub mod execution_reports;
/// The PDF document an execution report is delivered as.
mod execution_report_pdf;
/// Whether the role a plan's `executionRole` names is one a plan execution could act as.
pub mod execution_role;
/// The RESOLUTION every instant this service records is reported at: the one conversion
/// from a clock reading to a stored timestamp.
mod reported_timestamps;
pub use reported_timestamps::*;
/// The recovery time a plan execution measured, and the modelled duration it is reported
/// as.
mod recovery_time;
pub use recovery_time::*;
/// The service quota warnings a plan carries, which `ListServiceQuotaWarnings` reports.
pub mod service_quota_warnings;
mod pagination;
pub use pagination::*;

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, SystemTime};

use ::aws_smithy_types::DateTime;

use crate::ops::types::{
    AbbreviatedExecution, AbbreviatedPlan, ExecutionBlockConfiguration, ExecutionEvent,
    GeneratedReport, MinimalWorkflow, Plan, ResourceWarning, Route53HealthCheck, Step, StepState,
    Trigger, Workflow,
};

/// How long after the call that starts one the clock owes an execution its NEXT
/// transition — the first step after `StartPlanExecution`, and the step after the one
/// `ApprovePlanExecutionStep` just released.
///
/// AWS documents no duration for it, so this is the emulator's own choice, inside the
/// project's 250-750 ms band for a transition the clock owes: a caller that reads the
/// execution straight after starting it still observes `pending`, and its state errors.
pub const EXECUTION_START_SPAN: Duration = Duration::from_millis(500);

/// The `ExecutionState` an execution is created in, before the clock has reached its
/// first step, from the model's `ExecutionState` enum
/// (`smithy_query(query="shape", shape="ExecutionState", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`).
pub const PENDING: &str = "pending";

/// The `ExecutionState` of an execution that is between steps: a step has just been
/// decided and the clock has not yet reached the next one.
pub const IN_PROGRESS: &str = "inProgress";

/// The `ExecutionState` of an execution the clock has stopped at a manual-approval step.
///
/// It is NOT terminal: the execution still holds the plan, the step itself reports
/// [`STEP_PENDING_APPROVAL`], and `ApprovePlanExecutionStep` is what moves it on.
pub const PENDING_MANUAL_APPROVAL: &str = "pendingManualApproval";

/// The `ExecutionState` of an execution a caller stopped with `UpdatePlanExecution`'s
/// `pause` action.
///
/// It is NOT terminal: the execution still holds the plan, and the clock owes it nothing
/// while it stands here — a `resume` is the call that puts it back where it stood.
pub const PAUSED_BY_OPERATOR: &str = "pausedByOperator";

/// The `ExecutionState` of an execution stopped at a step that failed.
///
/// It is NOT terminal: the execution still holds the plan and carries no `endTime`, and
/// the operator calls are what move it on — `UpdatePlanExecutionStep` to take the failed
/// step out of the way, `UpdatePlanExecution`'s `resume` to put the execution back onto it
/// and have it performed again, or a cancel. A manual-approval step whose window closes
/// undecided is what this emulator reaches it from.
pub const PAUSED_BY_FAILED_STEP: &str = "pausedByFailedStep";

/// The `ExecutionState` values a `resume` lifts, from the model's `ExecutionState` enum.
pub const PAUSED_EXECUTION_STATES: &[&str] = &[PAUSED_BY_OPERATOR, PAUSED_BY_FAILED_STEP];

/// The `ExecutionMode` an execution runs in step by step, waiting on each one's own
/// health, from the model's `ExecutionMode` enum
/// (`smithy_query(query="shape", shape="ExecutionMode", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`).
/// It is also `StartPlanExecutionRequest$mode`'s modelled `@default`.
pub const MODE_GRACEFUL: &str = "graceful";

/// The other `ExecutionMode`: the switch is made without waiting on the resources it
/// moves away from.
pub const MODE_UNGRACEFUL: &str = "ungraceful";

/// The `ExecutionState` of an execution every step of which reached
/// [`STEP_COMPLETED`] — including a workflow that configures no execution block at all,
/// which has nothing to perform.
pub const COMPLETED: &str = "completed";

/// The `ExecutionState` of an execution that ran out of steps with a step of it NOT
/// completed: one an operator skipped ([`STEP_SKIPPED`]), say. The workflow ran to its
/// end, but not every step of it did what it was there for.
pub const COMPLETED_WITH_EXCEPTIONS: &str = "completedWithExceptions";

/// The `ExecutionState` of an execution stopped by a declined approval.
pub const CANCELED: &str = "canceled";

/// The `ExecutionState` of a plan execution that ran past the overall timeout of the PLAN
/// EXECUTION itself, rather than past the window of one execution block of it (an approval
/// block whose window closes undecided stops at [`PAUSED_BY_FAILED_STEP`] instead).
/// Nothing in this emulator produces it — no plan-wide timeout is configurable — but it is
/// one of the states an execution never leaves, so it is named where that rule is written.
pub const PLAN_EXECUTION_TIMED_OUT: &str = "planExecutionTimedOut";

/// The state an execution reaches when a step of it was not performed, from the model's
/// `ExecutionState` enum: the one this emulator cannot perform at all, and the custom
/// action whose own Lambda invocation failed.
///
/// It is the service's modelled FAILURE state, and it is the honest one: most of a
/// Region switch workflow's execution blocks drive OTHER services' resources (ECS, Auto
/// Scaling, RDS, Route 53, ARC routing controls), which this emulator does not run, so
/// nothing performed that step. Reporting `completed` would claim an outcome nothing
/// produced, and staying `inProgress` for ever would report a run that is not running AND
/// never release the plan. Failing with the reason recorded on the execution's events
/// ([`UNSUPPORTED_EXECUTION_REASON`] for a block nothing here performs, and what the
/// invocation failed with for one that was attempted) says what happened and frees the
/// plan.
///
/// Two block types are the exception, and the clock really does reach them: a manual
/// approval drives nothing outside this service (see [`PENDING_MANUAL_APPROVAL`]), and a
/// `CustomActionLambda` block drives AWS Lambda functions, which this emulator INVOKES
/// (see [`custom_action_lambda`]).
pub const FAILED: &str = "failed";

/// Why a plan execution whose step drives a resource outside this emulator fails,
/// recorded on the `stepFailed` event of the step that was not performed and on the
/// `executionFailed` event that ends the execution, both of which
/// `ListPlanExecutionEvents` reports, so a caller is told rather than left guessing.
pub const UNSUPPORTED_EXECUTION_REASON: &str =
    "The step this plan execution reached configures an execution block that drives \
     another service's resources, which this emulator does not run, so the step was not \
     performed.";

/// Why a manual-approval step nobody decided reaches [`STEP_FAILED`], recorded on the
/// `stepFailed` event of the step that pauses the execution.
pub const APPROVAL_TIMEOUT_REASON: &str =
    "The manual-approval step was neither approved nor declined inside the approval \
     window its execution block configures, so the step failed.";

/// Why a manual-approval step an operator DECLINED reaches [`STEP_FAILED`], recorded on
/// the `stepFailed` event of the declined step — the step's own negative outcome, as
/// against the execution-level cancel the decline also records.
pub const APPROVAL_DECLINED_REASON: &str =
    "The manual-approval step was declined, so the step failed.";

/// Why a step whose execution block was being performed fails: the block's own timeout
/// closed with no answer from the work it drove.
pub const PERFORMANCE_TIMEOUT_REASON: &str =
    "The step's execution block did not answer inside the timeout its configuration \
     gives it, so the step was not performed.";

/// The `StepStatus` of a step the clock has not reached, from the model's `StepStatus`
/// enum
/// (`smithy_query(query="shape", shape="StepStatus", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`).
pub const STEP_NOT_STARTED: &str = "notStarted";

/// The `StepStatus` of a manual-approval step the clock has reached and that is waiting
/// for `ApprovePlanExecutionStep`.
pub const STEP_PENDING_APPROVAL: &str = "pendingApproval";

/// The `StepStatus` of a step the clock has reached and whose execution block is BEING
/// performed — a `CustomActionLambda` block whose Lambda invocation is outstanding.
pub const STEP_RUNNING: &str = "running";

/// The `StepStatus` of a step that is done: a manual approval that was approved, and a
/// custom action whose Lambda functions returned.
pub const STEP_COMPLETED: &str = "completed";

/// The `StepStatus` of a step that reached a negative outcome of its own: one this
/// emulator could not perform, one whose Lambda invocation failed, one whose manual
/// approval was DECLINED, and one whose approval window closed with nobody deciding it.
pub const STEP_FAILED: &str = "failed";

/// The `StepStatus` of a step stopped from outside itself rather than by an outcome of its
/// own: the plan execution it belongs to was stopped while it stood there.
pub const STEP_CANCELED: &str = "canceled";

/// The `StepStatus` of a step an operator took out of the execution's way with
/// `UpdatePlanExecutionStep`'s `skip` action, so the workflow carries on past it without
/// it having been performed.
pub const STEP_SKIPPED: &str = "skipped";

/// The `StepStatus` values a step never leaves, from the model's `StepStatus` enum: it
/// reached an outcome of its own ([`STEP_COMPLETED`], [`STEP_FAILED`]) or it was stopped
/// or passed over from outside itself ([`STEP_CANCELED`], [`STEP_SKIPPED`]). The remaining
/// members ([`STEP_NOT_STARTED`], [`STEP_PENDING_APPROVAL`], [`STEP_RUNNING`]) are steps
/// the workflow has still to get through.
pub const FINISHED_STEP_STATUSES: &[&str] =
    &[STEP_COMPLETED, STEP_FAILED, STEP_CANCELED, STEP_SKIPPED];

/// The `StepStatus` values an operator call can no longer move a step out of: it did what
/// it was there for ([`STEP_COMPLETED`]), it was already taken out of the way
/// ([`STEP_SKIPPED`]), or the execution it belonged to was stopped around it
/// ([`STEP_CANCELED`]).
///
/// [`STEP_FAILED`] is deliberately NOT one of them: a step that reached a negative outcome
/// of its own is the step an execution stops ON ([`PAUSED_BY_FAILED_STEP`]), and taking it
/// out of the way is how an operator gets the switch past it. That holds only while the
/// execution really is stopped on it: one it has since been got past is behind the
/// execution and there is nothing left to take out of its way, which is what
/// [`StoredExecution::step_got_past`] decides.
pub const SETTLED_STEP_STATUSES: &[&str] = &[STEP_COMPLETED, STEP_SKIPPED, STEP_CANCELED];

/// The `ExecutionEventType` recorded when an execution is created.
pub const EVENT_EXECUTION_PENDING: &str = "executionPending";

/// The `ExecutionEventType` recorded when an execution reaches [`FAILED`] or
/// [`PLAN_EXECUTION_TIMED_OUT`]; the event's `error` says which it was and why. The
/// model's `ExecutionEventType` enum declares no timed-out member, so this is the
/// nearest it has.
pub const EVENT_EXECUTION_FAILED: &str = "executionFailed";

/// The `ExecutionEventType` recorded when the clock stops at a manual-approval step.
pub const EVENT_STEP_PENDING_APPROVAL: &str = "stepPendingApproval";

/// The `ExecutionEventType` recorded when the clock STARTS performing a step's execution
/// block.
pub const EVENT_STEP_STARTED: &str = "stepStarted";

/// The `ExecutionEventType` recorded when a step is done: a manual approval that was
/// approved, and a custom action whose Lambda functions returned.
pub const EVENT_STEP_SUCCEEDED: &str = "stepSucceeded";

/// The `ExecutionEventType` recorded when a step reached a negative outcome of its own:
/// the event carries what it failed with.
pub const EVENT_STEP_FAILED: &str = "stepFailed";

/// The `ExecutionEventType` recorded when a failed step leaves the execution standing on
/// it at [`PAUSED_BY_FAILED_STEP`]: it follows the step's own [`EVENT_STEP_FAILED`] and
/// says what the failure did to the execution.
pub const EVENT_STEP_PAUSED_BY_ERROR: &str = "stepPausedByError";

/// The `ExecutionEventType` recorded when an operator skips a step.
pub const EVENT_STEP_SKIPPED: &str = "stepSkipped";

/// The `ExecutionEventType` recorded when a step is stopped from OUTSIDE itself rather
/// than by an outcome of its own — the step counterpart of [`STEP_CANCELED`], which is
/// what the cancel of the plan execution the step belongs to writes onto it.
pub const EVENT_STEP_CANCELED: &str = "stepCanceled";

/// The `ExecutionEventType` recorded when ONE step is re-pointed at
/// [`MODE_UNGRACEFUL`], as against the execution-wide
/// [`EVENT_BEHAVIOR_CHANGED_TO_UNGRACEFUL`].
pub const EVENT_STEP_BEHAVIOR_CHANGED_TO_UNGRACEFUL: &str =
    "stepExecutionBehaviorChangedToUngraceful";

/// The `ExecutionEventType` recorded when an execution reaches [`COMPLETED`].
pub const EVENT_EXECUTION_SUCCEEDED: &str = "executionSucceeded";

/// The `ExecutionEventType` recorded when an execution is stopped from outside its own
/// workflow: a declined approval, and a caller's `CancelPlanExecution`.
pub const EVENT_EXECUTION_CANCELED: &str = "executionCanceled";

/// The `ExecutionEventType` recorded when a caller pauses an execution.
pub const EVENT_EXECUTION_PAUSED: &str = "executionPaused";

/// The `ExecutionEventType` recorded when the clock STARTS an execution: it leaves
/// [`PENDING`] and the workflow is being driven, which is also what a `resume` of a paused
/// execution does. One event type for both, because both are the same fact about the
/// execution — it is running now — and it is the only start event the timeline exposes, so
/// a caller reconstructing an execution's span reads it as the instant work began.
pub const EVENT_EXECUTION_STARTED: &str = "executionStarted";

/// The `ExecutionEventType` recorded when an execution is switched to [`MODE_GRACEFUL`].
pub const EVENT_BEHAVIOR_CHANGED_TO_GRACEFUL: &str = "executionBehaviorChangedToGraceful";

/// The `ExecutionEventType` recorded when an execution is switched to
/// [`MODE_UNGRACEFUL`].
pub const EVENT_BEHAVIOR_CHANGED_TO_UNGRACEFUL: &str = "executionBehaviorChangedToUngraceful";

/// The block timeout this emulator falls back to, in minutes.
///
/// It is the model's own default for the member that carries it — `timeoutMinutes` ("The
/// timeout value specified for the configuration", `@range(min: 1)`, `@default: 60`) on
/// both `ExecutionApprovalConfiguration` and `CustomActionLambdaConfiguration` — so a
/// stored block that somehow carries no usable value waits exactly as long as one that
/// spells the default out.
pub const DEFAULT_BLOCK_TIMEOUT_MINUTES: u64 = 60;

/// The Region a request that names no Region is attributed to — one carrying no SigV4
/// credential scope, and one whose scope's Region field is no Region label
/// ([`request_region`]). Matches the Region generated emulators default to.
pub const DEFAULT_REGION: &str = "us-east-1";

/// The `Route53HealthCheckStatus` this emulator reports for a health check it lists,
/// from the model's `Route53HealthCheckStatus` enum
/// (`smithy_query(query="shape", shape="Route53HealthCheckStatus", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`).
///
/// Nothing in this emulator probes a Route 53 record's endpoint, so no health state has
/// been observed for it: `unknown` is the modelled value for exactly that. Reporting
/// `healthy` or `unhealthy` would claim an observation nothing made.
pub const HEALTH_CHECK_STATUS_UNKNOWN: &str = "unknown";

/// The `EvaluationStatus` of a plan whose stored configuration raised no warning, from
/// the model's `EvaluationStatus` enum
/// (`smithy_query(query="shape", shape="EvaluationStatus", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`).
pub const EVALUATION_PASSED: &str = "passed";

/// The `EvaluationStatus` of a plan carrying at least one active warning: part of the
/// plan has to be corrected before a switch can shift traffic.
pub const EVALUATION_ACTION_REQUIRED: &str = "actionRequired";

/// The `ResourceWarningStatus` of a warning the plan's CURRENT version still raises,
/// from the model's `ResourceWarningStatus` enum
/// (`smithy_query(query="shape", shape="ResourceWarningStatus", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`).
///
/// Every warning this emulator reports is derived from the stored plan, so a warning the
/// configuration no longer raises is not reported at all; `resolved` would claim a
/// history of warnings that nothing records.
pub const WARNING_STATUS_ACTIVE: &str = "active";

/// The most plans this emulator stores. Not an AWS quota — AWS publishes its own, which
/// this does not claim to reproduce — but the ceiling that keeps an unauthenticated
/// caller from growing the store without limit. `CreatePlan` refuses past it, and
/// `DeletePlan` is the release path.
pub const MAX_PLANS: usize = 500;

/// The most executions this emulator keeps per plan. Reaching it evicts the oldest
/// execution that has reached a state it never leaves; if none has, `StartPlanExecution`
/// is refused. (One plan can hold only one non-terminal execution at a time, so this
/// ceiling is what bounds the history that accumulates behind it.)
pub const MAX_EXECUTIONS_PER_PLAN: usize = 50;

/// The most events this emulator keeps on one execution's timeline. Reaching it drops the
/// oldest event, so a caller that keeps updating one execution cannot grow the store
/// without limit; it is far above the event count a workflow's own steps produce.
pub const MAX_EVENTS_PER_EXECUTION: usize = 1_000;

/// The most tags one plan carries.
///
/// AWS documents this one: `TagResourceRequest$tags` reads "Tags that you add to a
/// resource. You can add a maximum of 50 tags in Region switch."
/// (`smithy_query(query="doc", shape="TagResourceRequest", member="tags", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`),
/// so it is the service's own limit rather than an emulator choice. The `Tags` map's
/// `@length(0..200)` bounds ONE request; this bounds what a plan accumulates over many,
/// and it also bounds the store, since tags are the one part of a plan record a caller
/// can keep growing after the plan exists.
pub const MAX_TAGS_PER_PLAN: usize = 50;

/// `TagKey`'s modelled minimum length (`@length(min: 1, max: 128)`), from
/// `smithy_query(query="shape", shape="TagKey", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`.
pub const TAG_KEY_MIN_LENGTH: usize = 1;

/// `TagKey`'s modelled maximum length, from the same shape.
pub const TAG_KEY_MAX_LENGTH: usize = 128;

/// `TagValue`'s modelled maximum length (`@length(min: 0, max: 256)`), from
/// `smithy_query(query="shape", shape="TagValue", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`.
///
/// Nothing here enforces it: the boundary validator reaches a map's VALUE target, so a
/// tag value past this length is refused before any handler runs. It is stated for the
/// tests that pin that bound.
pub const TAG_VALUE_MAX_LENGTH: usize = 256;

/// Why `key` is not an acceptable tag key, naming the member and the constraint it
/// breaks, or `None` when it is acceptable.
///
/// The boundary validator reaches a map's VALUE target but not its KEY target, so a
/// request carrying a tag key outside `TagKey`'s `@length` reaches the handler. This is
/// where that constraint is enforced, for every operation that takes tag keys.
pub fn tag_key_rejection(member: &str, key: &str) -> Option<String> {
    let length = key.chars().count();
    (!(TAG_KEY_MIN_LENGTH..=TAG_KEY_MAX_LENGTH).contains(&length)).then(|| {
        format!(
            "{member}: a tag key is {TAG_KEY_MIN_LENGTH} to {TAG_KEY_MAX_LENGTH} characters \
             long; {key:?} is {length}"
        )
    })
}

/// Why this set of tag keys is not acceptable, or `None` when every one of them is.
pub fn tag_keys_rejection<'a>(
    member: &str,
    keys: impl IntoIterator<Item = &'a str>,
) -> Option<String> {
    keys.into_iter()
        .find_map(|key| tag_key_rejection(member, key))
}

/// The most `clientToken` records this emulator keeps. Reaching it evicts the oldest
/// recorded token, so the idempotency cache cannot accumulate without bound; a caller
/// whose token was evicted is answered as a fresh request rather than a replay.
pub const MAX_CLIENT_TOKENS: usize = 2_048;

/// The `ExecutionState` values an execution never leaves, from the model's
/// `ExecutionState` enum
/// (`smithy_query(query="shape", shape="ExecutionState", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`).
/// Every other value — `pending`, `inProgress`, `pausedByFailedStep`,
/// `pausedByOperator`, `pendingManualApproval` — is a state the execution can still
/// move out of, so it still holds the plan.
pub const TERMINAL_EXECUTION_STATES: &[&str] = &[
    CANCELED,
    COMPLETED,
    "completedMonitoringApplicationHealth",
    COMPLETED_WITH_EXCEPTIONS,
    FAILED,
    PLAN_EXECUTION_TIMED_OUT,
];

/// The two Regions of a plan name one switch between them, so they have to be two
/// DIFFERENT Regions: `regions` is `@length(min: 2, max: 2)` (the boundary validator
/// refuses any other count before a handler runs) and an execution shifts traffic from
/// one of them to the other, which the same Region twice describes no such shift of.
///
/// `Some(message)` is the refusal for a handler that takes a plan's Region pair, which is
/// `CreatePlan` alone: `regions` is not a member of any other request, so no later write
/// can change the pair a plan was created with.
///
/// The sentence is the service's own, and it is FIXED text: it states what is wrong with
/// the plan and what to do about it, and interpolates nothing — the Region named twice is
/// in the request the caller sent, so the refusal quotes no value back.
pub fn region_pair_violation(regions: &[String]) -> Option<String> {
    let mut seen: BTreeSet<&String> = BTreeSet::new();
    regions.iter().find(|region| !seen.insert(region))?;
    Some(DUPLICATE_REGIONS_MESSAGE.to_string())
}

/// What a request naming the same Region twice in a plan's `regions` is refused with.
///
/// Fixed text, trailing space included: that is the sentence the service emits, and a
/// client that branches on it or localizes it matches it exactly.
pub const DUPLICATE_REGIONS_MESSAGE: &str =
    "There are duplicate regions defined in the plan. Please remove the duplicated regions. ";

/// Why the Region this request designates for the plan it addresses is not usable, or
/// `None` when the request designates one of the Regions that plan covers (and for a
/// request that designates none).
///
/// A plan's `regions` is the WHOLE set of Amazon Web Services Regions it covers — the
/// Region switch it describes shifts traffic between them, `ListPlansInRegion` reports it
/// only from them ([`StoredPlan::is_available_in_region`]) and the model leaves it at
/// exactly two (`RegionList`, `@length(min: 2, max: 2)`) — so every Region a request
/// designates for a plan has to be one of them. The `Region` shape's pattern says what a
/// Region LOOKS like and nothing about which Regions a plan covers, so the boundary
/// validator cannot refuse a Region the plan does not cover and this is where that rule
/// is read, for every member that designates one: `StartPlanExecution`'s `targetRegion`,
/// and — through [`uncovered_plan_region_violation`], which reads it once per member of
/// the configuration a plan write stores — a plan's `primaryRegion`, the `targetRegion` of
/// each of its triggers and the `workflowTargetRegion` of each of its workflows.
///
/// The sentence names the member the request spelled the Region in, that Region, and the
/// Regions the plan covers — all of them values of the request and of the plan the
/// request addressed.
pub fn uncovered_region_violation(
    member: &str,
    region: Option<&str>,
    regions: &[String],
) -> Option<String> {
    let designated = region?;
    (!regions.iter().any(|covered| covered == designated)).then(|| {
        format!(
            "{member} {designated} is not one of the plan's Regions ({})",
            regions.join(", ")
        )
    })
}

/// Why one of the Regions a plan-writing request designates for the plan it writes is not
/// usable, or `None` when every Region that request designates is one the plan covers.
///
/// A plan's own configuration designates a Region in three modelled `Region` members, and
/// the rule [`uncovered_region_violation`] words holds for each of them:
///
/// * `primaryRegion` — "the Region where the application normally runs before any Region
///   switch occurs";
/// * every trigger's `targetRegion` — a `Trigger` "defines a condition that can
///   automatically trigger the execution of a Region switch plan", so the only execution
///   a trigger can ever ask for is one against the Region it designates;
/// * every workflow's `workflowTargetRegion` — "the Amazon Web Services Region that the
///   workflow targets", the Region an execution of that workflow shifts traffic to.
///
/// A plan stored with any of them outside its own `regions` is internally impossible: the
/// only execution it describes is the one `StartPlanExecution` refuses as an invalid
/// argument through the SAME reading of the rule. So this is where a write of a plan
/// reads it, for every Region the written configuration designates rather than for the
/// primary Region alone.
///
/// The members are read in the order the shapes nest them and the FIRST violation is the
/// refusal; a member the request carries a list of is named with its index, so the
/// sentence names which member of the request the caller has to fix.
pub fn uncovered_plan_region_violation(
    primary_region: Option<&str>,
    triggers: Option<&[Trigger]>,
    workflows: &[Workflow],
    regions: &[String],
) -> Option<String> {
    uncovered_region_violation("primaryRegion", primary_region, regions)
        .or_else(|| {
            triggers
                .unwrap_or_default()
                .iter()
                .enumerate()
                .find_map(|(index, trigger)| {
                    uncovered_region_violation(
                        &format!("triggers[{index}].targetRegion"),
                        Some(trigger.target_region.as_str()),
                        regions,
                    )
                })
        })
        .or_else(|| {
            workflows
                .iter()
                .enumerate()
                .find_map(|(index, workflow)| {
                    uncovered_region_violation(
                        &format!("workflows[{index}].workflowTargetRegion"),
                        workflow.workflow_target_region.as_deref(),
                        regions,
                    )
                })
        })
}

/// Why the `recoveryExecutionId` of a `postRecovery` execution of the plan `plan_arn` is
/// not usable, or `None` when the request carries one in the documented form (and for
/// every other action, which needs none).
///
/// `recoveryExecutionId` is documented "Required when starting a post-recovery execution"
/// and `RecoveryExecutionId` is `region/executionId` (pattern
/// `^[a-z]{2}(-[a-z]+)+-[0-9]+/[0-9a-fA-F]{16}$`), so a post-recovery execution that
/// names none and one that names a value of another form are the SAME refusal: the id the
/// request has to carry is not there. One sentence for both, naming the plan the request
/// addressed and the form to supply.
pub fn recovery_execution_id_rejection(
    plan_arn: &str,
    action: &str,
    recovery_execution_id: Option<&str>,
) -> Option<String> {
    if action != ACTION_POST_RECOVERY {
        return None;
    }
    if recovery_execution_id.is_some_and(is_recovery_execution_id) {
        return None;
    }
    Some(format!(
        "The recoveryExecutionId is missing or incorrectly formatted for the {plan_arn}. \
         Please provide the recoveryExecutionId in the format 'region/executionId' for Post \
         Recovery execution."
    ))
}

/// The `ExecutionAction` that follows a recovery execution, from the model's
/// `ExecutionAction` enum
/// (`smithy_query(query="shape", shape="ExecutionAction", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`).
pub const ACTION_POST_RECOVERY: &str = "postRecovery";

/// Whether `value` is a `RecoveryExecutionId`: `region/executionId`, as the shape's
/// pattern `^[a-z]{2}(-[a-z]+)+-[0-9]+/[0-9a-fA-F]{16}$` spells it — a Region label
/// followed by a 16-digit hexadecimal execution id.
fn is_recovery_execution_id(value: &str) -> bool {
    let Some((region, id)) = value.split_once('/') else {
        return false;
    };
    id.len() == 16 && id.bytes().all(|byte| byte.is_ascii_hexdigit()) && is_region_label(region)
}

/// Whether `value` is an Amazon Web Services Region LABEL: two lowercase letters, one or
/// more lowercase-letter segments, and a trailing number.
///
/// This is the grammar every Region-carrying shape of this model states for the field —
/// `Region`'s own pattern `^[a-z]{2}-[a-z-]+-\d+$` and the Region part of
/// `RecoveryExecutionId`'s `^[a-z]{2}(-[a-z]+)+-[0-9]+/[0-9a-fA-F]{16}$` — so a value this
/// reports is a value of the `Region` shape, and text outside it names no Region at all.
/// Every place this service reads a Region out of something a caller controls goes through
/// it ([`is_recovery_execution_id`], [`request_region`]), so no part of a request is
/// reported back as a Region without having been read as one.
fn is_region_label(value: &str) -> bool {
    let mut segments = value.split('-');
    let Some(first) = segments.next() else {
        return false;
    };
    if first.len() != 2 || !first.bytes().all(|byte| byte.is_ascii_lowercase()) {
        return false;
    }
    let rest: Vec<&str> = segments.collect();
    let Some((number, middle)) = rest.split_last() else {
        return false;
    };
    !middle.is_empty()
        && middle
            .iter()
            .all(|segment| !segment.is_empty() && segment.bytes().all(|b| b.is_ascii_lowercase()))
        && !number.is_empty()
        && number.bytes().all(|byte| byte.is_ascii_digit())
}

/// Why the `latestVersion` a start of the plan `plan_arn` carries cannot be served, or
/// `None` when it asks for the plan's latest version (and for a request that carries none,
/// which asks for no other version).
///
/// `latestVersion` is typed `String` and documented "A boolean value indicating whether to
/// use the latest version of the plan. If set to false, you must specify a specific
/// version", so the value is read as a boolean rather than kept as free text: a value that
/// is not one is not a value the member admits. `true` asks for the version that is latest
/// when the execution starts, which is the version the execution is pinned to and reports.
/// `false` declines that version and makes a specific version REQUIRED — and
/// `StartPlanExecutionRequest` carries no member naming one
/// (`smithy_query(query="operation", operation="StartPlanExecution", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`),
/// so such a request names no version to run and is refused rather than served against the
/// version it just declined.
///
/// Each sentence names the plan the request addressed and what to supply, and interpolates
/// nothing else: the value the caller sent is in the request it sent. Their wording is the
/// service's own reading of the member's documented requirement — the boolean values it
/// admits, and the specific version `false` makes required — in the same voice as the other
/// argument refusals of this operation ([`recovery_execution_id_rejection`]).
pub fn latest_version_rejection(plan_arn: &str, latest_version: Option<&str>) -> Option<String> {
    match boolean_value(latest_version?) {
        Some(true) => None,
        Some(false) => Some(format!(
            "The latestVersion is false for the {plan_arn} and no specific version was \
             specified. Please provide latestVersion 'true' to execute the latest version of \
             the plan."
        )),
        None => Some(format!(
            "The latestVersion is not a boolean value for the {plan_arn}. Please provide \
             'true' or 'false' for latestVersion."
        )),
    }
}

/// `value` read as the boolean a member documented as "a boolean value" carries, or `None`
/// for a value that is not one.
///
/// A boolean travels on the wire as `true`/`false`; the comparison ignores ASCII case, so a
/// caller spelling it `True` is understood, and nothing else is — neither a number, nor a
/// surrounding space, nor the empty string.
fn boolean_value(value: &str) -> Option<bool> {
    if value.eq_ignore_ascii_case("true") {
        Some(true)
    } else if value.eq_ignore_ascii_case("false") {
        Some(false)
    } else {
        None
    }
}

/// Every operation of this service that addresses a plan by the ARN its request carries,
/// and so the set [`plan_not_found_message`] words the refusal for.
///
/// The set is the operations whose input carries a member targeting `PlanArn`
/// (`smithy_query(query="digest", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`):
/// resolving that ARN to a stored plan is what each of them does before anything else it
/// is asked for, so an ARN this emulator holds no plan under is refused by every one of
/// them. `ListServiceQuotaWarnings` is not one: its `planArns` targets `PlanArnList` and
/// is documented to ignore a plan ARN the caller cannot reach, so it resolves no single
/// plan and refuses nothing.
///
/// Written down ONCE, named by the input member that defines it rather than by a reading
/// of which handlers happen to call the function, and checked against the shipped model
/// by this crate's `plan_not_found_census` suite — so the set the sentence governs cannot
/// drift from the set of operations that resolve a plan.
pub const PLAN_ADDRESSED_OPERATIONS: [&str; 18] = [
    "ApprovePlanExecutionStep",
    "CancelPlanExecution",
    "DeletePlan",
    "GetPlan",
    "GetPlanEvaluationStatus",
    "GetPlanExecution",
    "GetPlanInRegion",
    "ListPlanExecutionEvents",
    "ListPlanExecutions",
    "ListRoute53HealthChecks",
    "ListRoute53HealthChecksInRegion",
    "ListTagsForResource",
    "StartPlanExecution",
    "TagResource",
    "UntagResource",
    "UpdatePlan",
    "UpdatePlanExecution",
    "UpdatePlanExecutionStep",
];

/// The `ResourceNotFoundException` message for a plan ARN this emulator cannot resolve a
/// plan from, built from the ARN the REQUEST carried.
///
/// One function so every operation that looks a plan up by ARN renders that refusal
/// identically — the whole of [`PLAN_ADDRESSED_OPERATIONS`], reaching it from its own
/// handler or through [`ExecutionMiss::message`]. A change to this sentence is a change
/// to every operation that set names.
///
/// Each of them answers it with the status its own response carries: the READS of a plan
/// ([`PLAN_READ_OPERATIONS`]) answer it at [`PLAN_READ_NOT_FOUND_STATUS`], and every other
/// one at the status `ResourceNotFoundException`'s `@httpError` names
/// ([`MODELLED_NOT_FOUND_STATUS`]).
pub fn plan_not_found_message(arn: &str) -> String {
    format!("Plan not found for ARN: {arn}")
}

/// The `ResourceNotFoundException` message for an `executionId` this emulator holds no
/// execution of the addressed plan under, built from the id the REQUEST carried.
///
/// An `ExecutionId` is carried on the wire as `<region>/<id>` ([`execution_id`]), and this
/// refusal names only the id itself: the Region prefix the request spelled is split off
/// ([`execution_id_parts`]) and nothing else is interpolated — not the Region, not the
/// plan. One function so every operation that looks an execution up renders it
/// identically — `GetPlanExecution`, `ListPlanExecutionEvents`, `UpdatePlanExecution`,
/// `UpdatePlanExecutionStep` and `ApprovePlanExecutionStep`.
pub fn execution_not_found_message(execution_id: &str) -> String {
    format!(
        "Execution not found for execution: {}",
        execution_id_parts(execution_id).1
    )
}

/// The `ResourceNotFoundException` message `CancelPlanExecution` renders for an
/// `executionId` this emulator holds no execution of the addressed plan under.
///
/// That operation's recorded refusal words the same class of miss differently from
/// [`execution_not_found_message`]: its fixed text is "Execution not found: " and its one
/// variable part is the `executionId` the REQUEST carried, as it carried it — the Region
/// prefix included, and nothing about the plan. Beside its sibling so the per-operation
/// wordings are read together.
pub fn cancel_execution_not_found_message(execution_id: &str) -> String {
    format!("Execution not found: {execution_id}")
}

/// The `ResourceNotFoundException` message `ApprovePlanExecutionStep` renders for a
/// decision addressed at an execution that has reached a state it never leaves, built
/// from the plan ARN the REQUEST carried.
///
/// A decision applies to an execution that is still running, so one that has ended leaves
/// the plan ongoing no execution the decision could apply to. The refusal is worded about
/// the plan, the way this service's other ongoing-execution refusals are, and says nothing
/// about the execution: one function so every ended execution of a plan is refused the
/// same way, whatever OTHER execution of that plan happens to be running.
pub fn no_ongoing_execution_message(plan_arn: &str) -> String {
    format!("There is no active execution ongoing for plan {plan_arn}")
}

/// The HTTP status a READ of a plan answers an `arn` it resolves no plan from.
///
/// `ResourceNotFoundException` carries `@httpError 404`, and that is the status this
/// service's recorded responses carry for a refusal of an id addressed WITHIN a plan (an
/// `executionId` the plan never issued), and for the operations that write a plan. The
/// recorded responses of its plan READS carry the same shape, the same `__type` and the
/// same message at HTTP 400 instead: asking a reporting operation about a plan that is not
/// there is answered as a plain client error. Only the status is the service's own —
/// everything on the wire stays the modelled shape's.
pub const PLAN_READ_NOT_FOUND_STATUS: u16 = 400;

/// The HTTP status `ResourceNotFoundException`'s `@httpError` names
/// (`smithy_query(query="shape", shape="ResourceNotFoundException", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`),
/// which is what every plan-addressed operation that is not a plan READ answers an
/// unresolvable ARN at.
pub const MODELLED_NOT_FOUND_STATUS: u16 = 404;

/// The operations of [`PLAN_ADDRESSED_OPERATIONS`] that READ the plan their ARN names, and
/// so answer an ARN they resolve no plan from at [`PLAN_READ_NOT_FOUND_STATUS`].
///
/// The set is read off the model
/// (`smithy_query(query="operation", operation="<Operation>", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`):
/// a plan-addressed operation belongs to it when it is `@readonly` — it reports the plan
/// and changes nothing — and its input addresses nothing WITHIN the plan, i.e. carries no
/// `executionId`. `GetPlanExecution` and `ListPlanExecutionEvents` are the two `@readonly`
/// operations the second half leaves out: their subject is one execution of the plan, and
/// a refusal of either id they carry is recorded at [`MODELLED_NOT_FOUND_STATUS`].
pub const PLAN_READ_OPERATIONS: [&str; 7] = [
    "GetPlan",
    "GetPlanEvaluationStatus",
    "GetPlanInRegion",
    "ListPlanExecutions",
    "ListRoute53HealthChecks",
    "ListRoute53HealthChecksInRegion",
    "ListTagsForResource",
];

/// The HTTP status `operation` answers a plan ARN it resolves no plan from with: the plan
/// READ's status for the operations [`PLAN_READ_OPERATIONS`] names, and the modelled one
/// for every other plan-addressed operation.
///
/// One function so the rule holds for the whole set ([`PLAN_ADDRESSED_OPERATIONS`]) from
/// one place rather than per handler.
pub fn plan_not_found_status(operation: &str) -> u16 {
    if PLAN_READ_OPERATIONS.contains(&operation) {
        PLAN_READ_NOT_FOUND_STATUS
    } else {
        MODELLED_NOT_FOUND_STATUS
    }
}

/// A Region switch plan as this emulator persists it: the modelled resource plus the
/// bookkeeping that is not part of the `Plan` shape.
#[derive(Debug, Clone)]
pub struct StoredPlan {
    /// The plan as the API reports it. `version` is NOT kept here — it is derived from
    /// [`StoredPlan::revision`], so there is one source of truth for it.
    pub plan: Plan,
    /// How many times the plan has been written. Rendered as the plan's `version`.
    pub revision: u64,
    /// The tags supplied for the plan, kept for `ListTagsForResource`/`TagResource`.
    pub tags: BTreeMap<String, String>,
    /// The ids of the executions started against this plan, oldest first. Bounded by
    /// [`MAX_EXECUTIONS_PER_PLAN`].
    pub executions: Vec<String>,
    /// The execution currently holding the plan, while it is in a non-terminal state.
    pub active_execution: Option<String>,
}

impl StoredPlan {
    /// The plan's `version`, derived from how many times it has been written.
    pub fn version(&self) -> String {
        self.revision.to_string()
    }

    /// The `Plan` shape for this record.
    pub fn as_plan(&self) -> Plan {
        let mut plan = self.plan.clone();
        plan.version = Some(self.version());
        plan
    }

    /// The `AbbreviatedPlan` projection `ListPlans` reports.
    pub fn as_abbreviated_plan(&self) -> AbbreviatedPlan {
        AbbreviatedPlan {
            arn: self.plan.arn.clone(),
            owner: self.plan.owner.clone(),
            name: self.plan.name.clone(),
            regions: self.plan.regions.clone(),
            recovery_approach: self.plan.recovery_approach.clone(),
            primary_region: self.plan.primary_region.clone(),
            version: Some(self.version()),
            updated_at: self.plan.updated_at,
            description: self.plan.description.clone(),
            execution_role: Some(self.plan.execution_role.clone()),
            active_plan_execution: self.active_execution.clone(),
            recovery_time_objective_minutes: self.plan.recovery_time_objective_minutes,
        }
    }

    /// Whether this plan is available in `region`.
    ///
    /// A plan's `regions` are the Amazon Web Services Regions it covers (`RegionList`,
    /// len 2..2), and `ListPlansInRegion` is documented to list the plans "available in
    /// the current Amazon Web Services Region" — so a plan is available in exactly the
    /// Regions its own `regions` names. The Region-scoped reads decide with this, through
    /// [`ComAmazonawsArcregionswitchArcregionswitchState::plan_available_in_region`].
    pub fn is_available_in_region(&self, region: &str) -> bool {
        self.plan.regions.iter().any(|r| r == region)
    }

    /// The plan's other Region: a plan carries exactly two (`RegionList`, len 2..2), so
    /// the Region that is not `region` is unique when `region` is one of them.
    pub fn counterpart_region(&self, region: &str) -> Option<String> {
        self.plan.regions.iter().find(|r| *r != region).cloned()
    }

    /// The Route 53 health checks this plan configures, as
    /// `ListRoute53HealthChecks` reports them: one per (hosted zone, record name,
    /// Region) triple any `Route53HealthCheck` execution block of its workflows names,
    /// deduplicated and in ascending order of that triple so paging over them is stable.
    ///
    /// The hosted zone and the record name come from the block's own `hostedZoneId` and
    /// `recordName`. The REGIONS are the Regions the block's `recordSets` name — and when
    /// it names none, the plan's own two Regions: `region` is a required member of
    /// `Route53HealthCheck`, a Region switch shifts traffic between both of the plan's
    /// Regions, and the record the block names is reached in each of them, so a block that
    /// singles out no record set configures a health check for that record in each Region
    /// the plan covers. A plan whose workflows carry no such block configures none.
    ///
    /// `healthCheckId` is absent and `status` is [`HEALTH_CHECK_STATUS_UNKNOWN`]: no
    /// Route 53 health check resource was created for the record — the id a caller would
    /// read back from Route 53 is Route 53's to mint, and this emulator reports none it
    /// does not hold — and nothing probed the record's endpoint.
    pub fn route53_health_checks(&self) -> Vec<Route53HealthCheck> {
        let mut found: BTreeSet<(String, String, String)> = BTreeSet::new();
        for workflow in &self.plan.workflows {
            collect_route53_health_checks(
                workflow.steps.as_deref().unwrap_or_default(),
                &self.plan.regions,
                &mut found,
            );
        }
        found
            .into_iter()
            .map(
                |(hosted_zone_id, record_name, region)| Route53HealthCheck {
                    hosted_zone_id,
                    record_name,
                    health_check_id: None,
                    status: Some(HEALTH_CHECK_STATUS_UNKNOWN.to_string()),
                    region,
                },
            )
            .collect()
    }

    /// The plan's current evaluation warnings, as `GetPlanEvaluationStatus` reports them:
    /// one active [`ResourceWarning`] for the plan's `executionRole` when that role cannot
    /// be acted as, one for every workflow step whose execution block leaves one of the
    /// plan's Regions unconfigured, and one for every regional resource it configures in a
    /// Region the plan does not cover.
    ///
    /// `execution_role_refusal` is why the plan's `executionRole` cannot be acted as, from
    /// [`execution_role::execution_role_refusal`] — the caller resolves it, because the
    /// role lives in ANOTHER service's store and this projection reads only the plan. A
    /// plan execution performs its workflows as that role, so a plan whose role does not
    /// resolve cannot execute at all, which is the first thing an evaluation has to say
    /// about it. That warning is about the PLAN rather than about one step, so it names
    /// neither a workflow nor a step and carries the role's ARN as its `resourceArn`.
    ///
    /// A plan covers exactly two Regions (`regions` is `@length(min: 2, max: 2)`) and a
    /// switch shifts traffic between them in either direction, so a step that drives
    /// regional resources needs one configured in EACH of them. Every execution block that
    /// drives such resources says which Region each one is for — a Region-keyed map
    /// (`RegionAuroraClusterMap`, `RdsDbInstanceArnMap`, `RegionEventSourceMappingMap`,
    /// `RegionSsmDocumentMap`, `RegionAndRoutingControls`, `RegionAuroraInstanceArnMap`), a
    /// resource ARN whose fourth segment is its Region, or a record set's own `region` —
    /// and several of those maps are modelled `@length(min: 1)`, so a configuration naming
    /// only one of the two Regions passes validation and is exactly what an evaluation has
    /// to flag. A block that drives nothing regional (a manual approval, a nested plan) has
    /// no Region to leave out and raises nothing.
    ///
    /// The warnings are derived from the stored plan on every read, so they are a function
    /// of the record: [`ResourceWarning::version`] is the plan version they were derived
    /// from and `warningUpdatedTime` is when that version was written, which is when the
    /// configuration last changed.
    pub fn evaluation_warnings(
        &self,
        execution_role_refusal: Option<String>,
    ) -> Vec<ResourceWarning> {
        let version = self.version();
        let updated_at = self.plan.updated_at.unwrap_or(DateTime::from_secs(0));
        let covered: BTreeSet<&str> = self.plan.regions.iter().map(String::as_str).collect();
        let regions = self.plan.regions.join(", ");
        let mut warnings = Vec::new();
        if let Some(warning_message) = execution_role_refusal {
            warnings.push(ResourceWarning {
                workflow: None,
                version: version.clone(),
                step_name: None,
                resource_arn: Some(self.plan.execution_role.clone()),
                warning_status: WARNING_STATUS_ACTIVE.to_string(),
                warning_updated_time: updated_at,
                warning_message,
            });
        }
        for workflow in &self.plan.workflows {
            // A stored workflow carries no `name` member, so the warning names it the only
            // two ways the record can: the action it performs and its own description.
            let origin = MinimalWorkflow {
                action: Some(workflow.workflow_target_action.clone()),
                name: workflow.workflow_description.clone(),
            };
            for step in flattened_steps(workflow.steps.as_deref().unwrap_or_default()) {
                let resources = regional_resources(&step.execution_block_configuration);
                if resources.is_empty() {
                    continue;
                }
                let block = &step.execution_block_type;
                let named: BTreeSet<&str> =
                    resources.iter().map(|r| r.region.as_str()).collect();
                for region in &self.plan.regions {
                    if named.contains(region.as_str()) {
                        continue;
                    }
                    warnings.push(ResourceWarning {
                        workflow: Some(origin.clone()),
                        version: version.clone(),
                        step_name: Some(step.name.clone()),
                        resource_arn: None,
                        warning_status: WARNING_STATUS_ACTIVE.to_string(),
                        warning_updated_time: updated_at,
                        warning_message: format!(
                            "The {block} execution block of step {} configures no resource in \
                             {region}. A Region switch shifts traffic between both of the \
                             plan's Regions ({regions}), so the step needs a resource \
                             configured in each of them.",
                            step.name
                        ),
                    });
                }
                for resource in resources.iter().filter(|r| !covered.contains(r.region.as_str()))
                {
                    let subject = match resource.arn.as_deref() {
                        Some(arn) => format!("the resource {arn}"),
                        None => "a resource".to_string(),
                    };
                    warnings.push(ResourceWarning {
                        workflow: Some(origin.clone()),
                        version: version.clone(),
                        step_name: Some(step.name.clone()),
                        resource_arn: resource.arn.clone(),
                        warning_status: WARNING_STATUS_ACTIVE.to_string(),
                        warning_updated_time: updated_at,
                        warning_message: format!(
                            "The {block} execution block of step {} configures {subject} in {}, \
                             which is not one of the plan's Regions ({regions}).",
                            step.name, resource.region
                        ),
                    });
                }
            }
        }
        warnings
    }
}

/// The `EvaluationStatus` of a plan whose evaluation produced `warnings`: a plan with an
/// active warning needs a correction, and one with none passed.
///
/// It is decided from EVERY warning of the plan, never from one page of them.
pub fn evaluation_state(warnings: &[ResourceWarning]) -> String {
    if warnings
        .iter()
        .any(|warning| warning.warning_status == WARNING_STATUS_ACTIVE)
    {
        EVALUATION_ACTION_REQUIRED.to_string()
    } else {
        EVALUATION_PASSED.to_string()
    }
}

/// One regional resource an execution block configures: the Region it is configured for,
/// and the ARN identifying it when the configuration records one.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct RegionalResource {
    region: String,
    arn: Option<String>,
}

impl RegionalResource {
    /// The resource an ARN names, or `None` when the ARN names no Region — a global
    /// resource (an IAM role, a Region switch plan) is not configured for a Region, so it
    /// is not evidence that any Region is covered.
    fn of_arn(arn: &str) -> Option<Self> {
        Some(Self {
            region: arn_region(arn)?.to_string(),
            arn: Some(arn.to_string()),
        })
    }

    /// The resource a Region-keyed configuration entry names: the Region is the key the
    /// configuration files it under, whatever Region its own ARN names.
    fn of_region(region: &str, arn: Option<&str>) -> Self {
        Self {
            region: region.to_string(),
            arn: arn.map(str::to_string),
        }
    }
}

/// The Region an ARN names, or `None` when its Region segment is empty.
///
/// An ARN is `arn:<partition>:<service>:<region>:<account>:<resource>`, so the Region is
/// its fourth colon-separated segment; a global resource leaves that segment empty.
fn arn_region(arn: &str) -> Option<&str> {
    arn.split(':').nth(3).filter(|region| !region.is_empty())
}

/// The regional resources one execution block configures, sorted and deduplicated so the
/// warnings derived from them are in the same order on every read (several of the
/// configurations hold their entries in a hash map).
///
/// A block that drives nothing regional yields none: a manual approval waits inside this
/// service, a nested Region switch plan is named by a Region-less ARN, and a parallel
/// block holds only the steps walked separately by [`flattened_steps`].
fn regional_resources(config: &ExecutionBlockConfiguration) -> Vec<RegionalResource> {
    let mut resources: Vec<RegionalResource> = match config {
        ExecutionBlockConfiguration::customActionLambdaConfig(config) => config
            .lambdas
            .iter()
            .filter_map(|lambda| RegionalResource::of_arn(lambda.arn.as_deref()?))
            .collect(),
        ExecutionBlockConfiguration::ec2AsgCapacityIncreaseConfig(config) => config
            .asgs
            .iter()
            .filter_map(|asg| RegionalResource::of_arn(asg.arn.as_deref()?))
            .collect(),
        ExecutionBlockConfiguration::ecsCapacityIncreaseConfig(config) => config
            .services
            .iter()
            .flat_map(|service| [service.service_arn.as_deref(), service.cluster_arn.as_deref()])
            .flatten()
            .filter_map(RegionalResource::of_arn)
            .collect(),
        ExecutionBlockConfiguration::eksResourceScalingConfig(config) => config
            .eks_clusters
            .iter()
            .flatten()
            .filter_map(|cluster| RegionalResource::of_arn(&cluster.cluster_arn))
            .collect(),
        ExecutionBlockConfiguration::globalAuroraConfig(config) => config
            .database_cluster_arns
            .iter()
            .filter_map(|arn| RegionalResource::of_arn(arn))
            .collect(),
        ExecutionBlockConfiguration::documentDbConfig(config) => config
            .database_cluster_arns
            .iter()
            .filter_map(|arn| RegionalResource::of_arn(arn))
            .collect(),
        ExecutionBlockConfiguration::arcRoutingControlConfig(config) => config
            .region_and_routing_controls
            .iter()
            .flat_map(|(region, controls)| {
                // A Region with no routing control still names the Region it is
                // configured for.
                if controls.is_empty() {
                    return vec![RegionalResource::of_region(region, None)];
                }
                controls
                    .iter()
                    .map(|control| {
                        RegionalResource::of_region(region, Some(&control.routing_control_arn))
                    })
                    .collect()
            })
            .collect(),
        ExecutionBlockConfiguration::lambdaEventSourceMappingConfig(config) => config
            .region_event_source_mappings
            .iter()
            .map(|(region, mapping)| RegionalResource::of_region(region, Some(&mapping.arn)))
            .collect(),
        ExecutionBlockConfiguration::auroraServerlessScalingConfig(config) => config
            .region_database_cluster_arns
            .iter()
            .map(|(region, arn)| RegionalResource::of_region(region, Some(arn)))
            .collect(),
        ExecutionBlockConfiguration::auroraProvisionedScalingConfig(config) => config
            .region_database_cluster_arns
            .iter()
            .chain(config.instance_arns.iter())
            .map(|(region, arn)| RegionalResource::of_region(region, Some(arn)))
            .collect(),
        ExecutionBlockConfiguration::neptuneGlobalDatabaseConfig(config) => config
            .region_database_cluster_arns
            .iter()
            .map(|(region, arn)| RegionalResource::of_region(region, Some(arn)))
            .collect(),
        ExecutionBlockConfiguration::rdsPromoteReadReplicaConfig(config) => config
            .db_instance_arn_map
            .iter()
            .map(|(region, arn)| RegionalResource::of_region(region, Some(arn)))
            .collect(),
        ExecutionBlockConfiguration::rdsCreateCrossRegionReadReplicaConfig(config) => config
            .db_instance_arn_map
            .iter()
            .map(|(region, arn)| RegionalResource::of_region(region, Some(arn)))
            .collect(),
        ExecutionBlockConfiguration::rdsSwitchoverReadReplicaConfig(config) => config
            .db_instance_arn_map
            .iter()
            .map(|(region, arn)| RegionalResource::of_region(region, Some(arn)))
            .collect(),
        ExecutionBlockConfiguration::ssmSendCommandConfig(config) => config
            .region_documents
            .iter()
            .map(|(region, document)| {
                RegionalResource::of_region(region, Some(&document.document_arn))
            })
            .collect(),
        ExecutionBlockConfiguration::route53HealthCheckConfig(config) => config
            .record_sets
            .iter()
            .flatten()
            .filter_map(|record_set| {
                Some(RegionalResource::of_region(
                    record_set.region.as_deref()?,
                    None,
                ))
            })
            .collect(),
        ExecutionBlockConfiguration::executionApprovalConfig(_)
        | ExecutionBlockConfiguration::regionSwitchPlanConfig(_)
        | ExecutionBlockConfiguration::parallelConfig(_) => Vec::new(),
    };
    resources.sort();
    resources.dedup();
    resources
}

/// The resources ONE execution block names, as `ExecutionEvent$resources` reports them for
/// an event about the step that configures it: the ARNs of the resources the block drives,
/// in ascending order and each once, so the list is the same on every read of the same
/// block (several of the configurations hold their entries in a hash map).
///
/// A block that names no resource of its own yields none: a manual approval waits inside
/// this service, a Route 53 health check names a hosted zone and a record rather than an
/// ARN, and a parallel block holds only the steps it nests, each of which is a step in its
/// own right carrying the resources of the block IT configures. A nested Region switch plan
/// is named by a Region-less ARN, which is still the resource that block drives, so it is
/// taken from the configuration here; every other block names its resources by ARNs
/// carrying the Region they are in, which is how [`regional_resources`] — the one walk over
/// a block's configured resources — collects them.
fn block_resources(config: &ExecutionBlockConfiguration) -> Vec<String> {
    let mut resources: Vec<String> = match config {
        ExecutionBlockConfiguration::regionSwitchPlanConfig(config) => {
            ::std::vec![config.arn.clone()]
        }
        config => regional_resources(config)
            .into_iter()
            .filter_map(|resource| resource.arn)
            .collect(),
    };
    resources.sort();
    resources.dedup();
    resources
}

/// Every step `steps` holds, in document order, descending into the steps a `Parallel`
/// block nests — each nested step is a step of the workflow, evaluated as one and, in an
/// execution of that workflow, run as one ([`PlannedStep`]).
///
/// This is the one walk every projection of a workflow's steps reads — the evaluation's
/// warnings, the execution's step list and the Route 53 health checks the plan configures
/// — so none of them can disagree about which steps belong to a workflow.
///
/// The walk keeps its own stack rather than recursing: how deeply `parallelConfig` nests
/// is chosen by whoever created the plan, so recursion would let one request grow the
/// call stack.
pub fn flattened_steps(steps: &[Step]) -> Vec<&Step> {
    let mut flattened = Vec::new();
    let mut pending: Vec<&Step> = steps.iter().rev().collect();
    while let Some(step) = pending.pop() {
        flattened.push(step);
        if let ExecutionBlockConfiguration::parallelConfig(nested) =
            &step.execution_block_configuration
        {
            pending.extend(nested.steps.iter().rev());
        }
    }
    flattened
}

/// Collect the `(hostedZoneId, recordName, region)` triples the `Route53HealthCheck`
/// blocks reachable from `steps` name.
///
/// Which steps are reachable is [`flattened_steps`]' rule and only its rule, so the
/// health-check projection and the plan's evaluation can never disagree about which steps
/// belong to a workflow. The walk's order is immaterial here: the triples go into a set
/// the caller reports in ascending order of the triple.
///
/// A block that singles out no record set is taken to configure the record it names in
/// each of `plan_regions`, the Regions the plan covers: `region` is required on the
/// reported health check, and a switch moves the record's traffic between exactly those
/// Regions.
fn collect_route53_health_checks(
    steps: &[Step],
    plan_regions: &[String],
    found: &mut BTreeSet<(String, String, String)>,
) {
    for step in flattened_steps(steps) {
        let ExecutionBlockConfiguration::route53HealthCheckConfig(config) =
            &step.execution_block_configuration
        else {
            continue;
        };
        let named: Vec<&String> = config
            .record_sets
            .iter()
            .flatten()
            .filter_map(|record_set| record_set.region.as_ref())
            .collect();
        let regions: Vec<&String> = if named.is_empty() {
            plan_regions.iter().collect()
        } else {
            named
        };
        for region in regions {
            found.insert((
                config.hosted_zone_id.clone(),
                config.record_name.clone(),
                region.clone(),
            ));
        }
    }
}

/// What the clock needs to know about one step of the workflow an execution runs,
/// captured when the execution is created so a later edit of the plan cannot change what
/// a running execution does.
///
/// It sits beside the modelled [`StepState`] projection (same order, same length): the
/// projection is what the API reports, this is what decides the next transition.
#[derive(Debug, Clone)]
pub struct PlannedStep {
    /// The step's name, as `StepState$name` reports it.
    pub name: String,
    /// What the clock does when it reaches the step, decided by the kind of execution
    /// block the step configures.
    pub block: PlannedBlock,
    /// The step's own `Step$executionBlockType`, as `ExecutionEvent$executionBlockType`
    /// reports it for every event about this step. `@required` on `Step`, so a stored step
    /// always carries one.
    pub block_type: String,
    /// The resources the step's execution block names, as `ExecutionEvent$resources`
    /// reports them for every event about this step ([`block_resources`]); empty for a
    /// block that names none.
    pub resources: Vec<String>,
}

/// What the clock does with one step's execution block when it reaches it.
#[derive(Debug, Clone)]
pub enum PlannedBlock {
    /// A manual-approval block: the one execution block whose work is inside THIS service.
    /// The clock stops at it for the window its configuration gives the approval, and
    /// `ApprovePlanExecutionStep` is what moves it on.
    ManualApproval(Duration),
    /// A `CustomActionLambda` block: its AWS Lambda functions are INVOKED, and what they
    /// answer is what the step comes to (see [`custom_action_lambda`]).
    ///
    /// `timeout` is how long the invocations have to come back, from the block's own
    /// configuration ([`block_timeout`]): an invocation still outstanding at its end is one
    /// the step never got an answer to.
    CustomActionLambda {
        action: custom_action_lambda::LambdaCustomAction,
        timeout: Duration,
    },
    /// A `Parallel` block: it configures no work of its own, only the steps it nests, and
    /// each of those is a step of the workflow performed by the kind of block IT configures
    /// (they are walked into the execution's step list by [`flattened_steps`]). So the
    /// clock passes THROUGH this step: there is nothing to perform and nothing to wait for,
    /// and the steps it nests carry the outcomes of the work the block groups.
    NestedStepsOnly,
    /// Every other block type: it drives another service's resources, which this emulator
    /// does not run, so it is a step nothing performs.
    Unperformable,
}

impl PlannedStep {
    /// The clock's plan for one step of a stored workflow, for an execution shifting
    /// traffic between `regions`.
    pub fn of(step: &Step, regions: &custom_action_lambda::ExecutionRegions) -> Self {
        let block = match &step.execution_block_configuration {
            ExecutionBlockConfiguration::executionApprovalConfig(config) => {
                PlannedBlock::ManualApproval(block_timeout(config.timeout_minutes))
            }
            ExecutionBlockConfiguration::customActionLambdaConfig(config) => {
                PlannedBlock::CustomActionLambda {
                    action: custom_action_lambda::LambdaCustomAction::of(config, regions),
                    timeout: block_timeout(config.timeout_minutes),
                }
            }
            // A parallel block drives no resource of its own ([`regional_resources`]): what
            // it configures is the steps it nests, which are steps of this execution in
            // their own right.
            ExecutionBlockConfiguration::parallelConfig(_) => PlannedBlock::NestedStepsOnly,
            _ => PlannedBlock::Unperformable,
        };
        Self {
            name: step.name.clone(),
            block,
            block_type: step.execution_block_type.clone(),
            resources: block_resources(&step.execution_block_configuration),
        }
    }
}

/// What an event about one step of an execution reports about that step: the three
/// members `ExecutionEvent` carries for the step it is about, read from ONE position of
/// the execution's step list ([`ComAmazonawsArcregionswitchArcregionswitchState::event_step`]).
#[derive(Debug, Clone)]
struct EventStep {
    /// `ExecutionEvent$stepName`.
    name: Option<String>,
    /// `ExecutionEvent$executionBlockType`: the type of execution block the step
    /// configures.
    block_type: Option<String>,
    /// `ExecutionEvent$resources`: the resources that block names, and none when it names
    /// none.
    resources: Option<Vec<String>>,
}

/// How long a step waits on its execution block, from the block's own configuration.
///
/// AWS documents the window on the block itself — `timeoutMinutes` ("The timeout value
/// specified for the configuration", `@range(min: 1)`, `@default: 60`) on both
/// `ExecutionApprovalConfiguration` and `CustomActionLambdaConfiguration` — so the
/// configured value is what is waited: for an approval the window the decision has, and for
/// a custom action the window its Lambda invocations have to come back in. This is not a
/// duration the emulator chooses. A value the model does not admit falls back to its
/// documented default.
fn block_timeout(timeout_minutes: i32) -> Duration {
    let minutes = u64::try_from(timeout_minutes)
        .ok()
        .filter(|minutes| *minutes >= 1)
        .unwrap_or(DEFAULT_BLOCK_TIMEOUT_MINUTES);
    Duration::from_secs(minutes * 60)
}

/// One execution of a plan, as this emulator persists it.
#[derive(Debug, Clone)]
pub struct StoredExecution {
    pub plan_arn: String,
    pub execution_id: String,
    /// Where this execution sits in the order the plan's executions were STARTED: the
    /// store's monotonic seed ([`ComAmazonawsArcregionswitchArcregionswitchState::next_seed`])
    /// at the instant it was started, so later starts carry greater values and no two
    /// executions share one.
    ///
    /// It is this execution's identity in the history `ListPlanExecutions` reports — the
    /// listing reports that history newest first, so its keys are these values in
    /// descending order and a token can name the execution a page ended on rather than how
    /// far into the history it sat ([`page_after`]).
    pub sequence: u64,
    /// The plan `version` this execution was started against.
    pub plan_version: String,
    /// The plan AS IT STOOD at that version, captured when the execution started, with its
    /// `version` member carrying [`Self::plan_version`].
    ///
    /// An execution runs ONE version of a plan: the version is pinned above and the steps
    /// below are captured with it, so what this service reports about the run describes that
    /// one version however often the plan is written afterwards. Reading the plan record
    /// live instead would report a configuration the run never had beside the version it
    /// did, and `stepStates` built from a workflow the reported `plan` no longer carries.
    pub plan: Plan,
    pub comment: Option<String>,
    pub mode: String,
    pub action: String,
    pub execution_state: String,
    pub execution_region: String,
    pub activate_region: Option<String>,
    pub deactivate_region: Option<String>,
    pub recovery_execution_id: Option<String>,
    pub start_time: DateTime,
    pub end_time: Option<DateTime>,
    pub updated_at: DateTime,
    pub step_states: Vec<StepState>,
    /// What the clock needs to know about each of those steps, in the same order.
    pub planned_steps: Vec<PlannedStep>,
    /// The execution's events, oldest first, as `ListPlanExecutionEvents` reports them,
    /// at most [`MAX_EVENTS_PER_EXECUTION`] of them: a caller that keeps asking for
    /// updates (pausing and resuming, say) appends events after the workflow's own, so
    /// the timeline has a ceiling and drops its oldest event at it.
    pub events: Vec<ExecutionEvent>,
    /// How many events this execution's timeline has dropped from its head at the ceiling
    /// above, so the event at index `i` of [`Self::events`] is the
    /// `events_evicted + i`-th event the execution ever appended.
    ///
    /// That running count is each event's identity in the timeline
    /// `ListPlanExecutionEvents` reports: the timeline grows at its tail and is evicted
    /// from its head, so an absolute ordinal names the same event for the whole of a walk
    /// while an index into what is currently stored does not ([`page_after`]).
    pub events_evicted: u64,
    /// When the clock owes this execution its next transition; `None` once it owes none —
    /// because the execution has reached a state it never leaves, or because it is waiting
    /// for a call (an approval) rather than for the clock.
    pub outcome_due_at: Option<SystemTime>,
    /// The `ExecutionState` a `pause` interrupted, so a `resume` puts the execution back
    /// where it stood instead of guessing a state for it; `None` whenever the execution is
    /// not paused, and `None` for one stopped on a step whose own outcome failed, which
    /// stands on that STEP rather than in an interrupted state
    /// ([`Self::step_failure_stopped_on`]).
    pub resumes_to: Option<String>,
    /// What the clock still owed the execution when a `pause` stopped it — the rest of a
    /// manual-approval window, say. A `resume` serves that remainder from the instant it
    /// is called, so a pause costs the execution no progress and takes none away either;
    /// `None` when the clock owed it nothing, or the execution is not paused.
    pub owed_on_resume: Option<Duration>,
    /// The report the plan's `reportConfiguration` had generated for this execution, as
    /// `generatedReportDetails` reports it.
    ///
    /// `None` while the execution has generated none: it has not ended, its plan configures
    /// no report generation, or nothing answered the write
    /// ([`execution_reports::PendingReport::generate`]).
    pub generated_report: Option<GeneratedReport>,
    /// Whether the report the END of this execution owed has already been queued for
    /// generation, so one execution generates ONE report however many times its ending is
    /// settled.
    pub report_requested: bool,
}

impl StoredExecution {
    /// This execution's key in the history `ListPlanExecutions` pages, from
    /// [`Self::sequence`].
    pub fn listing_key(&self) -> String {
        ordinal_key(self.sequence)
    }

    /// The key of the event at `index` of [`Self::events`] in the timeline
    /// `ListPlanExecutionEvents` pages: its ordinal among every event this execution ever
    /// appended, the head the timeline has dropped included
    /// ([`Self::events_evicted`]).
    pub fn event_key(&self, index: usize) -> String {
        ordinal_key(
            self.events_evicted
                .saturating_add(u64::try_from(index).unwrap_or(u64::MAX)),
        )
    }

    /// Whether the execution has reached a state it never leaves, so the plan is free.
    pub fn is_terminal(&self) -> bool {
        TERMINAL_EXECUTION_STATES.contains(&self.execution_state.as_str())
    }

    /// Whether the execution stands in a state a `resume` lifts.
    pub fn is_paused(&self) -> bool {
        PAUSED_EXECUTION_STATES.contains(&self.execution_state.as_str())
    }

    /// Record on this execution the `comment` one operator call carried.
    ///
    /// The rule every call that carries an `ExecutionComment` about an execution follows —
    /// `ApprovePlanExecutionStep`, `CancelPlanExecution`, `UpdatePlanExecution` and
    /// `UpdatePlanExecutionStep` alike: the comment the request carries is what the
    /// execution reports from then on, whatever the call did to it, and a request carrying
    /// none leaves the comment the execution already reports where it is. It lives here, in
    /// the one place every one of those transitions writes it, so a transition cannot
    /// implement the rule by forgetting it.
    ///
    /// The event a call appends records the comment too ([`Self::comment`] is the
    /// execution's own record, the event's `description` the event's), which is a separate
    /// record and does not stand in for this one.
    fn record_comment(&mut self, comment: &Option<String>) {
        if comment.is_some() {
            self.comment = comment.clone();
        }
    }

    /// The position of the step the execution is waiting for an approval decision on.
    pub fn step_awaiting_approval(&self) -> Option<usize> {
        self.step_states
            .iter()
            .position(|step| step.status.as_deref() == Some(STEP_PENDING_APPROVAL))
    }

    /// The position of the step whose execution block is BEING performed, while one is.
    pub fn step_being_performed(&self) -> Option<usize> {
        self.step_states
            .iter()
            .position(|step| step.status.as_deref() == Some(STEP_RUNNING))
    }

    /// The position of the step the execution is STOPPED on — the one step an operator call
    /// can still move it off.
    ///
    /// An execution stands on the step whose outcome it is waiting for: a manual approval
    /// waiting for a decision, or a block being performed. It also stands on the step whose
    /// negative outcome stopped it ([`PAUSED_BY_FAILED_STEP`]) — the latest such step, since
    /// the clock reaches the steps in order — including while an operator's pause holds that
    /// same state ([`Self::resumes_to`]). Every other step is either in front of the
    /// execution (the clock has not reached it) or behind it.
    ///
    /// `None` when the execution stands on no step at all: between steps, before the clock
    /// has started it, or past the end of its workflow.
    pub fn step_stopped_on(&self) -> Option<usize> {
        self.step_awaiting_approval()
            .or_else(|| self.step_being_performed())
            .or_else(|| self.step_failure_stopped_on())
    }

    /// The position of the step whose own negative outcome ([`STEP_FAILED`]) is what the
    /// execution is stopped on — the latest such step, since the clock reaches the steps in
    /// order.
    ///
    /// That is the execution at [`PAUSED_BY_FAILED_STEP`], and one whose pause recorded that
    /// stop as the state to go back to ([`Self::resumes_to`]). It is the step a `resume`
    /// goes back to: the execution stands on it, so what the resume puts it back into is
    /// performing THAT step again rather than the step behind it (see
    /// [`apply_execution_update`][apply]).
    ///
    /// `None` for every other execution: one that is between steps, one waiting on a step's
    /// outcome, and one that has ended.
    ///
    /// [apply]: ComAmazonawsArcregionswitchArcregionswitchState::apply_execution_update
    pub fn step_failure_stopped_on(&self) -> Option<usize> {
        let stopped_by_a_failure = self.execution_state == PAUSED_BY_FAILED_STEP
            || (self.execution_state == PAUSED_BY_OPERATOR
                && self.resumes_to.as_deref() == Some(PAUSED_BY_FAILED_STEP));
        if !stopped_by_a_failure {
            return None;
        }
        self.step_states
            .iter()
            .enumerate()
            .rfind(|(_, step)| step.status.as_deref() == Some(STEP_FAILED))
            .map(|(index, _)| index)
    }

    /// Whether the execution has GOT PAST the step at `index`, so an operator call has
    /// nothing left to take out of its way there.
    ///
    /// A step is got past when it reached an outcome an operator can no longer move it out
    /// of ([`SETTLED_STEP_STATUSES`]), and also when it reached a negative outcome of its
    /// own ([`STEP_FAILED`]) while the execution is no longer stopped on it
    /// ([`Self::step_failure_stopped_on`]): the execution stands somewhere else, so there is
    /// nothing of this step left in its way. A failure is never stepped over while the
    /// execution is still running — a `resume` goes back TO the failed step and `skip`
    /// records the step it takes out of the way — so what this covers is an execution that
    /// ENDED around the failure.
    ///
    /// A step the clock has NOT reached is not got past: it is still in front of the
    /// execution.
    pub fn step_got_past(&self, index: usize) -> bool {
        let Some(status) = self
            .step_states
            .get(index)
            .and_then(|step| step.status.as_deref())
        else {
            return false;
        };
        SETTLED_STEP_STATUSES.contains(&status)
            || (status == STEP_FAILED && self.step_failure_stopped_on() != Some(index))
    }

    /// The position of the first step the clock has not reached yet.
    pub fn next_unreached_step(&self) -> Option<usize> {
        self.step_states
            .iter()
            .position(|step| step.status.as_deref() == Some(STEP_NOT_STARTED))
    }

    /// Whether the clock has not reached `step` yet, so an execution-level mode switch is
    /// still free to re-point it.
    fn step_not_reached(step: &StepState) -> bool {
        step.status
            .as_deref()
            .is_none_or(|status| status == STEP_NOT_STARTED)
    }

    /// Whether re-pointing this execution, and every step the clock has not reached, at
    /// `mode` would change anything.
    ///
    /// The execution's own mode does not answer that on its own: one step can have been
    /// re-pointed by itself (`UpdatePlanExecutionStep`), which leaves a step the clock has
    /// not reached pointed at a mode the execution is not running, and re-pointing it is
    /// then exactly what the switch is for.
    pub fn mode_switch_changes(&self, mode: &str) -> bool {
        self.mode != mode
            || self.step_states.iter().any(|step| {
                Self::step_not_reached(step) && step.step_mode.as_deref() != Some(mode)
            })
    }

    /// The position of the step a call that names `name` is about.
    ///
    /// A step name stands for a POSITION, not for one step: `Step$name` is a plain string,
    /// `Steps` is a plain list with no uniqueness over it, and an execution's step list is
    /// the concatenation of the steps of every workflow its action selects, so one name can
    /// name several positions of one execution. A call that addresses a step by name is
    /// about the occurrence the execution can still act on, in this order:
    ///
    /// * the step the execution is STANDING on — waiting for a decision on it, or
    ///   performing it — when that step carries the name;
    /// * otherwise the earliest occurrence the execution is not done with
    ///   ([`Self::step_got_past`]): the step a negative outcome STOPPED it on, or one the
    ///   clock has not reached;
    /// * otherwise, every occurrence being one it is done with, the last of
    ///   them — the one the execution most recently stood on, which is the outcome a caller
    ///   asking about a name it can no longer act on is told about.
    ///
    /// `None` when the execution runs no step of that name at all.
    pub fn step_named(&self, name: &str) -> Option<usize> {
        let occurrences = || {
            self.step_states
                .iter()
                .enumerate()
                .filter(move |(_, step)| step.name.as_deref() == Some(name))
        };
        let standing = self
            .step_awaiting_approval()
            .or_else(|| self.step_being_performed());
        occurrences()
            .map(|(index, _)| index)
            .find(|index| standing == Some(*index))
            .or_else(|| {
                occurrences()
                    .map(|(index, _)| index)
                    .find(|index| !self.step_got_past(*index))
            })
            .or_else(|| occurrences().next_back().map(|(index, _)| index))
    }

    /// The recovery time this execution has measured, as `actualRecoveryTime` reports it:
    /// the span from the instant it started to the instant it ended, and none while it has
    /// not ended (see [`measured_recovery_time`]).
    pub fn actual_recovery_time(&self) -> Option<String> {
        measured_recovery_time(self.start_time, self.end_time)
    }

    /// The report generated for this execution, as `generatedReportDetails` reports it: the
    /// one report (`GeneratedReportDetails` is `@length(0..1)`), or none while the execution
    /// has generated none.
    pub fn generated_report_details(&self) -> Option<Vec<GeneratedReport>> {
        self.generated_report
            .clone()
            .map(|report| ::std::vec![report])
    }

    /// The `AbbreviatedExecution` projection `ListPlanExecutions` reports: the execution
    /// record without the per-step detail, the plan and the report `GetPlanExecution`
    /// adds.
    pub fn as_abbreviated_execution(&self) -> AbbreviatedExecution {
        AbbreviatedExecution {
            plan_arn: self.plan_arn.clone(),
            execution_id: self.execution_id.clone(),
            version: Some(self.plan_version.clone()),
            updated_at: Some(self.updated_at),
            comment: self.comment.clone(),
            start_time: self.start_time,
            end_time: self.end_time,
            mode: self.mode.clone(),
            execution_state: self.execution_state.clone(),
            execution_action: self.action.clone(),
            execution_region: self.execution_region.clone(),
            recovery_execution_id: self.recovery_execution_id.clone(),
            actual_recovery_time: self.actual_recovery_time(),
        }
    }
}

/// What a `clientToken` recorded, so a replay of `StartPlanExecution` returns the first
/// execution and a reuse with different parameters is refused.
#[derive(Debug, Clone)]
pub struct TokenRecord {
    /// The request parameters the token was first used with.
    pub fingerprint: String,
    pub plan_arn: String,
    pub execution_id: String,
    /// Where this record sits in the FIFO that bounds the token cache.
    pub recorded_at: u64,
}

/// The ONE transition the clock owes an execution, decided from the step it stands on.
enum Advance {
    /// Stop at the manual-approval step at this position, for the window given.
    HoldForApproval { index: usize, window: Duration },
    /// Perform the `CustomActionLambda` block of the step at this position: its functions
    /// are invoked once the store lock is gone, and
    /// [`ComAmazonawsArcregionswitchArcregionswitchState::complete_lambda_step`] applies
    /// what they answered, inside `timeout`.
    PerformLambda {
        index: usize,
        action: custom_action_lambda::LambdaCustomAction,
        timeout: Duration,
    },
    /// The step at this position configures no work of its own — a `Parallel` block, which
    /// holds only the steps it nests — so there is nothing to perform and nothing to wait
    /// for: it is done the instant the clock reaches it, and the steps it nests follow it.
    PassThrough(usize),
    /// The step at this position is an execution block this emulator cannot perform.
    UnsupportedStep(usize),
    /// The step at this position was being performed and its block's timeout has closed
    /// with no answer from the invocation.
    PerformanceWindowClosed(usize),
    /// The approval window of the step at this position has closed undecided.
    ApprovalWindowClosed(usize),
    /// No step is left to reach.
    WorkflowDone,
}

/// One step whose execution block the clock has REACHED and that is being performed: what
/// to invoke, and which step of which execution the outcome belongs to.
///
/// Queued by [`ComAmazonawsArcregionswitchArcregionswitchState::settle`], which holds the
/// store lock and so cannot perform anything itself, and drained by [`settle_due`] — the
/// one entry point every handler settles through. Bounded by the executions that exist:
/// an execution whose step is being performed is owed no further transition until the
/// outcome is applied, so it queues at most one entry at a time.
#[derive(Debug, Clone)]
pub struct PendingLambdaStep {
    /// The execution the step belongs to, as `(plan ARN, executionId)`.
    pub key: (String, String),
    /// The step's position in that execution's step list.
    pub index: usize,
    /// The execution metadata every invocation of the block carries.
    pub metadata: custom_action_lambda::InvocationMetadata,
    /// The functions to invoke.
    pub action: custom_action_lambda::LambdaCustomAction,
}

/// What [`ComAmazonawsArcregionswitchArcregionswitchState::apply_approval`] found when it
/// tried to decide a step, so `ApprovePlanExecutionStep` can answer the right modelled
/// failure for each case.
#[derive(Debug)]
pub enum ApprovalOutcome {
    /// The decision was applied.
    Applied,
    /// This emulator holds no plan under that ARN.
    NoSuchPlan,
    /// The addressed execution has reached a state it never leaves, so the plan is
    /// ongoing no execution this decision could apply to — whatever OTHER execution of
    /// the same plan may be running, which is no business of a decision addressed at this
    /// one.
    ExecutionEnded,
    /// This plan holds no execution with that id.
    NoSuchExecution,
    /// The execution runs no step of that name.
    NoSuchStep,
    /// The step is not waiting for a decision; it reports `status`.
    NotAwaitingApproval { status: String },
}

/// What `UpdatePlanExecution` asks of an execution, parsed from the modelled
/// `UpdatePlanExecutionAction` the request carries
/// (`smithy_query(query="shape", shape="UpdatePlanExecutionAction", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`:
/// `pause | resume | switchToGraceful | switchToUngraceful`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutionUpdate {
    /// Stop the clock on the execution, recording what it still owed.
    Pause,
    /// Put a paused execution back where it stood and let the clock drive it again.
    Resume,
    /// Run the rest of the workflow in this [`ExecutionMode`][MODE_GRACEFUL].
    SwitchMode(&'static str),
}

impl ExecutionUpdate {
    /// The update one modelled `UpdatePlanExecutionAction` value asks for; `None` for a
    /// value the enum does not declare, which the boundary validator has already refused.
    pub fn of(action: &str) -> Option<Self> {
        match action {
            "pause" => Some(Self::Pause),
            "resume" => Some(Self::Resume),
            "switchToGraceful" => Some(Self::SwitchMode(MODE_GRACEFUL)),
            "switchToUngraceful" => Some(Self::SwitchMode(MODE_UNGRACEFUL)),
            _ => None,
        }
    }

    /// What this update would do to the execution, for the message of a refusal that
    /// names the state it was refused from.
    pub fn effect(&self) -> String {
        match self {
            Self::Pause => "paused".to_string(),
            Self::Resume => "resumed".to_string(),
            Self::SwitchMode(mode) => format!("switched to {mode} mode"),
        }
    }
}

/// What [`ComAmazonawsArcregionswitchArcregionswitchState::apply_execution_update`] found
/// when it tried to apply one, so `UpdatePlanExecution` can answer the right modelled
/// failure for each case.
#[derive(Debug)]
pub enum ExecutionUpdateOutcome {
    /// The update was admitted, and whatever it had to change is changed.
    Applied,
    /// This emulator holds no plan under that ARN.
    NoSuchPlan,
    /// That plan holds no execution with that id.
    NoSuchExecution,
    /// The execution reports `state`, which it never leaves: there is no in-progress
    /// execution left to update.
    StateDisallows { state: String },
}

/// What [`ComAmazonawsArcregionswitchArcregionswitchState::cancel_execution`] found when
/// it tried to stop an execution, so `CancelPlanExecution` can answer the right modelled
/// outcome for each case.
#[derive(Debug)]
pub enum CancelOutcome {
    /// The execution was stopped: it reports [`CANCELED`] and the plan is released.
    Canceled,
    /// The execution had already reached a state it never leaves, so there was no
    /// in-progress execution left to stop and nothing changed.
    AlreadyEnded,
    /// This emulator holds no plan under that ARN.
    NoSuchPlan,
    /// That plan holds no execution with that id.
    NoSuchExecution,
}

/// Which of the two resources a `(planArn, executionId)` pair addresses this emulator
/// holds nothing under, as
/// [`ComAmazonawsArcregionswitchArcregionswitchState::execution_addressed`] resolves it.
///
/// The two misses are DIFFERENT refusals: a request whose `planArn` names no plan is
/// answered about the plan, and only a request whose plan IS stored, but holds no
/// execution under the id, is answered about the execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutionMiss {
    /// This emulator holds no plan under that ARN.
    NoSuchPlan,
    /// The plan is stored, and holds no execution with that id.
    NoSuchExecution,
}

impl ExecutionMiss {
    /// The `ResourceNotFoundException` message this miss renders, built from the ARN and
    /// the id the REQUEST carried: [`plan_not_found_message`] for the plan that is not
    /// there, [`execution_not_found_message`] for the execution of a plan that is.
    pub fn message(self, plan_arn: &str, execution_id: &str) -> String {
        match self {
            Self::NoSuchPlan => plan_not_found_message(plan_arn),
            Self::NoSuchExecution => execution_not_found_message(execution_id),
        }
    }
}

/// What `UpdatePlanExecutionStep` asks of ONE step of an execution, parsed from the
/// modelled `UpdatePlanExecutionStepAction` the request carries
/// (`smithy_query(query="shape", shape="UpdatePlanExecutionStepAction", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`:
/// `skip | switchToUngraceful`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepUpdate {
    /// Take the step out of the execution's way: it reports [`STEP_SKIPPED`] without
    /// having been performed, and the workflow carries on past it.
    Skip,
    /// Run this one step in [`MODE_UNGRACEFUL`], leaving the rest of the execution in the
    /// mode it is in.
    SwitchToUngraceful,
}

impl StepUpdate {
    /// The update one modelled `UpdatePlanExecutionStepAction` value asks for; `None` for
    /// a value the enum does not declare, which the boundary validator has already
    /// refused.
    pub fn of(action: &str) -> Option<Self> {
        match action {
            "skip" => Some(Self::Skip),
            "switchToUngraceful" => Some(Self::SwitchToUngraceful),
            _ => None,
        }
    }

    /// What this update would do to the step, for the message of a refusal that names the
    /// status it was refused from.
    pub fn effect(&self) -> &'static str {
        match self {
            Self::Skip => "skipped",
            Self::SwitchToUngraceful => "switched to ungraceful mode",
        }
    }
}

/// What [`ComAmazonawsArcregionswitchArcregionswitchState::apply_step_update`] found when
/// it tried to apply one, so `UpdatePlanExecutionStep` can answer the right failure for
/// each case.
#[derive(Debug)]
pub enum StepUpdateOutcome {
    /// The update was admitted, and whatever it had to change is changed.
    Applied,
    /// This emulator holds no plan under that ARN.
    NoSuchPlan,
    /// That plan holds no execution with that id.
    NoSuchExecution,
    /// That execution runs no step of that name.
    NoSuchStep,
    /// The execution reports `state`, which it never leaves: its steps are past updating.
    ExecutionEnded { state: String },
    /// The step is one the clock has not reached, so there is nothing to skip yet.
    StepNotStarted,
    /// The step has already ended, reporting `status`: what it did is what it did.
    StepEnded { status: String },
}

/// Per-service state for com-amazonaws-arcregionswitch-arcregionswitch. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsArcregionswitchArcregionswitchState {
    /// Plans by ARN, at most [`MAX_PLANS`] of them. A `BTreeMap` so `ListPlans` pages in
    /// a stable order and a token names the ARN to resume after, which is what
    /// [`Self::page_of_plans`] serves.
    pub plans: BTreeMap<String, StoredPlan>,
    /// Executions by `(plan ARN, executionId)`, at most [`MAX_EXECUTIONS_PER_PLAN`] per
    /// plan.
    pub executions: BTreeMap<(String, String), StoredExecution>,
    /// `clientToken` -> the execution it started, at most [`MAX_CLIENT_TOKENS`] of them.
    pub client_tokens: BTreeMap<String, TokenRecord>,
    /// The FIFO order of `client_tokens`, as `recorded_at -> clientToken`, so the oldest
    /// record can be evicted in log time instead of by scanning the cache.
    client_token_order: BTreeMap<u64, String>,
    /// The clock-owed transitions still outstanding, as
    /// `(due instant, plan ARN, executionId)`. Sorted by deadline, so [`Self::settle`]
    /// touches only what is actually due.
    due_transitions: BTreeSet<(SystemTime, String, String)>,
    /// The execution blocks the clock has reached that are performed outside this lock,
    /// waiting for [`settle_due`] to perform them. Drained by the pass that queued them.
    pending_lambda_steps: Vec<PendingLambdaStep>,
    /// The reports the executions that ENDED owe, waiting for [`settle_due`] to write them:
    /// writing one is a call into the account's object store, which this lock cannot be held
    /// across. Drained by the pass that queued them.
    pending_reports: Vec<execution_reports::PendingReport>,
    /// Monotonic seed for the ids this service mints and for the token FIFO.
    seed: u64,
}

impl ComAmazonawsArcregionswitchArcregionswitchState {
    /// The next value of this store's monotonic id seed.
    pub fn next_seed(&mut self) -> u64 {
        self.seed += 1;
        self.seed
    }

    /// The plan a Region-scoped (`...InRegion`) read's `arn` names, resolved from the
    /// Region the call reached: `None` when no plan is stored under that ARN, and when
    /// the plan stored under it does not cover `region`.
    ///
    /// One function so every Region-scoped read resolves its argument the same way. Both
    /// `None` cases are one refusal — from that Region's endpoint there is no such plan —
    /// so both answer [`plan_not_found_message`] at [`PLAN_READ_NOT_FOUND_STATUS`].
    pub fn plan_available_in_region(&self, arn: &str, region: &str) -> Option<&StoredPlan> {
        self.plans
            .get(arn)
            .filter(|record| record.is_available_in_region(region))
    }

    /// The execution a `(planArn, executionId)` pair addresses, or which of the two
    /// resources this emulator holds nothing under.
    ///
    /// Resolving the PLAN first is what distinguishes the two misses: an ARN no plan is
    /// stored under is a miss of the plan, whatever execution id the request carried, and
    /// only a stored plan that holds no execution under the id is a miss of the
    /// execution. One function so every operation addressed at an execution by that pair
    /// — the readers `GetPlanExecution` and `ListPlanExecutionEvents` here, and the
    /// operator calls through their own state methods — tells the two apart alike and
    /// renders each in this service's one wording for it ([`ExecutionMiss::message`]).
    pub fn execution_addressed(
        &self,
        plan_arn: &str,
        execution_id: &str,
    ) -> Result<&StoredExecution, ExecutionMiss> {
        if !self.plans.contains_key(plan_arn) {
            return Err(ExecutionMiss::NoSuchPlan);
        }
        self.executions
            .get(&(plan_arn.to_string(), execution_id.to_string()))
            .ok_or(ExecutionMiss::NoSuchExecution)
    }

    /// One page of the plans this account holds, projected as `AbbreviatedPlan` in ARN
    /// order: what the account-wide listing (`ListPlans`) and the Region-scoped one
    /// (`ListPlansInRegion`) each report.
    ///
    /// `resume_after` is the ARN of the plan the walk last served — the key
    /// [`next_token_key`] recovered from the request's `nextToken`, `None` without one —
    /// `page_size` how many entries the page carries at most, and `include` what narrows
    /// the listing: every stored plan account-wide, and the plans
    /// [`StoredPlan::is_available_in_region`] holds for the Region a Region-scoped listing
    /// was called in. The second element of the pair is the token the NEXT page resumes
    /// from, `None` when this page is the last — so a caller paginating until the token is
    /// null terminates.
    ///
    /// A plan IS its ARN here: the store is keyed by it and pages in its order, so the
    /// page starts at the first selected plan the listing reports after the named one and
    /// a plan created or deleted mid-walk moves no other plan's place in it
    /// ([`page_after`]).
    ///
    /// One function so both listings page alike, and a plan the narrowing excludes is
    /// never served and never ends a page.
    pub fn page_of_plans(
        &self,
        resume_after: Option<&str>,
        page_size: usize,
        include: impl Fn(&StoredPlan) -> bool,
    ) -> (Vec<AbbreviatedPlan>, Option<String>) {
        let selected: Vec<&StoredPlan> = self
            .plans
            .values()
            .filter(|record| include(record))
            .collect();
        // A plan IS its ARN, and the store pages in ARN order.
        let keys: Vec<String> = selected
            .iter()
            .map(|record| record.plan.arn.clone())
            .collect();
        let (page, next_token) = page_after(
            &selected,
            &keys,
            resume_after,
            page_size,
            KeyOrder::Ascending,
        );
        let plans = page
            .iter()
            .map(|record| record.as_abbreviated_plan())
            .collect();
        (plans, next_token)
    }

    /// Apply the state changes the clock already made due at `now`.
    ///
    /// Only clock-owed work: a transition that was owed at `now` even if nobody had
    /// called. EVERY handler runs this first — the reporting ones included, which is
    /// what keeps them from disagreeing with the mutating ones about what the current
    /// state is — and it costs only the transitions that are due, never a walk of the
    /// store.
    ///
    /// The transitions are the workflow's own progression, one step at a time (see
    /// [`Self::advance_execution`]): the clock reaches a step, and the step either stops
    /// the execution for a manual approval, is performed (a `CustomActionLambda` block,
    /// queued here and invoked by [`settle_due`] once this lock is gone), or is one this
    /// emulator cannot perform and fails it. A transition that lands another one in the
    /// past (a long-expired approval window, say) is applied in the same pass, which is
    /// why this loop re-reads the index rather than taking a snapshot of it.
    pub fn settle(&mut self, now: SystemTime) {
        while let Some(next) = self.due_transitions.pop_first() {
            if next.0 > now {
                self.due_transitions.insert(next);
                break;
            }
            let (due, plan_arn, execution_id) = next;
            self.advance_execution(&(plan_arn, execution_id), due);
        }
    }

    /// Take the execution blocks the clock has reached that are performed outside this
    /// lock, leaving none behind. [`settle_due`] is what calls it.
    pub fn take_pending_lambda_steps(&mut self) -> Vec<PendingLambdaStep> {
        std::mem::take(&mut self.pending_lambda_steps)
    }

    /// Take the reports the executions that ended owe, leaving none behind. [`settle_due`]
    /// is what calls it, for the same reason.
    pub fn take_pending_reports(&mut self) -> Vec<execution_reports::PendingReport> {
        std::mem::take(&mut self.pending_reports)
    }

    /// Record the report one execution generated, so every later read of that execution
    /// reports the same one.
    ///
    /// The execution it belongs to may have been evicted while the report was being written
    /// ([`Self::room_for_execution`]), in which case there is nothing left to record it on.
    pub fn record_generated_report(&mut self, key: &(String, String), report: GeneratedReport) {
        if let Some(execution) = self.executions.get_mut(key) {
            execution.generated_report = Some(report);
        }
    }

    /// Apply what one `CustomActionLambda` step's functions answered: `Ok` for an
    /// invocation that performed the step, `Err(why)` for one that did not.
    ///
    /// A performed step reports [`STEP_COMPLETED`] and the execution [`IN_PROGRESS`], with
    /// the clock owing the next step after [`EXECUTION_START_SPAN`] — exactly where an
    /// approved manual approval leaves an execution. A step whose invocation failed
    /// reports [`STEP_FAILED`] and the execution [`FAILED`], with the reason on both the
    /// `stepFailed` and the `executionFailed` event, and the plan released.
    ///
    /// The outcome applies only while the step is still the one being performed: an
    /// execution a caller canceled, or one the step list of which has moved on, is not
    /// moved by what came back. A PAUSED execution keeps its pause — the invocation
    /// already ran, so the step is recorded as what it came to, and the resume is what
    /// drives the workflow on. What that resume is owed is REWRITTEN with the step: the
    /// remainder the pause recorded was the rest of the window the step was being
    /// performed in, and that step is now finished, so the resume puts the execution
    /// between steps with [`EXECUTION_START_SPAN`] owed instead of waiting out a window
    /// nothing is waiting for any more.
    pub fn complete_lambda_step(
        &mut self,
        pending: &PendingLambdaStep,
        outcome: Result<(), String>,
        now: SystemTime,
    ) {
        let key = &pending.key;
        let Some(execution) = self.executions.get(key) else {
            return;
        };
        let performing = execution
            .step_states
            .get(pending.index)
            .and_then(|step| step.status.as_deref())
            == Some(STEP_RUNNING);
        if !performing || execution.is_terminal() {
            return;
        }
        let paused = execution.is_paused();
        let at = reported_instant(now);
        match outcome {
            Ok(()) => {
                self.mark_step(key, pending.index, STEP_COMPLETED, at, true);
                if let Some(execution) = self.executions.get_mut(key) {
                    // The outcome is written onto the record now, pause or no pause, so
                    // this is the instant the execution was last updated at.
                    execution.updated_at = at;
                    if paused {
                        // The step the pause interrupted is finished, so the resume puts
                        // the execution between steps rather than back into the wait for
                        // it.
                        execution.resumes_to = Some(IN_PROGRESS.to_string());
                        execution.owed_on_resume = Some(EXECUTION_START_SPAN);
                    } else {
                        execution.execution_state = IN_PROGRESS.to_string();
                    }
                }
                self.push_detailed_event(
                    key,
                    EVENT_STEP_SUCCEEDED,
                    Some(pending.index),
                    None,
                    None,
                    at,
                );
                if !paused {
                    self.schedule(key, Some(now + EXECUTION_START_SPAN));
                }
            }
            Err(reason) => {
                self.fail_step(key, pending.index, &reason, at);
                if let Some(execution) = self.executions.get_mut(key) {
                    execution.execution_state = FAILED.to_string();
                    execution.updated_at = at;
                    execution.end_time = Some(at);
                    execution.resumes_to = None;
                    execution.owed_on_resume = None;
                }
                self.push_event(key, EVENT_EXECUTION_FAILED, Some(reason), at);
                self.finish_execution(key);
            }
        }
    }

    /// Apply the ONE transition the clock owed `key` at `due`.
    ///
    /// An execution the clock reaches while it is still [`PENDING`] is STARTING: the
    /// workflow is being driven from here on, so an [`EVENT_EXECUTION_STARTED`] event
    /// anchors the timeline before the first event of the step this transition reaches.
    /// Once — a resume of an execution paused before it ever started has already recorded
    /// that the execution is running, and an execution starts only the one time.
    ///
    /// The step the execution stands on decides which transition it is:
    ///
    /// * a step waiting for a manual approval whose window has closed → the step
    ///   [`STEP_FAILED`] and the execution [`PAUSED_BY_FAILED_STEP`], which is not an
    ///   ending: it keeps its plan and waits for an operator;
    /// * a step being performed whose block's timeout has closed with no answer →
    ///   [`FAILED`], with [`PERFORMANCE_TIMEOUT_REASON`];
    /// * the next step not reached yet, when it IS a manual-approval block →
    ///   [`PENDING_MANUAL_APPROVAL`], and the clock then owes the window's end;
    /// * the next step not reached yet, when it is a `CustomActionLambda` block →
    ///   [`IN_PROGRESS`] with the step [`STEP_RUNNING`], and its functions queued for
    ///   [`settle_due`] to invoke;
    /// * the next step not reached yet, when it is a `Parallel` block → that step
    ///   [`STEP_COMPLETED`] at once and the first step it nests reached in the same pass,
    ///   because the block configures no work of its own, only the steps it nests;
    /// * the next step not reached yet, when it is any other block → [`FAILED`], because
    ///   that block drives another service's resources and nothing performed it;
    /// * no step left to reach → [`COMPLETED`], or [`COMPLETED_WITH_EXCEPTIONS`] when a
    ///   step of it did not complete.
    fn advance_execution(&mut self, key: &(String, String), due: SystemTime) {
        let at = reported_instant(due);
        let Some(execution) = self.executions.get(key) else {
            return;
        };
        let starting = execution.execution_state == PENDING
            && !execution
                .events
                .iter()
                .any(|event| event.r#type.as_deref() == Some(EVENT_EXECUTION_STARTED));
        let next = if execution.is_terminal() {
            // Nothing is owed to an execution that has reached a state it never leaves;
            // reaching here means a stale deadline outlived it, so it is dropped rather
            // than allowed to move a settled outcome.
            self.schedule(key, None);
            return;
        } else if let Some(index) = execution.step_awaiting_approval() {
            Advance::ApprovalWindowClosed(index)
        } else if let Some(index) = execution.step_being_performed() {
            Advance::PerformanceWindowClosed(index)
        } else if let Some(index) = execution.next_unreached_step() {
            match execution.planned_steps.get(index).map(|planned| &planned.block) {
                Some(PlannedBlock::ManualApproval(window)) => Advance::HoldForApproval {
                    index,
                    window: *window,
                },
                Some(PlannedBlock::CustomActionLambda { action, timeout }) => {
                    Advance::PerformLambda {
                        index,
                        action: action.clone(),
                        timeout: *timeout,
                    }
                }
                Some(PlannedBlock::NestedStepsOnly) => Advance::PassThrough(index),
                Some(PlannedBlock::Unperformable) | None => Advance::UnsupportedStep(index),
            }
        } else {
            // Every step of the workflow is done — or the workflow configures no
            // execution block at all, which has nothing to perform. Either way no
            // outcome is claimed for work nothing ran, because no work is left.
            Advance::WorkflowDone
        };

        // The execution was pending and the clock has now reached it: it is running, and
        // the event that says so precedes every event of the work this transition does.
        if starting {
            self.push_event(key, EVENT_EXECUTION_STARTED, None, at);
        }

        match next {
            Advance::HoldForApproval { index, window } => {
                self.mark_step(key, index, STEP_PENDING_APPROVAL, at, false);
                if let Some(execution) = self.executions.get_mut(key) {
                    execution.execution_state = PENDING_MANUAL_APPROVAL.to_string();
                    execution.updated_at = at;
                }
                self.push_detailed_event(
                    key,
                    EVENT_STEP_PENDING_APPROVAL,
                    Some(index),
                    None,
                    None,
                    at,
                );
                // The clock owes the window's end, not the outcome: until then this is a
                // call (`ApprovePlanExecutionStep`) the execution is waiting for.
                self.schedule(key, Some(due + window));
            }
            Advance::PerformLambda {
                index,
                action,
                timeout,
            } => {
                let name = self.mark_step(key, index, STEP_RUNNING, at, false);
                if let Some(execution) = self.executions.get_mut(key) {
                    execution.execution_state = IN_PROGRESS.to_string();
                    execution.updated_at = at;
                }
                self.push_detailed_event(key, EVENT_STEP_STARTED, Some(index), None, None, at);
                // What the clock owes while the invocation is outstanding is the END of the
                // window the block's own configuration gives it: the outcome itself comes
                // from the functions, not from a deadline.
                self.schedule(key, Some(due + timeout));
                self.pending_lambda_steps.push(PendingLambdaStep {
                    key: key.clone(),
                    index,
                    metadata: custom_action_lambda::InvocationMetadata {
                        plan_arn: key.0.clone(),
                        execution_id: key.1.clone(),
                        step_name: name.unwrap_or_default(),
                    },
                    action,
                });
            }
            Advance::PerformanceWindowClosed(index) => {
                self.fail_step(key, index, PERFORMANCE_TIMEOUT_REASON, at);
                if let Some(execution) = self.executions.get_mut(key) {
                    execution.execution_state = FAILED.to_string();
                    execution.updated_at = at;
                    execution.end_time = Some(at);
                }
                self.push_event(
                    key,
                    EVENT_EXECUTION_FAILED,
                    Some(PERFORMANCE_TIMEOUT_REASON.to_string()),
                    at,
                );
                self.finish_execution(key);
            }
            Advance::PassThrough(index) => {
                // The block holds nothing of its own but the steps it nests, which are
                // steps of this execution in their own right: there is no work to perform
                // and no answer to wait for, so the step is done the instant the clock
                // reaches it. The next transition is owed at this same instant — nothing is
                // being waited for — so the first step the block nests is reached in this
                // same settle pass rather than a span later. That re-entry is bounded: it
                // leaves one more step of this execution finished, and an execution's step
                // list is fixed when it starts, so the pass gets through at most as many
                // of them as the workflow has.
                self.mark_step(key, index, STEP_COMPLETED, at, true);
                if let Some(execution) = self.executions.get_mut(key) {
                    execution.execution_state = IN_PROGRESS.to_string();
                    execution.updated_at = at;
                }
                self.push_detailed_event(key, EVENT_STEP_SUCCEEDED, Some(index), None, None, at);
                self.schedule(key, Some(due));
            }
            Advance::UnsupportedStep(index) => {
                // The step reached a negative outcome of its OWN — nothing performed the
                // block it configures — so the step's own failure event is owed before the
                // execution-level one that says what that failure did to the execution.
                self.fail_step(key, index, UNSUPPORTED_EXECUTION_REASON, at);
                if let Some(execution) = self.executions.get_mut(key) {
                    execution.execution_state = FAILED.to_string();
                    execution.updated_at = at;
                    execution.end_time = Some(at);
                }
                self.push_event(
                    key,
                    EVENT_EXECUTION_FAILED,
                    Some(UNSUPPORTED_EXECUTION_REASON.to_string()),
                    at,
                );
                self.finish_execution(key);
            }
            Advance::ApprovalWindowClosed(index) => {
                // The window the step's own execution block configures closed with no
                // decision in it: that is the STEP's negative outcome, not the plan
                // execution's. The step failed, and the execution stops ON it — paused,
                // not ended: it stamps no `endTime`, keeps holding its plan and stays
                // open to the operator calls that move a paused execution on.
                self.fail_step(key, index, APPROVAL_TIMEOUT_REASON, at);
                if let Some(execution) = self.executions.get_mut(key) {
                    execution.execution_state = PAUSED_BY_FAILED_STEP.to_string();
                    execution.updated_at = at;
                    // The execution stands ON the step that failed, so there is no
                    // interrupted state to put it back into: a `resume` goes back to that
                    // step itself ([`StoredExecution::step_failure_stopped_on`]).
                    execution.resumes_to = None;
                    execution.owed_on_resume = None;
                }
                self.push_detailed_event(
                    key,
                    EVENT_STEP_PAUSED_BY_ERROR,
                    Some(index),
                    None,
                    None,
                    at,
                );
                // The clock owes a paused execution nothing: what it waits for now is a
                // call.
                self.schedule(key, None);
            }
            Advance::WorkflowDone => {
                // Every step of the workflow is done. One that did not COMPLETE — a step
                // an operator skipped out of the execution's way — is the exception
                // `completedWithExceptions` reports: the workflow ran to its end, but not
                // every step of it did what it was there for.
                let with_exceptions = self.executions.get(key).is_some_and(|execution| {
                    execution.step_states.iter().any(|step| {
                        step.status.as_deref().is_some_and(|status| status != STEP_COMPLETED)
                    })
                });
                let reached = if with_exceptions {
                    COMPLETED_WITH_EXCEPTIONS
                } else {
                    COMPLETED
                };
                if let Some(execution) = self.executions.get_mut(key) {
                    execution.execution_state = reached.to_string();
                    execution.updated_at = at;
                    execution.end_time = Some(at);
                }
                self.push_event(key, EVENT_EXECUTION_SUCCEEDED, None, at);
                self.finish_execution(key);
            }
        }
    }

    /// Apply a manual-approval decision to one step of one execution.
    ///
    /// The decision is addressed at the execution the request's `(planArn, executionId)`
    /// pair names, and that pair is what resolves it — the plan's CURRENT execution
    /// decides nothing here, so an execution the plan holds is answered about ITSELF
    /// whatever else the plan is running, exactly as the operator calls beside this one
    /// ([`Self::apply_execution_update`], [`Self::apply_step_update`],
    /// [`Self::cancel_execution`]) resolve the same pair. Only a pair this emulator holds
    /// no execution under is [`ApprovalOutcome::NoSuchExecution`].
    ///
    /// An execution that has reached a state it never leaves is past deciding: there is
    /// no execution left for the decision to apply to ([`ApprovalOutcome::ExecutionEnded`])
    /// — which is what a caller deciding a step twice runs into when the first decision
    /// finished the execution.
    ///
    /// Approving releases the step — it reports [`STEP_COMPLETED`], the execution
    /// [`IN_PROGRESS`], and the clock owes the next step after [`EXECUTION_START_SPAN`],
    /// so a caller reading straight after the approval still sees the execution between
    /// steps. An execution the OPERATOR paused keeps its pause — the decision records the
    /// step, and the `resume` is what drives the workflow on from it; what that resume is
    /// owed is rewritten with the step, because the wait the pause interrupted was the
    /// decided step's approval window and that step is now finished, so the resume puts
    /// the execution between steps with [`EXECUTION_START_SPAN`] owed.
    ///
    /// Declining stops the execution: the step reached a negative outcome OF ITS
    /// OWN, so it reports [`STEP_FAILED`] while the execution reports [`CANCELED`], and
    /// the plan is released — a paused execution included, which then has nothing left to
    /// resume to. [`STEP_CANCELED`] stays what it says — a step stopped from outside
    /// itself rather than by an outcome of its own. The step's own failure is accounted
    /// for on the timeline the way every other step transition accounts for one: the
    /// step-level [`EVENT_STEP_FAILED`] naming the step and carrying
    /// [`APPROVAL_DECLINED_REASON`], before the execution-level
    /// [`EVENT_EXECUTION_CANCELED`] that says what that failure did to the execution.
    ///
    /// A `comment` the request carries is what the execution reports from then on, either
    /// decision alike, and is recorded on the event the decision appends — the same as for
    /// every other operator call on an execution.
    pub fn apply_approval(
        &mut self,
        key: &(String, String),
        step_name: &str,
        approved: bool,
        comment: Option<String>,
        now: SystemTime,
    ) -> ApprovalOutcome {
        if !self.plans.contains_key(&key.0) {
            return ApprovalOutcome::NoSuchPlan;
        }
        let Some(execution) = self.executions.get(key) else {
            return ApprovalOutcome::NoSuchExecution;
        };
        if execution.is_terminal() {
            return ApprovalOutcome::ExecutionEnded;
        }
        let Some(index) = execution.step_named(step_name) else {
            return ApprovalOutcome::NoSuchStep;
        };
        if execution.step_awaiting_approval() != Some(index) {
            let status = execution
                .step_states
                .get(index)
                .and_then(|step| step.status.clone())
                .unwrap_or_else(|| STEP_NOT_STARTED.to_string());
            return ApprovalOutcome::NotAwaitingApproval { status };
        }

        let held_by_operator = execution.execution_state == PAUSED_BY_OPERATOR;

        let at = reported_instant(now);
        if approved {
            self.mark_step(key, index, STEP_COMPLETED, at, true);
            if let Some(execution) = self.executions.get_mut(key) {
                execution.updated_at = at;
                execution.record_comment(&comment);
                if held_by_operator {
                    // The decision is recorded, and the pause still holds: the step it
                    // interrupted is decided, so the resume puts the execution between
                    // steps rather than back into the wait for that decision.
                    execution.resumes_to = Some(IN_PROGRESS.to_string());
                    execution.owed_on_resume = Some(EXECUTION_START_SPAN);
                } else {
                    execution.execution_state = IN_PROGRESS.to_string();
                    // The decision is what the step was waiting for, so it takes the
                    // execution on itself: nothing is waiting on a resume any more, and
                    // the remainder a pause had recorded for that wait is gone with the
                    // step.
                    execution.resumes_to = None;
                    execution.owed_on_resume = None;
                }
            }
            self.push_detailed_event(key, EVENT_STEP_SUCCEEDED, Some(index), comment, None, at);
            if !held_by_operator {
                self.schedule(key, Some(now + EXECUTION_START_SPAN));
            }
        } else {
            // The decline is the step's OWN negative outcome: the step failed, and the
            // execution it was holding is canceled. Two distinct modelled `StepStatus`
            // values, so a caller reading `stepStates` can tell the step that ended the
            // execution by an operator's decline from one an external cancel stopped. The
            // step's own failure event is owed before the execution-level one, so a
            // timeline filtered by the step's name says what became of that step.
            self.fail_step(key, index, APPROVAL_DECLINED_REASON, at);
            if let Some(execution) = self.executions.get_mut(key) {
                execution.execution_state = CANCELED.to_string();
                execution.updated_at = at;
                execution.end_time = Some(at);
                // A paused execution that ends has nothing left to resume to.
                execution.resumes_to = None;
                execution.owed_on_resume = None;
                execution.record_comment(&comment);
            }
            self.push_detailed_event(
                key,
                EVENT_EXECUTION_CANCELED,
                Some(index),
                comment,
                None,
                at,
            );
            self.finish_execution(key);
        }
        ApprovalOutcome::Applied
    }

    /// Apply one `UpdatePlanExecution` action to one execution of one plan.
    ///
    /// The operation updates an IN-PROGRESS execution, so the one precondition is that
    /// the execution has not ended: one that has reached a state it never leaves is
    /// [`ExecutionUpdateOutcome::StateDisallows`] — the modelled `IllegalStateException`
    /// — for every action, because there is no longer an execution to update. While it is
    /// still running the action is admitted, and what it changes is decided by the state
    /// the execution stands in:
    ///
    /// * [`ExecutionUpdate::Pause`] stops it at [`PAUSED_BY_OPERATOR`], remembering the
    ///   state it stood in and what the clock still owed it. One already paused has no
    ///   progress left to stop, so nothing changes.
    /// * [`ExecutionUpdate::Resume`] puts a paused one ([`PAUSED_EXECUTION_STATES`]) back
    ///   into the state the pause interrupted, with the clock owing it the remainder it
    ///   had left, measured from this call. An execution standing on a step whose own
    ///   outcome FAILED ([`StoredExecution::step_failure_stopped_on`]) stands on that step,
    ///   so what it is put back into is performing THAT step: the step goes back into its
    ///   way ([`STEP_NOT_STARTED`], with the timestamps of the attempt that failed cleared)
    ///   and the clock owes it that same step again after [`EXECUTION_START_SPAN`] — it is
    ///   retried, not stepped over, because taking a step nothing performed OUT of the
    ///   execution's way is what [`StepUpdate::Skip`] does, and that records the step as
    ///   [`STEP_SKIPPED`]. One that is not paused is not waiting on a resume, so nothing
    ///   changes.
    /// * [`ExecutionUpdate::SwitchMode`] re-points it, and every step the clock has NOT
    ///   reached, at the given [`ExecutionMode`][MODE_GRACEFUL]; a step already reached
    ///   keeps the mode it ran in. Only an execution whose own mode AND every step the
    ///   clock has not reached are pointed there already has nothing to switch
    ///   ([`StoredExecution::mode_switch_changes`]) — the execution's mode alone does not
    ///   decide it, since [`StepUpdate::SwitchToUngraceful`] re-points ONE step without
    ///   moving the execution.
    ///
    /// An action that changes nothing appends no event: nothing happened to record. A
    /// `comment` the request carries is what the execution reports from then on either
    /// way, and is recorded on the event an action that DID change something appends.
    pub fn apply_execution_update(
        &mut self,
        key: &(String, String),
        update: ExecutionUpdate,
        comment: Option<String>,
        now: SystemTime,
    ) -> ExecutionUpdateOutcome {
        if !self.plans.contains_key(&key.0) {
            return ExecutionUpdateOutcome::NoSuchPlan;
        }
        let Some(execution) = self.executions.get(key) else {
            return ExecutionUpdateOutcome::NoSuchExecution;
        };
        if execution.is_terminal() {
            return ExecutionUpdateOutcome::StateDisallows {
                state: execution.execution_state.clone(),
            };
        }
        let state = execution.execution_state.clone();
        let at = reported_instant(now);

        let event = match update {
            ExecutionUpdate::Pause if !execution.is_paused() => {
                // Read what the clock owed before the deadline is dropped, so the
                // remainder a resume serves is the one that was outstanding.
                let owed = execution
                    .outcome_due_at
                    .map(|due| due.duration_since(now).unwrap_or_default());
                self.schedule(key, None);
                if let Some(execution) = self.executions.get_mut(key) {
                    execution.resumes_to = Some(state);
                    execution.owed_on_resume = owed;
                    execution.execution_state = PAUSED_BY_OPERATOR.to_string();
                }
                Some(EVENT_EXECUTION_PAUSED)
            }
            ExecutionUpdate::Resume if execution.is_paused() => {
                // An execution stopped on a step whose own outcome FAILED stands on that
                // step, so going back where it stood means performing that step again: it
                // goes back into the execution's way, as a step the clock has not reached,
                // and the clock owes the execution that same step. Carrying it on to the
                // step behind would take the workflow past a step nothing performed, which
                // is what `UpdatePlanExecutionStep`'s skip is for, and that records the step
                // it took out of the way.
                //
                // Otherwise the pause recorded the state it interrupted and what the clock
                // still owed that state, and the resume serves exactly those from here.
                let retried = execution.step_failure_stopped_on();
                let (resumed, owed) = match retried {
                    Some(_) => (IN_PROGRESS.to_string(), EXECUTION_START_SPAN),
                    None => (
                        execution
                            .resumes_to
                            .clone()
                            .unwrap_or_else(|| IN_PROGRESS.to_string()),
                        execution.owed_on_resume.unwrap_or(EXECUTION_START_SPAN),
                    ),
                };
                if let Some(execution) = self.executions.get_mut(key) {
                    execution.execution_state = resumed;
                    execution.resumes_to = None;
                    execution.owed_on_resume = None;
                    if let Some(step) =
                        retried.and_then(|index| execution.step_states.get_mut(index))
                    {
                        // The attempt that failed is over and the next one has not been
                        // reached yet, so the step is timestamped with neither a start nor
                        // an end until the clock reaches it again.
                        step.status = Some(STEP_NOT_STARTED.to_string());
                        step.start_time = None;
                        step.end_time = None;
                    }
                }
                self.schedule(key, Some(now + owed));
                Some(EVENT_EXECUTION_STARTED)
            }
            ExecutionUpdate::SwitchMode(mode) if execution.mode_switch_changes(mode) => {
                if let Some(execution) = self.executions.get_mut(key) {
                    execution.mode = mode.to_string();
                    for step in &mut execution.step_states {
                        if StoredExecution::step_not_reached(step) {
                            step.step_mode = Some(mode.to_string());
                        }
                    }
                }
                Some(if mode == MODE_UNGRACEFUL {
                    EVENT_BEHAVIOR_CHANGED_TO_UNGRACEFUL
                } else {
                    EVENT_BEHAVIOR_CHANGED_TO_GRACEFUL
                })
            }
            // The action asks for what the execution is already pointed at throughout: it
            // is admitted, and there is nothing for it to change.
            ExecutionUpdate::Pause | ExecutionUpdate::Resume | ExecutionUpdate::SwitchMode(_) => {
                None
            }
        };

        if event.is_some() || comment.is_some() {
            if let Some(execution) = self.executions.get_mut(key) {
                execution.updated_at = at;
                execution.record_comment(&comment);
            }
        }
        if let Some(event) = event {
            self.push_detailed_event(key, event, None, comment, None, at);
        }
        ExecutionUpdateOutcome::Applied
    }

    /// Stop one in-progress execution of one plan, as `CancelPlanExecution` asks.
    ///
    /// Cancelling stops the execution and prevents any further step from being processed:
    /// the clock owes it nothing more, it reports [`CANCELED`] with an end time, and the
    /// plan it held is released — so the plan is deletable and executable again, exactly
    /// as every other way an execution ends leaves it.
    ///
    /// Every step the execution had still to get through is stopped from OUTSIDE itself
    /// rather than by an outcome of its own, which is what [`STEP_CANCELED`] says: the one
    /// the workflow stood on (waiting for a manual-approval decision, or being performed)
    /// and the ones queued behind it alike, since no further step will be processed. A step
    /// that had already finished ([`FINISHED_STEP_STATUSES`]) keeps what it reached. A step
    /// the clock never reached was never performed, so it is timestamped with neither a
    /// start nor an end; one it HAD reached records the instant the cancel stopped it.
    ///
    /// Each step it stops is accounted for on the execution's timeline, as the step event
    /// its new status corresponds to ([`EVENT_STEP_CANCELED`]) naming that step — the same
    /// pairing of a status write with a step event every other step transition records — and
    /// the execution-level [`EVENT_EXECUTION_CANCELED`] follows them, naming the step the
    /// workflow stood on and carrying the comment the request gave.
    ///
    /// An execution that has already reached a state it never leaves has no further steps
    /// to prevent, and this operation models no state error, so it is
    /// [`CancelOutcome::AlreadyEnded`] — answered as a success that changes nothing, which
    /// keeps a second cancel from re-dating a settled outcome or moving it.
    pub fn cancel_execution(
        &mut self,
        key: &(String, String),
        comment: Option<String>,
        now: SystemTime,
    ) -> CancelOutcome {
        if !self.plans.contains_key(&key.0) {
            return CancelOutcome::NoSuchPlan;
        }
        let Some(execution) = self.executions.get(key) else {
            return CancelOutcome::NoSuchExecution;
        };
        if execution.is_terminal() {
            return CancelOutcome::AlreadyEnded;
        }
        // The step the workflow STOOD on is the one the cancel interrupted, so it is the
        // step the event is about; the ones queued behind it were never reached.
        let standing = execution
            .step_awaiting_approval()
            .or_else(|| execution.step_being_performed());

        let at = reported_instant(now);
        // Every step the cancel stops is recorded on the timeline below, so the positions
        // are collected as the statuses are written: what the events account for is exactly
        // what the cancel changed.
        let mut stopped: Vec<usize> = Vec::new();
        if let Some(execution) = self.executions.get_mut(key) {
            for (index, step) in execution.step_states.iter_mut().enumerate() {
                let finished = step
                    .status
                    .as_deref()
                    .is_some_and(|status| FINISHED_STEP_STATUSES.contains(&status));
                if finished {
                    continue;
                }
                step.status = Some(STEP_CANCELED.to_string());
                if step.start_time.is_some() {
                    step.end_time = Some(at);
                }
                stopped.push(index);
            }
            execution.execution_state = CANCELED.to_string();
            execution.updated_at = at;
            execution.end_time = Some(at);
            // A paused execution that is canceled has nothing left to resume to.
            execution.resumes_to = None;
            execution.owed_on_resume = None;
            execution.record_comment(&comment);
        }
        // Each step the cancel stopped is accounted for on the timeline by the step event
        // its new status corresponds to, naming that step, in workflow order; the
        // execution-level event that follows is what closes the execution, and it is the
        // one the caller's comment is about.
        for index in stopped {
            self.push_detailed_event(key, EVENT_STEP_CANCELED, Some(index), None, None, at);
        }
        self.push_detailed_event(key, EVENT_EXECUTION_CANCELED, standing, comment, None, at);
        self.finish_execution(key);
        CancelOutcome::Canceled
    }

    /// Apply one `UpdatePlanExecutionStep` action to ONE step of one execution.
    ///
    /// The operation updates a step of an IN-PROGRESS execution, so an execution that has
    /// reached a state it never leaves has no step left to update
    /// ([`StepUpdateOutcome::ExecutionEnded`]), and an execution that is still running is
    /// the one whose step the request names.
    ///
    /// * [`StepUpdate::Skip`] takes the step out of the execution's way: it reports
    ///   [`STEP_SKIPPED`] without having been performed, the execution is between steps
    ///   again and the clock owes it the next one after [`EXECUTION_START_SPAN`] — which
    ///   is how an operator gets a switch past the step that [`PAUSED_BY_FAILED_STEP`]
    ///   stopped it on, a `resume` putting that execution back onto the failed step rather
    ///   than past it ([`Self::apply_execution_update`]). Only the step the execution is
    ///   STOPPED on
    ///   ([`StoredExecution::step_stopped_on`]) is one it has in its way: a step the clock
    ///   has NOT reached has nothing to take out of the way yet
    ///   ([`StepUpdateOutcome::StepNotStarted`]), and one the execution has already been
    ///   carried PAST ([`StoredExecution::step_got_past`]) is behind it and past updating
    ///   ([`StepUpdateOutcome::StepEnded`]) — skipping that one would move an execution
    ///   standing somewhere else and drop the deadline the clock is holding for wherever it
    ///   does stand.
    /// * [`StepUpdate::SwitchToUngraceful`] re-points that one step at
    ///   [`MODE_UNGRACEFUL`], leaving the rest of the execution in the mode it is in. One
    ///   already running that way has nothing to switch.
    ///
    /// An action that changes nothing appends no event: nothing happened to record. A
    /// `comment` the request carries is what the execution reports from then on either
    /// way, and is recorded on the event an action that DID change something appends.
    ///
    /// Either way a step that has already ended is past updating
    /// ([`StepUpdateOutcome::StepEnded`]): what it did is what it did. An execution the
    /// OPERATOR paused keeps its pause — the skip records the step, and the `resume` is
    /// what drives the workflow on from it.
    pub fn apply_step_update(
        &mut self,
        key: &(String, String),
        update: StepUpdate,
        step_name: &str,
        comment: Option<String>,
        now: SystemTime,
    ) -> StepUpdateOutcome {
        if !self.plans.contains_key(&key.0) {
            return StepUpdateOutcome::NoSuchPlan;
        }
        let Some(execution) = self.executions.get(key) else {
            return StepUpdateOutcome::NoSuchExecution;
        };
        if execution.is_terminal() {
            return StepUpdateOutcome::ExecutionEnded {
                state: execution.execution_state.clone(),
            };
        }
        let Some(index) = execution.step_named(step_name) else {
            return StepUpdateOutcome::NoSuchStep;
        };
        let status = execution
            .step_states
            .get(index)
            .and_then(|step| step.status.clone())
            .unwrap_or_else(|| STEP_NOT_STARTED.to_string());
        let held_by_operator = execution.execution_state == PAUSED_BY_OPERATOR;

        let at = reported_instant(now);
        match update {
            StepUpdate::Skip => {
                if status == STEP_NOT_STARTED {
                    return StepUpdateOutcome::StepNotStarted;
                }
                // Only a step the execution still has in its way is one to take out of it.
                // A step it has got past is past updating — the step it is standing on is
                // somewhere else, so writing a skip here would move an execution that is
                // not on this step and replace the deadline the clock holds for the step
                // it IS on (an approval window, say) with the span owed between steps.
                if execution.step_got_past(index) {
                    return StepUpdateOutcome::StepEnded { status };
                }
                self.mark_step(key, index, STEP_SKIPPED, at, true);
                if let Some(execution) = self.executions.get_mut(key) {
                    execution.updated_at = at;
                    execution.record_comment(&comment);
                    if held_by_operator {
                        // The step the pause interrupted is gone, so the resume puts the
                        // execution between steps rather than back into a wait for it.
                        execution.resumes_to = Some(IN_PROGRESS.to_string());
                        execution.owed_on_resume = Some(EXECUTION_START_SPAN);
                    } else {
                        execution.execution_state = IN_PROGRESS.to_string();
                        execution.resumes_to = None;
                        execution.owed_on_resume = None;
                    }
                }
                self.push_detailed_event(key, EVENT_STEP_SKIPPED, Some(index), comment, None, at);
                if !held_by_operator {
                    // The step is out of the way: the clock owes the execution the next
                    // one, so a caller reading straight after the skip still sees the
                    // execution between steps.
                    self.schedule(key, Some(now + EXECUTION_START_SPAN));
                }
            }
            StepUpdate::SwitchToUngraceful => {
                if FINISHED_STEP_STATUSES.contains(&status.as_str()) {
                    return StepUpdateOutcome::StepEnded { status };
                }
                // The step already running that way has no mode left to switch: the action
                // is admitted and changes nothing about the step.
                let already = self
                    .executions
                    .get(key)
                    .and_then(|execution| execution.step_states.get(index))
                    .and_then(|step| step.step_mode.clone())
                    .as_deref()
                    == Some(MODE_UNGRACEFUL);
                let mut changed = false;
                if let Some(execution) = self.executions.get_mut(key) {
                    if !already || comment.is_some() {
                        execution.updated_at = at;
                    }
                    execution.record_comment(&comment);
                    if !already {
                        if let Some(step) = execution.step_states.get_mut(index) {
                            step.step_mode = Some(MODE_UNGRACEFUL.to_string());
                            changed = true;
                        }
                    }
                }
                if changed {
                    self.push_detailed_event(
                        key,
                        EVENT_STEP_BEHAVIOR_CHANGED_TO_UNGRACEFUL,
                        Some(index),
                        comment,
                        None,
                        at,
                    );
                }
            }
        }
        StepUpdateOutcome::Applied
    }

    /// Move the step at `index` to `status`, timestamping it, and report its name.
    ///
    /// `startTime` is filled in only when the step carries none: a step the clock stopped
    /// at for an approval already records the instant it was reached.
    fn mark_step(
        &mut self,
        key: &(String, String),
        index: usize,
        status: &str,
        at: DateTime,
        finished: bool,
    ) -> Option<String> {
        let execution = self.executions.get_mut(key)?;
        let step = execution.step_states.get_mut(index)?;
        step.status = Some(status.to_string());
        step.start_time = step.start_time.or(Some(at));
        if finished {
            step.end_time = Some(at);
        }
        step.name.clone()
    }

    /// Move the step at `index` to [`STEP_FAILED`] and record the [`EVENT_STEP_FAILED`]
    /// event its negative outcome owes.
    ///
    /// Every step that reaches a negative outcome of its own gets an event of its own on
    /// the timeline, naming the step and carrying `reason`, whichever outcome it was: a
    /// block nothing here performs, a block whose timeout closed with no answer from the
    /// work it drove, an invocation that failed, an approval an operator declined, or an
    /// approval window that closed with nobody deciding it. What the failure then does to the
    /// EXECUTION (it ends, or it stands paused on the step) is a separate event the caller
    /// appends after this one,
    /// so a timeline filtered by the step's name tells a caller what became of that step.
    fn fail_step(&mut self, key: &(String, String), index: usize, reason: &str, at: DateTime) {
        self.mark_step(key, index, STEP_FAILED, at, true);
        self.push_detailed_event(
            key,
            EVENT_STEP_FAILED,
            Some(index),
            None,
            Some(reason.to_string()),
            at,
        );
    }

    /// Record when the clock next owes `key` a transition — `None` for never — keeping
    /// the due-transition index and the execution's own `outcome_due_at` in step, so the
    /// two can never disagree about what is outstanding.
    fn schedule(&mut self, key: &(String, String), due: Option<SystemTime>) {
        let previous = self
            .executions
            .get(key)
            .and_then(|execution| execution.outcome_due_at);
        if let Some(previous) = previous {
            self.due_transitions
                .remove(&(previous, key.0.clone(), key.1.clone()));
        }
        if let Some(execution) = self.executions.get_mut(key) {
            execution.outcome_due_at = due;
        }
        if let Some(due) = due {
            self.due_transitions
                .insert((due, key.0.clone(), key.1.clone()));
        }
    }

    /// The execution has reached a state it never leaves: the clock owes it nothing more,
    /// and it no longer holds its plan — which becomes deletable and executable again.
    ///
    /// Its ending is also what owes the report a plan configuring report generation has
    /// generated "after each plan execution", so the report is queued here — one per
    /// execution, written by [`settle_due`] once this lock is gone.
    fn finish_execution(&mut self, key: &(String, String)) {
        self.schedule(key, None);
        if let Some(plan) = self.plans.get_mut(&key.0) {
            if plan.active_execution.as_ref() == Some(&key.1) {
                plan.active_execution = None;
            }
        }
        self.queue_execution_report(key);
    }

    /// Queue the report the END of `key` owes, if the plan version it ran configures one and
    /// it has not been queued already.
    ///
    /// The document is built from the FINISHED record, so every caller reaches here with the
    /// execution's state, timestamps and events already recorded — and from the plan the
    /// record pinned ([`StoredExecution::plan`]), so the report of a run describes the
    /// configuration that run had.
    fn queue_execution_report(&mut self, key: &(String, String)) {
        let pending = match self.executions.get(key) {
            Some(execution) if !execution.report_requested => {
                execution_reports::PendingReport::of(execution)
            }
            _ => None,
        };
        let Some(pending) = pending else {
            return;
        };
        if let Some(execution) = self.executions.get_mut(key) {
            execution.report_requested = true;
        }
        self.pending_reports.push(pending);
    }

    /// Append one execution-level event to an execution's timeline, chained to the one
    /// before it.
    pub fn push_event(
        &mut self,
        key: &(String, String),
        event_type: &str,
        error: Option<String>,
        at: DateTime,
    ) {
        self.push_detailed_event(key, event_type, None, None, error, at);
    }

    /// What an event about the step at `index` of `key`'s step list reports about that
    /// step, or `None` when the execution runs no step at that position — there is then
    /// no step for the event to be about.
    fn event_step(&self, key: &(String, String), index: usize) -> Option<EventStep> {
        let execution = self.executions.get(key)?;
        let reported = execution.step_states.get(index);
        let planned = execution.planned_steps.get(index);
        if reported.is_none() && planned.is_none() {
            return None;
        }
        Some(EventStep {
            name: reported
                .and_then(|step| step.name.clone())
                .or_else(|| planned.map(|planned| planned.name.clone())),
            block_type: planned.map(|planned| planned.block_type.clone()),
            // A block naming no resource reports none rather than an empty list: there is
            // nothing the event has to say about resources.
            resources: planned
                .map(|planned| planned.resources.clone())
                .filter(|resources| !resources.is_empty()),
        })
    }

    /// Append one event, which may be ABOUT one step of the execution — named by its
    /// position in the execution's step list — and carry a description.
    ///
    /// An event about a step reports that step as the execution pinned it: its name
    /// (`StepState$name`), the type of execution block it configures
    /// (`Step$executionBlockType`) and the resources that block names, all read from the
    /// one position, so a caller cannot be told about a step by one member and about
    /// another step by the next. An event about the execution itself (`step` is `None`)
    /// configures no execution block, so it reports neither a block type nor resources.
    ///
    /// The timeline is bounded by [`MAX_EVENTS_PER_EXECUTION`]: at the ceiling the oldest
    /// event is dropped, and the oldest one kept is unchained, so what a caller can read
    /// is always a complete chain.
    pub fn push_detailed_event(
        &mut self,
        key: &(String, String),
        event_type: &str,
        step: Option<usize>,
        description: Option<String>,
        error: Option<String>,
        at: DateTime,
    ) {
        let event_id = format!(
            "{:016x}",
            self.next_seed().wrapping_mul(EXECUTION_ID_MULTIPLIER)
        );
        let about = step.and_then(|index| self.event_step(key, index));
        if let Some(execution) = self.executions.get_mut(key) {
            let previous_event_id = execution.events.last().map(|event| event.event_id.clone());
            let (step_name, execution_block_type, resources) = match about {
                Some(about) => (about.name, about.block_type, about.resources),
                None => (None, None, None),
            };
            let event = ExecutionEvent {
                timestamp: Some(at),
                r#type: Some(event_type.to_string()),
                step_name,
                execution_block_type,
                resources,
                error,
                description,
                event_id,
                previous_event_id,
            };
            execution.events.push(event);
            let overflow = execution
                .events
                .len()
                .saturating_sub(MAX_EVENTS_PER_EXECUTION);
            if overflow > 0 {
                execution.events.drain(..overflow);
                execution.events_evicted = execution
                    .events_evicted
                    .saturating_add(overflow as u64);
                if let Some(oldest) = execution.events.first_mut() {
                    oldest.previous_event_id = None;
                }
            }
        }
    }

    /// Store `execution` against its plan, registering the transition the clock owes it
    /// and opening its event timeline.
    ///
    /// The caller must have made room with [`Self::room_for_execution`] first.
    pub fn insert_execution(&mut self, execution: StoredExecution) {
        let key = (execution.plan_arn.clone(), execution.execution_id.clone());
        let started_at = execution.start_time;
        if let Some(due) = execution.outcome_due_at {
            self.due_transitions
                .insert((due, key.0.clone(), key.1.clone()));
        }
        if let Some(plan) = self.plans.get_mut(&key.0) {
            plan.executions.push(key.1.clone());
            plan.active_execution = Some(key.1.clone());
        }
        self.executions.insert(key.clone(), execution);
        self.push_event(&key, EVENT_EXECUTION_PENDING, None, started_at);
    }

    /// Make room for one more execution of `plan_arn`, and report whether there is any.
    ///
    /// Under [`MAX_EXECUTIONS_PER_PLAN`] there is nothing to do. At it, the oldest
    /// execution that has reached a state it never leaves is dropped; if none has, there
    /// is no room and the caller refuses the request.
    pub fn room_for_execution(&mut self, plan_arn: &str) -> bool {
        // The common path reads the list by reference and allocates nothing; only a plan
        // at the ceiling pays for collecting its candidate ids.
        let at_ceiling = self
            .plans
            .get(plan_arn)
            .is_some_and(|plan| plan.executions.len() >= MAX_EXECUTIONS_PER_PLAN);
        if !at_ceiling {
            return true;
        }
        let recorded: Vec<String> = self
            .plans
            .get(plan_arn)
            .map(|plan| plan.executions.clone())
            .unwrap_or_default();
        let evictable = recorded.into_iter().find(|execution_id| {
            self.executions
                .get(&(plan_arn.to_string(), execution_id.clone()))
                .is_some_and(StoredExecution::is_terminal)
        });
        let Some(evictable) = evictable else {
            return false;
        };
        self.forget_execution(plan_arn, &evictable);
        true
    }

    /// Record `token` as having started `execution_id`, evicting the oldest record once
    /// the cache is at [`MAX_CLIENT_TOKENS`].
    pub fn record_client_token(
        &mut self,
        token: String,
        fingerprint: String,
        plan_arn: String,
        execution_id: String,
    ) {
        while self.client_tokens.len() >= MAX_CLIENT_TOKENS {
            let Some((_, evicted)) = self.client_token_order.pop_first() else {
                break;
            };
            self.client_tokens.remove(&evicted);
        }
        let recorded_at = self.next_seed();
        self.client_token_order.insert(recorded_at, token.clone());
        self.client_tokens.insert(
            token,
            TokenRecord {
                fingerprint,
                plan_arn,
                execution_id,
                recorded_at,
            },
        );
    }

    /// Drop one execution and everything that points at it.
    fn forget_execution(&mut self, plan_arn: &str, execution_id: &str) {
        let key = (plan_arn.to_string(), execution_id.to_string());
        if let Some(execution) = self.executions.remove(&key) {
            if let Some(due) = execution.outcome_due_at {
                self.due_transitions
                    .remove(&(due, key.0.clone(), key.1.clone()));
            }
        }
        // A report of an execution this store no longer holds has nothing left to be a
        // report OF, so it is dropped rather than written after the record is gone.
        self.pending_reports.retain(|report| report.key != key);
        if let Some(plan) = self.plans.get_mut(plan_arn) {
            plan.executions.retain(|id| id != execution_id);
            if plan.active_execution.as_deref() == Some(execution_id) {
                plan.active_execution = None;
            }
        }
        self.forget_tokens_for(|record| record.execution_id == execution_id);
    }

    /// Drop a plan and everything recorded against it, so nothing outlives the plan it
    /// belongs to.
    pub fn forget_plan(&mut self, plan_arn: &str) {
        self.plans.remove(plan_arn);
        self.executions.retain(|(arn, _), _| arn != plan_arn);
        self.due_transitions.retain(|(_, arn, _)| arn != plan_arn);
        self.pending_reports.retain(|report| report.key.0 != plan_arn);
        self.forget_tokens_for(|record| record.plan_arn == plan_arn);
    }

    /// Drop every token record `doomed` selects, from the cache and from its FIFO.
    fn forget_tokens_for(&mut self, doomed: impl Fn(&TokenRecord) -> bool) {
        let mut orders = Vec::new();
        self.client_tokens.retain(|_, record| {
            if doomed(record) {
                orders.push(record.recorded_at);
                false
            } else {
                true
            }
        });
        for order in orders {
            self.client_token_order.remove(&order);
        }
    }
}

/// The base-36 digits a plan ARN's suffix is drawn from: `[a-z0-9]`, as `PlanArn`'s
/// pattern requires.
const BASE36_DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";

/// How many distinct 6-character base-36 suffixes there are.
const PLAN_SUFFIX_SPACE: u64 = 36u64.pow(6);

/// Scrambles the seed so successive plans do not get visibly consecutive suffixes.
/// Odd and not a multiple of three, hence coprime with `36^6 = 2^12 * 3^12`, so
/// `seed -> suffix` is injective and two plans never collide on one suffix.
const PLAN_SUFFIX_MULTIPLIER: u64 = 2_654_435_761;

/// Scrambles the seed into an execution id. Odd, so multiplication modulo 2^64 is a
/// bijection and two executions never share an id.
const EXECUTION_ID_MULTIPLIER: u64 = 0x9E37_79B9_7F4A_7C15;

/// The 6-character suffix a plan ARN ends in, minted from the store's seed.
pub fn plan_arn_suffix(seed: u64) -> String {
    // `(seed % SPACE) * MULTIPLIER` is at most 2176782335 * 2654435761 < u64::MAX, so
    // the product is exact and the reduction below is a true modular multiplication.
    let mut value = (seed % PLAN_SUFFIX_SPACE) * PLAN_SUFFIX_MULTIPLIER % PLAN_SUFFIX_SPACE;
    let mut digits = [b'0'; 6];
    for slot in digits.iter_mut().rev() {
        *slot = BASE36_DIGITS[(value % 36) as usize];
        value /= 36;
    }
    String::from_utf8(digits.to_vec()).expect("base-36 digits are ASCII")
}

/// The ARN for a plan: `arn:aws:arc-region-switch::<account>:plan/<name>:<suffix>`, as
/// `PlanArn`'s pattern requires (the Region segment is empty — the plan is global).
pub fn plan_arn(name: &str, seed: u64) -> String {
    ::engine::emulator_arn(
        "arc-region-switch",
        "",
        &format!("plan/{name}:{}", plan_arn_suffix(seed)),
    )
}

/// The id for an execution: `<region>/<16 hex digits>`, the form `RecoveryExecutionId`'s
/// pattern gives a prior execution's id, minted from the store's seed.
pub fn execution_id(region: &str, seed: u64) -> String {
    format!(
        "{region}/{:016x}",
        seed.wrapping_mul(EXECUTION_ID_MULTIPLIER)
    )
}

/// The two parts of an `ExecutionId`: the Region it ran in and the BARE id after it.
///
/// An `ExecutionId` is `<region>/<id>` ([`execution_id`], the form
/// `RecoveryExecutionId`'s pattern spells), so anything that reports the two separately —
/// the `DeletePlan` refusal that names the execution holding the plan — renders each part
/// once instead of repeating the Region inside the id. A value carrying no separator is
/// all id and names no Region.
pub fn execution_id_parts(execution_id: &str) -> (&str, &str) {
    execution_id.split_once('/').unwrap_or(("", execution_id))
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsArcregionswitchArcregionswitchState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsArcregionswitchArcregionswitchState>)
}

/// How many rounds of "settle, then perform what the clock reached" one call of
/// [`settle_due`] drives.
///
/// Two steps of one workflow are never due at the same instant — the clock owes the next
/// one a span after the one before — so one round is what a call normally takes, and this
/// only bounds the work one request can be made to do.
const MAX_SETTLE_ROUNDS: usize = 8;

/// Materialise everything the clock owed at `now`, PERFORMING each execution block it
/// reached that this emulator performs and WRITING the report each execution that ended
/// owes.
///
/// Every handler of this service runs this before it reads the store — the reporting ones
/// included, which is what keeps them from disagreeing about what the current state is.
/// It is [`ComAmazonawsArcregionswitchArcregionswitchState::settle`] plus the half that
/// cannot be done under the store lock: a `CustomActionLambda` block's Lambda functions
/// are invoked with the guard RELEASED (they are in-process calls this emulator serves),
/// and what they answered is applied through
/// [`ComAmazonawsArcregionswitchArcregionswitchState::complete_lambda_step`]; the report a
/// finished execution owes is written the same way, and what the object store answered is
/// recorded through
/// [`ComAmazonawsArcregionswitchArcregionswitchState::record_generated_report`].
///
/// Only work that was already owed: every change it makes was due at `now` whether or not
/// anybody called.
pub async fn settle_due(
    state: &::engine::ServiceState<ComAmazonawsArcregionswitchArcregionswitchState>,
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    now: SystemTime,
) {
    for _ in 0..MAX_SETTLE_ROUNDS {
        let (steps, reports) = {
            let mut store = state.lock();
            store.settle(now);
            (
                store.take_pending_lambda_steps(),
                store.take_pending_reports(),
            )
        };
        if steps.is_empty() && reports.is_empty() {
            return;
        }
        for step in steps {
            let outcome = step.action.perform(callback, &step.metadata).await;
            state.lock().complete_lambda_step(&step, outcome, now);
        }
        for report in reports {
            if let Some(generated) = report.generate(callback, now).await {
                state
                    .lock()
                    .record_generated_report(&report.key, generated);
            }
        }
    }
}

/// Whether a plan whose creation did not say either way has service quota checks on.
///
/// `Plan$serviceQuotaChecksEnabled` is "Indicates whether service quota checks are enabled
/// for the Region switch plan"; the checks are part of what an evaluation of a plan does,
/// and a plan created without the member reports them enabled, so this is the value a
/// write materialises for a request that carries none.
pub const SERVICE_QUOTA_CHECKS_DEFAULT: bool = true;

/// Fill the members of a plan the service materialises on every write, so each read of
/// the record reports them and the `Plan` projection stays a straight read of it.
///
/// `associatedAlarms` ("The associated application health alarms for a plan") and
/// `triggers` ("The triggers for a plan") are the plan's alarm and trigger SETS: a plan
/// configured with none has them empty rather than absent, which is the difference between
/// a null collection and an empty one to a caller that iterates them. `serviceQuotaChecks`
/// is a flag with a service default ([`SERVICE_QUOTA_CHECKS_DEFAULT`]), so a plan created
/// without it carries the default rather than nothing.
pub fn materialise_plan_members(plan: &mut Plan) {
    if plan.associated_alarms.is_none() {
        plan.associated_alarms = Some(::std::collections::HashMap::new());
    }
    if plan.triggers.is_none() {
        plan.triggers = Some(Vec::new());
    }
    if plan.service_quota_checks_enabled.is_none() {
        plan.service_quota_checks_enabled = Some(SERVICE_QUOTA_CHECKS_DEFAULT);
    }
}

/// The Region a request is scoped to: the Region of its SigV4 credential scope, or
/// [`DEFAULT_REGION`] when it carries no Region.
///
/// The credential scope's Region field is caller-supplied text, and this value is both
/// reported in a modelled `Region` member (`GetPlanEvaluationStatusResponse$region`) and
/// used to decide which Region's plans a `...InRegion` read reports, so it is read under
/// the Region grammar every model states for the field ([`is_region_label`]) rather than
/// taken as text: a scope whose Region field is not a Region label names no Region, and
/// such a request falls back to the same default as one carrying no scope at all. Without
/// that reading the service would serialise whatever the caller signed with into a member
/// its own model says is a Region.
///
/// This service's plans are global (their ARN has an empty Region segment), so a
/// request's Region matters only to the `...InRegion` operations, which report what the
/// Region they were called in holds.
pub fn request_region(ctx: &smithy_server_runtime::OperationContext<'_>) -> String {
    ::emulator_server::sigv4_credential_scope(&ctx.parts().headers)
        .map(|scope| scope.region)
        .filter(|region| is_region_label(region))
        .unwrap_or_else(|| DEFAULT_REGION.to_string())
}

#[cfg(test)]
mod region_label_tests {
    use super::*;

    /// The grammar [`is_region_label`] reads, over a table spanning what a Region label is
    /// made of — the number of segments, the geography, the digit — and the ways a value
    /// departs from it: case, separator, a missing part, and length. Every accepted row is
    /// a value of the `Region` shape's pattern `^[a-z]{2}-[a-z-]+-\d+$`
    /// (`smithy_query(query="shape", shape="Region", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`).
    #[test]
    fn only_a_region_label_is_read_as_a_region() {
        let long = format!("us-{}-1", "e".repeat(300));
        let cases: Vec<(&str, &str, bool)> = vec![
            ("a two-segment Region", "us-east-1", true),
            ("another continent", "eu-central-1", true),
            ("the southern hemisphere", "ap-southeast-2", true),
            ("a three-segment Region", "us-gov-west-1", true),
            ("a multi-digit number", "ap-southeast-10", true),
            ("a long but well-formed label", &long, true),
            ("a word", "local", false),
            ("a bare token", "test", false),
            ("underscores for separators", "us_east_1", false),
            ("upper case", "US-EAST-1", false),
            ("no trailing number", "us-east", false),
            ("an empty number", "us-east-", false),
            ("a one-letter prefix", "u-east-1", false),
            ("a three-letter prefix", "usa-east-1", false),
            ("digits for the prefix", "12-east-1", false),
            ("an empty middle segment", "us--1", false),
            ("a digit inside a segment", "us-ea5t-1", false),
            ("no segments at all", "us", false),
            ("nothing", "", false),
            ("a path", "us-east-1/plan", false),
            ("an authority", "us-east-1:443", false),
            ("surrounding space", " us-east-1 ", false),
        ];

        for (case, value, expected) in cases {
            let actual = is_region_label(value);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected is_region_label({value:?}) to be {expected}, got \
                 {actual}"
            );
        }
    }
}
