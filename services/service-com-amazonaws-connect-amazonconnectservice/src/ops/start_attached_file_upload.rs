// SPDX-License-Identifier: CC0-1.0

//! @op StartAttachedFileUpload
//!
//! Mints the attached-file resource an upload is started for and publishes the pre-signed
//! target its content is uploaded to: the record is written into [`crate::state`] under the
//! instance it belongs to, carrying what the request declared, and the URL names that very
//! record — the attached-file plane in `crate::service` receives the content there, so a
//! target this operation hands out can be followed and the bytes that arrive are the bytes
//! `GetAttachedFile` serves back.
//!
//! The file is minted [`crate::state::FILE_STATUS_PROCESSING`]: the service is still waiting
//! on its content, and `CompleteAttachedFileUpload` is what confirms it.
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `StartAttachedFileUpload::new(engine)` and drives it through the centralized request walk:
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
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `StartAttachedFileUpload`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-connect-amazonconnectservice/smithy-model/com-amazonaws-connect-amazonconnectservice.json")
//! ```
//!
//! Provides a pre-signed Amazon S3 URL in response for uploading your content. You may only
//! use this API to upload attachments to a Connect Customer Case, Connect Customer Email,
//! or Connect Customer Task.
//!
//! ## Input
//!
//! * `AssociatedResourceArn` (ARN) **required** — The resource to which the attached file is
//!   (being) uploaded to. The supported resources are Cases, Email, and Task. This value must
//!   be a valid ARN.
//! * `ClientToken` (ClientToken, len 0..500, @idempotencyToken) — A unique, case-sensitive
//!   identifier that you provide to ensure the idempotency of the request. If not provided,
//!   the Amazon Web Services SDK populates this field. For more information about
//!   idempotency, see Making retries safe with idempotent APIs.
//! * `CreatedBy` (CreatedByInfo) — Represents the identity that created the file.
//! * `FileName` (FileName, len 1..256, pattern ^\P{C}*$) **required** — A case-sensitive name
//!   of the attached file being uploaded.
//! * `FileSizeInBytes` (FileSizeInBytes, range 1..) **required** — The size of the attached
//!   file in bytes.
//! * `FileUseCaseType` (FileUseCaseType, one of: ATTACHMENT | CONTACT_ANALYSIS |
//!   EMAIL_MESSAGE | EMAIL_MESSAGE_PLAIN_TEXT | EMAIL_MESSAGE_PLAIN_TEXT_REDACTED |
//!   EMAIL_MESSAGE_REDACTED | VOICE_RECORDING) **required** — The use case for the file. Only
//!   ATTACHMENTS are supported.
//! * `InstanceId` (InstanceId, len 1..100) **required** — The unique identifier of the
//!   Connect Customer instance.
//! * `Tags` (TagMap, len 1..50) — The tags used to organize, track, or control access for
//!   this resource. For example, { "Tags": {"key1":"value1", "key2":"value2"} }.
//! * `UrlExpiryInSeconds` (URLExpiryInSeconds, range 5..300) — Optional override for the
//!   expiry of the pre-signed S3 URL in seconds. The default value is 300.
//!
//! ## Output
//!
//! * `CreatedBy` (CreatedByInfo) — Represents the identity that created the file.
//! * `CreationTime` (ISO8601Datetime) — The time of Creation of the file resource as an ISO
//!   timestamp. It's specified in ISO 8601 format: yyyy-MM-ddThh:mm:ss.SSSZ. For example,
//!   2024-05-03T02:41:28.172Z.
//! * `FileArn` (ARN) — The unique identifier of the attached file resource (ARN).
//! * `FileId` (FileId, len 1..256) — The unique identifier of the attached file resource.
//! * `FileStatus` (FileStatusType, one of: APPROVED | DRAFTING | FAILED | PROCESSING |
//!   REJECTED) — The current status of the attached file.
//! * `UploadUrlMetadata` (UploadUrlMetadata) — The headers to be provided while uploading the
//!   file to the URL.
//!
//! ## Errors
//!
//! * `AccessDeniedException` (HTTP 403) — You do not have sufficient permissions to perform
//!   this action.
//! * `InternalServiceException` (HTTP 500) — Request processing failed because of an error or
//!   failure with the service.
//! * `InvalidRequestException` (HTTP 400) — The request is not valid.
//! * `ResourceConflictException` (HTTP 409) — A resource already has that name.
//! * `ServiceQuotaExceededException` (HTTP 402) — The service quota has been exceeded.
//! * `ThrottlingException` (HTTP 429) — The throttling limit has been exceeded.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `StartAttachedFileUploadError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-connect-amazonconnectservice.json");

