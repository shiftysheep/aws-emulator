// SPDX-License-Identifier: CC0-1.0

//! What a model compilation job REALLY does with the model it was given.
//!
//! "Starts a model compilation job. After the model has been compiled, Amazon SageMaker AI
//! saves the resulting model artifacts to an Amazon Simple Storage Service (Amazon S3) bucket
//! that you specify" (`CreateCompilationJob`): the job READS the trained model its
//! `InputConfig` names, as the role it runs as, and WRITES one compiled model under its
//! `OutputConfig.S3OutputLocation`. Both legs are performed here, against the emulator's own
//! Amazon S3 over the in-process callback, so the artifact a completed job reports is an object
//! a client can download and the digest it reports is the digest of those very bytes.
//!
//! WHAT THE COMPILED MODEL HOLDS: the files the input archive carried, plus one document
//! stating what the compilation was asked for — the framework, the target, the compiler options
//! and the input model this output was built from. Nothing is synthesised to look like the
//! output of a machine-code compiler: the model the archive carries is the one the input
//! carried, so a compiled artifact deployed on an endpoint still serves the inferences its
//! source model does, and the metadata beside it is read off the request and off the input's own
//! bytes.
//!
//! EITHER LEG CAN FAIL THE JOB — a location holding no object, a read the bucket's policy, the
//! role's grant or the object's KMS key refuses, an input that is not an archive at all, a
//! write the destination refuses — and the job then reports the `ClientError:` reason naming
//! that leg instead of a status for work that produced nothing.
//!
//! So can the ROLE itself: the job runs AS the role its request named, and SageMaker resolves
//! that role when the job RUNS rather than when the request is admitted, so a role it cannot
//! assume fails the job with what this emulator's own IAM answered about that role
//! ([`compilation_assume_role_failed`]) instead of refusing the create.
//!
//! Nothing here holds a store guard across a call into another service.

use super::*;

use crate::ops::types::{InputConfig, OutputConfig};

/// The most bytes of an input model this run downloads: the same ceiling every other read of a
/// caller's own object in this crate takes ([`MAX_OBJECT_BYTES`]).
const MAX_INPUT_MODEL_BYTES: usize = MAX_OBJECT_BYTES;

/// The file the compiled archive states the compilation in, which is one of the files SageMaker
/// Neo's own compiled artifacts carry beside the model.
const COMPILED_MODEL_DOCUMENT: &str = "compiled_model.json";

/// The job's own inputs, taken off the request before the store is reached so the run holds no
/// borrow of it.
#[derive(Debug, Clone)]
pub struct CompilationTarget {
    pub role_arn: String,
    pub input: InputConfig,
    pub output: OutputConfig,
}

