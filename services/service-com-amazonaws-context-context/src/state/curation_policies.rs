// SPDX-License-Identifier: CC0-1.0

//! The curation-policy resource of this service's store.
//!
//! A curation policy is two things at once: the WORKING COPY a caller edits, guarded
//! by the opaque `revisionId` every read hands back, and the published versions
//! frozen from it. Both live on one record, because a published version IS the
//! working copy as it stood when it was published, and every read of the resource
//! projects one or the other.
//!
//! The derivation helpers (the id, the ARN, a fresh revision token, the reported
//! projection) live beside the record rather than in one operation's file, because
//! several operations read them and each is a property of the STORE rather than of a
//! single request.

use std::collections::{BTreeMap, BTreeSet};
use std::time::SystemTime;

use super::*;
use crate::ops::types::CurationPolicySummary;

/// The sequence a curation-policy page cursor names, so a cursor minted for one
/// collection cannot be replayed against another.
const CURATION_POLICY_PAGE_TOKEN_PREFIX: &str = "curation-policies:";

/// The ARN resource type a curation policy is published under —
/// `CurationPolicyArnString`'s pattern is `…:curation-policy/<id>`.
pub const CURATION_POLICY_ARN_RESOURCE: &str = "curation-policy";

/// The prefix of a `CurationPolicyId`, as the model's own examples write one
/// (`pol-6b8d0f2a4c1e4b7d9a3c5e7f1b3d5a8c`, in a proposal's `triggeringPolicies`).
pub const CURATION_POLICY_ID_PREFIX: &str = "pol-";

/// `CurationPolicyStatus`: "The policy has never been published, so no agent context
/// enforces it."
pub const CURATION_POLICY_STATUS_DRAFT: &str = "DRAFT";

/// `CurationPolicyStatus`: "The policy has a published version, which the agent
/// contexts associated with it enforce."
pub const CURATION_POLICY_STATUS_ACTIVE: &str = "ACTIVE";

/// `CurationPolicyStatus`: "The policy is deleted. Nothing enforces it, and only
/// GetCurationPolicy still returns it."
pub const CURATION_POLICY_STATUS_DELETED: &str = "DELETED";

/// The highest version number a published version can be reported under.
///
/// `CurationPolicyVersionString` is "A published version number, as a decimal string"
/// of 1 to 6 characters matching `^[1-9][0-9]{0,5}$`, so 999999 is the last version a
/// policy can report `lastPublishedVersion` for and the last one a read can name.
pub const MAX_CURATION_POLICY_VERSION: u32 = 999_999;

/// The quota a publication past [`MAX_CURATION_POLICY_VERSION`] would exceed, for the
/// `quotaCode` its refusal carries.
pub const VERSIONS_PER_CURATION_POLICY_QUOTA_CODE: &str = "versions-per-curation-policy";

/// The `version` value that names the WORKING COPY rather than a published version:
/// `CurationPolicyVersion`'s pattern is `^(DRAFT|[1-9][0-9]{0,5})$`, and its doc is
/// "`DRAFT` for the working copy, or a published version number."
pub const WORKING_COPY_VERSION: &str = "DRAFT";

/// The smallest `autoRejectAfterSeconds` the service accepts, from the member's own
/// doc: "Valid range: 86,400 (1 day) to 15,552,000 (180 days)."
pub const MIN_AUTO_REJECT_AFTER_SECONDS: i64 = 86_400;

/// The largest one, from the same sentence.
pub const MAX_AUTO_REJECT_AFTER_SECONDS: i64 = 15_552_000;

/// How many curation policies this store holds before `CreateCurationPolicy`
/// refuses, for the same reason as [`MAX_AGENT_CONTEXTS`]: the emulator's OWN ceiling
/// on a caller looping on create, set far above any workflow an emulator serves.
pub const MAX_CURATION_POLICIES: usize = 10_000;