// The operation's MODELED errors, widened with `extra_errors` by the one shape this SERVICE
// models for the resource this upload addresses and may not find: the instance itself
// (`com.amazonaws.connect#ResourceNotFoundException`, HTTP 404), the shape every other
// operation of the instance plane states for an instance this account does not hold
// (`crate::state::resource_not_found`). Without it an upload against an instance that is not
// there would have to report a malformed request for a well-formed identifier, or claim it
// minted a file inside an instance that does not exist.
#[smithy_macros::operation_error(
    "com.amazonaws.connect#StartAttachedFileUpload",
    extra_errors = ["ResourceNotFoundException"]
)]
#[derive(Debug)]
pub enum StartAttachedFileUploadErrorModeled {
    AccessDeniedException(AccessDeniedException),
    InternalServiceException(InternalServiceException),
    InvalidRequestException(InvalidRequestException),
    ResourceConflictException(ResourceConflictException),
    ResourceNotFoundException(ResourceNotFoundException),
    ServiceQuotaExceededException(ServiceQuotaExceededException),
    ThrottlingException(ThrottlingException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::start_attached_file_upload::StartAttachedFileUploadError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type StartAttachedFileUploadError = crate::scaffolded::Scaffolded<StartAttachedFileUploadErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<StartAttachedFileUploadErrorModeled> for StartAttachedFileUploadError {
    fn from(modeled: StartAttachedFileUploadErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `StartAttachedFileUpload` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct StartAttachedFileUpload<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> StartAttachedFileUpload<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for StartAttachedFileUpload<Eng>
{
    type Input = StartAttachedFileUploadInput;
    type Output = StartAttachedFileUploadOutput;
    type Error = StartAttachedFileUploadError;

    const NAME: &'static str = "StartAttachedFileUpload";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::START_ATTACHED_FILE_UPLOAD_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::START_ATTACHED_FILE_UPLOAD_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        // Modeled constraints — `FileName`'s length and `^\P{C}*$` pattern,
        // `FileSizeInBytes`'s `range 1..`, `UrlExpiryInSeconds`'s `range 5..300`,
        // `FileUseCaseType`'s value set — are already refused BEFORE this handler runs, so
        // reaching here means the input satisfies every one of them.
        //
        // An `InstanceId` label this service could never read as an identifier is refused
        // ahead of any lookup, in the one wording the instance plane states for it.
        if let Some(refusal) = crate::state::instance_label_refusal(&input.instance_id) {
            return Err(StartAttachedFileUploadErrorModeled::InvalidRequestException(refusal).into());
        }
        // "The resource to which the attached file is (being) uploaded to. … This value must
        // be a valid ARN": a value that is no ARN at all addresses no resource, so no file is
        // minted for it. What an ARN IS comes from the tree's one reading of the form.
        if ::service_common::arn::parse(&input.associated_resource_arn).is_none() {
            return Err(StartAttachedFileUploadErrorModeled::InvalidRequestException(
                crate::state::invalid_request(),
            )
            .into());
        }
        // A `FileName` is "a case-sensitive name of the attached file being uploaded", and the
        // modelled pattern excludes control characters alone — so a name holding nothing but
        // whitespace, and one carrying a path separator, satisfy the model and still name no
        // file. That is the reason the model declares for such a refusal
        // (`AttachedFileInvalidRequestExceptionReason$INVALID_FILE_NAME`).
        if input.file_name.trim().is_empty() || input.file_name.contains(['/', '\\']) {
            return Err(invalid_file(
                INVALID_FILE_NAME_REASON,
                INVALID_FILE_NAME_MESSAGE.to_string(),
            ));
        }

        let state = crate::state::service_state(&*self.engine).ok_or_else(store_unavailable)?;
        let now = ::std::time::SystemTime::now();
        let mut store = state.lock();

        // Minted before the instance is borrowed, so the borrow below is the only one.
        // Identifiers need not be contiguous: a refused upload simply leaves its id unused.
        let file_id = store.mint_resource_id();
        let instance = store
            .instances
            .get_mut(&input.instance_id)
            .ok_or_else(instance_not_found)?;

        // A repeated `ClientToken` must answer with the file the first call minted —
        // including the very target it published — and must not mint a second one.
        if let Some(token) = input.client_token.as_deref().filter(|token| !token.is_empty()) {
            if let Some(replayed) = instance.attached_file_started_with_token(token) {
                return Ok(upload_output(replayed));
            }
        }

        // What this instance allows to be attached to the resource the request names, as its
        // attached-files configuration stands: an upload outside it is refused before a target
        // is published, so no caller is handed a working target for a file the instance would
        // not keep. Each refusal states the reason the model declares for it.
        let limits = crate::state::attached_file_limits(instance, &input.associated_resource_arn);
        if let Some(message) = limits.size_problem(input.file_size_in_bytes) {
            return Err(invalid_file(INVALID_FILE_SIZE_REASON, message));
        }
        if let Some(message) = limits.extension_problem(&input.file_name) {
            return Err(invalid_file(INVALID_FILE_TYPE_REASON, message));
        }

        // The store is bounded: an attached file is kept until it is deleted, so an upload that
        // would grow this instance past either bound is refused with the modelled quota error,
        // stating which of the two the model distinguishes was reached.
        if instance.attached_files.len() >= crate::state::ATTACHED_FILES_PER_INSTANCE_QUOTA {
            return Err(quota_exceeded(
                TOTAL_FILE_COUNT_EXCEEDED_REASON,
                TOTAL_FILE_COUNT_MESSAGE.to_string(),
            ));
        }
        if instance
            .attached_file_bytes()
            .saturating_add(input.file_size_in_bytes)
            > crate::state::TOTAL_ATTACHED_FILE_BYTES_PER_INSTANCE
        {
            return Err(quota_exceeded(
                TOTAL_FILE_SIZE_EXCEEDED_REASON,
                TOTAL_FILE_SIZE_MESSAGE.to_string(),
            ));
        }

        // The upload target is an address the CALLER follows, so it is pre-signed against this
        // emulator's own endpoint and carries the file's own path; the plane in
        // `crate::service` receives the content there. The window is the one the request asked
        // for, and otherwise the documented default.
        let expires_in = crate::state::url_expiry(input.url_expiry_in_seconds);
        let instance_arn = instance.arn.clone();
        let Some(signed) = crate::state::attached_file_url(
            ctx,
            ::http::Method::PUT,
            &input.instance_id,
            &file_id,
            // An upload target states nothing about how a response serving the content is
            // presented: the disposition is the download URL's, and only `GetAttachedFile`
            // carries a member for it.
            None,
            expires_in,
        ) else {
            return Err(StartAttachedFileUploadErrorModeled::InternalServiceException(
                InternalServiceException {
                    message: Some("no upload URL could be signed for this attached file".to_string()),
                },
            )
            .into());
        };

        let record = crate::state::AttachedFileRecord {
            id: file_id.clone(),
            arn: crate::state::attached_file_arn(&instance_arn, &file_id),
            associated_resource_arn: input.associated_resource_arn,
            file_name: input.file_name,
            file_size_in_bytes: input.file_size_in_bytes,
            file_use_case_type: input.file_use_case_type,
            // The content has not arrived yet, which is what
            // `CompleteAttachedFileUpload` confirms.
            status: crate::state::FILE_STATUS_PROCESSING.to_string(),
            created_by: input.created_by,
            creation_time: now,
            tags: crate::state::tags_in(input.tags),
            client_token: input.client_token.filter(|token| !token.is_empty()),
            upload_url: signed.as_str().to_string(),
            upload_url_expiry: signed.expires_at(),
            upload_headers: crate::state::upload_headers(&signed, input.file_size_in_bytes),
            // No bytes yet: they arrive when something follows the URL.
            uploaded: None,
            // No download URL has been published for it yet; `GetAttachedFile` is what does
            // that, and the plane serves the content only inside the window it announced.
            download_url_expiry: None,
        };
        // Answered out of the record that was just persisted, so this response and the plane
        // that serves the URL cannot disagree about the file.
        let output = upload_output(&record);
        instance.attached_files.insert(file_id, record);
        Ok(output)
    }
}

/// `AttachedFileInvalidRequestExceptionReason$INVALID_FILE_NAME`, from
/// `ATTACHED_FILE_INVALID_REQUEST_EXCEPTION_REASON_VALUES`: the reason the model declares for an
/// upload whose `FileName` names no file.
const INVALID_FILE_NAME_REASON: &str = "INVALID_FILE_NAME";

/// `AttachedFileInvalidRequestExceptionReason$INVALID_FILE_SIZE`: the reason for a
/// `FileSizeInBytes` outside what the instance accepts.
const INVALID_FILE_SIZE_REASON: &str = "INVALID_FILE_SIZE";

/// `AttachedFileInvalidRequestExceptionReason$INVALID_FILE_TYPE`: the reason for a file whose
/// extension the instance does not allow.
const INVALID_FILE_TYPE_REASON: &str = "INVALID_FILE_TYPE";

/// `AttachedFileServiceQuotaExceededExceptionReason$TOTAL_FILE_COUNT_EXCEEDED`, from
/// `ATTACHED_FILE_SERVICE_QUOTA_EXCEEDED_EXCEPTION_REASON_VALUES`.
const TOTAL_FILE_COUNT_EXCEEDED_REASON: &str = "TOTAL_FILE_COUNT_EXCEEDED";

/// `AttachedFileServiceQuotaExceededExceptionReason$TOTAL_FILE_SIZE_EXCEEDED`.
const TOTAL_FILE_SIZE_EXCEEDED_REASON: &str = "TOTAL_FILE_SIZE_EXCEEDED";

/// The `Message` an upload whose `FileName` names no file is refused with: fixed text naming
/// the member the model declares the reason for, and quoting nothing the caller sent.
const INVALID_FILE_NAME_MESSAGE: &str = "FileName is not a valid file name.";

/// The `Message` an upload past [`crate::state::ATTACHED_FILES_PER_INSTANCE_QUOTA`] is refused
/// with: the shape's own documented sentence, since the count the quota bounds is this
/// emulator's own rather than one AWS publishes.
const TOTAL_FILE_COUNT_MESSAGE: &str =
    "The number of attached files exceeds the service quota.";

/// The `Message` an upload past [`crate::state::TOTAL_ATTACHED_FILE_BYTES_PER_INSTANCE`] is
/// refused with, on the terms [`TOTAL_FILE_COUNT_MESSAGE`] gives.
const TOTAL_FILE_SIZE_MESSAGE: &str =
    "The total size of the attached files exceeds the service quota.";

/// The modelled `InvalidRequestException` (HTTP 400) an upload this instance cannot accept the
/// FILE of is refused with, carrying the reason the model declares for that class
/// (`InvalidRequestException$Reason`) so a client can branch on which of the three it was.
fn invalid_file(reason: &str, message: String) -> StartAttachedFileUploadError {
    StartAttachedFileUploadErrorModeled::InvalidRequestException(InvalidRequestException {
        message: Some(message),
        reason: Some(
            InvalidRequestExceptionReason::AttachedFileInvalidRequestExceptionReason(
                reason.to_string(),
            ),
        ),
    })
    .into()
}

/// The modelled `ServiceQuotaExceededException` (HTTP 402) an upload past one of this store's
/// bounds is refused with, carrying the reason the model declares for that class
/// (`ServiceQuotaExceededException$Reason`).
fn quota_exceeded(reason: &str, message: String) -> StartAttachedFileUploadError {
    StartAttachedFileUploadErrorModeled::ServiceQuotaExceededException(
        ServiceQuotaExceededException {
            message: Some(message),
            reason: Some(
                ServiceQuotaExceededExceptionReason::AttachedFileServiceQuotaExceededExceptionReason(
                    reason.to_string(),
                ),
            ),
        },
    )
    .into()
}

/// The modelled `ResourceNotFoundException` (HTTP 404) an `InstanceId` that resolved to no
/// instance is refused with: this service's fixed not-found sentence, as every operation whose
/// addressed resource lives INSIDE an instance words it
/// ([`crate::state::resource_not_found`]).
fn instance_not_found() -> StartAttachedFileUploadError {
    StartAttachedFileUploadErrorModeled::ResourceNotFoundException(
        crate::state::resource_not_found(),
    )
    .into()
}

/// The modelled `InternalServiceException` (HTTP 500) for an engine that does not carry this
/// service's store at all.
fn store_unavailable() -> StartAttachedFileUploadError {
    StartAttachedFileUploadErrorModeled::InternalServiceException(InternalServiceException {
        message: Some("the Amazon Connect store is unavailable".to_string()),
    })
    .into()
}

/// One stored file as the response its upload is reported with: what the file resource is, and
/// the pre-signed target its content is uploaded to.
///
/// Built from the STORED record rather than from the request, so a repeated `ClientToken` is
/// answered with exactly what the first call reported.
fn upload_output(file: &crate::state::AttachedFileRecord) -> StartAttachedFileUploadOutput {
    StartAttachedFileUploadOutput {
        file_arn: Some(file.arn.clone()),
        file_id: Some(file.id.clone()),
        creation_time: Some(file.creation_time()),
        file_status: Some(file.status.clone()),
        created_by: file.created_by.clone(),
        upload_url_metadata: Some(file.to_upload_url_metadata()),
    }
}
