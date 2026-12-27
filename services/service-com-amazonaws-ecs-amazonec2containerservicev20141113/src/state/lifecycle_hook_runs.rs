// SPDX-License-Identifier: CC0-1.0

//! The INVOCATION of a service deployment's `AWS_LAMBDA` lifecycle hooks: the one hop this
//! service makes to AWS Lambda while a rollout stands at a hooked stage.
//!
//! # The rule this module implements
//!
//! A hook whose `DeploymentLifecycleHook$targetType` is `AWS_LAMBDA` "invokes a Lambda
//! function at the specified lifecycle stage", and the function it invokes is the one its
//! `hookTargetArn` names: "For `AWS_LAMBDA` hooks, this is the Lambda function ARN"
//! (`smithy_query(query="shape",shape="DeploymentLifecycleHook")`). The invocation carries
//! the hook's own details — which deployment it is about, which stage the rollout stands at,
//! which hook EXECUTION it is, and the custom parameters the hook configured ("custom
//! parameters that Amazon ECS passes to your Lambda function on each invocation") — and what
//! becomes of the rollout is the FUNCTION's answer and never a verdict reached here:
//!
//! * a hook the function reports SUCCEEDED for is resolved, and the rollout travels on to the
//!   stage after it, exactly as a `CONTINUE` takes a paused rollout on;
//! * a hook the function reports FAILED for fails the rollout, which is rolled back to the
//!   previous service revision;
//! * a hook the function reports IN_PROGRESS for has not finished: the rollout is HELD at
//!   that stage and the function is asked again ([`LIFECYCLE_HOOK_POLL_SPAN`]) until it
//!   reports a terminal status or the hook's own timeout runs out, which is where the
//!   configured timeout action is taken
//!   (`DeploymentLifecycleHookTimeoutConfiguration$timeoutInMinutes`).
//!
//! An invocation AWS Lambda has NOT run the function for — a function it is still
//! provisioning, a throttled request — is no answer at all: the hook is asked again rather
//! than settled on something the function never said.
//!
//! # How it runs
//!
//! Nothing about the RUN is this service's: the function is invoked over AWS Lambda's own
//! modelled `Invoke` through the in-process callback, so the function that runs is the one
//! `CreateFunction` created, and what it may reach, how long it may take and what it may
//! allocate are the bounds that service already applies to every invocation it serves. This
//! module holds no credential of its own (it signs with the callback's), reads no host
//! resource and starts no process.
//!
//! The invocation is made OFF the request path, in a task of its own, because the call that
//! started the rollout answered long before: the deployment is in flight while its hook runs,
//! which is exactly the window a client polls. WHICH hooks are due is the store's
//! ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::claim_due_lifecycle_hook_runs`]),
//! and the answer is written back through the same store, so a rollout advances only once the
//! answer is in it.

use std::sync::Arc;

use ::smithy_server_runtime::EmbeddedEmulator;

use super::*;

/// The member of the event naming the hook EXECUTION the function is invoked for — the
/// `DeploymentLifecycleHookDetail$hookId` of the hook the rollout stands at.
const EVENT_EXECUTION_ID: &str = "executionId";

/// The member naming the `ServiceDeploymentLifecycleStage` the rollout stands at.
const EVENT_LIFECYCLE_STAGE: &str = "lifecycleStage";

/// The member naming the SERVICE DEPLOYMENT the hook is about — the ARN
/// `ContinueServiceDeployment` and `DescribeServiceDeployments` address that rollout by.
const EVENT_SERVICE_DEPLOYMENT_ARN: &str = "serviceDeploymentArn";

/// The member naming the `Deployment$id` of that rollout.
const EVENT_DEPLOYMENT_ID: &str = "deploymentId";

/// The member naming the service being deployed.
const EVENT_SERVICE_ARN: &str = "serviceArn";

/// The member naming the service revision the rollout is deploying — the green revision the
/// stages are stated about.
const EVENT_TARGET_SERVICE_REVISION_ARN: &str = "targetServiceRevisionArn";

/// The member carrying `DeploymentLifecycleHook$hookDetails`: "custom parameters that Amazon
/// ECS passes to your Lambda function on each invocation."
const EVENT_HOOK_DETAILS: &str = "hookDetails";

/// The member of the function's ANSWER that reports what became of the hook, and the values
/// it reports: the `DeploymentLifecycleHookStatus` members a hook execution can report.
const ANSWER_HOOK_STATUS: &str = "hookStatus";

