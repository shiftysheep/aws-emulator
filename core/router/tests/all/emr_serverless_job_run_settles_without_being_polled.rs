// SPDX-License-Identifier: CC0-1.0

//! Retired suite: it needed only services the OWNING crate's own test router already mounts, so
//! the suite now lives in that crate. What is left here is the one helper a sibling of this
//! directory still calls.
//!
//! What it held — that the terminal `JobRunState` a submitted run reports is what RUNNING its
//! work came to, owed to the run from the instant that execution ANSWERED and therefore reached
//! with nothing reading the run at all, with the instants and the duration that span really took
//! — needs EMR Serverless and Amazon S3 and nothing else: it mounted those two on a router of
//! its own rather than the assembled one. It moved unchanged, assertion for assertion, into
//! `services/service-com-amazonaws-emrserverless-awstoledowebservice/tests/all/job_run_settles_without_being_polled.rs`,
//! where that crate's own `application_lifecycle::emulator_with_engine` mounts both services on
//! one router over one shared engine, exactly as `core/router/src/lib.rs` mounts them — so
//! nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget.
//!
//! [`make_owed_states_due`] stays because
//! [`super::emr_serverless_spark_save_as_table_in_glue`] — a suite that needs Amazon S3, AWS
//! Glue and EMR Serverless together, and so belongs here — drives a submitted run through it.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use service_com_amazonaws_emrserverless_awstoledowebservice::state::service_state;

/// Make every state the clock still owes this run DUE, by moving its due instants into the
/// past through the store — the span itself is not what any row is about, so it is moved
/// rather than slept out.
///
/// Shared with every other suite of this target that drives a submitted job run
/// ([`super::emr_serverless_spark_save_as_table_in_glue`]), so two of them cannot disagree on
/// how an owed state is made due.
pub(crate) fn make_owed_states_due(
    engine: &Arc<engine::InMemoryEngine>,
    application_id: &str,
    job_run_id: &str,
) {
    let already_past = SystemTime::now() - Duration::from_secs(1);
    let state = service_state(&**engine).expect("the engine carries the EMR Serverless store");
    let mut store = state.lock();
    let Some(run) = store
        .applications
        .get_mut(application_id)
        .and_then(|application| application.job_runs.get_mut(job_run_id))
    else {
        panic!("the run {job_run_id:?} of {application_id:?} is held in the store");
    };
    for pending in &mut run.pending {
        pending.due = already_past;
    }
}
