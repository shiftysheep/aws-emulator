// SPDX-License-Identifier: CC0-1.0

//! The RUN of a submitted telemetry query, which happens out of band of the submission that
//! accepted it.
//!
//! `StartTelemetryQuery` "submits the provided query string for execution in the specified
//! session. Use GetTelemetryQueryResults to poll for results and check query status", so the
//! submission records the query as running and answers with its id while the run is still in
//! flight — that is what makes a query observable as `Running`, and so what a stop has something
//! to act on. The run then records what it produced on the query's own record
//! ([`super::super::ComAmazonawsCloudwatchomniCloudwatchomnifrontendState::settle_telemetry_query`]),
//! which is what every later read of that query reports.
//!
//! The statement is caller-written and the engine that evaluates it BLOCKS — a thread running a
//! statement cannot be taken off it from outside — so the work is handed to the blocking pool
//! and bounded three ways, exactly as it was when the submission waited for it: a place among
//! the runs this process evaluates at once ([`super::RunPermit`], taken by the submission and
//! held by the run, so it is free again when the engine stops), the engine's own deadline, and
//! the wait below, past which the run is told to stop ([`super::RunCancellation`]) — which is
//! what releases its thread, since dropping the handle would not.
//!
//! WHAT BOUNDS IT: one task per query the submission accepted, and a submission is accepted only
//! while a place among the runs in flight is free, so the tasks in flight are bounded by that
//! limit rather than by how often a caller calls. Each task waits for its own run and ends after
//! recording it: there is no loop over the clock and no retry.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use super::{AdmittedQuery, RunCancellation, RunPermit, TelemetryScan, MAX_RUN_WAIT};

/// Run `admitted` for the query recorded under `query_id`, and record what it produced.
///
/// Returns at once: the run is the QUERY's rather than the submission's, so it happens in a task
/// of its own. `permit` is the place among the runs in flight the submission took, and
/// `cancellation` is the signal the record holds, so a stop that arrives while this run is in
/// flight reaches the engine.
pub fn run_telemetry_query<Eng: Send + Sync + 'static>(
    engine: Arc<Eng>,
    query_id: String,
    admitted: AdmittedQuery,
    permit: RunPermit,
    cancellation: RunCancellation,
) {
    ::tokio::spawn(async move {
        let scan = produced(admitted, permit, &cancellation).await;
        // The record lives in this very store, so a store that is not there holds no query to
        // record this run on.
        let Some(state) = crate::state::service_state(&*engine) else {
            return;
        };
        state.lock().settle_telemetry_query(&query_id, scan);
    });
}

/// What the run answered, or the unfinished run of a statement that did not answer inside the
/// wait this run holds itself to.
async fn produced(
    admitted: AdmittedQuery,
    permit: RunPermit,
    cancellation: &RunCancellation,
) -> TelemetryScan {
    let stop = Arc::clone(cancellation);
    let work = ::tokio::task::spawn_blocking(move || {
        // The place among the runs in flight is released when the ENGINE stops, which is why
        // the permit is held here rather than by the task that waits for it.
        let _permit = permit;
        admitted.run_cancelled_by(&stop)
    });
    match ::tokio::time::timeout(MAX_RUN_WAIT, work).await {
        Ok(Ok(scan)) => scan,
        // The run did not answer inside the wait, or did not answer at all. Tell it to stop,
        // and record the one thing that is true: this run produced no result.
        Ok(Err(_)) | Err(_) => {
            cancellation.store(true, Ordering::SeqCst);
            TelemetryScan::unfinished()
        }
    }
}
