// SPDX-License-Identifier: CC0-1.0

//! The record that keeps one Region's GuardDuty enablement, and what a detector IS
//! the instant it comes into existence.
//!
//! A detector "is a resource that represents the GuardDuty service" of which "you can
//! have only one per account per Region", and "you must create a detector in each
//! Region where you enable the service"
//! (`smithy_query(query="doc",shape="CreateDetector")`). So a Region's endpoint serves
//! NO detector until a caller's own `CreateDetector` enables GuardDuty there: an
//! account that has not enabled the service in a Region enumerates no detectors there,
//! and every resource that hangs off a detector is addressed through the id that
//! create answered.
//!
//! The Region a create enabled is recorded
//! ([`ComAmazonawsGuarddutyGuarddutyapiserviceState::record_account_detector`]) and the
//! entry is never removed, so the partition a Region already occupies is not counted
//! twice when the account deletes its detector and creates another.

use super::*;

/// The resource portion of GuardDuty's service-linked role, the value `ServiceRole`
/// reports.
pub const GUARDDUTY_SERVICE_LINKED_ROLE: &str =
    "role/aws-service-role/guardduty.amazonaws.com/AWSServiceRoleForAmazonGuardDuty";

/// The resource portion of the Malware Protection service-linked role, the value
/// `DataSources.MalwareProtection.ServiceRole` reports. Malware Protection runs
/// under its own service principal (`malware-protection.guardduty.amazonaws.com`),
/// so this is a different role from [`GUARDDUTY_SERVICE_LINKED_ROLE`] — the model
/// calls it "The GuardDuty Malware Protection service role"
/// (`smithy_query(shape="MalwareProtectionConfigurationResult")`).
pub const MALWARE_PROTECTION_SERVICE_LINKED_ROLE: &str = "role/aws-service-role/malware-protection.guardduty.amazonaws.com/AWSServiceRoleForAmazonGuardDutyMalwareProtection";

/// The publishing frequency a detector gets when nothing names one. AWS documents
/// SIX_HOURS as the cadence a new detector exports findings on; the member's three
/// legal values come from `smithy_query(shape="FindingPublishingFrequency")`.
pub const DEFAULT_FINDING_PUBLISHING_FREQUENCY: &str = "SIX_HOURS";

impl Detector {
    /// An ENABLED detector as it stands the instant it comes into existence: the
    /// service-linked roles GuardDuty reads the account through, the default
    /// publishing frequency, the feature set a detector comes up with
    /// ([`default_features`]) and nothing else — no findings, no filters, no lists,
    /// no members and no administrator.
    ///
    /// The ONE place a detector record is built — a caller's own `CreateDetector` is
    /// the only thing that gives a Region its detector — so every detector comes into
    /// existence alike. Only what the REQUEST states — the status, the frequency, the
    /// features and the tags — is written over it afterwards, by the create.
    pub fn enabled(id: String, region: String, now: i64) -> Self {
        Self {
            id,
            region,
            status: ENABLED.to_string(),
            // GuardDuty reads the account's data through its own service-linked
            // role; the account id and partition come from `engine::emulator_arn`.
            service_role: ::engine::emulator_arn("iam", "", GUARDDUTY_SERVICE_LINKED_ROLE),
            // Malware Protection reads through its OWN service-linked role, under
            // its own service principal.
            malware_protection_service_role: ::engine::emulator_arn(
                "iam",
                "",
                MALWARE_PROTECTION_SERVICE_LINKED_ROLE,
            ),
            finding_publishing_frequency: Some(DEFAULT_FINDING_PUBLISHING_FREQUENCY.to_string()),
            features: default_features(now),
            tags: BTreeMap::new(),
            created_at_millis: now,
            updated_at_millis: now,
            findings: BTreeMap::new(),
            filters: BTreeMap::new(),
            publishing_destinations: BTreeMap::new(),
            threat_intel_sets: BTreeMap::new(),
            investigations: BTreeMap::new(),
            trusted_entity_sets: BTreeMap::new(),
            threat_entity_sets: BTreeMap::new(),
            ip_sets: BTreeMap::new(),
            // Malware Protection scans every eligible resource and retains no
            // snapshot until `UpdateMalwareScanSettings` says otherwise.
            malware_scan_settings: MalwareScanSettings::default(),
            // A new detector administers nobody: `CreateMembers` is what records a
            // member account against it.
            members: BTreeMap::new(),
            // And nobody administers it: an invitation is delivered to this account
            // by another account's `InviteMembers`, and accepting one is what
            // establishes the administrator relationship.
            received_invitations: BTreeMap::new(),
            administrator: None,
            // Nothing is auto-enabled for the organization's accounts until an
            // `UpdateOrganizationConfiguration` says so.
            organization: OrganizationConfiguration::default(),
        }
    }
}

impl ComAmazonawsGuarddutyGuarddutyapiserviceState {
    /// Record `id` as the detector a `CreateDetector` enabled `region`'s GuardDuty
    /// with.
    ///
    /// Written where a Region is GIVEN its one detector, which is only ever that
    /// create. The entry outlives the detector it names: a Region whose detector was
    /// deleted keeps the store partition it already occupied, so a create-then-delete
    /// cycle over invented Region strings cannot add a partition per cycle.
    ///
    /// The create refuses past [`Self::detector_regions_exhausted`] before it reaches
    /// this, which is the bound on the index this writes: a Region already holding an
    /// entry re-uses its own, and a new one is taken only while the store will
    /// partition again.
    pub fn record_account_detector(&mut self, region: &str, id: &str) {
        self.account_detector_ids
            .insert(region.to_string(), id.to_string());
    }

    /// Drop the detector `region`'s endpoint serves for `id`, reporting whether there
    /// was one to drop.
    ///
    /// Dropping the detector drops the findings, filters, lists, destinations,
    /// investigations and members it owns, which is the cascade GuardDuty performs,
    /// and the idempotency mappings that named it stop resolving — a replayed
    /// `CreateDetector` must not answer with a detector id that no longer exists.
    ///
    /// The Region's entry ([`Self::account_detector_ids`]) is LEFT naming the deleted
    /// id: it records that GuardDuty was enabled there, and the Region keeps the store
    /// partition it already occupied — [`Self::detector_regions_exhausted`] counts it
    /// either way — so a delete frees no partition and the two maps are bounded by
    /// the same ceiling.
    pub fn remove_detector_in(&mut self, region: &str, id: &str) -> bool {
        if self.detector_in(region, id).is_none() {
            return false;
        }
        self.detectors.remove(id);
        self.forget_client_tokens_for(id);
        true
    }
}