/// One published version of a curation policy: the working copy as it stood when the
/// version was published.
///
/// `CurationPolicyVersionString`'s doc: "Each CreateCurationPolicyVersion call
/// creates the next version as an immutable snapshot", so nothing here changes once
/// it is stored.
#[derive(Debug, Clone)]
pub struct PublishedCurationPolicy {
    pub name: String,
    pub description: Option<String>,
    pub policy_document: String,
    pub auto_reject_after_seconds: Option<i64>,
    /// The working copy's `revisionId` from the instant this version was published,
    /// which is the token the publication established on the working copy too.
    pub revision_id: String,
    /// When the version was published, which is the last instant this snapshot
    /// changed.
    pub published_at: SystemTime,
}

/// A stored curation policy: everything `CreateCurationPolicy` persisted, which every
/// read of the resource projects.
#[derive(Debug, Clone)]
pub struct StoredCurationPolicy {
    pub id: String,
    pub arn: String,
    pub name: String,
    pub description: Option<String>,
    pub policy_document: String,
    pub auto_reject_after_seconds: Option<i64>,
    /// The working copy's opaque revision token, which an update must still match.
    pub revision_id: String,
    pub status: String,
    /// The versions published from this policy, by version number.
    pub versions: BTreeMap<u32, PublishedCurationPolicy>,
    pub tags: BTreeMap<String, String>,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
    /// Position in this store's insertion order, so a listing pages deterministically.
    pub seq: u64,
}

impl StoredCurationPolicy {
    /// `lastPublishedVersion`: "Newest published version. Absent until the policy's
    /// first version is created (a DRAFT that has never been published has no
    /// version)."
    pub fn last_published_version(&self) -> Option<String> {
        self.versions.keys().next_back().map(u32::to_string)
    }

    /// The number the next publication would freeze this working copy under.
    ///
    /// `CurationPolicyVersionString` is "A published version number, as a decimal
    /// string ("1", "2", and so on). Each CreateCurationPolicyVersion call creates the
    /// next version", so a policy that has published none would publish version 1 and
    /// every later publication continues from the newest.
    pub fn next_version(&self) -> u32 {
        self.versions
            .keys()
            .next_back()
            .map_or(1, |newest| newest.saturating_add(1))
    }

    /// Freeze the working copy as the next published version, and answer the number it
    /// was published under.
    ///
    /// "Publishes a curation policy's working copy as a new, immutable version", so the
    /// snapshot holds the working copy's members exactly as they stand. The resource
    /// itself changes with it: its status becomes ACTIVE ("The policy has a published
    /// version, which the agent contexts associated with it enforce"), `updatedAt` is
    /// "when the resource last changed", and the working copy takes a fresh
    /// `revisionId` — the opaque token the NEXT write of the working copy has to
    /// present, which this change advances as every change to the resource does.
    pub fn publish(&mut self, now: SystemTime) -> u32 {
        let version = self.next_version();
        let revision_id = mint_revision_id();
        self.versions.insert(
            version,
            PublishedCurationPolicy {
                name: self.name.clone(),
                description: self.description.clone(),
                policy_document: self.policy_document.clone(),
                auto_reject_after_seconds: self.auto_reject_after_seconds,
                revision_id: revision_id.clone(),
                published_at: now,
            },
        );
        self.revision_id = revision_id;
        self.status = CURATION_POLICY_STATUS_ACTIVE.to_string();
        self.updated_at = write_instant(now, self.updated_at);
        version
    }

    /// Whether this record is the DELETED tombstone a delete left behind, which
    /// `CurationPolicyStatus` describes as "The policy is deleted. Nothing enforces it,
    /// and only GetCurationPolicy still returns it" — so every operation but a read
    /// refuses it.
    pub fn is_deleted(&self) -> bool {
        self.status == CURATION_POLICY_STATUS_DELETED
    }

    /// Mark the policy deleted, leaving the tombstone `GetCurationPolicy` still
    /// answers for.
    ///
    /// "After the delete, GetCurationPolicy returns the policy with status DELETED,
    /// and ListCurationPolicies doesn't return it", so the record stays where it is
    /// and only its status moves; `updatedAt` is "when the resource last changed",
    /// which this is. The working copy's `revisionId` stays as it stood: the token is
    /// what the NEXT write of the working copy presents, and a deleted policy takes
    /// none.
    pub fn delete(&mut self, now: SystemTime) {
        self.status = CURATION_POLICY_STATUS_DELETED.to_string();
        self.updated_at = write_instant(now, self.updated_at);
    }

