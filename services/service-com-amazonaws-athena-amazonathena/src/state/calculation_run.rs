// SPDX-License-Identifier: CC0-1.0

//! RUNNING one submitted calculation, on a task of this process rather than inside the
//! submission that asked for it.
//!
//! `StartCalculationExecution` "submits calculations for execution within a session": the
//! submission ANSWERS with the calculation it created — "CREATED - The calculation has been
//! created and is ready to run" — and a client learns where the run got to by polling
//! `GetCalculationExecutionStatus`, by reading the calculation back, or by asking the SESSION,
//! which reports "BUSY - The session is processing another task and is unable to accept a
//! calculation" exactly while one of its calculations has not reached a terminal state
//! (`SessionStatus$State`, composed in
//! [`crate::state::ComAmazonawsAthenaAmazonathenaState::session_state_at`]). So the run cannot
//! be performed by the submitting call: a call that waited for the code block to finish would
//! answer with the state the calculation ENDED in, leave no instant at which the session is
//! processing anything, and hold the caller for as long as the cell ran — none of which a
//! caller that submits a long cell and then stops it can observe.
//!
//! The work the run owes is therefore carried out here, by a task the submission starts and
//! does not wait for ([`run_submitted_calculation`]), against the same shared store every read
//! of the calculation answers out of. Everything the task needs is read off the submitting
//! request while it is being served and MOVED into it — the code block, the session's working
//! directory and log destination, the SDK seam a cell's own call travels over, and where the
//! object notifications its writes owe are published — so nothing of the request is borrowed
//! past the answer.
//!
//! Every bound the run is held to is still the engine's ([`super::calculation_engine`]), and
//! the task applies the same ceiling the submission used to: a run nothing answered for inside
//! it records NO outcome, and the calculation stops running at the instant that is known —
//! which, for a calculation no run of it ever answers for, is the instant a run of it could no
//! longer report ([`super::CALCULATION_RUN_REPORT_CEILING`]).

use ::std::sync::Arc;

use ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::AwsAccess;

/// What one submitted calculation needs in order to RUN, read off the submitting request.
///
/// A value rather than a borrow of the request: the run happens after the submission has been
/// answered, so each field is owned by the task that performs it.
pub struct SubmittedCalculation {
    /// The `CalculationExecutionId` the submission minted, which is the record the outcome is
    /// written onto and the request id the run is traced under.
    pub calculation_execution_id: String,
    /// The session the calculation is a cell of, which names the folder its output is saved
    /// under.
    pub session_id: String,
    /// The code block the submission carried, which is what the engine evaluates.
    pub code_block: String,
    /// `SessionConfiguration$WorkingDirectory` of that session, under which the run's output
    /// objects are saved — `None` for a session that resolved none, which saves nothing.
    pub working_directory: Option<String>,
    /// What the run reaches of the rest of this emulator: the engine the statements its cell
    /// submits are planned and run on, and the SDK seam a call the cell makes itself travels
    /// over, signed as the session's execution role. `None` where none could be built.
    pub access: Option<AwsAccess>,
    /// Where the object event notifications the saved objects owe are published.
    pub publication: super::query_results::Publication,
    /// Where the cell's console output is delivered, or `None` for a session nothing asked
    /// CloudWatch delivery of.
    pub log_delivery: Option<super::SessionLogDelivery>,
    /// Where the cell's console output is PUBLISHED as objects, or `None` for a session nothing
    /// asked Amazon S3 delivery of.
    pub s3_log_delivery: Option<super::SessionS3LogDelivery>,
    /// The in-process transport that delivery travels over.
    pub logs_callback: ::smithy_server_runtime::EmbeddedEmulator,
    /// The Region that delivery is made in, which is the Region the submission was signed for.
    pub logs_region: String,
}