/// Compile the model `target` names and write the result under its output location, answering
/// what the job REPORTS and the artifact the stage that publishes it has to write.
///
/// The artifact is answered rather than written here: it appears under the output location when
/// the stage that publishes it falls due ([`publish_due_compiled_model`]), which is the instant
/// the job is owed its terminal status, so no caller reads a `COMPLETED` job whose object is
/// still missing and a job the caller stopped leaves nothing behind. A run that FAILED has no
/// artifact at all.
pub async fn run_compilation_job<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    target: &CompilationTarget,
) -> (CompilationOutcome, Option<PendingArtifact>) {
    // The FIRST leg of the work: the job is performed AS the role its request named, so a role
    // this emulator's own IAM answers SageMaker cannot assume backs no leg at all and the job
    // reports that rather than a read it never made. Asked here rather than at the create,
    // because the recorded service ACCEPTS a compilation job around such a role and fails the
    // job on it ([`compilation_assume_role_failed`] is how the compilation API words it).
    if execution_role_is_unassumable(ctx, region, &target.role_arn).await {
        return (
            failed(compilation_assume_role_failed(&target.role_arn)),
            None,
        );
    }
    let Some(source) = S3Location::parse(&target.input.s3_uri) else {
        return (
            failed(compilation_download_failed(
                &target.input.s3_uri,
                NO_BUCKET_DETAIL,
            )),
            None,
        );
    };
    let Some(destination) = compiled_model_location(&target.output) else {
        return (
            failed(compilation_upload_failed(
                &target.output.s3_output_location,
                NO_BUCKET_DETAIL,
            )),
            None,
        );
    };
    let partition = arn_partition(&target.role_arn);
    let client = s3_client(ctx, region);

    // The model is read AS the job's execution role, so every authority over that read is
    // asked before anything is compiled: the bucket's own policy, the grant in force on the
    // role, and the KMS key the object may be sealed under.
    if let Some(detail) = object_read_refusal(
        engine,
        ctx,
        &client,
        region,
        &target.role_arn,
        &partition,
        &source,
    )
    .await
    {
        return (
            failed(compilation_download_failed(&source.uri(), &detail)),
            None,
        );
    }
    let model = match read_object(&client, &source, MAX_INPUT_MODEL_BYTES).await {
        Ok(bytes) => bytes,
        Err(detail) => {
            return (
                failed(compilation_download_failed(&source.uri(), &detail)),
                None,
            )
        }
    };

    // "This path must point to a single gzip compressed tar archive (.tar.gz suffix)"
    // (`InputConfig$S3Uri`): an object that is not one carries no model to compile, so the job
    // fails on its input rather than claiming a compilation of nothing.
    let entries = archive_entries_named(&model);
    if entries.is_empty() {
        return (
            failed(compilation_input_is_not_an_archive(&source.uri())),
            None,
        );
    }

    // What SageMaker Neo derives about the model when the request left its data input
    // configuration out ("the data input configuration that SageMaker Neo automatically derived
    // for the model", `DerivedInformation$DerivedDataInputConfig`): the input shape is read off
    // the model the archive actually carries, so it is reported only for a model this emulator
    // can read one from and never guessed for any other.
    let derived_data_input_config = target
        .input
        .data_input_config
        .is_none()
        .then(|| derived_data_input_config(&model))
        .flatten();

    let document = compilation_document(target, &source, &entries, derived_data_input_config.as_deref());
    let mut compiled = entries;
    compiled.push((COMPILED_MODEL_DOCUMENT.to_string(), document));
    let Ok(archive) = model_archive(&compiled) else {
        return (failed(INTERNAL_FAILURE_REASON.to_string()), None);
    };

    // The write is made as the role too, so a destination it may not write to fails the job on
    // the leg that would have written it rather than on the publication nobody is watching.
    if object_write_is_unauthorized(
        ctx,
        &client,
        region,
        &target.role_arn,
        &partition,
        &destination,
    )
    .await
    {
        return (
            failed(compilation_upload_failed(
                &destination.uri(),
                &access_denied_detail(),
            )),
            None,
        );
    }

    let digest = artifact_digest(&archive);
    (
        CompilationOutcome::Compiled {
            artifact: destination.uri(),
            digest,
            derived_data_input_config,
        },
        Some(PendingArtifact {
            location: destination,
            archive,
        }),
    )
}

/// A run that failed on one of its legs.
fn failed(reason: String) -> CompilationOutcome {
    CompilationOutcome::Failed { reason }
}

/// Where the compiled model goes: the output location the request named, then the one object a
/// compilation leaves there — `model-<target>.tar.gz`, the name SageMaker Neo's own output
/// carries under the configured `S3OutputLocation` (its documented example writes
/// `model-ml_c5.tar.gz` for a job whose `TargetDevice` is `ml_c5`).
///
/// The `<target>` is the target the job was compiled FOR, which is what distinguishes two
/// compilations of one model under one location: the `TargetDevice` when the request named one,
/// and otherwise the platform's own operating system and architecture, because "`TargetDevice`
/// and `TargetPlatform` are mutually exclusive" and one of the two is always named
/// ([`COMPILATION_TARGET_IS_MISSING`]).
#[must_use]
pub fn compiled_model_location(output: &OutputConfig) -> Option<S3Location> {
    let location = S3Location::parse(&output.s3_output_location)?;
    let prefix = location.key.trim_end_matches('/');
    let object = format!("model-{}.tar.gz", compilation_target_label(output));
    Some(S3Location {
        bucket: location.bucket,
        key: if prefix.is_empty() {
            object
        } else {
            format!("{prefix}/{object}")
        },
    })
}