    /// Apply an edit to the working copy, and answer the fresh `revisionId` it now
    /// carries.
    ///
    /// `UpdateCurationPolicy` "updates only the members that you include. You can't use
    /// it to clear an optional member", so an absent member leaves the stored one
    /// where it is. The edit mints a new `revisionId` — the token the next write has to
    /// present — and moves `updatedAt`, which is "when the resource last changed".
    pub fn edit(&mut self, patch: CurationPolicyEdit, now: SystemTime) -> String {
        if let Some(name) = patch.name {
            self.name = name;
        }
        if let Some(description) = patch.description {
            // `description`'s doc across this service: "An empty string is the same as
            // none."
            self.description = stored_description(Some(description));
        }
        if let Some(policy_document) = patch.policy_document {
            self.policy_document = policy_document;
        }
        if let Some(seconds) = patch.auto_reject_after_seconds {
            self.auto_reject_after_seconds = Some(seconds);
        }
        self.revision_id = mint_revision_id();
        self.updated_at = write_instant(now, self.updated_at);
        self.revision_id.clone()
    }

    /// The condensed projection `ListCurationPolicies` reports.
    ///
    /// `CurationPolicySummary`'s doc: "A summary of a curation policy … It omits the
    /// full resource's `description` and `policyDocument`", so the shape carries the
    /// working copy's identity, window, revision and status and nothing else.
    pub fn summary(&self) -> CurationPolicySummary {
        CurationPolicySummary {
            id: self.id.clone(),
            arn: self.arn.clone(),
            name: self.name.clone(),
            last_published_version: self.last_published_version(),
            revision_id: self.revision_id.clone(),
            created_at: timestamp(self.created_at),
            updated_at: timestamp(self.updated_at),
            auto_reject_after_seconds: self.auto_reject_after_seconds,
            status: self.status.clone(),
        }
    }

    /// The WORKING COPY as a read reports it.
    pub fn working_copy(&self) -> ReportedCurationPolicy {
        ReportedCurationPolicy {
            id: self.id.clone(),
            arn: self.arn.clone(),
            name: self.name.clone(),
            last_published_version: self.last_published_version(),
            revision_id: self.revision_id.clone(),
            created_at: self.created_at,
            updated_at: self.updated_at,
            auto_reject_after_seconds: self.auto_reject_after_seconds,
            description: self.description.clone(),
            policy_document: self.policy_document.clone(),
            status: self.status.clone(),
        }
    }

    /// The policy at the requested `version`, or `None` when the value names a
    /// version this policy has never published.
    ///
    /// An absent `version` and `DRAFT` both name the working copy ("If you omit it,
    /// AWS Context returns the working copy"); a number names the immutable snapshot
    /// that version froze, so its own members are what the read reports, while the
    /// policy's identity, status and newest published version stay the resource's.
    pub fn at_version(&self, version: Option<&str>) -> Option<ReportedCurationPolicy> {
        let Some(version) = version.filter(|value| *value != WORKING_COPY_VERSION) else {
            return Some(self.working_copy());
        };
        let published = self.versions.get(&version.parse::<u32>().ok()?)?;
        Some(ReportedCurationPolicy {
            name: published.name.clone(),
            revision_id: published.revision_id.clone(),
            // The snapshot has not changed since it was published, whatever the
            // working copy did afterwards.
            updated_at: published.published_at,
            auto_reject_after_seconds: published.auto_reject_after_seconds,
            description: published.description.clone(),
            policy_document: published.policy_document.clone(),
            ..self.working_copy()
        })
    }
}

/// The members an `UpdateCurationPolicy` request replaces on the working copy.
///
/// Each is `Some` only when the request carried it: "This operation updates only the
/// members that you include. You can't use it to clear an optional member."
#[derive(Debug, Default, Clone)]
pub struct CurationPolicyEdit {
    pub name: Option<String>,
    pub description: Option<String>,
    pub policy_document: Option<String>,
    pub auto_reject_after_seconds: Option<i64>,
}

