// SPDX-License-Identifier: CC0-1.0

//! The ATTACHED FILES an instance holds: the record an upload mints for one, the
//! pre-signed targets published for it, and the bytes that arrive at them.
//!
//! One concern, so one file — and a different one from the attached-files CONFIGURATION
//! beside it (`super::attached_files`), which says what an instance ALLOWS to be attached
//! while this says what it HOLDS. The two meet in [`attached_file_limits`], which reads the
//! configuration of the attachment scope the associated resource belongs to and is what an
//! upload is judged against.
//!
//! An attached file has a LIFECYCLE. `StartAttachedFileUpload` "Provides a pre-signed Amazon
//! S3 URL in response for uploading your content", and `CompleteAttachedFileUpload` "Allows
//! you to confirm that the attached file has been uploaded using the pre-signed URL provided
//! in the StartAttachedFileUpload API" — so the record the first call mints is
//! [`FILE_STATUS_PROCESSING`], the status Amazon Connect reports for a file whose content it
//! is still waiting on, and the confirmation is what settles it to
//! [`FILE_STATUS_APPROVED`]. A download is published for the approved file alone.
//!
//! Both targets are addresses a CALLER follows, so each has to name a host this emulator
//! answers on — no production AWS hostname resolves here. Each is therefore PRESIGNED against
//! this emulator's own base URL ([`attached_file_url`]) with the file's own address in the
//! path ([`attached_file_object_path`]), and [`parse_attached_file_path`] reads that path back,
//! so the URL this service hands out and the request `crate::service`'s attached-file plane
//! serves cannot disagree about which file is named.
//!
//! Every store here is bounded. One file holds at most [`MAX_ATTACHED_FILE_BYTES`] — the size
//! the upload declared, which the plane holds the arriving body to — one instance holds at
//! most [`ATTACHED_FILES_PER_INSTANCE_QUOTA`] of them and at most
//! [`TOTAL_ATTACHED_FILE_BYTES_PER_INSTANCE`] bytes across them, and a file is dropped with the
//! instance it belongs to, so nothing a caller can drive grows without limit.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use ::service_com_amazonaws_connectparticipant_amazonconnectparticipantservicelambda as participant;

use super::{tags_out, InstanceRecord, DEFAULT_MAXIMUM_SIZE_LIMIT_IN_BYTES};
use crate::ops::types::{AttachedFile, CreatedByInfo, DownloadUrlMetadata, UploadUrlMetadata};

/// `FileStatusType$PROCESSING`, from `FILE_STATUS_TYPE_VALUES`: a file resource that has been
/// minted and whose content the service is still waiting on.
///
/// The status an upload START reports: Amazon Connect answers `PROCESSING` for a file whose
/// upload has been started and not yet confirmed, and the other values of the enum describe a
/// file whose content HAS been submitted — the scan cleared it (`APPROVED`) or turned it away
/// (`REJECTED`), or the upload failed (`FAILED`) — or a draft nothing has uploaded for
/// (`DRAFTING`).
pub const FILE_STATUS_PROCESSING: &str = "PROCESSING";

/// `FileStatusType$APPROVED`: a file whose upload `CompleteAttachedFileUpload` has confirmed
/// and that nothing turned away. The only status a download is published for.
pub const FILE_STATUS_APPROVED: &str = "APPROVED";

/// `AttachmentScope$CASE`, from `ATTACHMENT_SCOPE_VALUES`: the configuration that governs the
/// files attached to a case.
pub const CASE_ATTACHMENT_SCOPE: &str = "CASE";

/// `AttachmentScope$TASK`: the configuration that governs the files attached to a task.
pub const TASK_ATTACHMENT_SCOPE: &str = "TASK";

/// The ARN vendor namespace of Amazon Connect Cases, which is what a case's ARN names.
const CASES_VENDOR: &str = "cases";

/// The ARN vendor namespace of Amazon Connect itself, which is what a contact's ARN names.
const CONNECT_VENDOR: &str = "connect";

/// The resource type an instance's ARN carries, which every resource INSIDE an instance —
/// a contact included — hangs its own ARN off.
const INSTANCE_RESOURCE_TYPE: &str = "instance";