/// How long this service waits for ONE invocation of a hook's function to answer.
///
/// The RUN is bounded by AWS Lambda — the function's own configured timeout — so this is the
/// bound on the WAIT: a function still running when it elapses is not waited for any longer
/// and the hook is asked again, which leaves the rollout held at its stage rather than
/// settled on an answer nothing gave. This emulator's own figure, above the longest run
/// Lambda gives a function in this process.
const HOOK_RUN_BUDGET: Duration = Duration::from_secs(60);

/// AWS Lambda's ARN namespace, for reading the Region a hook's function lives in out of the
/// ARN the hook names it by.
const LAMBDA_ARN_NAMESPACE: &str = "lambda";

/// The failures of an invocation AWS Lambda has NOT run the function for and that its own
/// documentation answers by telling the caller to wait and make the call again: the function
/// or its code artifact is still being provisioned, its network attachment is not ready yet,
/// the request was throttled, or Lambda answered an internal error — each from `Invoke`'s own
/// modelled errors.
///
/// None of them is an answer about the hook, so an invocation refused with one leaves the
/// hook running and is made again.
const WAIT_AND_RETRY_FAILURES: &[&str] = &[
    "ResourceConflictException",
    "ResourceNotReadyException",
    "SnapStartNotReadyException",
    "SnapStartRegenerationFailureException",
    "CodeArtifactUserPendingException",
    "ENINotReadyException",
    "EC2ThrottledException",
    "TooManyRequestsException",
    "ServiceException",
];

/// ONE invocation a rollout's `AWS_LAMBDA` lifecycle hook is due, with everything the event
/// carries.
///
/// Collected from the stored rollouts under this service's lock
/// ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::claim_due_lifecycle_hook_runs`])
/// and made through AWS Lambda's own API with no lock held, which is why the values the event
/// needs are copied out rather than read off the record.
#[derive(Debug, Clone)]
pub struct LifecycleHookRun {
    /// The rollout the hook belongs to.
    pub deployment_arn: String,
    /// The hook, as `DeploymentLifecycleHookDetail$hookId` spells it.
    pub hook_id: String,
    /// The stage the rollout stands at while the hook runs.
    pub stage: String,
    /// The function the hook's `hookTargetArn` names.
    pub function: String,
    /// The custom parameters the hook configured, and `None` for a hook that configured none.
    pub hook_details: Option<::serde_json::Value>,
    /// The Region the rollout was started in, which is where a hook naming its function by
    /// bare name is addressed.
    pub region: String,
    /// `Deployment$id` of the rollout.
    pub deployment_id: String,
    /// The service being deployed.
    pub service_arn: String,
    /// The service revision the rollout is deploying.
    pub target_service_revision_arn: String,
}

/// What ONE invocation of a hook's function came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LifecycleHookAnswer {
    /// The function reported the hook SUCCEEDED: the rollout travels on.
    Succeeded,
    /// The function reported the hook FAILED, or answered nothing this status could be read
    /// from: the rollout is rolled back, with what the function reported as the reason.
    Failed,
    /// The function reported the hook is still running: it is asked again.
    InProgress,
    /// AWS Lambda did not RUN the function at all ([`WAIT_AND_RETRY_FAILURES`]), so there is
    /// no answer yet: the invocation is made again.
    NotRunYet,
}