/// One curation policy as a read reports it: the working copy, or a published
/// snapshot.
///
/// `CreateCurationPolicy` and `GetCurationPolicy` each generate their OWN output
/// struct from the model, and the model gives both the same eleven members — so the
/// projection is computed once into this shape and instantiated with the shape the
/// calling operation answers in ([`crate::curation_policy_output`]), rather than
/// copied where the copies could drift.
#[derive(Debug, Clone)]
pub struct ReportedCurationPolicy {
    pub id: String,
    pub arn: String,
    pub name: String,
    pub last_published_version: Option<String>,
    pub revision_id: String,
    pub created_at: SystemTime,
    pub updated_at: SystemTime,
    pub auto_reject_after_seconds: Option<i64>,
    pub description: Option<String>,
    pub policy_document: String,
    pub status: String,
}

impl ComAmazonawsContextContextState {
    /// Mint a `curationPolicyId` no stored curation policy holds.
    pub fn mint_curation_policy_id(&self) -> String {
        loop {
            let candidate = format!("{CURATION_POLICY_ID_PREFIX}{}", fresh_hex32());
            if !self.curation_policies.contains_key(&candidate) {
                return candidate;
            }
        }
    }

    /// The stored curation policy a `CurationPolicyIdentifier` — a bare id or a full
    /// ARN — addresses.
    pub fn curation_policy(&self, identifier: &str) -> Option<&StoredCurationPolicy> {
        self.curation_policies
            .get(curation_policy_id_of(identifier))
    }

    /// The ids of the agent contexts still associated with the curation policy
    /// `curation_policy_id`, in ascending order so a refusal that reports them reads
    /// the same way whatever order the store holds them in.
    ///
    /// `curationPolicyIds` addresses each policy "by its ID … or its full ARN", so
    /// every stored association is compared by the id it names.
    pub fn agent_contexts_enforcing_curation_policy(
        &self,
        curation_policy_id: &str,
    ) -> Vec<String> {
        let mut ids: Vec<String> = self
            .agent_contexts
            .values()
            .filter(|context| {
                context
                    .curation_policy_ids
                    .iter()
                    .any(|identifier| curation_policy_id_of(identifier) == curation_policy_id)
            })
            .map(|context| context.id.clone())
            .collect();
        ids.sort();
        ids
    }

    /// One page of the curation-policy listing: the stored policies the request's
    /// filters admit, at most `page_size` of them, and the token the NEXT page
    /// resumes after — `None` when nothing is left over. The whole answer is `None`
    /// when `next_token` is a value this store did not mint, which the caller refuses.
    ///
    /// The filters come from the operation's own contract. A DELETED policy is never
    /// among them (`CurationPolicyStatusFilter`: "Deleted policies are never listed",
    /// and the status itself is "Nothing enforces it, and only GetCurationPolicy still
    /// returns it"); `status` keeps only the policies standing in the status it names
    /// ("If you omit it, policies in both statuses are returned"); and `agent_context_id`
    /// keeps only the policies that agent context is associated with, while an
    /// identifier naming no agent context of this account "returns an empty page
    /// instead of an error".
    ///
    /// The walk itself is the one every listing of this service shares, over the same
    /// total order (last changed first, the insertion sequence breaking a tie), which
    /// is what makes a cursor over it sound.
    pub fn curation_policy_page(
        &self,
        agent_context_id: Option<&str>,
        status: Option<&str>,
        next_token: Option<&str>,
        page_size: usize,
    ) -> Option<(Vec<CurationPolicySummary>, Option<String>)> {
        let resume_after = match next_token {
            None => None,
            Some(token) => Some(decode_page_cursor(
                &self.page_token_key,
                CURATION_POLICY_PAGE_TOKEN_PREFIX,
                token,
            )?),
        };
        let associated = match agent_context_id {
            None => None,
            Some(identifier) => {
                let Some(context) = self.agent_contexts.get(agent_context_id_of(identifier))
                else {
                    return Some((Vec::new(), None));
                };
                // An association is stored as the identifier the request carried, so
                // each is read back as the id it names whichever form that was.
                Some(
                    context
                        .curation_policy_ids
                        .iter()
                        .map(|associated| curation_policy_id_of(associated).to_string())
                        .collect::<BTreeSet<String>>(),
                )
            }
        };
        let (page, resume_at) = page_of(
            self.curation_policies
                .values()
                .filter(|record| record.status != CURATION_POLICY_STATUS_DELETED)
                .filter(|record| status.is_none_or(|wanted| record.status == wanted))
                .filter(|record| {
                    associated
                        .as_ref()
                        .is_none_or(|ids| ids.contains(&record.id))
                })
                .map(|record| (record_cursor(record.updated_at, record.seq), record)),
            resume_after,
            page_size,
        );
        Some((
            page.iter().map(|record| record.summary()).collect(),
            resume_at.map(|cursor| {
                encode_page_cursor(
                    &self.page_token_key,
                    CURATION_POLICY_PAGE_TOKEN_PREFIX,
                    cursor,
                )
            }),
        ))
    }
}