/// Run `submitted` and record what the run came to on the calculation's stored record.
///
/// The code block is the SUBMITTING REQUEST's own, so every bound it is held to is this
/// emulator's and none of them is reachable from the code — and they are named here, where that
/// code reaches the engine:
///
/// * it is evaluated by the contained interpreter this workspace embeds, whose native surface
///   registers no host filesystem, socket, process, native-library or environment module at
///   all, so the code reaches nothing of this host ([`super::calculation_engine`], and the
///   engine it names);
/// * the RUN is bounded by the engine: a wall clock of its own
///   (`CALCULATION_RUN_CEILING`), a step budget, a memory ceiling, a recursion limit and an
///   output cap (`calculation_budget`), plus the HOST time one run may take
///   (`CALCULATION_HOST_CEILING`);
/// * how many runs this process performs at once is bounded
///   (`MAX_CONCURRENT_CALCULATION_RUNS`), each permit held by the run's own thread;
/// * and this TASK is bounded too: it waits at most
///   [`super::calculation_engine::CALCULATION_CALL_CEILING`] for the run, after which nothing
///   is recorded for it.
///
/// A run a BOUND of this emulator cut short, or one nothing answered for, says nothing about
/// what the code block came to, so NO outcome is recorded for it and no object is saved under
/// the session's working directory: nothing claims a result for work that produced none. Such a
/// calculation is no longer RUNNING either — nothing is running its code block — so the instant
/// its run answered that is recorded on it, and it is FAILED with the reason that change was
/// made for from then on ([`super::CalculationRecord::state_at`]).
pub async fn run_submitted_calculation<Eng: Send + Sync + 'static>(
    engine: Arc<Eng>,
    held: ::engine::ServiceState<super::ComAmazonawsAthenaAmazonathenaState>,
    submitted: SubmittedCalculation,
) {
    let SubmittedCalculation {
        calculation_execution_id: run_id,
        session_id,
        code_block,
        working_directory,
        access,
        publication,
        log_delivery,
        s3_log_delivery,
        logs_callback,
        logs_region,
    } = submitted;
    let run = ::tokio::time::timeout(
        super::calculation_engine::CALCULATION_CALL_CEILING,
        super::calculation_engine::run(code_block, run_id.clone(), access),
    )
    .await
    .unwrap_or_else(|_| super::calculation_engine::not_answered());
    if run.stopped {
        // A run a BOUND of this emulator cut short, or one no interpreter performed, says
        // nothing about what the code block came to — so no outcome is recorded for it and no
        // object is saved under the session's working directory. What it DOES say is that
        // nothing is running the code block any more, which is recorded on the calculation at
        // this instant: "RUNNING - The calculation is running" is not a state a calculation
        // nothing runs rests in, so it stops running here rather than waiting out the span a
        // run of it could still have answered inside
        // ([`super::CalculationRecord::run_reported_nothing`]).
        if let Some(record) = held.lock().calculations.calculation_mut(&run_id) {
            record.run_reported_nothing(::std::time::SystemTime::now());
        }
        return;
    }
    // What the run produced is first RECORDED on the calculation and then SAVED under the
    // session's working directory, in that order — so the objects a read of a completed
    // calculation names are already there when it first reports a terminal state, which is the
    // order a client polling for one depends on.
    let (objects, outcome) = super::calculation_result_objects(
        working_directory.as_deref(),
        &session_id,
        &run_id,
        &run,
    );
    if let Some(record) = held.lock().calculations.calculation_mut(&run_id) {
        record.report(outcome, ::std::time::SystemTime::now());
    }
    // The objects are stored under the destination bucket's own default encryption, as a write
    // that asks for none is, which is the one rule the object store applies to every write
    // another service makes into a bucket.
    let recorded = super::query_results::write(&*engine, objects, &None);
    // And each one is an object CREATED in its bucket, so the bucket's own event notification
    // configuration is notified of it — the same deliveries an object a client wrote itself
    // owes.
    publication.publish(&*engine, &recorded);
    // What the cell WROTE is also the output of the session's Spark driver, so it is delivered
    // to the driver's own log streams in the group the session was started with: its standard
    // output to that stream and its standard error to the other, line for line
    // (`crate::state::session_logs`). A cell that printed nothing leaves no event, and one that
    // raised leaves its own traceback where a client debugging the session reads it.
    if let Some(delivery) = log_delivery {
        super::deliver_driver_output(
            &logs_callback,
            &logs_region,
            &delivery,
            &super::log_lines(&run.stdout),
            &super::log_lines(&run.stderr),
        )
        .await;
    }
    // And it is PUBLISHED as objects under the Amazon S3 location the session was started with,
    // keyed under the calculation that wrote it and encrypted under the key that configuration
    // names (`crate::state::session_s3_logs`) — the same driver output, delivered to the other
    // destination a monitoring configuration can name.
    if let Some(delivery) = s3_log_delivery {
        let published = super::publish_driver_output(
            &*engine,
            &logs_region,
            &delivery,
            Some(&run_id),
            &super::log_lines(&run.stdout),
            &super::log_lines(&run.stderr),
        );
        publication.publish(&*engine, &published);
    }
}