/// The path element a contact's ARN carries inside its instance's resource field:
/// `instance/<instanceId>/contact/<contactId>`.
const CONTACT_ARN_ELEMENT: &str = "contact";

/// The resource element an attached file's ARN carries inside its instance's:
/// `<instance ARN>/file/<fileId>`, the form every resource of an instance takes
/// (`super::prompt_arn` is the same shape for a prompt).
pub const ATTACHED_FILE_SEGMENT: &str = "file";

/// The shortest window a caller may ask a published URL for:
/// `URLExpiryInSeconds` is modelled `range 5..300`.
pub const MIN_URL_EXPIRY_SECONDS: i64 = 5;

/// The longest window a caller may ask for, from that same modelled range.
pub const MAX_URL_EXPIRY_SECONDS: i64 = 300;

/// The window a published URL is signed for when the request names none:
/// `UrlExpiryInSeconds` documents it — "Optional override for the expiry of the pre-signed S3
/// URL in seconds. The default value is 300."
pub const DEFAULT_URL_EXPIRY_SECONDS: i64 = 300;

/// The largest attached file this emulator holds, in bytes.
///
/// State is in memory, so the size one caller can drive is capped; an upload declaring more
/// than this is refused rather than publishing a target for a file that cannot be held. It is
/// the bound the Connect Participant Service already states for an attached file of the same
/// Amazon Connect instance (`StartAttachmentUpload` publishes a target into the same
/// emulator's memory), so the emulator holds ONE bound for an attached file rather than a
/// second number here.
pub const MAX_ATTACHED_FILE_BYTES: i64 = participant::state::MAX_ATTACHMENT_BYTES;

/// How many attached files one instance holds before an upload is refused with the modelled
/// `ServiceQuotaExceededException`. The emulator's own bound on the store, for the reason
/// [`MAX_ATTACHED_FILE_BYTES`] gives; released by deleting a file or the instance.
pub const ATTACHED_FILES_PER_INSTANCE_QUOTA: usize = 100;

/// How many bytes of attached files one instance holds before an upload is refused with that
/// same modelled error, counting what each upload DECLARED.
///
/// The emulator's own bound too, and the second half of what the quota reason distinguishes
/// (`AttachedFileServiceQuotaExceededExceptionReason` is `TOTAL_FILE_COUNT_EXCEEDED` or
/// `TOTAL_FILE_SIZE_EXCEEDED`): the count above cannot bound the bytes, because a file may
/// declare any size up to [`MAX_ATTACHED_FILE_BYTES`].
pub const TOTAL_ATTACHED_FILE_BYTES_PER_INSTANCE: i64 = DEFAULT_MAXIMUM_SIZE_LIMIT_IN_BYTES;

/// One attached file of one instance: what the upload declared, how far its lifecycle has got,
/// the upload target that was published for it and the bytes that arrived there.
#[derive(Debug, Clone)]
pub struct AttachedFileRecord {
    /// `FileId` — the identifier every later call names this file by.
    pub id: String,
    /// `FileArn` — the file's own ARN, hanging off its instance's ([`attached_file_arn`]).
    pub arn: String,
    /// The resource the file is (being) uploaded to, as `AssociatedResourceArn` named it.
    /// Only a call naming THAT resource reaches the file: a file of one case is not a file
    /// of another.
    pub associated_resource_arn: String,
    /// `FileName`, "A case-sensitive name of the attached file being uploaded".
    pub file_name: String,
    /// `FileSizeInBytes`, the size the upload declared, which is what a read reports and what
    /// the plane holds the arriving body to.
    pub file_size_in_bytes: i64,
    /// `FileUseCaseType`, the use the file was uploaded for.
    pub file_use_case_type: String,
    /// `FileStatus`: [`FILE_STATUS_PROCESSING`] until the upload is confirmed, then
    /// [`FILE_STATUS_APPROVED`].
    pub status: String,
    /// `CreatedBy`, "the identity that created the file", as the request named it.
    pub created_by: Option<CreatedByInfo>,
    /// When this file resource was created, which `CreationTime` reports.
    pub creation_time: SystemTime,
    /// The tags the upload carried.
    pub tags: BTreeMap<String, String>,
    /// The `ClientToken` the upload that minted this file carried, so a repeat of that
    /// request is answered with this file rather than minting a second one.
    pub client_token: Option<String>,
    /// The pre-signed upload target published for this file, stored so a repeated
    /// `ClientToken` is answered with the very target the first call published.
    pub upload_url: String,
    /// When that target stops accepting the upload.
    pub upload_url_expiry: SystemTime,
    /// The headers the upload must carry, as `UploadUrlMetadata$HeadersToInclude` reported
    /// them.
    pub upload_headers: BTreeMap<String, String>,
    /// The bytes that arrived at the upload target, once they have. `None` for a file nothing
    /// has uploaded: no content is invented for it, so a download of one names an object that
    /// does not exist.
    pub uploaded: Option<Vec<u8>>,
    /// When the download target stops serving this file: the end of the window of the
    /// longest-lived pre-signed download URL a read has published for it, and `None` until one
    /// has been. A URL already handed out keeps working for the window it was announced with,
    /// which is why this only ever moves later.
    pub download_url_expiry: Option<SystemTime>,
}