/// `arn:aws:context:<region>:<account>:curation-policy/<id>` —
/// `CurationPolicyArnString`'s pattern.
pub fn curation_policy_arn(region: &str, curation_policy_id: &str) -> String {
    ::engine::emulator_arn(
        ARN_SERVICE,
        region,
        &format!("{CURATION_POLICY_ARN_RESOURCE}/{curation_policy_id}"),
    )
}

/// The `curationPolicyId` a `CurationPolicyIdentifier` names, by the same rule as
/// [`agent_context_id_of`]: the identifier itself, or the id that follows the
/// resource type when the caller sent the full ARN form.
pub fn curation_policy_id_of(identifier: &str) -> &str {
    resource_id_of(identifier, CURATION_POLICY_ARN_RESOURCE)
}

/// A fresh `CurationPolicyRevision` for a working copy that has just changed.
///
/// The shape's doc is "An opaque revision token … AWS Context generates it and
/// compares it exactly. Printable ASCII, 1 to 64 characters. It isn't a resource ID",
/// so the value is a fresh version-4 UUID — drawn, like every other id of this
/// service, through `emulator_telemetry`'s uuid-backed id newtype rather than from a
/// generator written here.
pub fn mint_revision_id() -> String {
    ::emulator_telemetry::BatchId::random().as_str().to_string()
}

/// Why a requested `autoRejectAfterSeconds` cannot be stored, or `None` when it can.
///
/// The member's own doc narrows it to "86,400 (1 day) to 15,552,000 (180 days)",
/// which is tighter than the `@range(1..15552000)` its shape models — so the boundary
/// walk admits a window the service does not, and a handler that takes the member is
/// where the documented floor is applied.
pub fn auto_reject_after_seconds_rejection(
    requested: Option<i64>,
) -> Option<ValidationException> {
    let seconds = requested?;
    (!(MIN_AUTO_REJECT_AFTER_SECONDS..=MAX_AUTO_REJECT_AFTER_SECONDS).contains(&seconds)).then(
        || {
            value_out_of_range(
                "autoRejectAfterSeconds",
                MIN_AUTO_REJECT_AFTER_SECONDS,
                MAX_AUTO_REJECT_AFTER_SECONDS,
            )
        },
    )
}

/// The modelled 404 for a version a curation policy has never published.
///
/// `version`'s doc is "The version to return: `DRAFT` for the working copy, or a
/// published version number", so a well-formed number no snapshot answers to
/// addresses a resource this account does not hold. The sentence names the policy the
/// request addressed and the version it asked that policy for, which is the whole
/// reference the caller sent.
pub fn curation_policy_version_not_found(
    curation_policy_id: &str,
    version: &str,
) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: format!(
            "{} {curation_policy_id} has no version {version}",
            resource_noun(RESOURCE_TYPE_CURATION_POLICY)
        ),
        resource_id: Some(curation_policy_id.to_string()),
        resource_type: Some(RESOURCE_TYPE_CURATION_POLICY.to_string()),
    }
}

/// The modelled 409 for a write that presents a `revisionId` which is not the one the
/// working copy currently carries.
///
/// `revisionId` is "The revisionId of the working copy …, as last read. A working copy
/// whose revision has since advanced is a ConflictException", so the sentence names the
/// policy the request addressed and the token it presented — the whole reference the
/// caller sent, which is what a caller comparing it to the token a fresh read reports
/// needs to see.
pub fn curation_policy_revision_conflict(
    curation_policy_id: &str,
    revision_id: &str,
) -> ConflictException {
    conflict(
        RESOURCE_TYPE_CURATION_POLICY,
        curation_policy_id,
        format!(
            "Revision conflict on policy {curation_policy_id} (expected \
             revisionId={revision_id})"
        ),
    )
}