/// The status a function's answer reports, read off the payload it returned.
///
/// The answer is the function's own: "your function must return `hookStatus`", so a payload
/// that is no JSON object, that carries no such member, or that carries a value outside
/// `DeploymentLifecycleHookStatus`'s terminal and running members reports NOTHING about the
/// hook — and a hook nothing reported for is a hook that did not succeed
/// ([`LifecycleHookAnswer::Failed`]), never one this service passes on the strength of having
/// invoked something.
pub fn lifecycle_hook_answer(payload: &[u8]) -> LifecycleHookAnswer {
    let reported = ::serde_json::from_slice::<::serde_json::Value>(payload)
        .ok()
        .and_then(|answered| {
            answered
                .get(ANSWER_HOOK_STATUS)
                .and_then(::serde_json::Value::as_str)
                .map(str::to_string)
        });
    match reported.as_deref() {
        Some(LIFECYCLE_HOOK_SUCCEEDED) => LifecycleHookAnswer::Succeeded,
        Some(LIFECYCLE_HOOK_IN_PROGRESS) => LifecycleHookAnswer::InProgress,
        _ => LifecycleHookAnswer::Failed,
    }
}

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// Whether any `AWS_LAMBDA` lifecycle-hook invocation is DUE as of `now` — what keeps the
    /// clock pump awake until the hooks a rollout stands at have been asked
    /// ([`super::task_events`]).
    ///
    /// A hook whose invocation falls due in the FUTURE is one the pump waits for like every
    /// other owed instant ([`super::service_action_events`]); this is the one that is owed
    /// NOW, which a pump that stood down on it would leave a rollout waiting on for ever.
    pub(super) fn has_due_lifecycle_hook_runs(&self, now: SystemTime) -> bool {
        self.service_deployments.values().any(|record| {
            !record.is_finished()
                && !record.is_stopping()
                && record.lifecycle_hooks.iter().any(|hook| {
                    hook.status == LIFECYCLE_HOOK_IN_PROGRESS
                        && hook.target_arn.is_some()
                        && hook.invoke_due_at.is_some_and(|due| due <= now)
                })
        })
    }

    /// Record that the rollout `arn` records has REACHED the hook `stop` its configuration put
    /// at the stage it now stands at, and answer whether that hook HOLDS it there.
    ///
    /// The hook's id is minted here rather than when the rollout started, so an id is never
    /// burned on a stage no rollout entered. What the hook does there is its target type's: a
    /// `PAUSE` hook waits for the action `ContinueServiceDeployment` takes
    /// ([`LIFECYCLE_HOOK_AWAITING_ACTION`]), and an `AWS_LAMBDA` hook is RUNNING from this
    /// instant ([`LIFECYCLE_HOOK_IN_PROGRESS`]) with its first invocation due at once.
    ///
    /// A hook that names no function to invoke holds nothing: "You must provide this parameter
    /// when configuring an `AWS_LAMBDA` lifecycle hook"
    /// (`DeploymentLifecycleHook$hookTargetArn`), so a configuration carrying none names no
    /// work for the rollout to wait on and the rollout is not held for work nothing was asked
    /// to do.
    pub(super) fn reach_lifecycle_hook(
        &mut self,
        arn: &str,
        stop: LifecycleHookStop,
        now: SystemTime,
    ) -> bool {
        let invokes = stop.target_type != LIFECYCLE_HOOK_TARGET_PAUSE;
        let target_arn = stated(&stop.target_arn).map(str::to_string);
        if invokes && target_arn.is_none() {
            return false;
        }
        let hook_id = self.next_lifecycle_hook_id(&stop.target_type);
        let Some(record) = self.service_deployments.get_mut(arn) else {
            return false;
        };
        let deployment_id = record.deployment_id.clone();
        let status = if invokes {
            LIFECYCLE_HOOK_IN_PROGRESS
        } else {
            LIFECYCLE_HOOK_AWAITING_ACTION
        };
        let stage = stop.stage.clone();
        let hook_type = stop.target_type.clone();
        record.lifecycle_hooks.push(LifecycleHookRecord {
            hook_id: hook_id.clone(),
            stage: stop.stage,
            target_type: stop.target_type,
            target_arn,
            hook_details: stop.hook_details,
            status: status.to_string(),
            // "The number of minutes Amazon ECS waits for the lifecycle hook to complete
            // before taking the timeout action", counted from the instant the rollout reached
            // the stage.
            expires_at: minutes_from(now, stop.timeout_minutes),
            timeout_action: stop.timeout_action,
            // Nobody has acted on a hook the rollout has only just reached.
            taken_action: None,
            // The function of an `AWS_LAMBDA` hook is invoked as soon as the stage is reached;
            // a `PAUSE` hook invokes nothing.
            invoke_due_at: invokes.then_some(now),
        });
        // The hook has MOVED into the status it was reached in, which the bus carries like
        // every other move of the rollout ([`super::deployment_events`]): a `PAUSE` hook is now
        // waiting for an action, and nothing else tells a client watching the bus WHICH hook
        // it has to act on.
        let reason = if invokes {
            hook_running_reason(&deployment_id, reported_lifecycle_stage(&stage))
        } else {
            hook_awaiting_action_reason(&deployment_id, reported_lifecycle_stage(&stage))
        };
        self.record_lifecycle_hook_event(
            arn,
            LifecycleHookMove {
                hook_id: &hook_id,
                hook_type: &hook_type,
                stage: &stage,
                status,
                reason: &reason,
            },
            now,
        );
        true
    }

    /// Take every `AWS_LAMBDA` lifecycle-hook invocation that is DUE as of `now`, and mark
    /// each as being made.
    ///
    /// Claimed inside the one critical section that observes it, so two passes never invoke
    /// one hook's function twice for the same wait: the instant the invocation falls due is
    /// cleared with the claim, and the answer (or the guard that stands in for one) is what
    /// sets the next.
    pub(super) fn claim_due_lifecycle_hook_runs(
        &mut self,
        now: SystemTime,
    ) -> Vec<LifecycleHookRun> {
        let mut claimed = Vec::new();
        for record in self.service_deployments.values_mut() {
            // A rollout that has ended, or that is on its way to an end somebody asked for,
            // invokes nothing further: the hook it stood at never gets its answer.
            if record.is_finished() || record.is_stopping() {
                continue;
            }
            for hook in &mut record.lifecycle_hooks {
                if hook.status != LIFECYCLE_HOOK_IN_PROGRESS {
                    continue;
                }
                if hook.invoke_due_at.is_none_or(|due| due > now) {
                    continue;
                }
                let Some(function) = hook.target_arn.clone() else {
                    continue;
                };
                hook.invoke_due_at = None;
                claimed.push(LifecycleHookRun {
                    deployment_arn: record.arn.clone(),
                    hook_id: hook.hook_id.clone(),
                    stage: hook.stage.clone(),
                    function,
                    hook_details: hook.hook_details.clone(),
                    region: record.region.clone(),
                    deployment_id: record.deployment_id.clone(),
                    service_arn: record.service_arn.clone(),
                    target_service_revision_arn: record.target_service_revision_arn.clone(),
                });
            }
        }
        claimed
    }

    /// Record what ONE invocation of `run`'s function answered, as of `now`.
    ///
    /// The hook's status is the function's answer, and what the rollout does next follows from
    /// it ([`Self::resume_service_deployment`]): a hook that succeeded takes the rollout on
    /// only once every other hook of the stage it stands at has been resolved too, since a
    /// stage may carry a `PAUSE` hook beside the function's.
    ///
    /// A hook that is no longer running — the rollout ended, a caller stopped it, or the
    /// hook's own timeout was taken — keeps what it already reports: this writes nothing over
    /// a hook that has already been settled.
    pub(super) fn record_lifecycle_hook_answer(
        &mut self,
        run: &LifecycleHookRun,
        answer: &LifecycleHookAnswer,
        now: SystemTime,
    ) {
        let arn = run.deployment_arn.as_str();
        let Some(record) = self.service_deployments.get(arn) else {
            return;
        };
        if record.is_finished() || record.is_stopping() {
            return;
        }
        let running = record
            .lifecycle_hooks
            .iter()
            .any(|hook| hook.hook_id == run.hook_id && hook.status == LIFECYCLE_HOOK_IN_PROGRESS);
        if !running {
            return;
        }
        let status = match answer {
            // Still running, and an invocation Lambda did not run the function for alike: the
            // hook is asked again, which is a stored instant rather than a wait.
            LifecycleHookAnswer::InProgress | LifecycleHookAnswer::NotRunYet => {
                if let Some(hook) = self.lifecycle_hook_mut(arn, &run.hook_id) {
                    hook.invoke_due_at = Some(now + LIFECYCLE_HOOK_POLL_SPAN);
                }
                return;
            }
            LifecycleHookAnswer::Succeeded => LIFECYCLE_HOOK_SUCCEEDED,
            LifecycleHookAnswer::Failed => LIFECYCLE_HOOK_FAILED,
        };
        if let Some(hook) = self.lifecycle_hook_mut(arn, &run.hook_id) {
            hook.status = status.to_string();
            hook.invoke_due_at = None;
        }
        // The status the function reported is the hook's own move, which the bus carries.
        let reported = hook_reported_status_reason(status, &run.stage);
        self.record_lifecycle_hook_event(
            arn,
            LifecycleHookMove {
                hook_id: &run.hook_id,
                hook_type: LIFECYCLE_HOOK_TARGET_LAMBDA,
                stage: &run.stage,
                status,
                reason: &reported,
            },
            now,
        );
        if answer == &LifecycleHookAnswer::Failed {
            // A hook the function failed fails the rollout: it is rolled back to the previous
            // service revision, the same end the timeout action rolls one back to. A rollback
            // the service has no earlier revision for cannot be carried out, and nobody is
            // left to refuse it to: the rollout ends there.
            let reason = hook_failure_rollback_reason(&run.stage);
            let refused = self
                .resume_service_deployment(arn, LIFECYCLE_HOOK_ACTION_ROLLBACK, now, &reason)
                .is_err();
            if refused {
                if let Some(record) = self.service_deployments.get_mut(arn) {
                    let reason = no_previous_revision_reason(&record.service_arn);
                    finish_deployment(
                        record,
                        reported_instant(now),
                        SERVICE_DEPLOYMENT_ROLLBACK_FAILED,
                        &reason,
                    );
                }
            }
            return;
        }
        // The stage the rollout stands at may carry another hook — a `PAUSE` one waiting for
        // its action, or a second function — and the rollout leaves it only once every one of
        // them has been resolved.
        let held = self
            .service_deployments
            .get(arn)
            .is_some_and(|record| record.unresolved_hook().is_some());
        if !held {
            // A CONTINUE rolls nothing back, so it states no rollback reason.
            let _ = self.resume_service_deployment(arn, LIFECYCLE_HOOK_ACTION_CONTINUE, now, "");
        }
    }

    /// The hook `hook_id` of the rollout `arn` records, to write an answer onto.
    fn lifecycle_hook_mut(
        &mut self,
        arn: &str,
        hook_id: &str,
    ) -> Option<&mut LifecycleHookRecord> {
        self.service_deployments
            .get_mut(arn)?
            .lifecycle_hooks
            .iter_mut()
            .find(|hook| hook.hook_id == hook_id)
    }
}

