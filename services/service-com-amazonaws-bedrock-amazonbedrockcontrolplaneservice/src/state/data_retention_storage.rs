// SPDX-License-Identifier: CC0-1.0

//! The RETENTION STORAGE family: the record a scope's retention storage write stores for one
//! model provider, the cross-member rule every such write is held to, and the ONE projection
//! every retention-storage-returning operation reports it through.
//!
//! One file for the family because the write and the read report the SAME field set — the
//! model declares `PutProjectDataRetentionStorageResponse` and
//! `GetProjectDataRetentionStorageResponse` with the same members
//! (`smithy_query(query="operation",operation="PutProjectDataRetentionStorage,GetProjectDataRetentionStorage")`)
//! — so the record, the lookups over it and the projection of it belong together rather than
//! in one operation's file. The cross-member rule a write is held to lives here for the same
//! reason the guardrail content-filter rule does: the account-, organization- and
//! project-scoped writes carry the same two members and are held to the same rule, so there
//! is one statement of it rather than one per operation.
//!
//! Whether the destination resources a `customer_managed` configuration names are ones this
//! service could deliver into is NOT decided here but in
//! [`super::data_retention_destinations`], for the reason [`super::model_source`] keeps its
//! question apart: deciding it means asking the services that OWN buckets and keys, while the
//! record the answer is reported beside lives here.

use super::*;

/// `DataRetentionStorageScope` — "The named project addressed by the request"
/// (`smithy_query(query="shape",shape="DataRetentionStorageScope")`), the scope the
/// project-scoped retention storage operations address.
pub const DATA_RETENTION_STORAGE_SCOPE_PROJECT: &str = "project";

/// `DataRetentionStorageDestination` — "Retained data uses Amazon-managed storage. Do not
/// provide `storageConfiguration`"
/// (`smithy_query(query="shape",shape="DataRetentionStorageDestination")`).
pub const STORAGE_DESTINATION_AMAZON_MANAGED: &str = "amazon_managed";

/// `DataRetentionStorageDestination` — "Stores retained data in the Amazon S3 bucket you
/// specify and encrypts it with the AWS KMS key you specify. You must provide
/// `storageConfiguration`".
pub const STORAGE_DESTINATION_CUSTOMER_MANAGED: &str = "customer_managed";

/// What a retention storage write answers for a `customer_managed` destination that carries
/// no `storageConfiguration`.
///
/// RECORDED behaviour: the corpus records Amazon Bedrock refusing that request with this
/// sentence, which states the rule the member itself documents — "Destination bucket and key.
/// Required when storageDestination is customer_managed; rejected with ValidationException
/// when amazon_managed"
/// (`smithy_query(query="doc",shape="PutProjectDataRetentionStorageRequest",
/// member="storageConfiguration")`) — naming the two members and the enum value by their
/// MODELLED spelling, beside the three members a configuration carries
/// (`smithy_query(query="shape",shape="DataRetentionStorageConfiguration")`). Wholly FIXED
/// text: it carries no part of the request.
pub const STORAGE_CONFIGURATION_REQUIRED: &str =
    "storageConfiguration with s3BucketArn, kmsKeyArn, and s3BucketOwner is required when \
     storageDestination is customer_managed.";

/// What a retention storage write answers for an `amazon_managed` destination that carries a
/// `storageConfiguration` — the other half of the rule [`STORAGE_CONFIGURATION_REQUIRED`]
/// states, worded as that recorded sentence's own negative, so one rule reads as one pair of
/// sentences naming the same modelled members.
pub const STORAGE_CONFIGURATION_NOT_SUPPORTED: &str =
    "storageConfiguration must not be provided when storageDestination is amazon_managed.";