/// Why a requested `policyDocument` cannot be stored, or `None` when it can.
///
/// `policyDocument` is "The policy's rules, as a Cedar policy document": ONE static
/// Cedar policy, read by the Cedar language's own implementation (`cedar_policy`, the
/// parser the language publishes) rather than by a text scan written here. A document
/// that parser cannot read as a single static policy is refused by naming the member,
/// with the parser's own reason for THIS document after the fixed sentence — so a
/// caller reads back what about the text was rejected rather than only that something
/// was.
pub fn policy_document_rejection(policy_document: &str) -> Option<ValidationException> {
    let reason = ::cedar_policy::Policy::parse(None, policy_document)
        .err()?
        .to_string();
    Some(field_validation(
        "policyDocument",
        format!("policyDocument must be a single well-formed static Cedar policy: {reason}"),
    ))
}

/// The modelled 409 for deleting a curation policy an agent context still enforces.
///
/// "While the policy is associated with any agent context, the request fails with
/// ConflictException. Disassociate it with DisassociateCurationPolicy first" — so the
/// sentence names the policy the request addressed and the call that clears the
/// association, while `resourceId` reports the agent contexts that CAUSED the conflict.
pub fn curation_policy_in_use_conflict(
    curation_policy_id: &str,
    agent_context_ids: &[String],
) -> ConflictException {
    conflict(
        RESOURCE_TYPE_AGENT_CONTEXT,
        &agent_context_ids.join(","),
        format!(
            "Curation policy {curation_policy_id} is associated with one or more agent \
             contexts. Disassociate it with DisassociateCurationPolicy, and then retry \
             the request."
        ),
    )
}

/// The modelled 409 for a write addressed to a policy that is DELETED, which
/// `CurationPolicyStatus` describes as "The policy is deleted. Nothing enforces it, and
/// only GetCurationPolicy still returns it" — so a read still answers for it and
/// nothing else does.
pub fn curation_policy_deleted_conflict(curation_policy_id: &str) -> ConflictException {
    conflict(
        RESOURCE_TYPE_CURATION_POLICY,
        curation_policy_id,
        format!(
            "Curation policy {curation_policy_id} is {CURATION_POLICY_STATUS_DELETED} and \
             can't be changed."
        ),
    )
}

/// The modelled 402 for a publication that would mint a version number past
/// [`MAX_CURATION_POLICY_VERSION`], which the resource could no longer report.
pub fn curation_policy_version_quota_exceeded(
    curation_policy_id: &str,
) -> ServiceQuotaExceededException {
    ServiceQuotaExceededException {
        message: format!(
            "Curation policy {curation_policy_id} already holds the maximum of \
             {MAX_CURATION_POLICY_VERSION} published versions."
        ),
        quota_code: Some(VERSIONS_PER_CURATION_POLICY_QUOTA_CODE.to_string()),
        service_code: Some(SERVICE_CODE.to_string()),
        resource_id: Some(curation_policy_id.to_string()),
        resource_type: Some(RESOURCE_TYPE_CURATION_POLICY.to_string()),
    }
}

/// Project a reported curation policy into one of the output shapes that report the
/// whole resource.
#[macro_export]
macro_rules! curation_policy_output {
    ($shape:ident, $reported:expr) => {{
        let reported: &$crate::state::ReportedCurationPolicy = $reported;
        $shape {
            id: reported.id.clone(),
            arn: reported.arn.clone(),
            name: reported.name.clone(),
            last_published_version: reported.last_published_version.clone(),
            revision_id: reported.revision_id.clone(),
            created_at: $crate::state::timestamp(reported.created_at),
            updated_at: $crate::state::timestamp(reported.updated_at),
            auto_reject_after_seconds: reported.auto_reject_after_seconds,
            description: reported.description.clone(),
            policy_document: reported.policy_document.clone(),
            status: reported.status.clone(),
        }
    }};
}