/// Invoke the function of every `AWS_LAMBDA` lifecycle hook whose invocation is due.
///
/// Call it with NO guard of this store held, from a door that has just written a service or
/// from the clock pump: it takes the lock itself to claim the invocations
/// ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::claim_due_lifecycle_hook_runs`])
/// and each invocation it starts is an in-process task that outlives the call — the hop is a
/// call to the service that HOLDS the function, which no store pass can make. With no async
/// runtime to start them on nothing is invoked, and the hook stays due for the next pass.
pub fn settle_lifecycle_hook_runs<Eng: Send + Sync + 'static>(
    callback: &EmbeddedEmulator,
    engine: &Arc<Eng>,
) {
    let Some(state) = service_state(&**engine) else {
        return;
    };
    let Ok(runtime) = ::tokio::runtime::Handle::try_current() else {
        return;
    };
    // The guard this statement takes is a TEMPORARY: it is released at the end of the
    // statement, so nothing below holds it.
    let claimed = state.lock().claim_due_lifecycle_hook_runs(SystemTime::now());
    for run in claimed {
        // The hook is WAITING for this answer ([`AwaitedHookRun`]), so the next invocation is
        // owed whatever becomes of the work below.
        let awaited = AwaitedHookRun {
            state: ::engine::ServiceState::clone(&state),
            run: run.clone(),
            answered: false,
        };
        let callback = callback.clone();
        let engine = Arc::clone(engine);
        runtime.spawn(async move {
            let answer = invoke_hook_function(&callback, &run).await;
            awaited.answer(&answer);
            // The rollout now has somewhere to travel to — the stage after this one, the end
            // of its plan, the rollback a failed hook earned, or the next invocation of a hook
            // that is still running — and each of those is an instant the clock settles with
            // no further call from anybody ([`super::task_events`]).
            super::drive_lifecycle_hook_clock(&callback, &engine, &run.region);
        });
    }
}

