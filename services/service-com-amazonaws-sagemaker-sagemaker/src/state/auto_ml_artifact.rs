// SPDX-License-Identifier: CC0-1.0

//! The PUBLICATION of what an AutoML job's run produced: the model each candidate fitted and
//! the two notebooks the job reports as its artifacts, and the instant the clock owes their
//! appearance under the job's output location.
//!
//! The run itself is performed inside the create that accepted the job
//! ([`super::run_auto_ml_job_v2`]), which is earlier than the stages of the work that produce
//! its output. So what the run BUILT is held on the job record
//! ([`super::AutoMLJobV2::pending_output`]) and written when the stage that writes it falls
//! due:
//!
//! * [`publish_auto_ml_output_when_due`] arms that instant from the create, because a client
//!   that submits a job and then watches the output location may never call this service
//!   again;
//! * [`publish_due_auto_ml_output`] makes the publication a read finds already due, which is
//!   the same materialisation [`super::AutoMLJobV2::settle_status`] makes of the stages
//!   themselves.
//!
//! Both claim the held objects ([`super::AutoMLJobV2::claim_due_output`]) under the store's
//! publication gate
//! ([`super::ComAmazonawsSagemakerSagemakerState::artifact_publications`]), so whichever gets
//! there first writes them exactly once and a reader arriving while a publication is in flight
//! waits for it rather than reporting a finished job whose artifacts are still missing.
//!
//! And a job whose work the caller asked to shut down before that stage fell due publishes
//! NOTHING at all: the stop abandons the run ([`super::AutoMLJobV2::request_stop`]), so what
//! it produced is never revealed — the caller's bucket gains nothing from a job it stopped,
//! and a client that deletes what it put there can delete the bucket itself.

use super::*;

/// How long past the due instant a publication armed by the create is attempted, so a task
/// woken a hair early still finds the stage due.
const DUE_SLACK: Duration = Duration::from_millis(50);

/// Arm the publication of one AutoML job's output for the instant the stage that writes it
/// falls due.
///
/// Returns at once: the create has to answer while the job is still `InProgress` and its output
/// is not published until the stages that produce it are over. The task waits no longer than
/// the span the clock lays a job's whole walk out over ([`super::AUTO_ML_JOB_TERMINAL_AFTER`]),
/// so a clock jump cannot leave it sleeping, and it claims the same held objects a read claims.
///
/// One task is armed per ACCEPTED job and holds nothing but that wait and the job's key — the
/// objects stay in the store until they are claimed — so what is in flight is bounded by the
/// jobs the store admits at all ([`super::AUTO_ML_JOB_QUOTA`]).
pub fn publish_auto_ml_output_when_due<Eng: Send + Sync + 'static>(
    engine: ::std::sync::Arc<Eng>,
    callback: smithy_server_runtime::EmbeddedEmulator,
    region: String,
    job_key: String,
    due_at: SystemTime,
) {
    ::tokio::spawn(async move {
        let wait = due_at
            .duration_since(SystemTime::now())
            .unwrap_or_default()
            .saturating_add(DUE_SLACK)
            .min(super::AUTO_ML_JOB_TERMINAL_AFTER.saturating_add(DUE_SLACK));
        ::tokio::time::sleep(wait).await;
        publish_due_auto_ml_output(&*engine, &callback, &region, SystemTime::now(), &job_key).await;
    });
}

/// Make the publication of the output of the AutoML job held under `job_key` that the CLOCK has
/// already made due.
///
/// Every read of an AutoML job calls this before it reports: the objects were owed at this
/// instant whether or not anybody polled, so writing them changes nothing a caller could not
/// have observed by waiting — and it is what makes them present for the read that first reports
/// the job's own artifacts. A job with nothing held, one whose stage is not due yet, and one
/// whose run the caller abandoned are each left exactly as they were found.
///
/// The store's guard is given up before Amazon S3 is called, so this service's state is never
/// held across a call into another service's; the whole publication — the CLAIM of the held
/// objects together with the writes — is made under the store's publication gate, so a caller
/// arriving while another publication is in flight waits for it rather than reporting a job
/// whose artifacts are not there yet.
pub async fn publish_due_auto_ml_output<Eng: Send + Sync + 'static>(
    engine: &Eng,
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    now: SystemTime,
    job_key: &str,
) {
    let Some(state) = service_state(engine) else {
        return;
    };
    // Taken before anything is claimed and held until every write is over. The store's own
    // guard is given up on this line, so the gate is the only thing held across the calls into
    // Amazon S3.
    let gate = ::std::sync::Arc::clone(&state.lock().artifact_publications);
    let _publishing = gate.lock().await;
    let (claimed, output_kms_key_id) = {
        let mut store = state.lock();
        match store.auto_ml_jobs_v2.get_mut(job_key) {
            Some(job) => (
                job.claim_due_output(now),
                // These are the job's OUTPUT, so each is written under the key its output
                // configuration declared ("the Key Management Service encryption key ID",
                // `AutoMLOutputDataConfig$KmsKeyId`).
                job.output_data_config.kms_key_id.clone(),
            ),
            None => (Vec::new(), None),
        }
    };
    if claimed.is_empty() {
        return;
    }
    let client = s3_client_through(callback, region);
    for object in claimed {
        let written = write_object(
            &client,
            &object.location,
            object.archive,
            output_kms_key_id.as_deref(),
        )
        .await;
        if let Err(detail) = written {
            // The leg of the run that writes its output failed, which is the JOB's own failure:
            // the reason names that leg, the same way a read the run could not make names the
            // one that reads its data. The rest of the output is not written either — the job
            // failed there — which is what dropping what is left of the claim does.
            let reason = model_upload_failed(&object.location.uri(), &detail);
            if let Some(job) = state.lock().auto_ml_jobs_v2.get_mut(job_key) {
                job.record_output_failure(reason);
            }
            return;
        }
    }
}