/// What a project-scoped retention storage operation answers for a `projectIdentifier`
/// naming the account's DEFAULT project.
///
/// The member states the rule — "The ID or ARN of a named project owned by the calling
/// account in this AWS Region. The default project is not supported; use the account-level
/// retention storage operations instead"
/// (`smithy_query(query="doc",shape="PutProjectDataRetentionStorageRequest",
/// member="projectIdentifier")`).
///
/// RECORDED behaviour: the corpus records Amazon Bedrock refusing both the write and the read
/// of that scope with this sentence, which states the documented rule as what the default
/// project cannot hold and which scope governs it instead. The default project is named by the
/// literal scope token, so the sentence is wholly FIXED text carrying no part of the request.
pub const DEFAULT_PROJECT_RETENTION_STORAGE_NOT_SUPPORTED: &str =
    "The default project cannot carry a retention storage configuration; the account scope \
     applies.";

/// What a retention storage WRITE answers for a project that has been archived.
///
/// Both writes of the family document it — "an archived project returns ValidationException"
/// for the put, and "For an archived project, the operation returns ValidationException. You
/// can read the archived project's stored configuration until Amazon Bedrock purges the
/// project" for the delete — so the sentence belongs to the family rather than to one
/// operation: an archived project's configuration stays READABLE and stops being writable,
/// whether the write stores a record or removes one.
///
/// RECORDED behaviour: the corpus records Amazon Bedrock refusing such a write with this
/// sentence, which names the project's lifecycle rather than the configuration — an archived
/// project is frozen, and the retention storage record is one of the things that freezes.
/// Wholly FIXED text: it carries no part of the request.
pub const ARCHIVED_PROJECT_RETENTION_STORAGE_NOT_WRITABLE: &str =
    "cannot update an archived project";

/// What a retention storage READ answers while the scope it resolved holds no configuration
/// for the provider asked about.
///
/// `GetProjectDataRetentionStorage` gives the three cases one STATUS and one error class —
/// "Returns ResourceNotFoundException when the project does not exist, is not owned by the
/// calling account, or has no configuration"
/// (`smithy_query(query="doc",shape="GetProjectDataRetentionStorage")`) — but the resource
/// reported absent is not the same one in all three: a scope that does not resolve is the
/// scope reported absent ([`project_not_found_message`] for a project), while a scope that
/// DOES resolve and holds no record for the provider asked about reports the missing
/// resource it was asked for, which is the configuration. The corpus records Amazon Bedrock
/// answering this sentence for the latter — a project read before any write, one read after
/// its record was deleted again, and an archived one that was never configured all give it —
/// so it is the recorded sentence rather than a paraphrase of the operation's prose. Wholly
/// FIXED text naming the two things the record is keyed by as prose: it carries no part of
/// the request, so a scope and a provider cannot be read off it.
pub const RETENTION_STORAGE_CONFIGURATION_NOT_FOUND: &str =
    "No retention storage configuration exists for this scope and provider.";

/// What a retention storage write answers while no applicable approval for a storage-capable
/// trusted access program of `model_provider` applies to the scope it addresses.
///
/// The write "requires applicable project, account, or organization approval for a
/// storage-capable trusted access program of the provider, with no applicable revocation.
/// Otherwise, the operation returns ConflictException. Enrollment is not required to save the
/// configuration" (`smithy_query(query="doc",shape="PutProjectDataRetentionStorage")`), while
/// the DELETE of the same family is held to no such rule — "you do not need to participate in
/// the program to delete the configuration"
/// (`smithy_query(query="doc",shape="DeleteProjectDataRetentionStorage")`) — so this answer
/// belongs to a write alone.
///
/// It reports the thing the request needs and does not have, naming the provider the request
/// itself carried — the only variable part — and nothing else of it: no project, no account,
/// no destination.
#[must_use]
pub fn retention_storage_not_approved_message(model_provider: &str) -> String {
    format!(
        "No applicable approval for a storage-capable trusted access program of \
         {model_provider} applies to this project."
    )
}

