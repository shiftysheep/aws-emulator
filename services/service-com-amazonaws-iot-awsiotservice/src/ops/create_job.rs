// SPDX-License-Identifier: CC0-1.0

//! @op CreateJob
//!
//! Registers the job under the `jobId` the request names and CREATES ONE JOB
//! EXECUTION per targeted thing, `QUEUED`, in the shared job-execution store the IoT
//! Jobs data plane serves — so a device targeted by a job sees it on its very next
//! `GetPendingJobExecutions` / `StartNextPendingJobExecution` poll. A target ARN that
//! names another resource type (or a name outside the model's `ThingName`) is the
//! modelled 400, a `thingName` or a thing group the registry does not hold the modelled
//! 404, a dynamic thing group — whose devices are the things its query selects, which
//! nothing here evaluates — the modelled 400, and a `jobId` already in use the modelled
//! 409; nothing is written on any of them. A thing GROUP that holds no device is a
//! target like any other: the job is created, and a continuous one reaches a device that
//! joins the group later.
//!
//! `targetSelection` decides whether a job "will continue to run (CONTINUOUS), or will
//! be complete after all those things specified as targets have completed the job
//! (SNAPSHOT)" — a job is one or the other, so a create that names none records the
//! snapshot selection and every reader of the job reports it.
//!
//! `targets` is modelled with a minimum and NO maximum, so the FAN-OUT of one request
//! — the targets parsed, the execution records created and the copy of the document
//! each one carries — is bounded by [`crate::state::MAX_JOB_TARGETS`] before any work
//! proportional to it, and refused past it with the modelled `LimitExceededException`.
//!
//! `documentParameters` are the values the document's substitution parameters resolve
//! to, so they are persisted with the job and the executions carry the RESOLVED
//! document, which is what the device acts on; `GetJobDocument` then reports either
//! view. A request whose parameters expand the document past what `JobDocument` may
//! carry, or that names more of them than
//! [`crate::state::MAX_JOB_DOCUMENT_PARAMETERS`], is refused before anything is
//! written.
//!
//! What this handler does not honour, and how it answers instead:
//!
//! * `schedulingConfig` — a scheduled job queues no execution until its window opens,
//!   and nothing here schedules, so the member is REFUSED with the modelled
//!   `InvalidRequestException` rather than reporting a scheduled job as dispatched.
//! * `jobExecutionsRolloutConfig` / `presignedUrlConfig` — these two shape the RATE of a
//!   rollout and how its download URLs are issued, not whether an execution exists: every
//!   target is given its execution at once, which is the end state of a completed rollout.
//!   They are PERSISTED with the job as stated, because a caller stated them and every
//!   reader of the job reports them back unchanged
//!   (`crate::state::job_rollout_configuration`); staging a rollout at that rate is its
//!   own change.
//! * `abortConfig` / `jobExecutionsRetryConfig` — these two are PERSISTED with the job and
//!   acted on when an execution of it reaches a terminal failure: the retry criteria hand
//!   the device its work again while their retries last, and the abort criteria cancel the
//!   job and the executions still queued for it
//!   (`service_common::iot_job_rollout`, reached from the device-facing update paths).
//! * `documentSource` — "an S3 link, or S3 object URL, to the job document": the object it
//!   names is FETCHED from the Amazon S3 this emulator serves, so the job it creates holds
//!   the same document a job created with `document` holds and its executions carry one.
//! * the job document's PRE-SIGNED URL placeholders — each names an S3 object the device
//!   downloads, so the document is checked before anything is written (a placeholder that
//!   is never closed, and an object `presignedUrlConfig.roleArn` may not read, are each the
//!   modelled `InvalidRequestException`) and the copy a device is handed carries a URL
//!   minted for that object instead of the placeholder
//!   ([`crate::state::job_document`]).
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `CreateJob::new(engine)` and drives it through the centralized request walk:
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
//! # Modeled contract for `CreateJob`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-iot-awsiotservice/smithy-model/com-amazonaws-iot-awsiotservice.json")
//! ```
//!
//! Creates a job. Requires permission to access the CreateJob action.
//!
//! ## Input
//!
//! * `abortConfig` (AbortConfig) — Allows you to create the criteria to abort a job.
//! * `description` (JobDescription, len 0..2028, pattern ^[^\p{C}]+$) — A short text
//!   description of the job.
//! * `destinationPackageVersions` (DestinationPackageVersions) — The package version Amazon
//!   Resource Names (ARNs) that are installed on the device when the job successfully
//!   completes. The package version must be in either the Published or Deprecated state when
//!   the job deploys. For more information, see Package version lifecycle. Note:The following
//!   Length Constraints relates to a single ARN. Up to 25 package version ARNs are allowed.
//! * `document` (JobDocument, len 0..32768) — The job document. Required if you don't specify
//!   a value for documentSource.
//! * `documentParameters` (ParameterMap) — Parameters of an Amazon Web Services managed
//!   template that you can specify to create the job document. documentParameters can only be
//!   used when creating jobs from Amazon Web Services managed templates. This parameter can't
//!   be used with custom job templates or to create jobs from them.
//! * `documentSource` (JobDocumentSource, len 1..1350) — An S3 link, or S3 object URL, to the
//!   job document. The link is an Amazon S3 object URL and is required if you don't specify a
//!   value for document. For example, --document-source
//!   https://s3.region-code.amazonaws.com/example-firmware/device-firmware.1.0 For more
//!   information, see Methods for accessing a bucket.
//! * `jobExecutionsRetryConfig` (JobExecutionsRetryConfig) — Allows you to create the
//!   criteria to retry a job.
//! * `jobExecutionsRolloutConfig` (JobExecutionsRolloutConfig) — Allows you to create a
//!   staged rollout of the job.
//! * `jobId` (JobId, len 1..64, pattern ^[a-zA-Z0-9_-]+$) **required** — A job identifier
//!   which must be unique for your account. We recommend using a UUID. Alpha-numeric
//!   characters, "-" and "_" are valid for use here.
//! * `jobTemplateArn` (JobTemplateArn, len 1..1600, pattern ^arn:[!-~]+$) — The ARN of the
//!   job template used to create the job.
//! * `namespaceId` (NamespaceId, pattern ^[a-zA-Z0-9_-]+$) — The namespace used to indicate
//!   that a job is a customer-managed job. When you specify a value for this parameter,
//!   Amazon Web Services IoT Core sends jobs notifications to MQTT topics that contain the
//!   value in the following format.
//!   $aws/things/THING_NAME/jobs/JOB_ID/notify-namespace-NAMESPACE_ID/ The namespaceId
//!   feature is only supported by IoT Greengrass at this time. For more information, see
//!   Setting up IoT Greengrass core devices.
//! * `presignedUrlConfig` (PresignedUrlConfig) — Configuration information for pre-signed S3
//!   URLs.
//! * `schedulingConfig` (SchedulingConfig) — The configuration that allows you to schedule a
//!   job for a future date and time in addition to specifying the end behavior for each job
//!   execution.
//! * `tags` (TagList) — Metadata which can be used to manage the job.
//! * `targetSelection` (TargetSelection, one of: CONTINUOUS | SNAPSHOT) — Specifies whether
//!   the job will continue to run (CONTINUOUS), or will be complete after all those things
//!   specified as targets have completed the job (SNAPSHOT). If continuous, the job may also
//!   be run on a thing when a change is detected in a target. For example, a job will run on
//!   a thing when the thing is added to a target group, even after the job was completed by
//!   all things originally in the group. We recommend that you use continuous jobs instead of
//!   snapshot jobs for dynamic thing group targets. By using continuous jobs, devices that
//!   join the group receive the job execution even after the job has been created.
//! * `targets` (JobTargets, len 1..) **required** — A list of things and thing groups to
//!   which the job should be sent.
//! * `timeoutConfig` (TimeoutConfig) — Specifies the amount of time each device has to finish
//!   its execution of the job. The timer is started when the job execution status is set to
//!   IN_PROGRESS. If the job execution status is not set to another terminal state before the
//!   time expires, it will be automatically set to TIMED_OUT.
//!
//! ## Output
//!
//! * `description` (JobDescription, len 0..2028, pattern ^[^\p{C}]+$) — The job description.
//! * `jobArn` (JobArn) — The job ARN.
//! * `jobId` (JobId, len 1..64, pattern ^[a-zA-Z0-9_-]+$) — The unique identifier you
//!   assigned to this job.
//!
//! ## Errors
//!
//! * `InvalidRequestException` (HTTP 400) — The request is not valid.
//! * `LimitExceededException` (HTTP 410) — A limit has been exceeded.
//! * `ResourceAlreadyExistsException` (HTTP 409) — The resource already exists.
//! * `ResourceNotFoundException` (HTTP 404) — The specified resource does not exist.
//! * `ServiceUnavailableException` (HTTP 503) — The service is temporarily unavailable.
//! * `ThrottlingException` (HTTP 400) — The rate exceeds the limit.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `CreateJobError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-iot-awsiotservice.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `CreateJobError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.iot#CreateJob")]
#[derive(Debug)]
pub enum CreateJobErrorModeled {
    InvalidRequestException(InvalidRequestException),
    LimitExceededException(LimitExceededException),
    ResourceAlreadyExistsException(ResourceAlreadyExistsException),
    ResourceNotFoundException(ResourceNotFoundException),
    ServiceUnavailableException(ServiceUnavailableException),
    ThrottlingException(ThrottlingException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::create_job::CreateJobError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type CreateJobError = crate::scaffolded::Scaffolded<CreateJobErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<CreateJobErrorModeled> for CreateJobError {
    fn from(modeled: CreateJobErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `CreateJob` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct CreateJob<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> CreateJob<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> CreateJob<Eng> {
    /// The role and the S3 URL of the FIRST pre-signed-URL placeholder of `document` whose
    /// object `presigned_url_config.roleArn` may not read, and `None` when there is none.
    ///
    /// Written as one step of the handler rather than inline so the IAM store is taken,
    /// read and released in one place — the question is asked of the IAM records in the
    /// SAME shared engine, before this operation's own stores are locked, exactly as this
    /// crate's other role pre-flights ask it (`ops::create_topic_rule`). A request stating
    /// no role, or an engine with no IAM store to ask, establishes nothing about any
    /// object, so neither bars the create.
    fn unreadable_placeholder_object(
        &self,
        document: &str,
        presigned_url_config: Option<&PresignedUrlConfig>,
    ) -> Option<(String, String)> {
        let role_arn = presigned_url_config?.role_arn.as_deref()?;
        let iam = crate::state::rule_action_role::iam_state(&*self.engine)?;
        let iam = iam.lock();
        crate::state::job_document::presigned_url_placeholders(document)
            .into_iter()
            .find(|s3_url| {
                crate::state::job_document::role_cannot_read_placeholder_object(
                    &iam, role_arn, s3_url,
                )
            })
            .map(|s3_url| (role_arn.to_string(), s3_url))
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for CreateJob<Eng>
{
    type Input = CreateJobInput;
    type Output = CreateJobOutput;
    type Error = CreateJobError;

    const NAME: &'static str = "CreateJob";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::CREATE_JOB_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::CREATE_JOB_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let unavailable = || -> CreateJobError {
            CreateJobErrorModeled::ServiceUnavailableException(ServiceUnavailableException {
                message: Some("the IoT emulator has no state store attached".to_string()),
            })
            .into()
        };
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(unavailable());
        };
        // The job itself goes in the SHARED jobs store, which is where every creator of
        // an IoT job records one and where this plane's readers find it.
        let Some(jobs) = crate::state::job_store(&*self.engine) else {
            return Err(unavailable());
        };
        // The executions this job creates are the device-facing records the IoT Jobs
        // data plane serves, so they go in the SHARED store, not in this service's.
        let Some(executions) = crate::state::job_execution_store(&*self.engine) else {
            return Err(unavailable());
        };

        let invalid = |message: String| -> CreateJobError {
            CreateJobErrorModeled::InvalidRequestException(InvalidRequestException {
                message: Some(message),
            })
            .into()
        };
        let over_limit = |message: String| -> CreateJobError {
            CreateJobErrorModeled::LimitExceededException(LimitExceededException {
                message: Some(message),
            })
            .into()
        };
        // How a document that does not FIT once its placeholders are resolved is refused:
        // one sentence for both resolutions a device's copy goes through, so the two
        // cannot word the same ceiling differently.
        let too_large = |length: usize| -> CreateJobError {
            invalid(format!(
                "the job document is {length} bytes once its substitution placeholders \
                 are resolved; a job document may be at most {} bytes",
                crate::state::MAX_JOB_DOCUMENT_BYTES
            ))
        };

        // "The job document. Required if you don't specify a value for
        // documentSource" / "The link is an Amazon S3 object URL and is required if
        // you don't specify a value for document": one of the two must be there.
        if input.document.is_none() && input.document_source.is_none() {
            return Err(invalid(
                "One of document or documentSource is required".to_string(),
            ));
        }

        // A job created with a `schedulingConfig.startTime` "will begin rollout of the job
        // document to all devices in the target group" at that instant: the member's window
        // — at least thirty minutes ahead and at most a year — is read against the server's
        // own clock, and a value outside it is refused with the modelled client error before
        // anything is written, so the refused job id names no job afterwards
        // (`crate::state::job_scheduling`).
        let now = ::service_common::iot_job_executions::now_epoch_seconds();
        let scheduled_start_at =
            crate::state::scheduled_start_at(input.scheduling_config.as_ref(), now)
                .map_err(invalid)?;

        // What the rest of a `schedulingConfig` asks for is NOT honoured here: `endTime`
        // "is the time a job will stop rollout of the job document", `endBehavior`
        // "specifies the end behavior for all job executions after a job reaches the
        // selected endTime" and `maintenanceWindows` sets up "a recurring maintenance
        // window" — each of them work this emulator would have to report as carried out
        // while nothing carried it out. So a configuration carrying one of them, and one
        // carrying no `startTime` to roll out at either, is refused with the modelled
        // client error rather than answered with a wrong outcome.
        if let Some(scheduling_config) = input.scheduling_config.as_ref() {
            let unhonoured = scheduling_config.end_time.is_some()
                || scheduling_config.end_behavior.is_some()
                || scheduling_config
                    .maintenance_windows
                    .as_ref()
                    .is_some_and(|windows| !windows.is_empty());
            if unhonoured || scheduled_start_at.is_none() {
                return Err(invalid(
                    "schedulingConfig is not supported beyond startTime: this emulator \
                     begins a job's rollout at its startTime and dispatches every other \
                     job's executions when the job is created"
                        .to_string(),
                ));
            }
        }

        // Every ARN this request mints, and every pre-signed URL the job's document ends up
        // carrying, is scoped to the Region the request's SigV4 credential scope names, so
        // the Region is read once, here.
        let region = crate::state::request_region(ctx.parts());

        // "An S3 link, or S3 object URL, to the job document": the document of a job created
        // that way IS the content of the object that link names, so it is FETCHED from the
        // Amazon S3 this emulator serves — over the emulator's own in-process transport,
        // which opens no socket and resolves no name — and the job holds the same document a
        // job created with `document` holds. A request carrying `document` states the
        // document itself, and that is the one that stands.
        let authored_document = match input.document.clone() {
            Some(document) => Some(document),
            None => match input.document_source.as_deref() {
                Some(source) => {
                    crate::state::job_document::document_at_source(ctx, &region, source).await
                }
                None => None,
            },
        };

        // The document IS the work every targeted device will run, so it is read before any
        // of it is deployed, and both refusals below are decided with nothing written — so a
        // refused create leaves neither the job nor one execution of it behind:
        //
        // * a placeholder the document OPENS and never closes is a malformed document; the
        //   device would be handed the literal, unresolved text instead of a value;
        // * every pre-signed-URL placeholder names an S3 object the DEVICE downloads under
        //   the role `presignedUrlConfig` supplies ("the ARN of an IAM role that grants
        //   permission to download files from the S3 bucket where the job data/updates are
        //   stored"), so a job naming an object that role may not read is a job whose devices
        //   could never fetch it.
        if let Some(document) = authored_document.as_deref() {
            if crate::state::job_document::unterminated_placeholder(document) {
                return Err(invalid(
                    crate::state::job_document::UNTERMINATED_PLACEHOLDER_MESSAGE.to_string(),
                ));
            }
            if let Some((role_arn, s3_url)) =
                self.unreadable_placeholder_object(document, input.presigned_url_config.as_ref())
            {
                return Err(invalid(
                    crate::state::job_document::presigned_url_permission_denied_message(
                        &role_arn, &s3_url,
                    ),
                ));
            }
        }

        // How a refusal of the targets is answered: one wording and one status per
        // reason, shared with every other operation that targets devices with a job.
        let refused = |refusal: crate::state::JobTargetsRefusal| -> CreateJobError {
            match refusal {
                crate::state::JobTargetsRefusal::Invalid(message) => invalid(message),
                crate::state::JobTargetsRefusal::NotFound(message) => {
                    CreateJobErrorModeled::ResourceNotFoundException(ResourceNotFoundException {
                        message: Some(message),
                    })
                    .into()
                }
                crate::state::JobTargetsRefusal::OverLimit(message) => over_limit(message),
            }
        };

        // Which DEVICES this job runs on: a thing target names one, a thing-group
        // target names its members. Resolved BEFORE any lock is taken, so a malformed
        // request never reaches the stores at all, and bounded by
        // `MAX_JOB_TARGETS` before the walk, so the FAN-OUT of one request — the
        // records it creates and the document each record carries — is capped before
        // any work proportional to it.
        let fanout = crate::state::resolve_job_targets(&input.targets).map_err(refused)?;

        // "The package version Amazon Resource Names (ARNs) that are installed on the
        // device when the job successfully completes": the association is what the
        // version reporting a finished job performs is computed from, so it is persisted
        // with the job rather than read and dropped. The member's own documentation
        // publishes how many a job may name — "Up to 25 package version ARNs are
        // allowed" — so a create past that is refused with the modelled limit error
        // before anything is written, which also bounds what one job's reporting walks.
        let destination_package_versions =
            input.destination_package_versions.clone().unwrap_or_default();
        if destination_package_versions.len() > crate::state::MAX_DESTINATION_PACKAGE_VERSIONS {
            return Err(over_limit(format!(
                "a job may name at most {} package version ARNs, got {}",
                crate::state::MAX_DESTINATION_PACKAGE_VERSIONS,
                destination_package_versions.len()
            )));
        }

        // `documentParameters` are the values the document's substitution parameters
        // resolve to, so they are persisted with the job: a reader reports the document
        // as written OR with every parameter resolved, and a device is handed the
        // resolved one. `ParameterMap` is modelled with no maximum entry count, so how
        // many substitutions a stored job imposes on its readers is bounded HERE, at
        // the write, and refused past the ceiling with the modelled error.
        let document_parameters: ::std::collections::BTreeMap<String, String> = input
            .document_parameters
            .as_ref()
            .map(|parameters| {
                parameters
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect()
            })
            .unwrap_or_default();
        if document_parameters.len() > crate::state::MAX_JOB_DOCUMENT_PARAMETERS {
            return Err(over_limit(format!(
                "a job may carry at most {} document parameters, got {}",
                crate::state::MAX_JOB_DOCUMENT_PARAMETERS,
                document_parameters.len()
            )));
        }
        // `abortConfig`'s criteria are weighed on every terminal failure of the job, and
        // `AbortCriteriaList` is modelled with no maximum entry count (the retry list
        // beside it is `length 1..2`), so how much work one stored job imposes on each
        // later device report is bounded HERE, at the write, and refused past the ceiling
        // with the modelled limit error.
        let abort_criteria = crate::state::stored_abort_criteria(input.abort_config.as_ref());
        if abort_criteria.len() > crate::state::MAX_ABORT_CRITERIA {
            return Err(over_limit(format!(
                "a job may carry at most {} abort criteria, got {}",
                crate::state::MAX_ABORT_CRITERIA,
                abort_criteria.len()
            )));
        }

        // The document a device is handed is the RESOLVED one, so a request whose
        // placeholders expand the document past what `JobDocument` may carry is refused
        // before anything is written, rather than stored as a job no reader can report.
        // The resolution needs the PACKAGE CATALOG the job's association resolves
        // attribute placeholders from, so it happens under this service's store lock
        // below.

        // `Tag$Key` is `@required` and keys a resource's tag set, so the last value given
        // for a key is the one the job carries. How MANY tags one request may carry is
        // bounded, the same ceiling every family of this service holds a create to
        // ([`crate::state::MAX_RESOURCE_TAGS`]): `TagList` has no modelled maximum, so
        // without it one request would choose how large a single record is. The tags are
        // PERSISTED with the job, and the tag plane reads and writes that very set
        // (`crate::state::TaggedResource::Job`).
        let requested_tags = input.tags.clone().unwrap_or_default();
        if requested_tags.len() > crate::state::MAX_RESOURCE_TAGS {
            return Err(over_limit(format!(
                "a job may carry at most {} tags; this request carries {}",
                crate::state::MAX_RESOURCE_TAGS,
                requested_tags.len()
            )));
        }
        let tags: ::std::collections::BTreeMap<String, Option<String>> = requested_tags
            .into_iter()
            .map(|tag| (tag.key, tag.value))
            .collect();

        // The identity and the lifecycle come from the shared record's constructor (a
        // job that is rolling out), the rest from this request.
        let job = crate::state::RegisteredJob {
            description: input.description.clone(),
            // The document AS AUTHORED: the one the request carried, or the content of the
            // object `documentSource` named, which is what makes a job created from a link
            // report a document and hand one to its devices.
            document: authored_document,
            document_source: input.document_source.clone(),
            targets: input.targets.clone(),
            // "Specifies whether the job will continue to run (CONTINUOUS), or will be
            // complete after all those things specified as targets have completed the
            // job (SNAPSHOT)": a job is one or the other, so a create that names no
            // selection records the one a job that is complete when its targets are
            // done carries — which is what every reader of the job then reports.
            target_selection: Some(
                input
                    .target_selection
                    .clone()
                    .unwrap_or_else(|| crate::state::iot_jobs::TARGET_SELECTION_SNAPSHOT.to_string()),
            ),
            in_progress_timeout_minutes: input
                .timeout_config
                .as_ref()
                .and_then(|config| config.in_progress_timeout_in_minutes),
            document_parameters,
            destination_package_versions,
            // The two pieces of configuration about FAILURE are acted on rather than
            // merely reported — the retry criteria requeue a failed execution and the
            // abort criteria cancel the job and its queued executions
            // (`service_common::iot_job_rollout`) — so they are persisted with the job,
            // in the order the request named them.
            abort_criteria,
            retry_criteria: crate::state::stored_retry_criteria(
                input.job_executions_retry_config.as_ref(),
            ),
            // The configuration the job is DEPLOYED under is the caller's own value: the
            // create stated it, so the record keeps it as stated and every reader of the
            // job reports it back (`crate::state::job_rollout_configuration`).
            rollout_rate: crate::state::stored_rollout_rate(
                input.job_executions_rollout_config.as_ref(),
            ),
            presigned_url: crate::state::stored_presigned_url(input.presigned_url_config.as_ref()),
            // "Metadata which can be used to manage the job": the tag plane addresses a job
            // by its ARN and reads this very set, so the tags the create named outlive it.
            tags,
            // A job whose rollout is still ahead of it is SCHEDULED: it has no execution on
            // any device yet, and the status its creator records is the one a reader
            // reports until the window opens (`crate::state::job_scheduling`).
            status: match scheduled_start_at {
                Some(_) => crate::state::SCHEDULED_JOB_STATUS.to_string(),
                None => crate::state::iot_jobs::JOB_STATUS_IN_PROGRESS.to_string(),
            },
            ..crate::state::RegisteredJob::in_progress(
                input.job_id.clone(),
                crate::state::job_arn(&region, &input.job_id),
                now,
            )
        };

        // Nothing is written until every target resolves and the id is free, so a
        // request this operation refuses creates neither the job nor an execution for
        // the targets that did resolve. Only the DECISION and the writes are inside
        // the locks; the bounded work above is not.
        let mut store = state.lock();
        // The document the job's executions carry is resolved against the job's own
        // parameters AND the attributes of the package versions its association names,
        // read out of the catalog this store holds: both kinds of placeholder are
        // resolved in the one view a device is handed.
        let resolved_document = match job.document.as_deref() {
            Some(document) => {
                let package_attributes = crate::state::job_package_attributes(
                    &store.packages,
                    &job.destination_package_versions,
                );
                match crate::state::resolve_job_document(
                    document,
                    &job.document_parameters,
                    &package_attributes,
                ) {
                    // The copy a DEVICE is handed resolves one more kind of placeholder:
                    // a pre-signed-URL placeholder names an S3 object the device has to
                    // DOWNLOAD, and no device can resolve one itself, so each is replaced
                    // by a URL minted for that object under the job's own
                    // `presignedUrlConfig` span. A minted URL is LONGER than the
                    // placeholder it replaces, so this resolution is held to the same
                    // document ceiling and refused past it in the same sentence.
                    Ok(resolved) => Some(
                        crate::state::job_document::resolve_presigned_url_placeholders(
                            &resolved,
                            ctx,
                            &region,
                            job.presigned_url
                                .as_ref()
                                .and_then(|settings| settings.expires_in_sec),
                        )
                        .map_err(too_large)?,
                    ),
                    Err(length) => return Err(too_large(length)),
                }
            }
            None => None,
        };
        // LOCK ORDER: this service's store first, the shared jobs store second, the
        // shared execution store third, as `crate::state::job_store` documents.
        let mut registry = jobs.lock();

        // "A job identifier which must be unique for your account": a second
        // CreateJob under a live job's id is the conflict
        // `ResourceAlreadyExistsException` (HTTP 409) names. The body carries the jobs
        // plane's sentence alone — AWS reports neither `resourceId` nor `resourceArn`
        // for the job that already exists.
        if let Some(existing) = registry.job(&job.job_id) {
            return Err(CreateJobErrorModeled::ResourceAlreadyExistsException(
                ResourceAlreadyExistsException {
                    message: Some(crate::state::existing_job_message(&existing.job_id)),
                    resource_id: None,
                    resource_arn: None,
                },
            )
            .into());
        }
        if registry.is_full() {
            return Err(over_limit(format!(
                "the maximum of {} jobs is already reached",
                crate::state::MAX_JOBS
            )));
        }
        // WHICH DEVICES the job runs on, resolved against the registry
        // ([`crate::state::ComAmazonawsIotAwsiotserviceState::job_target_devices`]): a
        // thing target names one device of this account and a `thingName` the registry
        // does not hold is the modelled 404, while a group target names the things the
        // group holds — however many, including none. The fan-out a group adds is
        // bounded by the same ceiling the request's own target list is.
        let targeted_things = store.job_target_devices(&fanout).map_err(refused)?;

        // Targeting a thing with a job IS creating that thing's job execution: it is
        // QUEUED, at version 1, and carries the job's document and in-progress
        // timeout, which is what the device then polls for, starts and reports on.
        //
        // A job whose window has not opened targets those same devices and hands them
        // nothing YET: its rollout is parked until its `startTime`
        // (`crate::state::job_scheduling`), so no execution exists on any device before
        // then and the first reader after that instant finds the rollout carried out.
        let mut pending = executions.lock();
        let scheduled_rollout = scheduled_start_at.map(|start_at| crate::state::ScheduledJobRollout {
            start_at,
            // Reported back by every reader of the job, for the whole life of the job, as the
            // create stated it.
            scheduling_config: input.scheduling_config.clone().unwrap_or_default(),
            // What the rollout will write when the window opens.
            pending: Some(crate::state::PendingJobRollout {
                targeted_things: targeted_things.clone(),
                document: resolved_document.clone(),
                in_progress_timeout_minutes: job.in_progress_timeout_minutes,
            }),
        });
        if scheduled_rollout.is_none() {
            if let Err(quota) = crate::state::queue_job_executions(
                &mut pending,
                &job.job_id,
                resolved_document.as_deref(),
                job.in_progress_timeout_minutes,
                &targeted_things,
                now,
            ) {
                return Err(over_limit(quota));
            }
        }

        // The response is built from the record that is about to be persisted, so
        // what this call reports and what a later reader reads are one value.
        let output = CreateJobOutput {
            job_arn: Some(job.job_arn.clone()),
            job_id: Some(job.job_id.clone()),
            description: job.description.clone(),
        };
        let job_id = job.job_id.clone();
        // The rollout a scheduled job owes is parked BEFORE the register, because the park is
        // what the account's ceiling on parked rollouts is enforced at: past it nothing is
        // parked and the create is refused with the modelled limit error, rather than this
        // store growing with the requests that reach it. A job created under an id whose
        // earlier job was deleted starts from no parked rollout at all rather than
        // inheriting the one that job was waiting on.
        match scheduled_rollout {
            Some(rollout) => {
                if let Err(ceiling) = store.schedule_job_rollout(&job_id, rollout) {
                    return Err(over_limit(format!(
                        "the maximum of {ceiling} scheduled job rollouts is already reached"
                    )));
                }
            }
            None => {
                store.release_job_rollout(&job_id);
            }
        }
        // The store refuses the same two cases checked above, under the one lock this
        // whole decision is taken under — so each is answered with the modelled error
        // for that case here as well, and a refused register writes nothing.
        if let Err(refusal) = registry.register(job) {
            // Including the rollout just parked: a create the registry refused leaves no
            // rollout behind either.
            store.release_job_rollout(&job_id);
            return Err(match refusal {
                crate::state::iot_jobs::RegisterRefusal::AlreadyRegistered => {
                    CreateJobErrorModeled::ResourceAlreadyExistsException(
                        ResourceAlreadyExistsException {
                            message: Some(crate::state::existing_job_message(&job_id)),
                            resource_id: None,
                            resource_arn: None,
                        },
                    )
                    .into()
                }
                crate::state::iot_jobs::RegisterRefusal::StoreFull => {
                    over_limit(refusal.to_string())
                }
            });
        }
        // Every targeted device's NEXT work has just changed, which is what the message
        // broker announces on that device's own reserved `notify-next` topic
        // ([`crate::state::mqtt_jobs`]): a device listening there learns of the job without
        // asking for it. Published with every store released — the announcement reads the
        // executions and then hands a message to the broker, and no guard is held while
        // another store is taken — and bounded by the targets one request may name
        // ([`crate::state::MAX_JOB_TARGETS`]), checked above.
        drop(pending);
        drop(registry);
        drop(store);
        if scheduled_start_at.is_none() {
            for thing_name in &targeted_things {
                crate::state::notify_next(&*self.engine, thing_name);
            }
        }
        Ok(output)
    }
}
