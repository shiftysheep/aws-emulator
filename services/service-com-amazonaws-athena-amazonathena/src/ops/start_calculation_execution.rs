// SPDX-License-Identifier: CC0-1.0

//! @op StartCalculationExecution
//!
//! The code of one calculation submitted into a notebook session, written into this
//! service's [`crate::state::CalculationRegistry`]: the submission mints a
//! `CalculationExecutionId`, stores a [`crate::state::CalculationRecord`] holding the code
//! block the request carried, and `GetCalculationExecutionCode` answers out of that same
//! record — so the code a later read reports is the code this call persisted.
//!
//! A calculation runs INSIDE a session, so a session this account holds none of runs none: it
//! is refused in the one sentence every session-addressed request this service will not act
//! on is refused with ([`crate::state::SESSION_NOT_FOUND`]) — the same sentence a session
//! whose WORKGROUP selected an engine version Athena runs no calculation on is refused with
//! ([`crate::state::runs_calculations`]: Athena takes cells on the PySpark line its notebooks
//! and sessions run, and a session of a workgroup that selected another engine version takes
//! none, so nothing is minted for such a submission). A session this account DOES hold on an
//! engine that runs them takes a calculation only while it is able to accept one — "IDLE -
//! The session is able to accept a calculation" — and one in any other state is refused in
//! the sentence that NAMES that state
//! ([`crate::state::session_not_accepting_calculations`]), which is a different
//! answer: the caller holds the session and is told to start another. Whether that session
//! was started in a notebook decides which notebook the calculation is a cell of and nothing
//! else — a session started for programmatic access takes calculations exactly as a
//! notebook's session does, which is the documented path "Submits calculations for execution
//! within a session" names.
//!
//! What the submission REPORTS is the state it reached: "CREATED - The calculation has been
//! created and is ready to run". The code block is then RUN — evaluated by the Python engine
//! this crate embeds, bounded and contained ([`crate::state::calculation_engine`]), as a cell
//! of the session, whose own Spark session it finds bound and whose statements are planned and
//! run against the account's Data Catalog ([`crate::state::calculation_session_sql`]) — and
//! what that run produced is recorded on the calculation and saved as objects under the
//! session's working directory ([`crate::state::calculation_result_objects`]), which is what a
//! later read reports as the calculation's result. The run is carried out by a TASK this
//! submission starts and does NOT wait for ([`crate::state::run_submitted_calculation`]):
//! Athena answers a submission with the calculation it created, and a client learns where the
//! run got to by polling `GetCalculationExecutionStatus` or by asking the SESSION, which
//! reports BUSY exactly while a calculation of it has not reached a terminal state. So a caller
//! that submits a long cell is answered at once and can stop it, and the states the calculation
//! walks from there are owed by the clock ([`crate::state::CalculationRecord::state_at`], whose
//! completion span is never shorter than the span owed from the submission), while the session
//! the calculation was submitted into is PROCESSING it until it settles. A run this emulator's
//! own bounds cut short records nothing — nothing is known about what the code block came to —
//! and such a calculation is running only while a run of it could still report
//! ([`crate::state::CALCULATION_RUN_REPORT_CEILING`]).
//!
//! The code to run travels under the current `CodeBlock` member or under the deprecated
//! `CalculationConfiguration$CodeBlock`; a request that carries BOTH runs the configuration's
//! code, and one that carries neither names no code at all and is refused
//! ([`crate::state::CALCULATION_CODE_REQUIRED`]). A `ClientRequestToken` that already
//! identifies a calculation answers with THAT calculation whatever the repeat carries, so a
//! client retrying a submission recovers its original calculation — reported in the state
//! that calculation is in at the instant of the repeat.
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `StartCalculationExecution::new(engine)` and drives it through the centralized request walk:
//! deserialize → validate → `handle` → serialize. You write ONLY the `handle` body.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request — so
//! engine access is guaranteed by the time any request runs. Reach the store through
//! [`crate::state::service_state`] and read and write it through the guard it hands back:
//!
//! ```ignore
//!     let state = crate::state::service_state(&*self.engine)
//!         .ok_or(/* a modelled server error */)?;
//!     state.lock().your_field = /* ... */;
//! ```
//!
//! `ctx` ([`smithy_server_runtime::OperationContext`]) carries request metadata only —
//! headers, URI, method, and anything middleware placed in `ctx.parts().extensions`.
//! The engine is NOT reached through `ctx`.
//!
//! @generated by the emulator core scaffold op-stub generator.
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `StartCalculationExecution`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-athena-amazonathena/smithy-model/com-amazonaws-athena-amazonathena.json")
//! ```
//!
//! Submits calculations for execution within a session. You can supply the code to run as
//! an inline code block within the request. The request syntax requires the
//! StartCalculationExecutionRequest$CodeBlock parameter or the
//! CalculationConfiguration$CodeBlock parameter, but not both. Because
//! CalculationConfiguration$CodeBlock is deprecated, use the
//! StartCalculationExecutionRequest$CodeBlock parameter instead.
//!
//! ## Input
//!
//! * `CalculationConfiguration` (CalculationConfiguration) — Contains configuration
//!   information for the calculation.
//! * `ClientRequestToken` (IdempotencyToken, len 32..128) — A unique case-sensitive string
//!   used to ensure the request to create the calculation is idempotent (executes only once).
//!   If another StartCalculationExecutionRequest is received, the same response is returned
//!   and another calculation is not created. If a parameter has changed, an error is
//!   returned. This token is listed as not required because Amazon Web Services SDKs (for
//!   example the Amazon Web Services SDK for Java) auto-generate the token for users. If you
//!   are not using the Amazon Web Services SDK or the Amazon Web Services CLI, you must
//!   provide this token or the action will fail.
//! * `CodeBlock` (CodeBlock, len 0..68000) — A string that contains the code of the
//!   calculation. Use this parameter instead of CalculationConfiguration$CodeBlock, which is
//!   deprecated.
//! * `Description` (DescriptionString, len 1..1024) — A description of the calculation.
//! * `SessionId` (SessionId, len 1..256) **required** — The session ID.
//!
//! ## Output
//!
//! * `CalculationExecutionId` (CalculationExecutionId, len 1..36) — The calculation execution
//!   UUID.
//! * `State` (CalculationExecutionState, one of: CANCELED | CANCELING | COMPLETED | CREATED |
//!   CREATING | FAILED | QUEUED | RUNNING) — CREATING - The calculation is in the process of
//!   being created. CREATED - The calculation has been created and is ready to run. QUEUED -
//!   The calculation has been queued for processing. RUNNING - The calculation is running.
//!   CANCELING - A request to cancel the calculation has been received and the system is
//!   working to stop it. CANCELED - The calculation is no longer running as the result of a
//!   cancel request. COMPLETED - The calculation has completed without error. FAILED - The
//!   calculation failed and is no longer running.
//!
//! ## Errors
//!
//! * `InternalServerException` (HTTP 500) — Indicates a platform issue, which may be due to a
//!   transient condition or outage.
//! * `InvalidRequestException` (HTTP 400) — Indicates that something is wrong with the input
//!   to the request. For example, a required parameter may be missing or out of range.
//! * `ResourceNotFoundException` (HTTP 400) — A resource, such as a workgroup, was not found.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `StartCalculationExecutionError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-athena-amazonathena.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `StartCalculationExecutionError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.athena#StartCalculationExecution")]
#[derive(Debug)]
pub enum StartCalculationExecutionErrorModeled {
    InternalServerException(InternalServerException),
    InvalidRequestException(InvalidRequestException),
    ResourceNotFoundException(ResourceNotFoundException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::start_calculation_execution::StartCalculationExecutionError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type StartCalculationExecutionError = crate::scaffolded::Scaffolded<StartCalculationExecutionErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<StartCalculationExecutionErrorModeled> for StartCalculationExecutionError {
    fn from(modeled: StartCalculationExecutionErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The longest code block a submission may carry: the modelled `@length` maximum of
/// `CodeBlock` (`smithy_query(query="shape",shape="CodeBlock")`, 0..68000), which is the
/// longest `@length` maximum this model declares for any member.
///
/// `pub(crate)` because a refusal for breaking it quotes the code block back
/// ([`crate::service::input_validation::LENGTHS_QUOTING_THE_REJECTED_VALUE`]), and what one
/// clause of this service may quote is derived from this maximum
/// ([`crate::service::quoted_values::LARGEST_QUOTED_VALUE_BYTES`]) rather than stated twice.
pub(crate) const MAX_CODE_BLOCK_CHARS: usize = 68_000;

/// The `StartCalculationExecution` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct StartCalculationExecution<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> StartCalculationExecution<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for StartCalculationExecution<Eng>
{
    type Input = StartCalculationExecutionInput;
    type Output = StartCalculationExecutionOutput;
    type Error = StartCalculationExecutionError;

    const NAME: &'static str = "StartCalculationExecution";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::START_CALCULATION_EXECUTION_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::START_CALCULATION_EXECUTION_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        // The character constraint the service applies to a `SessionId`, measured before any
        // lock is taken and before the id is resolved against anything this account holds
        // (`crate::state::session_id_pattern_refusal`).
        if let Some(refused) = crate::state::session_id_pattern_refusal(&input.session_id) {
            return Err(refused);
        }
        // "You can supply the code to run as an inline code block within the request" — under
        // the current `CodeBlock` member or under the deprecated
        // `CalculationConfiguration$CodeBlock`. A request that supplies it under BOTH runs the
        // CONFIGURATION's code: the two carry one parameter, so the one the deprecated
        // structure states is the one the calculation runs, and nothing is refused for having
        // stated it twice. A request that supplies it under neither names no code to run at
        // all and is refused before any lock is taken, so a request that is going to be
        // refused never walks the registry. The modelled length of a `CodeBlock` is 0..68000,
        // so an EMPTY code block is a code block the request supplied.
        let deprecated = input
            .calculation_configuration
            .as_ref()
            .and_then(|configuration| configuration.code_block.clone());
        let code_block = match (deprecated, input.code_block) {
            (Some(code_block), _) | (None, Some(code_block)) => code_block,
            (None, None) => {
                return Err(invalid_request(crate::state::CALCULATION_CODE_REQUIRED));
            }
        };

        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(
                StartCalculationExecutionErrorModeled::InternalServerException(
                    InternalServerException {
                        message: Some("Athena state is not reachable on this engine".to_string()),
                    },
                )
                .into(),
            );
        };
        // The Region this call was signed for: the Region the session's workgroup is resolved
        // in (a workgroup exists only in the Region it was created in,
        // `crate::state::work_groups`) and the Region the run's own calls are made in.
        let region = crate::state::authorization::region_from_request(ctx.parts());
        let now = ::std::time::SystemTime::now();
        // The store is held for the SUBMISSION alone and released before the code block is
        // run: the run is a synchronous, CPU-bound evaluation on a thread of its own, and no
        // store of this service is held across it.
        let (
            calculation_execution_id,
            state_reached,
            session_id,
            working_directory,
            execution_role,
            log_delivery,
            s3_log_delivery,
        ) = {
            let mut store = state.lock();

            // "A unique case-sensitive string used to ensure the request to create the
            // calculation is idempotent (executes only once). If another
            // StartCalculationExecutionRequest is received, the same response is returned and
            // another calculation is not created." A repeat under a token this store already
            // minted a calculation for answers with THAT calculation and submits nothing
            // further — and runs nothing further either. The TOKEN alone resolves it: what
            // else the repeat carries is not weighed, so a client retrying after a timeout
            // recovers its original calculation rather than being told its retry describes a
            // different one, and the calculation keeps the code, the session and the
            // description the submission that minted it persisted.
            if let Some(token) = input.client_request_token.as_deref() {
                if let Some(minted) = store.calculations.calculation_of_token(token) {
                    return Ok(StartCalculationExecutionOutput {
                        calculation_execution_id: Some(minted.id.clone()),
                        // The state that calculation is in AT THIS INSTANT, derived from its
                        // record like every read of it — so a repeat arriving after the run
                        // finished reports the state it finished in rather than the state it
                        // was created in, and a client that lost the first answer learns from
                        // the repeat where its calculation got to.
                        state: Some(minted.state_at(now).to_string()),
                    });
                }
            }

            // "Submits calculations for execution WITHIN A SESSION": the id names a session
            // this account holds, or it names nothing this service will act on — the one
            // sentence every session-addressed operation of this service states for that
            // (`crate::state::session_not_authorized`), which discloses nothing about which
            // ids name sessions.
            let Some(session) = store.sessions.session(&input.session_id) else {
                return Err(crate::state::session_not_authorized());
            };
            // A session whose resources are not UP runs nothing, so there is nothing for a
            // calculation to be submitted into — and neither does one already PROCESSING work:
            // the state a session reports is composed from its own lifecycle and the
            // calculations in flight on it (`crate::state::session_state_at`), which is the
            // state every read of the session reports and the one this admission is taken on.
            let session_state = store.session_state_at(session, now);
            if session_state != crate::state::SESSION_STATE_IDLE {
                // "IDLE - The session is able to accept a calculation", so a session this
                // account holds in any other state takes none, and the refusal NAMES the state
                // it is in beside the state it would have to be in
                // (`crate::state::session_not_accepting_calculations`). A different sentence
                // from the one above on purpose: the caller HOLDS this session, so it is told
                // to start another rather than that it may not address this one.
                return Err(invalid_request(
                    crate::state::session_not_accepting_calculations(session_state),
                ));
            }
            // And the ENGINE the session's workgroup selected has to be one Athena runs
            // calculations on: the PySpark line its notebooks and sessions run cells on
            // (`crate::state::runs_calculations`). A session of a workgroup that selected
            // another engine version takes no calculation, so this submission mints none and
            // leaves the session in the state it was in — refused in the one sentence this
            // service states about a session-addressed request it will not act on.
            let selected_engine_version = store
                .work_groups
                .get(&region, &session.work_group)
                .and_then(|work_group| work_group.configuration.engine_version.as_ref())
                .and_then(|version| version.selected_engine_version.clone());
            if !crate::state::runs_calculations(selected_engine_version.as_deref()) {
                return Err(crate::state::session_not_authorized());
            }
            // The code of a calculation is the code of a cell of the notebook the session's
            // engine serves, and WHICH notebook that is was decided by the start that bound
            // the session to one (`crate::state::NOTEBOOK_ID_CONFIG`). A session started for
            // no notebook — or one whose notebook this account no longer holds — is a cell of
            // none, and still runs the calculation: that is the programmatic path this
            // operation documents, where a caller starts a session and submits code into it
            // without a notebook anywhere.
            let notebook_id = session
                .notebook_id
                .as_deref()
                .filter(|notebook_id| store.notebooks.notebook(notebook_id).is_some())
                .map(ToString::to_string);
            let session_id = session.id.clone();
            let work_group = session.work_group.clone();
            // Where this calculation's output is saved: the working directory the SESSION was
            // started under (`SessionConfiguration$WorkingDirectory`), read off the stored
            // session rather than off this request, which carries none.
            let working_directory = session.configuration.working_directory.clone();
            // WHO the run's own reads and writes are made as: "the ARN of the execution role
            // used to access user resources for Spark sessions", resolved onto the session
            // when it was started (`SessionConfiguration$ExecutionRole`). A session that
            // resolved none presents no identity of one, and a call the cell makes is then
            // signed with the credential the framework hands this emulator's handlers.
            let execution_role = session
                .configuration
                .execution_role
                .clone()
                .unwrap_or_default();
            // WHERE what this cell writes on each console stream is delivered: the CloudWatch
            // Logs group the SESSION was started with, read off the session's own record
            // (`crate::state::session_logs`) — the driver's output is the session's, so a cell
            // of it writes into the group its session is bound to whatever the workgroup
            // configures now.
            let log_delivery = crate::state::session_log_delivery(session);
            // And WHERE it is published as objects: the Amazon S3 location that same
            // configuration names, read off the session's own record too
            // (`crate::state::session_s3_logs`).
            let s3_log_delivery = crate::state::session_s3_log_delivery(session);

            // Athena hands back a calculation that has been created, and the states it walks
            // from there are owed by the clock
            // (`crate::state::CalculationRecord::state_at`).
            let mut record = crate::state::CalculationRecord::submitted(
                crate::state::new_calculation_execution_id(),
                session_id.clone(),
                work_group,
                code_block.clone(),
                now,
            );
            record.notebook_id = notebook_id;
            record.description = input.description;
            let calculation_execution_id = record.id.clone();
            // What the submission ANSWERS is the state it CREATED the calculation in, read off
            // the record at the instant it was submitted rather than at the instant the answer
            // is serialized — so the value is "CREATED - The calculation has been created and
            // is ready to run" whenever the run's own task is scheduled, and the states from
            // there are the clock's for a client to read.
            let state_reached = record.state_at(record.submitted_at).to_string();
            store
                .calculations
                .insert(record, input.client_request_token);

            // Work has been submitted INTO the session, so the session is not idle: its idle
            // window runs from this instant, which is what keeps Athena from reclaiming a
            // session a caller is running calculations on
            // (`crate::state::SessionRecord::worked_at`).
            if let Some(session) = store.sessions.session_mut(&session_id) {
                session.worked_at(now);
            }

            (
                calculation_execution_id,
                state_reached,
                session_id,
                working_directory,
                execution_role,
                log_delivery,
                s3_log_delivery,
            )
        };

        // The calculation RUNS, and this submission does NOT wait for it: "Submits
        // calculations for execution within a session" is answered with the calculation it
        // created — "CREATED - The calculation has been created and is ready to run" — and a
        // client learns where the run got to by polling `GetCalculationExecutionStatus` or by
        // asking the SESSION, which reports BUSY exactly while a calculation of it has not
        // reached a terminal state (`crate::state::session_state_at`). A call that waited for
        // the code block to finish would answer with the state the calculation ENDED in, leave
        // no instant at which the session is processing anything, and hold the caller for as
        // long as the cell ran. So the run is carried out by a TASK of this process against
        // this same shared store (`crate::state::run_submitted_calculation`), which is where
        // every bound the run is held to is named, and the states a calculation walks from
        // here are the clock's ([`crate::state::CalculationRecord::state_at`]).
        //
        // What the run reaches of the rest of this emulator is the seam built here, where this
        // request's own context is: the engine the statements the cell submits are planned and
        // run on — the account's own Data Catalog and the data behind it
        // (`crate::state::calculation_session_sql`) — and the SDK a cell's own call travels
        // over, signed as the session's execution role.
        let engine = ::std::sync::Arc::clone(&self.engine);
        let access =
            ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::function_sdk_access(
                &*self.engine,
                ctx,
                &region,
                &execution_role,
                &session_id,
            )
            .map(|access| {
                access.running_statements_on(Some(::std::sync::Arc::new(
                    crate::state::calculation_session_sql(
                        ::std::sync::Arc::clone(&self.engine),
                        &calculation_execution_id,
                        &region,
                    ),
                )))
            });
        // Everything the run needs is read off THIS request while it is being served and moved
        // into the task, so nothing of the request is borrowed past the answer: where the
        // notifications the objects this calculation saves owe are published (this request's
        // own callback, address and chain), and the in-process transport the cell's own output
        // is delivered to CloudWatch Logs over beside the Region that write is made in.
        ::tokio::spawn(crate::state::run_submitted_calculation(
            engine,
            state.clone(),
            crate::state::SubmittedCalculation {
                calculation_execution_id: calculation_execution_id.clone(),
                session_id,
                code_block,
                working_directory,
                access,
                publication: crate::state::query_results::Publication::of_request(ctx),
                log_delivery,
                s3_log_delivery,
                logs_callback: ctx.callback().clone(),
                logs_region: region,
            },
        ));

        Ok(StartCalculationExecutionOutput {
            calculation_execution_id: Some(calculation_execution_id),
            state: Some(state_reached),
        })
    }
}

/// The operation's own client error (HTTP 400), carrying `message`.
///
/// Every refusal above is a bad request rather than an unwritten operation, and
/// `InvalidRequestException` is the client error this operation models: "Indicates that
/// something is wrong with the input to the request." Each one is caused by the request
/// itself, which is the class [`crate::state::ERROR_CODE_INVALID_INPUT`] names.
fn invalid_request(message: impl Into<String>) -> StartCalculationExecutionError {
    StartCalculationExecutionError::invalid_request(crate::state::ERROR_CODE_INVALID_INPUT, message)
}