/// Which half of the destination/configuration rule a write BREAKS, or `None` for a request
/// that satisfies it.
///
/// The two members decide each other: `customer_managed` names a bucket and a key of the
/// caller's own, so the configuration carrying them is required, and `amazon_managed` names
/// Amazon's own storage, so a configuration is a member the request has no use for. A
/// destination outside `DataRetentionStorageDestination` cannot reach this — the constraint
/// walk refuses it ahead of the handler — so nothing is decided for one.
#[must_use]
pub fn broken_storage_destination_rule(
    storage_destination: &str,
    storage_configuration: Option<&DataRetentionStorageConfiguration>,
) -> Option<&'static str> {
    match (storage_destination, storage_configuration) {
        (STORAGE_DESTINATION_CUSTOMER_MANAGED, None) => Some(STORAGE_CONFIGURATION_REQUIRED),
        (STORAGE_DESTINATION_AMAZON_MANAGED, Some(_)) => Some(STORAGE_CONFIGURATION_NOT_SUPPORTED),
        _ => None,
    }
}

/// One stored retention storage record: where a scope's retained data is delivered for one
/// model provider, the destination's own configuration when the caller supplies it, the
/// validation state each configured resource resolved to, and the instant the record last
/// changed.
///
/// A write "replaces the complete stored configuration. The last successful write wins"
/// (`smithy_query(query="doc",shape="PutProjectDataRetentionStorage")`), so a further write
/// REPLACES this record whole rather than merging into it.
#[derive(Debug, Clone)]
pub struct DataRetentionStorageRecord {
    /// `storageDestination`, as the admitted write carried it — one of
    /// [`STORAGE_DESTINATION_AMAZON_MANAGED`] and [`STORAGE_DESTINATION_CUSTOMER_MANAGED`],
    /// since the constraint walk refuses every other value ahead of the handler.
    pub storage_destination: String,
    /// `storageConfiguration` — the destination bucket and key the write carried, absent for
    /// an `amazon_managed` record, which carries none by the rule
    /// [`broken_storage_destination_rule`] holds a write to.
    pub storage_configuration: Option<DataRetentionStorageConfiguration>,
    /// `s3BucketStatus` — what the bucket of that configuration resolved to when the write
    /// stored it ([`super::data_retention_destinations`]), absent for a record that names no
    /// bucket.
    pub s3_bucket_status: Option<String>,
    /// `kmsKeyStatus` — the same for the key of that configuration.
    pub kms_key_status: Option<String>,
    /// `updatedAt` — "Time the stored record last changed", which is the instant the write
    /// that last replaced it was served at.
    pub updated_at: SystemTime,
}

/// How every retention-storage-returning operation reports a stored record: the field set
/// `PutProjectDataRetentionStorageResponse` and `GetProjectDataRetentionStorageResponse`
/// share, rendered once here so a write and a read cannot report one record two ways.
#[derive(Debug, Clone)]
pub struct DataRetentionStorageView {
    /// `scope` — the scope the operation that returned the record addresses.
    pub scope: String,
    /// `modelProvider` — the provider the record is held for.
    pub model_provider: String,
    /// `storageDestination`.
    pub storage_destination: String,
    /// `storageConfiguration`, "present only when storageDestination is customer_managed".
    pub storage_configuration: Option<DataRetentionStorageConfiguration>,
    /// `s3BucketStatus`, present on the same condition.
    pub s3_bucket_status: Option<String>,
    /// `kmsKeyStatus`, present on the same condition.
    pub kms_key_status: Option<String>,
    /// `updatedAt`.
    pub updated_at: ::aws_smithy_types::DateTime,
}

/// The projection of a stored record onto the field set every retention-storage-returning
/// operation reports, for the `scope` the operation addresses and the `model_provider` it was
/// asked about.
#[must_use]
pub fn data_retention_storage_view(
    scope: &str,
    model_provider: &str,
    record: &DataRetentionStorageRecord,
) -> DataRetentionStorageView {
    DataRetentionStorageView {
        scope: scope.to_string(),
        model_provider: model_provider.to_string(),
        storage_destination: record.storage_destination.clone(),
        storage_configuration: record.storage_configuration.clone(),
        s3_bucket_status: record.s3_bucket_status.clone(),
        kms_key_status: record.kms_key_status.clone(),
        updated_at: date_time(record.updated_at),
    }
}