impl AttachedFileRecord {
    /// Whether this file's upload has been confirmed, so the target published for it describes
    /// an upload that is over.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.status != FILE_STATUS_PROCESSING
    }

    /// Record that a pre-signed download URL valid until `expiry` has been published for this
    /// file, so the plane serves its content for exactly as long as the longest window a caller
    /// was handed.
    ///
    /// Part of MINTING that URL — the one write a read of the file makes, because the read is
    /// documented as providing the URL — and never a shortening: a window already announced
    /// cannot be taken back by a later, shorter one.
    pub fn downloadable_until(&mut self, expiry: SystemTime) {
        if self.download_url_expiry.is_none_or(|held| held < expiry) {
            self.download_url_expiry = Some(expiry);
        }
    }

    /// Whether a download of this file is inside the window of a URL that was published for it:
    /// `at` is before the end of the longest one. That is what the signature of a pre-signed
    /// URL decides for the store this target stands in for, and a file no download URL was ever
    /// published for is outside every window.
    #[must_use]
    pub fn is_downloadable_at(&self, at: SystemTime) -> bool {
        self.download_url_expiry.is_some_and(|expiry| at < expiry)
    }

    /// This file's `CreationTime`, in the documented `yyyy-MM-ddThh:mm:ss.SSSZ` form the
    /// model's `ISO8601Datetime` carries.
    #[must_use]
    pub fn creation_time(&self) -> String {
        participant::state::format_instant(self.creation_time)
    }

    /// The modelled `AttachedFile` shape a metadata read reports for this file.
    #[must_use]
    pub fn to_attached_file(&self) -> AttachedFile {
        AttachedFile {
            creation_time: self.creation_time(),
            file_arn: self.arn.clone(),
            file_id: self.id.clone(),
            file_name: self.file_name.clone(),
            file_size_in_bytes: self.file_size_in_bytes,
            file_status: self.status.clone(),
            created_by: self.created_by.clone(),
            file_use_case_type: Some(self.file_use_case_type.clone()),
            associated_resource_arn: Some(self.associated_resource_arn.clone()),
            tags: tags_out(&self.tags),
        }
    }

    /// The modelled `UploadUrlMetadata` an upload START reports: the target published for this
    /// file, when it stops accepting the upload, and the headers the upload must carry.
    ///
    /// Built from the STORED record rather than from the request, so a repeated `ClientToken`
    /// is answered with exactly what the first call reported.
    #[must_use]
    pub fn to_upload_url_metadata(&self) -> UploadUrlMetadata {
        UploadUrlMetadata {
            url: Some(self.upload_url.clone()),
            url_expiry: Some(participant::state::format_instant(self.upload_url_expiry)),
            headers_to_include: super::map_out(&self.upload_headers),
        }
    }
}

/// The modelled `DownloadUrlMetadata` a read reports for a published download target.
#[must_use]
pub fn download_url_metadata(url: &str, expires_at: SystemTime) -> DownloadUrlMetadata {
    DownloadUrlMetadata {
        url: Some(url.to_string()),
        url_expiry: Some(participant::state::format_instant(expires_at)),
    }
}

