// SPDX-License-Identifier: CC0-1.0

//! The AUDIT RECORD one request of this service leaves behind.
//!
//! Every call that resolves, writes or refuses a resource emits one record naming the
//! operation, the identity that made the call, what it asked for and how it was answered
//! ([`AuditOutcome`]). Every field of it is request-derived, so each is bounded and stripped
//! of the control characters that would forge a second record ([`audit_field`]); the record
//! carries no credential and no body.

use super::*;

/// Longest request-derived value one audit field carries.
///
/// A SigV4 access key id, a request path and a resource name are all
/// caller-controlled, so an unbounded echo would let one request emit an
/// arbitrarily long log line.
pub(super) const MAX_AUDIT_FIELD: usize = 256;

/// What the `resource` field reads as when the call resolved no resource.
pub const AUDIT_NO_RESOURCE: &str = "-";

/// A request-derived value as it may appear in an audit record: control
/// characters (above all CR and LF, which would forge a second record) replaced,
/// and the whole value bounded by [`MAX_AUDIT_FIELD`] on a character boundary.
pub(super) fn audit_field(value: &str) -> String {
    value
        .chars()
        .map(|character| if character.is_control() { '.' } else { character })
        .take(MAX_AUDIT_FIELD)
        .collect()
}

/// What a call answered, as the one closed set [`audit`] records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditOutcome {
    /// A report group was minted and stored.
    ReportGroupCreated,
    /// A report group's settings were changed and stored.
    ReportGroupUpdated,
    /// A report group was removed from the store.
    ReportGroupDeleted,
    /// A compute fleet was minted and stored.
    FleetCreated,
    /// A compute fleet's settings were changed and stored.
    FleetUpdated,
    /// A compute fleet's deletion was started: the fleet is `PENDING_DELETION` until
    /// the clock makes its removal from the store due.
    FleetDeleted,
    /// The request was refused as invalid (400 `InvalidInputException`).
    ValidationRefused,
    /// The caller's own identity-based policies do not allow the action the request asked
    /// for on the resource it addressed (403 `AccessDeniedException`), so nothing was read
    /// or written for it ([`identity_authorization`]).
    AuthorizationRefused,
    /// A resource of that name already exists (400
    /// `ResourceAlreadyExistsException`).
    AlreadyExists,
    /// An account quota — the service's, or this emulator's own ceiling — was met
    /// (400 `AccountLimitExceededException`).
    QuotaExceeded,
    /// A build project was minted and stored.
    ProjectCreated,
    /// A build project's settings were changed and stored.
    ProjectUpdated,
    /// A build project was removed from the store, with the resource-based policy
    /// attached to it.
    ProjectDeleted,
    /// A batch build was removed from the store, with the builds of that batch.
    BuildBatchDeleted,
    /// A build was removed from the store, with its place in its project's index.
    BuildDeleted,
    /// A batch build that was still running was ended by a caller.
    BuildBatchStopped,
    /// A batch build that had failed was restarted by a caller, which runs its build
    /// groups again.
    BuildBatchRetried,
    /// No resource of that name exists (400 `ResourceNotFoundException`).
    NotFound,
    /// A resource-based policy was stored against a resource's ARN.
    ResourcePolicyStored,
    /// A resource-based policy was removed from a resource's ARN, which unshares that
    /// resource.
    ResourcePolicyDeleted,
}

impl AuditOutcome {
    /// The stable token this outcome is logged as.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReportGroupCreated => "report-group-created",
            Self::ReportGroupUpdated => "report-group-updated",
            Self::ReportGroupDeleted => "report-group-deleted",
            Self::FleetCreated => "fleet-created",
            Self::FleetUpdated => "fleet-updated",
            Self::FleetDeleted => "fleet-deleted",
            Self::ValidationRefused => "validation-refused",
            Self::AuthorizationRefused => "authorization-refused",
            Self::AlreadyExists => "already-exists",
            Self::QuotaExceeded => "quota-exceeded",
            Self::ProjectCreated => "project-created",
            Self::ProjectUpdated => "project-updated",
            Self::ProjectDeleted => "project-deleted",
            Self::BuildBatchDeleted => "build-batch-deleted",
            Self::BuildDeleted => "build-deleted",
            Self::BuildBatchStopped => "build-batch-stopped",
            Self::BuildBatchRetried => "build-batch-retried",
            Self::NotFound => "not-found",
            Self::ResourcePolicyStored => "resource-policy-stored",
            Self::ResourcePolicyDeleted => "resource-policy-deleted",
        }
    }
}

/// One structured audit record for a state-changing call: which operation, the
/// identity the request presented, what it was addressed to, the resource it
/// resolved and the outcome. The `tracing` subscriber supplies the timestamp.
///
/// There is no network peer in the record because a Smithy handler is not given
/// one: the request's parts carry its method, URI, headers and extensions, and
/// nothing in this framework puts a peer address in them, so the presented
/// credential is what identifies the caller. Never the credential itself — only
/// the access key id — and deliberately metadata only: no tag, buildspec or
/// export destination is logged, so a caller's own data never reaches the log.
/// Every interpolated value is request-derived, so [`audit_field`] bounds it and
/// replaces the control characters that would otherwise let one request forge a
/// second record.
pub fn audit(
    operation: &str,
    parts: &::http::request::Parts,
    outcome: AuditOutcome,
    resource: Option<&str>,
) {
    ::tracing::info!(
        target: "emulator::audit",
        service = ARN_NAMESPACE,
        operation = %audit_field(operation),
        access_key_id = %audit_field(&request_access_key_id(parts)),
        request_target = %audit_field(&format!("{} {}", parts.method, parts.uri.path())),
        resource = %audit_field(resource.unwrap_or(AUDIT_NO_RESOURCE)),
        outcome = outcome.as_str(),
        "codebuild api call"
    );
}