impl ComAmazonawsBedrockAmazonbedrockcontrolplaneserviceState {
    /// Whether an applicable approval for a storage-capable trusted access program of
    /// `model_provider` reaches the project `project_arn`.
    ///
    /// The scopes an approval is resolved over are the three the write names — "applicable
    /// project, account, or organization approval" — and a grant at ANY of them applies to the
    /// project, since the broader scopes carry the account and its organization. An approval is
    /// the provider's to grant rather than a preference a scope stores, so a stored enrollment
    /// is not consulted here: "enrollment is not required to save the configuration".
    #[must_use]
    pub fn retention_storage_approval_applies(
        &self,
        project_arn: &str,
        model_provider: &str,
    ) -> bool {
        [
            TrustedAccessEnrollmentScope::Project(project_arn.to_string()),
            TrustedAccessEnrollmentScope::Account,
            TrustedAccessEnrollmentScope::Organization,
        ]
        .into_iter()
        .any(|scope| {
            self.retention_storage_approvals
                .contains(&(scope, model_provider.to_string()))
        })
    }

    /// The retention storage record the project `project_arn` holds for `model_provider`, or
    /// `None` while it holds none.
    ///
    /// Keyed by the project's own `ProjectArn` so both spellings a `ProjectIdentifier` admits
    /// reach ONE record, exactly as the project itself is keyed.
    #[must_use]
    pub fn project_data_retention_storage(
        &self,
        project_arn: &str,
        model_provider: &str,
    ) -> Option<&DataRetentionStorageRecord> {
        self.project_data_retention_storage
            .get(&(project_arn.to_string(), model_provider.to_string()))
    }

    /// Store `record` as the project's retention storage for `model_provider`, replacing
    /// whatever that project held for it, and hand back the record now stored — so the write
    /// reports exactly what the next read will.
    ///
    /// The slot is reached through the entry API rather than by inserting and looking the key
    /// up again, so storing a record cannot fail or panic on a key it has just written.
    pub fn store_project_data_retention_storage(
        &mut self,
        project_arn: &str,
        model_provider: &str,
        record: DataRetentionStorageRecord,
    ) -> &DataRetentionStorageRecord {
        match self
            .project_data_retention_storage
            .entry((project_arn.to_string(), model_provider.to_string()))
        {
            ::std::collections::btree_map::Entry::Occupied(entry) => {
                let stored = entry.into_mut();
                *stored = record;
                stored
            }
            ::std::collections::btree_map::Entry::Vacant(entry) => entry.insert(record),
        }
    }