/// `<instance ARN>/file/<fileId>`: the attached-file ARN form Connect reports, which hangs off
/// the instance's own ARN the way every other resource of an instance does.
#[must_use]
pub fn attached_file_arn(instance_arn: &str, file_id: &str) -> String {
    format!("{instance_arn}/{ATTACHED_FILE_SEGMENT}/{file_id}")
}

impl InstanceRecord {
    /// The file `file_id` names, when it is a file of the resource `associated_resource_arn`.
    ///
    /// An id this instance holds no file for, and a file of ANOTHER associated resource, both
    /// resolve to nothing: every attached-file call names the resource the file belongs to, so
    /// which files a caller can reach is decided by that resource.
    #[must_use]
    pub fn attached_file_of_resource(
        &self,
        file_id: &str,
        associated_resource_arn: &str,
    ) -> Option<&AttachedFileRecord> {
        self.attached_files
            .get(file_id)
            .filter(|file| file.associated_resource_arn == associated_resource_arn)
    }

    /// [`Self::attached_file_of_resource`], for a caller that moves the file's lifecycle on or
    /// records the window a download URL was published for.
    pub fn attached_file_of_resource_mut(
        &mut self,
        file_id: &str,
        associated_resource_arn: &str,
    ) -> Option<&mut AttachedFileRecord> {
        self.attached_files
            .get_mut(file_id)
            .filter(|file| file.associated_resource_arn == associated_resource_arn)
    }

    /// The file an upload carrying the idempotency token `client_token` already minted: the
    /// caller is repeating a request, so it must be answered with what the first call stored.
    #[must_use]
    pub fn attached_file_started_with_token(
        &self,
        client_token: &str,
    ) -> Option<&AttachedFileRecord> {
        self.attached_files
            .values()
            .find(|file| file.client_token.as_deref() == Some(client_token))
    }

    /// How many bytes of attached files this instance holds, counting what each upload
    /// DECLARED — which is what [`TOTAL_ATTACHED_FILE_BYTES_PER_INSTANCE`] bounds.
    #[must_use]
    pub fn attached_file_bytes(&self) -> i64 {
        self.attached_files
            .values()
            .fold(0i64, |held, file| {
                held.saturating_add(file.file_size_in_bytes)
            })
    }
}

