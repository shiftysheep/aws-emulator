// SPDX-License-Identifier: CC0-1.0

//! @op StartFlow
//! Runs a stored flow: appends a run to that flow's history and answers with the
//! identifier of the run it recorded — which `DescribeFlowExecutionRecords` then
//! returns. The transfer that run makes is carried out BESIDE this request, as work of the
//! service rather than of the call, so the run goes on to its terminal status whether or not
//! the caller waits for this answer. The stored DEFINITION is untouched; only the run history
//! grows. The starts of ONE flow are serialized: a call holds the flow for the span it spends
//! admitting its run, so another start arriving inside that span is refused as a conflict.
//!
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `StartFlow`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-appflow-sandstoneconfigurationservicelambda/smithy-model/com-amazonaws-appflow-sandstoneconfigurationservicelambda.json")
//! ```
//!
//! Activates an existing flow. For on-demand flows, this operation runs the flow
//! immediately. For schedule and event-triggered flows, this operation activates the flow.
//!
//! ## Input
//!
//! * `clientToken` (ClientToken, len 1..256, pattern ^[ -~]+$, @idempotencyToken) — The
//!   clientToken parameter is an idempotency token. It ensures that your StartFlow request
//!   completes only once. You choose the value to pass. For example, if you don't receive a
//!   response from your request, you can safely retry the request with the same clientToken
//!   parameter value. If you omit a clientToken value, the Amazon Web Services SDK that you
//!   are using inserts a value for you. This way, the SDK can safely retry requests multiple
//!   times after a network error. You must provide your own value for other use cases. If you
//!   specify input parameters that differ from your first request, an error occurs for flows
//!   that run on a schedule or based on an event. However, the error doesn't occur for …
//! * `flowName` (FlowName, len 0..256, pattern ^[a-zA-Z0-9][\w!@#.-]+$) **required** — The
//!   specified name of the flow. Spaces are not allowed. Use underscores (_) or hyphens (-)
//!   only.
//!
//! ## Output
//!
//! * `executionId` (ExecutionId, len 0..256, pattern ^\S+$) — Returns the internal execution
//!   ID of an on-demand flow when the flow is started. For scheduled or event-triggered
//!   flows, this value is null.
//! * `flowArn` (FlowArn, len 0..512, pattern ^arn:aws:appflow:.*:[0-9]+:) — The flow's Amazon
//!   Resource Name (ARN).
//! * `flowStatus` (FlowStatus, one of: Active | Deleted | Deprecated | Draft | Errored |
//!   Suspended) — Indicates the current status of the flow.
//!
//! ## Errors
//!
//! * `ConflictException` (HTTP 409) — There was a conflict when processing the request (for
//!   example, a flow with the given name already exists within the account. Check for
//!   conflicting resource names and try again.
//! * `InternalServerException` (HTTP 500) — An internal service error occurred during the
//!   processing of your request. Try again later.
//! * `ResourceNotFoundException` (HTTP 404) — The resource specified in the request (such as
//!   the source or destination connector profile) is not found.
//! * `ServiceQuotaExceededException` (HTTP 402) — The request would cause a service quota
//!   (such as the number of flows) to be exceeded.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `StartFlowError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-appflow-sandstoneconfigurationservicelambda.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `StartFlowError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.appflow#StartFlow")]
#[derive(Debug)]
pub enum StartFlowErrorModeled {
    ConflictException(ConflictException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ServiceQuotaExceededException(ServiceQuotaExceededException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::start_flow::StartFlowError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type StartFlowError = crate::scaffolded::Scaffolded<StartFlowErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<StartFlowErrorModeled> for StartFlowError {
    fn from(modeled: StartFlowErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `StartFlow` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct StartFlow<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> StartFlow<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for StartFlow<Eng>
{
    type Input = StartFlowInput;
    type Output = StartFlowOutput;
    type Error = StartFlowError;

    const NAME: &'static str = "StartFlow";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::START_FLOW_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::START_FLOW_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            StartFlowErrorModeled::InternalServerException(InternalServerException {
                message: Some("the AppFlow emulator holds no state on this engine".to_string()),
            })
        })?;

        let now = ::std::time::SystemTime::now();
        // When this call began admitting the run, so the flow is held for the whole span a
        // start spends being served (`crate::state::FLOW_START_ADMISSION_SPAN`) however long
        // the transfer below takes.
        let admitting_since = ::std::time::Instant::now();

        // The DECISION, under the store's guard: whether this call starts a run at all,
        // and the part of the flow's definition a run of it would move. The guard is
        // released before the transfer, so the work below runs on no lock.
        let (flow_arn, flow_status, execution_id, plan, _admitting) = {
            let mut store = state.lock();
            // Whether another `StartFlow` of this flow is still being served, read before the
            // flow itself is taken for writing. The whole decision below is made under this
            // one guard, so what this answers cannot change between here and the moment this
            // call takes the flow for its own start.
            let start_in_flight = store.flow_start_in_flight(&input.flow_name);
            let flow = store.flows.get_mut(&input.flow_name).ok_or_else(|| {
                StartFlowErrorModeled::ResourceNotFoundException(ResourceNotFoundException {
                    message: Some(crate::state::no_such_flow(&input.flow_name)),
                })
            })?;
            flow.settle_due_executions(now);

            // A retried StartFlow carrying the same `@idempotencyToken` answers with the
            // run the FIRST call recorded, rather than starting a second one.
            if let Some(execution) = input
                .client_token
                .as_deref()
                .and_then(|token| flow.execution_for_client_token(token))
            {
                return Ok(StartFlowOutput {
                    flow_arn: Some(flow.flow_arn.clone()),
                    flow_status: Some(flow.flow_status.as_str().to_string()),
                    execution_id: Some(execution.execution_id.clone()),
                });
            }

            // An on-demand flow "runs the flow immediately" every time it is asked, so a
            // run already in flight is NOT a reason to refuse: back-to-back starts each
            // record a run of their own.
            //
            // Starting a schedule- or event-triggered flow ARMS its trigger, so one whose
            // trigger is already armed has nothing left to start.
            if !flow.is_on_demand() && flow.flow_status == crate::state::FlowStatus::Active {
                return Err(StartFlowErrorModeled::ConflictException(ConflictException {
                    message: Some(crate::state::flow_already_activated(&flow.flow_name)),
                })
                .into());
            }

            // Starting a flow does not re-define it, so nothing about the stored
            // definition moves here: `lastUpdatedAt`/`lastUpdatedBy` describe the
            // definition, and only the trigger and the run history below change.
            //
            // A flow that runs ITSELF is activated rather than run now, and reports no
            // run: `executionId` "[r]eturns the internal execution ID of an on-demand
            // flow when the flow is started. For scheduled or event-triggered flows, this
            // value is null" (`smithy_query(query="doc", shape="StartFlowResponse",
            // member="executionId")`). Only an on-demand flow starts a run here.
            if flow.activate_trigger() {
                return Ok(StartFlowOutput {
                    flow_arn: Some(flow.flow_arn.clone()),
                    flow_status: Some(flow.flow_status.as_str().to_string()),
                    execution_id: None,
                });
            }

            // From here this call RUNS the flow. Deciding that and recording the run are ONE
            // critical section with the taking of the flow below, so of the starts of one
            // flow in flight together exactly one records a run and every other finds the
            // flow held — the conflict between two CALLS on one flow that AppFlow answers
            // with its parameter-free conflict sentence. A run that is merely still going is
            // NOT such a conflict: an on-demand flow "runs the flow immediately" every time
            // it is asked, so a start made after the previous one answered records a run of
            // its own.
            if start_in_flight {
                return Err(StartFlowErrorModeled::ConflictException(ConflictException {
                    message: Some(crate::state::CONCURRENT_RUN_CONFLICT.to_string()),
                })
                .into());
            }

            // The run is recorded IN PROGRESS before the work begins, so a caller reading
            // in between sees the run this call started. The clock owes it nothing yet: its
            // terminal status falls due when the work is done
            // ([`crate::state::Flow::attach_run_outcome`]).
            let execution_id = crate::state::new_execution_id();
            flow.record_execution(crate::state::FlowExecution {
                execution_id: execution_id.clone(),
                client_token: input.client_token,
                execution_status: crate::state::ExecutionStatus::InProgress,
                execution_result: None,
                started_at: now,
                last_updated_at: now,
                settles_at: None,
                outcome: None,
                data_pull_start_time: None,
                data_pull_end_time: None,
                // Nothing is registered in a catalog until the run's work is done.
                metadata_catalog_details: None,
            });
            let flow_arn = flow.flow_arn.clone();
            let flow_status = flow.flow_status.as_str().to_string();
            let plan = flow.run_plan();

            // The flow is TAKEN for this start, still under the same guard that read it as
            // free and recorded the run: from here every other start of it is refused until
            // this request releases it, which it does however it ends ([`StartInFlight`]).
            store.claim_flow_start(&input.flow_name);
            (
                flow_arn,
                flow_status,
                execution_id,
                plan,
                StartInFlight {
                    state: state.clone(),
                    flow_name: input.flow_name.clone(),
                },
            )
        };

        // The RUN itself: an on-demand flow "runs the flow immediately"
        // (`smithy_query(query="doc", shape="StartFlow")`), so the transfer between the
        // locations this flow names begins HERE — but as work of this SERVICE rather than of
        // this call. `StartFlow` answers with the run it recorded and the transfer is carried
        // out beside the request, off this service's guard and bounded by what one run of this
        // emulator may hold and how long it is given (`crate::state::perform_run`), so a run
        // reaches its terminal status, and registers what it wrote, whether or not the caller
        // that started it is still waiting for this answer. A flow with an endpoint this
        // emulator does not connect to has no plan at all, and a run of one performs nothing:
        // such a run is handed no outcome, which is the state the clock settles it from.
        //
        // Everything the run needs is taken off THIS request while it is being served and
        // moved into the task: the shared store it reads and writes, the callback the services
        // it hands data to are reached over, and the Region this start was addressed to.
        //
        // The task is DETACHED on purpose — a run that stopped when its caller did would be a
        // run nothing ever finished — and what bounds it is the run's own allowance rather than
        // the request's lifetime: one run holds at most what `crate::state::perform_run` opens
        // for it, the runs in flight together hold at most the process-wide ceiling that
        // allowance is taken out of, and the work itself carries a deadline it asks between
        // every unit of it, so a run that cannot finish gives its thread and its bytes back
        // instead of standing there. The starts of one flow are serialized by the hold below,
        // so one caller cannot pile runs of the same flow up behind each other either.
        let engine = ::std::sync::Arc::clone(&self.engine);
        let run_state = state.clone();
        let callback = ctx.callback().clone();
        let region = crate::state::request_region(ctx.parts());
        let run_flow_name = input.flow_name.clone();
        let run_execution_id = execution_id.clone();
        ::tokio::spawn(async move {
            let outcome = match plan {
                Some(plan) => {
                    // The work is carried out in a task of its OWN, so that the outcome below is
                    // attached however that work ends: a run whose work panicked, and one that
                    // did not come to an outcome inside the allowance a whole run is given
                    // (`crate::state::RUN_ATTEMPT_BUDGET`), still reaches a terminal status
                    // carrying what happened instead of standing in progress for ever — which is
                    // a run no client can tell from one still going.
                    let work_execution_id = run_execution_id.clone();
                    let work = ::tokio::spawn(async move {
                        crate::state::perform_run(
                            &*engine,
                            &callback,
                            &region,
                            &plan,
                            &work_execution_id,
                            now,
                        )
                        .await
                    });
                    match ::tokio::time::timeout(crate::state::RUN_ATTEMPT_BUDGET, work).await {
                        Ok(Ok(outcome)) => Some(outcome),
                        Ok(Err(_)) | Err(_) => Some(crate::state::run_not_carried_through()),
                    }
                }
                None => None,
            };
            // The OUTCOME, under the guard: from here the clock owes the run its terminal
            // status, which a later read materialises.
            if let Some(flow) = run_state.lock().flows.get_mut(&run_flow_name) {
                flow.attach_run_outcome(
                    &run_execution_id,
                    outcome,
                    ::std::time::SystemTime::now(),
                );
            }
        });

        // The rest of the span this call spends admitting the run, spent with the store's
        // guard released and the flow still held, so the starts of this flow a caller sent
        // beside this one reach the decision above while this call still holds the flow,
        // instead of arriving after its write of the run has already landed.
        if let Some(rest) =
            crate::state::FLOW_START_ADMISSION_SPAN.checked_sub(admitting_since.elapsed())
        {
            ::tokio::time::sleep(rest).await;
        }

        Ok(StartFlowOutput {
            flow_arn: Some(flow_arn),
            flow_status: Some(flow_status),
            execution_id: Some(execution_id),
        })
    }
}

/// Holds the flow one `StartFlow` took for as long as that request is being served, and
/// releases it however the request ends — answered, refused, or dropped because its caller
/// went away.
///
/// Without that release a flow one start took would refuse every later start of it, so the
/// hold is tied to the REQUEST's lifetime rather than to any one exit path — and to the
/// request rather than to the run it recorded, because the run goes on past the call that
/// started it while the flow is asked to run again whenever its caller asks.
struct StartInFlight {
    state: ::engine::ServiceState<
        crate::state::ComAmazonawsAppflowSandstoneconfigurationservicelambdaState,
    >,
    flow_name: String,
}

impl Drop for StartInFlight {
    fn drop(&mut self) {
        self.state.lock().release_flow_start(&self.flow_name);
    }
}