/// How the target a model was compiled for is NAMED: the `TargetDevice` member, or the target
/// platform's operating system and architecture joined by `_`.
#[must_use]
pub fn compilation_target_label(output: &OutputConfig) -> String {
    if let Some(device) = output.target_device.as_deref() {
        return device.to_string();
    }
    match output.target_platform.as_ref() {
        Some(platform) => format!("{}_{}", platform.os, platform.arch),
        None => String::new(),
    }
}

/// The document the compiled archive states the compilation in: what it was asked for, and what
/// it was built from.
///
/// Every value is read off the request or off the input model's own bytes — the framework and
/// its version, the target, the compiler options, the data input configuration in force, and
/// the input artifact with the files it carried — so the document reports the compilation
/// rather than claiming anything about a compiler's output.
fn compilation_document(
    target: &CompilationTarget,
    source: &S3Location,
    entries: &[(String, Vec<u8>)],
    derived_data_input_config: Option<&str>,
) -> Vec<u8> {
    let document = ::serde_json::json!({
        "framework": target.input.framework,
        "frameworkVersion": target.input.framework_version,
        "target": compilation_target_label(&target.output),
        "targetDevice": target.output.target_device,
        "targetPlatform": target.output.target_platform.as_ref().map(|platform| {
            ::serde_json::json!({
                "os": platform.os,
                "arch": platform.arch,
                "accelerator": platform.accelerator,
            })
        }),
        "compilerOptions": target.output.compiler_options,
        "dataInputConfig": target
            .input
            .data_input_config
            .as_deref()
            .or(derived_data_input_config),
        "sourceModel": {
            "s3Uri": source.uri(),
            "files": entries.iter().map(|(name, _)| name.clone()).collect::<Vec<_>>(),
        },
    });
    let mut bytes = document.to_string().into_bytes();
    bytes.push(b'\n');
    bytes
}

/// "Provides a BLAKE2 hash value that identifies the compiled model artifacts in Amazon S3"
/// (`DescribeCompilationJob$ModelDigests`): a BLAKE2 digest over the bytes this compilation
/// stored, rendered as lowercase hex — a value the member's own pattern (`^[\w:]+$`) admits.
///
/// The function is the one the member documents rather than whichever hash this crate reaches
/// for elsewhere, computed with the maintained implementation. It is taken over the artifact's
/// content and nothing else, so two reads of one job report the same digest and a client that
/// downloads the object can verify it against what it got.
#[must_use]
pub fn artifact_digest(archive: &[u8]) -> String {
    let digest = <::blake2::Blake2s256 as ::blake2::Digest>::digest(archive);
    ::hex::encode(digest)
}

/// The data input configuration DERIVED from the model an input archive carries, and `None`
/// for an archive this emulator can read no model out of.
///
/// `DataInputConfig` is "the name and shape of the expected data inputs for your trained model
/// with a JSON dictionary form" (`InputConfig$DataInputConfig`), and the shape of a model this
/// emulator's own training produced is stated by the model itself: one input row of as many
/// values as the fit has weights. So the derived configuration is read off the artifact rather
/// than assumed, and an archive carrying no such model derives nothing at all.
#[must_use]
pub fn derived_data_input_config(model: &[u8]) -> Option<String> {
    let fitted = model_from_archive(model)?;
    let features = i64::try_from(fitted.weights.len()).ok()?;
    Some(::serde_json::json!({ DERIVED_INPUT_NAME: [1, features] }).to_string())
}