/// Invoke `run`'s function once and answer what it reported.
///
/// The event is the hook's own details; the answer is read off the payload the function
/// returned ([`lifecycle_hook_answer`]). A function that RAISED reported nothing about the
/// hook, which is a hook that did not succeed.
async fn invoke_hook_function(
    callback: &EmbeddedEmulator,
    run: &LifecycleHookRun,
) -> LifecycleHookAnswer {
    let client = client(callback, invocation_region(&run.function, &run.region));
    let invoked = client
        .invoke()
        .function_name(&run.function)
        .invocation_type(::aws_sdk_lambda::types::InvocationType::RequestResponse)
        .payload(::aws_sdk_lambda::primitives::Blob::new(
            hook_event(run).to_string().into_bytes(),
        ))
        .send();
    match ::tokio::time::timeout(HOOK_RUN_BUDGET, invoked).await {
        Ok(Ok(output)) => {
            if let Some(function_error) = output.function_error() {
                ::tracing::warn!(
                    deployment = %run.deployment_arn,
                    lifecycle_stage = %run.stage,
                    function = %run.function,
                    function_error,
                    "a lifecycle hook's function raised, so the hook reported no status"
                );
                return LifecycleHookAnswer::Failed;
            }
            lifecycle_hook_answer(output.payload().map(::aws_sdk_lambda::primitives::Blob::as_ref).unwrap_or_default())
        }
        Ok(Err(error)) if not_run_yet(&error) => LifecycleHookAnswer::NotRunYet,
        Ok(Err(error)) => {
            ::tracing::warn!(
                deployment = %run.deployment_arn,
                lifecycle_stage = %run.stage,
                function = %run.function,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "a lifecycle hook's function could not be invoked, so the hook reported no status"
            );
            LifecycleHookAnswer::Failed
        }
        Err(_elapsed) => {
            ::tracing::warn!(
                deployment = %run.deployment_arn,
                lifecycle_stage = %run.stage,
                function = %run.function,
                "a lifecycle hook's function did not answer inside this service's budget"
            );
            LifecycleHookAnswer::NotRunYet
        }
    }
}

