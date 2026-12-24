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

use std::collections::BTreeMap;
use std::time::SystemTime;

use super::*;

/// The ARN resource type a curation policy is published under —
/// `CurationPolicyArnString`'s pattern is `…:curation-policy/<id>`.
pub const CURATION_POLICY_ARN_RESOURCE: &str = "curation-policy";

/// The prefix of a `CurationPolicyId`, as the model's own examples write one
/// (`pol-6b8d0f2a4c1e4b7d9a3c5e7f1b3d5a8c`, in a proposal's `triggeringPolicies`).
pub const CURATION_POLICY_ID_PREFIX: &str = "pol-";

/// `CurationPolicyStatus`: "The policy has never been published, so no agent context
/// enforces it."
pub const CURATION_POLICY_STATUS_DRAFT: &str = "DRAFT";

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
    /// The working copy's `revisionId` at the instant this version was published.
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
            "{} {curation_policy_id} has no version {version}.",
            resource_noun(RESOURCE_TYPE_CURATION_POLICY)
        ),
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