/// The name the derived configuration gives the model's one input, which is the name
/// `InputConfig$DataInputConfig`'s own examples use for a single-input model
/// (`{"input":[1,1024,1024,3]}`).
const DERIVED_INPUT_NAME: &str = "input";

/// How a compilation job reports an execution role SageMaker could not assume: the exception
/// class the compilation-job API names such a failure by, carrying the exception the role
/// resolution itself raised — the action SageMaker was not authorized to perform, the role it
/// was not authorized to perform it on and the trust relationship that role has to carry — and
/// then the troubleshooting guide the compilation API points a caller at.
///
/// Recorded wire behaviour: the compilation API words this failure ONE way whichever reading of
/// the role this emulator's own IAM answered with, because what the service observed is its own
/// `sts:AssumeRole` being refused rather than anything it can report about the document behind
/// that refusal. The two variable parts are the role ARN, taken from the request, and the
/// service principal a SageMaker execution role's trust document has to admit
/// ([`SERVICE_PRINCIPAL`], the crate's one reading of it); the single quotes delimiting that
/// principal and the two spaces before the troubleshooting sentence are the service's own
/// rendering, written exactly as it renders them, so nothing of any one run is written here.
///
/// A compilation job's role is resolved when the job RUNS, so this is the JOB's own reason rather
/// than a refusal of the call that created it.
#[must_use]
pub fn compilation_assume_role_failed(role_arn: &str) -> String {
    let action = ::service_common::iam_trust_policy::ASSUME_ROLE_ACTION;
    format!(
        "{ASSUME_ROLE_EXCEPTION}: <InvalidInputException(message=\"SageMaker is not authorized \
         to perform: {action} on resource: {role_arn}. Check if you have a trust relationship \
         for '{SERVICE_PRINCIPAL}' to assume the role.\")>{FAILURE_REASON_BREAK}For further \
         troubleshooting common failures please visit: {COMPILATION_TROUBLESHOOTING_GUIDE}"
    )
}

/// What a `FailureReason` carrying both the exception a leg raised and the troubleshooting
/// sentence that follows it separates the two by, which is the compilation API's own rendering:
/// a client surfacing the reason shows the exception and the guide apart.
const FAILURE_REASON_BREAK: &str = "  ";

/// The class the compilation-job API names a failure to assume the job's execution role by,
/// which is what a client matching the reason reads it off.
const ASSUME_ROLE_EXCEPTION: &str = "AssumeRoleException";

/// The guide the compilation API points a caller at for a job that failed, which its own
/// `FailureReason` ends with: the SageMaker Developer Guide's page on troubleshooting Neo
/// compilation failures.
const COMPILATION_TROUBLESHOOTING_GUIDE: &str =
    "https://docs.aws.amazon.com/sagemaker/latest/dg/neo-troubleshooting-compilation.html";

/// How SageMaker words a compilation job that could not read the model it was given: the
/// `ClientError:` class a failure of the caller's own input carries, then the leg that failed
/// (the download of the input model) and what failed on it.
#[must_use]
pub fn compilation_download_failed(uri: &str, detail: &str) -> String {
    format!("ClientError: InputConfiguration: Unable to download input model from {uri}:{detail}")
}

/// How it words an input object that is not the archive the member documents.
#[must_use]
pub fn compilation_input_is_not_an_archive(uri: &str) -> String {
    format!(
        "ClientError: InputConfiguration: Unable to untar input model at {uri}. The S3 path must \
         point to a single gzip compressed tar archive (.tar.gz suffix)."
    )
}

/// How it words a compiled model that could not be written to the output location.
#[must_use]
pub fn compilation_upload_failed(uri: &str, detail: &str) -> String {
    format!("ClientError: Unable to upload the compiled model to {uri}:{detail}")
}