/// The attachment scope the resource `associated_resource_arn` of `instance` belongs to, and
/// `None` for a resource whose scope this service cannot place.
///
/// `AssociatedResourceArn` is "the resource to which the attached file is (being) uploaded to.
/// The supported resources are Cases, Email, and Task", and `AttachmentScope` is the enum the
/// attached-files configuration is keyed by, so the two meet on the KIND of resource the ARN
/// names: a case is the [`CASE_ATTACHMENT_SCOPE`], and a contact of this instance is the scope
/// of its own channel — a task contact the [`TASK_ATTACHMENT_SCOPE`], a chat contact the
/// [`super::CHAT_ATTACHMENT_SCOPE`]. An ARN naming anything else places no scope, and the
/// upload is then held to the default ceiling alone ([`attached_file_limits`]).
///
/// The ARN is read by the tree's one reading of that form (`service_common::arn`), so no two
/// services can disagree about what an ARN is or which vendor and resource it names.
#[must_use]
pub fn attachment_scope_of(
    instance: &InstanceRecord,
    associated_resource_arn: &str,
) -> Option<&'static str> {
    let arn = ::service_common::arn::parse(associated_resource_arn)?;
    match arn.vendor {
        CASES_VENDOR => Some(CASE_ATTACHMENT_SCOPE),
        CONNECT_VENDOR => {
            let contact_id = contact_of_instance_arn(arn.resource)?;
            if instance.task_contacts.contains_key(contact_id) {
                Some(TASK_ATTACHMENT_SCOPE)
            } else if instance.chat_contacts.contains_key(contact_id) {
                Some(super::CHAT_ATTACHMENT_SCOPE)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// The contact identifier the resource field `resource` of an Amazon Connect ARN names
/// (`instance/<instanceId>/contact/<contactId>`), or `None` when it names anything else.
fn contact_of_instance_arn(resource: &str) -> Option<&str> {
    let mut elements = resource.split('/');
    if elements.next()? != INSTANCE_RESOURCE_TYPE {
        return None;
    }
    // The instance the contact belongs to; which instance a call acts on is the request's own
    // `InstanceId`, so it is not compared here.
    elements.next()?;
    if elements.next()? != CONTACT_ARN_ELEMENT {
        return None;
    }
    let contact_id = elements.next()?;
    (elements.next().is_none() && !contact_id.is_empty()).then_some(contact_id)
}

/// What `instance` allows to be attached to the resource `associated_resource_arn`: the
/// attached-files configuration of that resource's attachment scope, held to what this
/// emulator can keep.
///
/// The configuration is the instance's own ([`super::AttachedFilesConfigurationRecord`], which
/// `UpdateAttachedFilesConfiguration` writes and a scope nobody configured reports the defaults
/// of), so a narrowed size limit or a configured extension set takes effect on the very next
/// upload. The ceiling is never higher than [`MAX_ATTACHED_FILE_BYTES`], which is what this
/// emulator can hold.
///
/// The limits are the shape the Connect Participant Service reads them in, and are applied
/// through its own two judgements ([`participant::state::AttachedFileLimits`]), so one Amazon
/// Connect instance's configuration is enforced by ONE rule whichever service an attached file
/// of it arrives through.
#[must_use]
pub fn attached_file_limits(
    instance: &InstanceRecord,
    associated_resource_arn: &str,
) -> participant::state::AttachedFileLimits {
    let configuration = attachment_scope_of(instance, associated_resource_arn)
        .map(|scope| instance.attached_files_configuration(scope));
    let configured = configuration
        .as_ref()
        .and_then(|configuration| configuration.maximum_size_limit_in_bytes)
        .unwrap_or(DEFAULT_MAXIMUM_SIZE_LIMIT_IN_BYTES);
    participant::state::AttachedFileLimits {
        maximum_size_in_bytes: Some(configured.min(MAX_ATTACHED_FILE_BYTES)),
        allowed_extensions: configuration.and_then(|configuration| configuration.allowed_extensions),
    }
}

/// The path prefix every attached-file object this service publishes a URL into carries: the
/// path space of the attached-file operations themselves.
pub const ATTACHED_FILE_PATH_PREFIX: &str = "/attached-files";

/// The last element of a published attached-file URL's path, which is what keeps it off every
/// route the model binds: the modelled attached-file operations address
/// `/attached-files/{InstanceId}` and `/attached-files/{InstanceId}/{FileId}`, and a label the
/// model binds never spans a `/`, so a path one element deeper names no modelled operation at
/// all — which is what makes such a request reach the attached-file plane.
pub const ATTACHED_FILE_CONTENT_ELEMENT: &str = "content";

/// The path one attached file's object is addressed at: the instance, the file under it, and
/// the content of that file.
///
/// ONE place states the form, so the URL this service hands out and the request it serves back
/// cannot disagree about it (see [`parse_attached_file_path`]).
#[must_use]
pub fn attached_file_object_path(instance_id: &str, file_id: &str) -> String {
    format!("{ATTACHED_FILE_PATH_PREFIX}/{instance_id}/{file_id}/{ATTACHED_FILE_CONTENT_ELEMENT}")
}

/// The instance and the file a request path names, or `None` when it addresses no attached-file
/// object at all.
///
/// Read from the same elements [`attached_file_object_path`] builds the published URL out of.
/// Any signature the URL carries is not part of WHICH object it names, so it plays no part here.
#[must_use]
pub fn parse_attached_file_path(path: &str) -> Option<(String, String)> {
    let rest = path
        .strip_prefix(ATTACHED_FILE_PATH_PREFIX)?
        .strip_prefix('/')?;
    let mut elements = rest.split('/');
    let instance_id = elements.next()?;
    let file_id = elements.next()?;
    if elements.next()? != ATTACHED_FILE_CONTENT_ELEMENT || elements.next().is_some() {
        return None;
    }
    (!instance_id.is_empty() && !file_id.is_empty())
        .then(|| (instance_id.to_string(), file_id.to_string()))
}

/// The pre-signed URL one attached file's content is uploaded to (`method` `PUT`) or downloaded
/// from (`GET`), valid for `expires_in`.
///
/// Signed through the framework's URL signer, which is what makes the URL both a pre-signed one
/// and one this emulator ANSWERS: it signs for the emulator's current base URL, so the announced
/// host is the host the caller reached this service on rather than a host only AWS serves.
/// `response_disposition` (a header value from
/// [`participant::state::content_disposition_header`]) is carried in the URL's own response
/// override field, which is how a pre-signed URL states how the response that serves the content
/// must present it.
///
/// `None` only when the request cannot be signed at all, which the caller reports as a
/// server-side failure rather than handing out an address nothing answers.
#[must_use]
pub fn attached_file_url(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    method: ::http::Method,
    instance_id: &str,
    file_id: &str,
    response_disposition: Option<&str>,
    expires_in: Duration,
) -> Option<::smithy_server_runtime::SignedUrl> {
    let path = attached_file_object_path(instance_id, file_id);
    let mut request = ::smithy_server_runtime::SignedUrlRequest::new(
        method,
        ctx.identity().signing_name(),
        &path,
    );
    if let Some(disposition) = response_disposition {
        request = request.query(
            participant::state::RESPONSE_CONTENT_DISPOSITION_FIELD,
            disposition,
        );
    }
    ctx.url_signer().sign(request, expires_in).ok()
}

/// The window a published URL is signed for: the one the caller asked for, and otherwise the
/// documented default ([`DEFAULT_URL_EXPIRY_SECONDS`]).
///
/// The modelled `range 5..300` is enforced before a handler runs; the clamp keeps the signed
/// window inside it whatever reaches here.
#[must_use]
pub fn url_expiry(requested_seconds: Option<i32>) -> Duration {
    let seconds = i64::from(requested_seconds.unwrap_or(DEFAULT_URL_EXPIRY_SECONDS as i32))
        .clamp(MIN_URL_EXPIRY_SECONDS, MAX_URL_EXPIRY_SECONDS);
    Duration::from_secs(seconds as u64)
}

/// The headers an upload must carry, as `UploadUrlMetadata$HeadersToInclude` ("A map of headers
/// that should be provided when uploading the attached file") reports them: every header the
/// pre-signed URL bound into its signature, plus the length of the content the upload declared —
/// which is the length the plane holds the arriving body to.
///
/// The same list the Connect Participant Service publishes for the same kind of target, built by
/// its one builder, so an upload target of this emulator states its headers in one voice.
#[must_use]
pub fn upload_headers(
    url: &::smithy_server_runtime::SignedUrl,
    size_in_bytes: i64,
) -> BTreeMap<String, String> {
    participant::state::upload_headers(url, size_in_bytes)
        .into_iter()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An instance to hang files and configurations off; nothing here depends on the
    /// instance's own members.
    fn instance() -> InstanceRecord {
        InstanceRecord::new(
            "us-east-1",
            "4cd1aa0d-5ae8-497f-901e-e5a6892bcee8",
            "CONNECT_MANAGED",
            None,
            SystemTime::UNIX_EPOCH,
            SystemTime::UNIX_EPOCH,
        )
    }

    /// RULE: a published URL's path names the instance and the file, and nothing else is read
    /// back as one — so the address this service hands out is exactly the address its plane
    /// serves.
    #[test]
    fn a_published_path_round_trips_and_nothing_else_parses() {
        let instance_id = "4cd1aa0d-5ae8-497f-901e-e5a6892bcee8";
        let file_id = "11111111-2222-3333-4444-555555555555";
        let path = attached_file_object_path(instance_id, file_id);
        let parsed = parse_attached_file_path(&path);
        assert_eq!(
            parsed,
            Some((instance_id.to_string(), file_id.to_string())),
            "case {path:?}: expected the instance and the file back, got {parsed:?}"
        );

        // (case, the path, whether it names an attached-file object)
        for (case, candidate) in [
            ("the modelled upload route", format!("/attached-files/{instance_id}")),
            (
                "the modelled file route",
                format!("/attached-files/{instance_id}/{file_id}"),
            ),
            (
                "a path one element deeper still",
                format!("/attached-files/{instance_id}/{file_id}/content/extra"),
            ),
            (
                "another last element",
                format!("/attached-files/{instance_id}/{file_id}/bytes"),
            ),
            (
                "no file at all",
                format!("/attached-files/{instance_id}//content"),
            ),
            ("another path space", format!("/prompts/{instance_id}/x/content")),
        ] {
            let parsed = parse_attached_file_path(&candidate);
            assert!(
                parsed.is_none(),
                "case {case:?} ({candidate}): expected no attached-file object, got {parsed:?}"
            );
        }
    }

    /// RULE: the scope an upload is judged under follows the KIND of resource its
    /// `AssociatedResourceArn` names — a case, or a contact of this instance by its own
    /// channel — and an ARN naming anything else places no scope.
    #[test]
    fn the_attachment_scope_follows_the_associated_resource() {
        let mut record = instance();
        let instance_arn = record.arn.clone();
        let task_contact = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";
        record.task_contacts.insert(
            task_contact.to_string(),
            super::super::TaskContactRecord::started(
                task_contact.to_string(),
                "a task".to_string(),
                "11111111-1111-4111-8111-111111111111".to_string(),
                SystemTime::UNIX_EPOCH,
            ),
        );

        // (case, the associated resource ARN, the scope it places)
        for (case, arn, expected) in [
            (
                "a case of a cases domain",
                "arn:aws:cases:us-east-1:000000000000:domain/d1/case/c1".to_string(),
                Some(CASE_ATTACHMENT_SCOPE),
            ),
            (
                "a task contact of this instance",
                format!("{instance_arn}/contact/{task_contact}"),
                Some(TASK_ATTACHMENT_SCOPE),
            ),
            (
                "a contact this instance does not hold",
                format!("{instance_arn}/contact/11111111-2222-3333-4444-555555555555"),
                None,
            ),
            ("the instance itself", instance_arn.clone(), None),
            (
                "a resource of another vendor",
                "arn:aws:s3:::bucket/key".to_string(),
                None,
            ),
            ("no ARN at all", "not-an-arn".to_string(), None),
        ] {
            let placed = attachment_scope_of(&record, &arn);
            assert_eq!(
                placed, expected,
                "case {case:?} ({arn}): expected {expected:?}, got {placed:?}"
            );
        }
    }

    /// RULE: an upload is held to the configuration of its resource's scope, and never to more
    /// than this emulator can hold.
    #[test]
    fn the_limits_come_from_the_scopes_configuration() {
        let mut record = instance();
        let case_arn = "arn:aws:cases:us-east-1:000000000000:domain/d1/case/c1";

        // Nobody has configured the case scope: the default ceiling applies, held to what this
        // emulator keeps, and no extension is excluded.
        let limits = attached_file_limits(&record, case_arn);
        assert_eq!(
            limits.maximum_size_in_bytes,
            Some(MAX_ATTACHED_FILE_BYTES),
            "case \"unconfigured\": got {limits:?}"
        );
        assert_eq!(
            limits.allowed_extensions, None,
            "case \"unconfigured\": got {limits:?}"
        );

        // (case, the configured ceiling, the ceiling an upload is held to)
        for (case, configured, expected) in [
            ("a ceiling under the emulator's", 1_024i64, 1_024i64),
            (
                "a ceiling over it",
                MAX_ATTACHED_FILE_BYTES * 2,
                MAX_ATTACHED_FILE_BYTES,
            ),
            (
                "the emulator's own",
                MAX_ATTACHED_FILE_BYTES,
                MAX_ATTACHED_FILE_BYTES,
            ),
        ] {
            record
                .attached_files_configuration_mut(CASE_ATTACHMENT_SCOPE)
                .apply(
                    Some(configured),
                    Some(vec!["pdf".to_string()]),
                    SystemTime::UNIX_EPOCH,
                );
            let limits = attached_file_limits(&record, case_arn);
            assert_eq!(
                limits.maximum_size_in_bytes,
                Some(expected),
                "case {case:?}: expected {expected}, got {limits:?}"
            );
            assert_eq!(
                limits.allowed_extensions,
                Some(vec!["pdf".to_string()]),
                "case {case:?}: the configured extensions apply, got {limits:?}"
            );
        }
    }
}