/// The event ONE invocation of a hook's function carries.
pub fn hook_event(run: &LifecycleHookRun) -> ::serde_json::Value {
    let mut event = ::serde_json::Map::new();
    event.insert(
        EVENT_EXECUTION_ID.to_string(),
        run.hook_id.as_str().into(),
    );
    // The stage the hook is CONFIGURED at, as `DeploymentLifecycleHookStage` names it: that
    // enum carries a stage the deployment's own does not, and what the function is invoked for
    // is the stage its configuration named.
    event.insert(
        EVENT_LIFECYCLE_STAGE.to_string(),
        run.stage.as_str().into(),
    );
    event.insert(
        EVENT_SERVICE_DEPLOYMENT_ARN.to_string(),
        run.deployment_arn.as_str().into(),
    );
    event.insert(
        EVENT_DEPLOYMENT_ID.to_string(),
        run.deployment_id.as_str().into(),
    );
    event.insert(
        EVENT_SERVICE_ARN.to_string(),
        run.service_arn.as_str().into(),
    );
    event.insert(
        EVENT_TARGET_SERVICE_REVISION_ARN.to_string(),
        run.target_service_revision_arn.as_str().into(),
    );
    // Carried only by a hook that configured some: "This field is not used for `PAUSE`
    // hooks", and a hook that states none passes none.
    if let Some(details) = run.hook_details.clone() {
        event.insert(EVENT_HOOK_DETAILS.to_string(), details);
    }
    ::serde_json::Value::Object(event)
}

/// Whether `error` says AWS Lambda has not run the function at all and the call is to be made
/// again; see [`WAIT_AND_RETRY_FAILURES`].
fn not_run_yet<E, R>(error: &::aws_sdk_lambda::error::SdkError<E, R>) -> bool
where
    E: ::aws_sdk_lambda::error::ProvideErrorMetadata,
{
    ::aws_sdk_lambda::error::ProvideErrorMetadata::code(error)
        .is_some_and(|code| WAIT_AND_RETRY_FAILURES.contains(&code))
}

/// `Rollback$reason` ("The reason the rollback happened") of the rollback a hook whose
/// function reported a FAILURE earned: the kind of hook, the stage it ran at and what it
/// reported, with nothing of the run itself invented.
fn hook_failure_rollback_reason(stage: &str) -> String {
    format!(
        "The {LIFECYCLE_HOOK_TARGET_LAMBDA} lifecycle hook at the {stage} stage of this \
         service deployment reported {LIFECYCLE_HOOK_FAILED}."
    )
}

/// The `reason` of the hook event published for the status a hook's FUNCTION reported: the
/// kind of hook, the stage it ran at and the status itself, invented no more than the rollback
/// reason beside it is.
fn hook_reported_status_reason(status: &str, stage: &str) -> String {
    format!(
        "The {LIFECYCLE_HOOK_TARGET_LAMBDA} lifecycle hook at the {stage} stage of this \
         service deployment reported {status}."
    )
}