    /// Take the retention storage record the project `project_arn` holds for
    /// `model_provider` out of the store, and report the record that was removed, or `None`
    /// where the pair held none.
    ///
    /// "Deleting an absent configuration on an active project succeeds"
    /// (`smithy_query(query="doc",shape="DeleteProjectDataRetentionStorage")`), so the slot
    /// being empty is no failure here: the caller is told what was removed rather than
    /// refused. Keyed the way [`Self::project_data_retention_storage`] reads it, so a delete
    /// of either spelling of a `ProjectIdentifier` removes the ONE record every read reports.
    pub fn remove_project_data_retention_storage(
        &mut self,
        project_arn: &str,
        model_provider: &str,
    ) -> Option<DataRetentionStorageRecord> {
        self.project_data_retention_storage
            .remove(&(project_arn.to_string(), model_provider.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: `customer_managed` requires a `storageConfiguration` and `amazon_managed`
    /// forbids one; every other pairing of the two members satisfies the rule.
    ///
    /// The rows span the four combinations the two modelled destinations and the presence of
    /// the configuration make.
    #[test]
    fn the_destination_decides_whether_a_configuration_is_carried() {
        let configuration = DataRetentionStorageConfiguration {
            s3_bucket_arn: "arn:aws:s3:::retained-data".to_string(),
            kms_key_arn: format!(
                "arn:aws:kms:us-west-2:{}:key/11111111-2222-3333-4444-555555555555",
                ::engine::emulator_account_id()
            ),
            s3_bucket_owner: ::engine::emulator_account_id().to_string(),
        };
        // (case, destination, whether a configuration is carried, the sentence it breaks)
        let rows = [
            (
                "customer_managed without a configuration",
                STORAGE_DESTINATION_CUSTOMER_MANAGED,
                false,
                Some(STORAGE_CONFIGURATION_REQUIRED),
            ),
            (
                "customer_managed with a configuration",
                STORAGE_DESTINATION_CUSTOMER_MANAGED,
                true,
                None,
            ),
            (
                "amazon_managed with a configuration",
                STORAGE_DESTINATION_AMAZON_MANAGED,
                true,
                Some(STORAGE_CONFIGURATION_NOT_SUPPORTED),
            ),
            (
                "amazon_managed without a configuration",
                STORAGE_DESTINATION_AMAZON_MANAGED,
                false,
                None,
            ),
        ];
        for (case, destination, carries, expected) in rows {
            let carried = carries.then(|| configuration.clone());
            let actual = broken_storage_destination_rule(destination, carried.as_ref());
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: removing a stored record takes out the ONE (project, provider) pair it addresses
    /// and reports what it removed, and removing a pair that holds none is no failure —
    /// "deleting an absent configuration on an active project succeeds".
    ///
    /// The rows span the pairs two projects and two providers make, so a removal that reached
    /// another project's or another provider's slot fails here.
    #[test]
    fn removing_a_record_empties_the_one_pair_it_addresses() {
        let mut state = ComAmazonawsBedrockAmazonbedrockcontrolplaneserviceState::default();
        let one = project_arn("us-west-2", "proj_aaaaaaaaaaaaaaaaaaaa");
        let other = project_arn("us-west-2", "proj_bbbbbbbbbbbbbbbbbbbb");
        // (the provider the record is held for, the destination it names)
        let providers = ["anthropic", "openai"];
        for arn in [&one, &other] {
            for provider in providers {
                state.store_project_data_retention_storage(
                    arn,
                    provider,
                    DataRetentionStorageRecord {
                        storage_destination: STORAGE_DESTINATION_AMAZON_MANAGED.to_string(),
                        storage_configuration: None,
                        s3_bucket_status: None,
                        kms_key_status: None,
                        updated_at: SystemTime::UNIX_EPOCH,
                    },
                );
            }
        }

        // (case, the project removed from, the provider removed, whether a record was there,
        // how many records the store holds afterwards)
        let rows = [
            ("the first pair", &one, providers[0], true, 3),
            ("that pair again", &one, providers[0], false, 3),
            ("the same project's other provider", &one, providers[1], true, 2),
            ("the other project's first provider", &other, providers[0], true, 1),
            (
                "a provider no project of this store holds",
                &other,
                providers[1],
                true,
                0,
            ),
        ];
        for (case, arn, provider, was_there, left) in rows {
            let removed = state.remove_project_data_retention_storage(arn, provider);
            assert_eq!(
                removed.is_some(),
                was_there,
                "case {case:?}: expected a removed record to be reported {was_there}, got \
                 {removed:?}"
            );
            let absent = state.project_data_retention_storage(arn, provider);
            assert!(
                absent.is_none(),
                "case {case:?}: expected the pair to hold nothing afterwards, got {absent:?}"
            );
            let count = state.project_data_retention_storage.len();
            assert_eq!(
                count, left,
                "case {case:?}: expected {left} record(s) left in the store, got {count}"
            );
        }
    }
}