/// What a leg's detail carries for a value that names no Amazon S3 bucket at all.
const NO_BUCKET_DETAIL: &str = " the value names no Amazon S3 bucket";

/// How long past the due instant a publication armed by the create is attempted, so a task
/// woken a hair early still finds the stage due.
const DUE_SLACK: Duration = Duration::from_millis(50);

/// Arm the publication of one compilation job's compiled model for the instant the stage that
/// publishes it falls due.
///
/// Returns at once: the create has to answer while the job is still `STARTING` and the artifact
/// is not published until the compilation ends, and a client that submits a job and then
/// watches the output location may never call this service again. The wait is bounded by the
/// longest schedule a compilation job's work is laid out over
/// ([`LONGEST_COMPILATION_JOB_SCHEDULE`]), so a clock jump cannot leave the task sleeping, and
/// it claims the same held archive a read claims, so whichever gets there first writes it once.
pub fn publish_compiled_model_when_due<Eng: Send + Sync + 'static>(
    engine: ::std::sync::Arc<Eng>,
    callback: smithy_server_runtime::EmbeddedEmulator,
    region: String,
    job_name: String,
    due_at: SystemTime,
) {
    ::tokio::spawn(async move {
        let wait = due_at
            .duration_since(SystemTime::now())
            .unwrap_or_default()
            .saturating_add(DUE_SLACK)
            .min(LONGEST_COMPILATION_JOB_SCHEDULE.saturating_add(DUE_SLACK));
        ::tokio::time::sleep(wait).await;
        publish_due_compiled_model(&*engine, &callback, &region, SystemTime::now(), &job_name)
            .await;
    });
}

/// Make the publication of `job_name`'s compiled model that the CLOCK has already made due.
///
/// Every read of a compilation job calls this before it reports: the object was owed at this
/// instant whether or not anybody polled, so writing it changes nothing a caller could not have
/// observed by waiting — and it is what makes the artifact present for the read that first
/// reports the job `COMPLETED`. A job with nothing held, one whose stage is not due yet, and one
/// the caller asked to stop are each left exactly as they were found.
///
/// The store's guard is given up before Amazon S3 is called, so this service's state is never
/// held across a call into another service's; the whole publication — the CLAIM of the held
/// object together with the write — is made under the store's publication gate, so a caller
/// arriving while another publication is in flight waits for it rather than reporting the
/// status with the object still missing.
pub async fn publish_due_compiled_model<Eng: Send + Sync + 'static>(
    engine: &Eng,
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    now: SystemTime,
    job_name: &str,
) {
    let Some(state) = service_state(engine) else {
        return;
    };
    let gate = ::std::sync::Arc::clone(&state.lock().artifact_publications);
    let _publishing = gate.lock().await;
    let (claimed, output_kms_key_id) = {
        let mut store = state.lock();
        match store.compilation_jobs.get_mut(job_name) {
            Some(job) => (
                job.claim_due_artifact(now),
                // The compiled model is the job's OUTPUT, so it is written under the key its
                // output configuration declared ("the … KMS key that Amazon SageMaker AI uses
                // to encrypt your output models with Amazon S3 server-side encryption after
                // compilation job", `OutputConfig$KmsKeyId`).
                job.output_config.kms_key_id.clone(),
            ),
            None => (None, None),
        }
    };
    let Some(artifact) = claimed else {
        return;
    };
    let client = s3_client_through(callback, region);
    let written = write_object(
        &client,
        &artifact.location,
        artifact.archive,
        output_kms_key_id.as_deref(),
    )
    .await;
    if let Err(detail) = written {
        // The upload leg of the job failed, which is the JOB's own failure: the reason names
        // that leg, the same way a read the run could not make names the download leg.
        let reason = compilation_upload_failed(&artifact.location.uri(), &detail);
        if let Some(job) = state.lock().compilation_jobs.get_mut(job_name) {
            job.record_artifact_failure(reason);
        }
    }
}