/// The Region one hook's invocation is addressed to: the one the function's own ARN names,
/// and otherwise the Region the ROLLOUT was started in.
///
/// A Lambda function is a regional resource — it lives in the Region it was created in and is
/// reachable only through that Region's endpoint — and the full-ARN form is the only one that
/// names a Region. The transport is in process either way: the label selects the endpoint the
/// client is configured for, and the invocation is served by the Lambda this emulator mounts.
fn invocation_region<'value>(function: &'value str, deployment_region: &'value str) -> &'value str {
    ::service_common::arn::region_of(function, LAMBDA_ARN_NAMESPACE).unwrap_or(deployment_region)
}

/// AWS Lambda's client for this hop, over the in-process callback into this same emulator: a
/// hook's function is one this emulator holds, so the invocation never leaves the process.
///
/// The transport is in-process, so what a network client needs and this one cannot have is
/// disabled — retries, timeouts, stalled-stream protection and identity caching each need a
/// sleep implementation the callback transport is not given, and the wait is bounded by
/// [`HOOK_RUN_BUDGET`] above.
fn client(callback: &EmbeddedEmulator, region: &str) -> ::aws_sdk_lambda::Client {
    let config = ::aws_sdk_lambda::Config::builder()
        .behavior_version(::aws_sdk_lambda::config::BehaviorVersion::latest())
        .http_client(callback.http_client())
        .credentials_provider(callback.aws_credentials_provider())
        .region(::aws_sdk_lambda::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://lambda.{region}.amazonaws.com"))
        .retry_config(::aws_sdk_lambda::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_lambda::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_lambda::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_lambda::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_lambda::Client::from_conf(config)
}

/// The ANSWER one started invocation owes the hook it was made for.
///
/// The rollout is HELD at the hook's stage until that answer arrives, so an answer that never
/// arrives is a rollout that never travels on — and the work that produces it runs outside the
/// call that started it, where this emulator's own bounds, a panic or a runtime that goes away
/// can end it before it answers. The answer is therefore recorded from a guard rather than
/// from the work: an invocation whose work ended without one leaves the hook RUNNING with the
/// next invocation due, which is the question being asked again rather than an answer nothing
/// gave.
struct AwaitedHookRun {
    /// The store the answer is recorded in.
    state: ::engine::ServiceState<ComAmazonawsEcsAmazonec2containerservicev20141113State>,
    /// The invocation it is owed for.
    run: LifecycleHookRun,
    /// Whether it has been recorded already, which is what keeps the guard from recording a
    /// second one over it.
    answered: bool,
}

impl AwaitedHookRun {
    /// Record `answer` as what the function reported.
    fn answer(mut self, answer: &LifecycleHookAnswer) {
        self.answered = true;
        self.state.lock().record_lifecycle_hook_answer(
            &self.run,
            answer,
            SystemTime::now(),
        );
    }
}

impl Drop for AwaitedHookRun {
    fn drop(&mut self) {
        if self.answered {
            return;
        }
        self.state.lock().record_lifecycle_hook_answer(
            &self.run,
            &LifecycleHookAnswer::NotRunYet,
            SystemTime::now(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One run, as a hook at `stage` carrying `details` is invoked for.
    fn run(stage: &str, details: Option<::serde_json::Value>) -> LifecycleHookRun {
        LifecycleHookRun {
            deployment_arn: "arn:aws:ecs:us-east-1:000000000000:service-deployment/c/s/1"
                .to_string(),
            hook_id: "ecs-aws_lambda-00000000-0000-4000-8000-000000000001".to_string(),
            stage: stage.to_string(),
            function: "arn:aws:lambda:us-east-1:000000000000:function:hook".to_string(),
            hook_details: details,
            region: "us-east-1".to_string(),
            deployment_id: "ecs-svc/1234567890123456789".to_string(),
            service_arn: "arn:aws:ecs:us-east-1:000000000000:service/c/s".to_string(),
            target_service_revision_arn:
                "arn:aws:ecs:us-east-1:000000000000:service-revision/c/s/1".to_string(),
        }
    }

    /// RULE: the event one invocation carries names the hook execution, the stage the rollout
    /// stands at and the deployment it is about, and carries the hook's own custom parameters
    /// only where the hook configured some.
    ///
    /// The rows span what the rule generalises over: a stage reported as it is configured, a
    /// `PRE_` stage reported as the stage it holds the rollout before, and a hook with and
    /// without custom parameters.
    #[test]
    fn the_event_carries_the_hooks_own_details() {
        let rows: &[(&str, &str, &str, Option<::serde_json::Value>)] = &[
            (
                "a stage of both enums",
                "POST_SCALE_UP",
                "POST_SCALE_UP",
                None,
            ),
            (
                "a stage only the hook enum carries",
                "PRE_PRODUCTION_TRAFFIC_SHIFT",
                "PRE_PRODUCTION_TRAFFIC_SHIFT",
                None,
            ),
            (
                "a hook carrying custom parameters",
                "TEST_TRAFFIC_SHIFT",
                "TEST_TRAFFIC_SHIFT",
                Some(::serde_json::json!({ "suite": "smoke" })),
            ),
        ];
        for (case, stage, reported, details) in rows {
            let run = run(stage, details.clone());
            let event = hook_event(&run);
            assert_eq!(
                event[EVENT_EXECUTION_ID].as_str(),
                Some(run.hook_id.as_str()),
                "case {case:?}: expected the hook id as the execution id, got {event:?}"
            );
            assert_eq!(
                event[EVENT_LIFECYCLE_STAGE].as_str(),
                Some(*reported),
                "case {case:?}: expected stage {reported:?}, got {event:?}"
            );
            assert_eq!(
                event[EVENT_SERVICE_DEPLOYMENT_ARN].as_str(),
                Some(run.deployment_arn.as_str()),
                "case {case:?}: expected the rollout's ARN, got {event:?}"
            );
            assert_eq!(
                event[EVENT_DEPLOYMENT_ID].as_str(),
                Some(run.deployment_id.as_str()),
                "case {case:?}: expected the rollout's deployment id, got {event:?}"
            );
            assert_eq!(
                event.get(EVENT_HOOK_DETAILS),
                details.as_ref(),
                "case {case:?}: expected {details:?} as the hook details, got {event:?}"
            );
        }
    }

    /// RULE: what becomes of a hook is the status the function REPORTED, and a payload that
    /// reports none is a hook that did not succeed.
    ///
    /// The rows span every value the member may carry, a terminal status of the enum the
    /// function does not report ([`LIFECYCLE_HOOK_TIMED_OUT`] is Amazon ECS's own), a payload
    /// that is no object, an empty payload and one whose status is not a string.
    #[test]
    fn the_hook_status_is_the_one_the_function_reported() {
        let rows: &[(&str, &[u8], LifecycleHookAnswer)] = &[
            (
                "a function reporting success",
                br#"{"hookStatus":"SUCCEEDED"}"#,
                LifecycleHookAnswer::Succeeded,
            ),
            (
                "a function reporting failure",
                br#"{"hookStatus":"FAILED"}"#,
                LifecycleHookAnswer::Failed,
            ),
            (
                "a function that has not finished",
                br#"{"hookStatus":"IN_PROGRESS"}"#,
                LifecycleHookAnswer::InProgress,
            ),
            (
                "a function reporting its status beside other members",
                br#"{"detail":"baking","hookStatus":"IN_PROGRESS"}"#,
                LifecycleHookAnswer::InProgress,
            ),
            (
                "a status outside the running and terminal members",
                br#"{"hookStatus":"TIMED_OUT"}"#,
                LifecycleHookAnswer::Failed,
            ),
            (
                "a status spelled in another case",
                br#"{"hookStatus":"succeeded"}"#,
                LifecycleHookAnswer::Failed,
            ),
            (
                "an answer carrying no status at all",
                br#"{"detail":"done"}"#,
                LifecycleHookAnswer::Failed,
            ),
            (
                "a status that is no string",
                br#"{"hookStatus":true}"#,
                LifecycleHookAnswer::Failed,
            ),
            ("an answer that is no object", br#""SUCCEEDED""#, LifecycleHookAnswer::Failed),
            ("no answer at all", b"", LifecycleHookAnswer::Failed),
        ];
        for (case, payload, expected) in rows {
            let answer = lifecycle_hook_answer(payload);
            assert_eq!(
                answer, *expected,
                "case {case:?}: expected {expected:?}, got {answer:?}"
            );
        }
    }
}
