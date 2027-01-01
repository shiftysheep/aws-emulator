// SPDX-License-Identifier: CC0-1.0

//! The file-cache slice of this service's state: the records `CreateFileCache` writes and
//! `DescribeFileCaches` reads.
//!
//! An Amazon File Cache is a resource of its own — "a new, empty Amazon File Cache resource
//! with an assigned ID" (`CreateFileCache`) — so it is minted and stored here rather than
//! folded into any file system's record, and it is placed in the subnets the ACCOUNT has:
//! the VPC a cache reports is read off the subnet record the owner of subnets answered with
//! ([`super::resolve_requested_subnets`]), never built here.
//!
//! A cache starts `CREATING` and the clock owes it its way to `AVAILABLE`, which is what AWS
//! documents: "The CreateFileCache call returns while the cache's lifecycle state is still
//! CREATING."

use std::collections::BTreeMap;
use std::time::{Instant, SystemTime};

use crate::ops::types::{
    CreateFileCacheLustreConfiguration, FileCache, FileCacheCreating, FileCacheLustreConfiguration,
    FileCacheLustreMetadataConfiguration,
};

use super::{
    epoch_date_time, fsx_arn, tag_list, within_error_message_length,
    ComAmazonawsFsxAwssimbaapiserviceV20180301State, PendingTransition, TransitionTarget,
};

/// The resource type a cache's `ResourceARN` names, as the `<type>/<id>` half of an FSx ARN
/// (one of [`super::FSX_RESOURCE_TYPES`]).
pub const FILE_CACHE_RESOURCE_TYPE: &str = "file-cache";

/// `FileCacheLifecycle` members this slice uses, from the modelled enum
/// (`smithy_query(query="shape", shape="FileCacheLifecycle")`: AVAILABLE | CREATING |
/// DELETING | UPDATING | FAILED).
pub const FILE_CACHE_LIFECYCLE_CREATING: &str = "CREATING";
/// See [`FILE_CACHE_LIFECYCLE_CREATING`].
pub const FILE_CACHE_LIFECYCLE_AVAILABLE: &str = "AVAILABLE";

/// The most caches this store holds at once.
///
/// CHOSEN, not stated by this model: the store is memory a caller grows one entry per
/// `CreateFileCache`, so it is bounded at the most ONE page of `DescribeFileCaches` can
/// report (the modelled `FileCaches` list's own `length max 50`, which is also the most
/// `FileCacheIds` one request can name). A create past it is refused with the modelled
/// `ServiceLimitExceeded` naming [`SERVICE_LIMIT_FILE_CACHE_COUNT`], and deleting a cache
/// makes room again.
pub const MAX_FILE_CACHES: usize = 50;

/// The largest page `DescribeFileCaches` returns, from the modelled `FileCaches` list's own
/// `length max 50` (`smithy_query(query="operation", operation="DescribeFileCaches")`).
pub const MAX_FILE_CACHES_PER_PAGE: usize = 50;

/// The modelled `ServiceLimit` value that goes with [`MAX_FILE_CACHES`]
/// (`smithy_query(query="shape", shape="ServiceLimit")`, which lists `FILE_CACHE_COUNT`).
pub const SERVICE_LIMIT_FILE_CACHE_COUNT: &str = "FILE_CACHE_COUNT";

/// One stored cache. Mirrors the modelled `FileCache` shape so
/// [`FileCacheRecord::to_file_cache`] is a projection and never a second source of truth.
#[derive(Debug, Clone)]
pub struct FileCacheRecord {
    pub file_cache_id: String,
    pub owner_id: String,
    pub creation_time: SystemTime,
    pub file_cache_type: String,
    pub file_cache_type_version: String,
    pub lifecycle: String,
    pub storage_capacity: i32,
    /// The VPC the cache's subnets belong to, as [`super::resolve_requested_subnets`]
    /// resolved them when the cache was created: the VPC of the account's network those
    /// subnets sit in, never an invented id.
    pub vpc_id: Option<String>,
    pub subnet_ids: Vec<String>,
    /// Kept as stored: AWS documents that `SecurityGroupIds` "isn't returned in later
    /// requests to describe the cache", and neither modelled cache shape has a member for it.
    pub security_group_ids: Vec<String>,
    /// The elastic network interfaces FSx creates for the cache. Empty, for the same reason
    /// as a file system's: the account's network model carries no interfaces, and an
    /// `eni-...` id for an interface nothing allocated would report a resource that does not
    /// exist.
    pub network_interface_ids: Vec<String>,
    pub dns_name: String,
    pub kms_key_id: Option<String>,
    pub resource_arn: String,
    pub tags: BTreeMap<String, String>,
    pub copy_tags_to_data_repository_associations: bool,
    pub lustre_configuration: FileCacheLustreConfiguration,
    pub pending: Option<PendingTransition>,
}

impl FileCacheRecord {
    /// This record as the modelled `FileCache` shape, which `DescribeFileCaches` reports.
    /// Every member comes from the stored record, so a response can never disagree with what
    /// a later read sees.
    pub fn to_file_cache(&self) -> FileCache {
        FileCache {
            owner_id: Some(self.owner_id.clone()),
            creation_time: Some(epoch_date_time(self.creation_time)),
            file_cache_id: Some(self.file_cache_id.clone()),
            file_cache_type: Some(self.file_cache_type.clone()),
            file_cache_type_version: Some(self.file_cache_type_version.clone()),
            lifecycle: Some(self.lifecycle.clone()),
            // Nothing failed: a cache this slice stores was accepted, and the one state that
            // would fail it — a subnet the account does not have — is refused on the create
            // instead of stored as a failed cache.
            failure_details: None,
            storage_capacity: Some(self.storage_capacity),
            vpc_id: self.vpc_id.clone(),
            subnet_ids: Some(self.subnet_ids.clone()),
            network_interface_ids: Some(self.network_interface_ids.clone()),
            dns_name: Some(self.dns_name.clone()),
            kms_key_id: self.kms_key_id.clone(),
            resource_arn: Some(self.resource_arn.clone()),
            lustre_configuration: Some(self.lustre_configuration.clone()),
            // The associations this cache is linked to, by `AssociationId`: none, because a
            // data repository association is a resource of the slice beside this one and no
            // call this emulator SERVES links one to a cache — a create that names
            // `DataRepositoryAssociations` is answered 501 rather than accepted without them
            // (see `crate::ops::create_file_cache`). An id here would name an association
            // `DescribeDataRepositoryAssociations` reports nothing for.
            data_repository_association_ids: Some(Vec::new()),
        }
    }

    /// The SAME record projected onto the modelled `FileCacheCreating` shape, which a create
    /// answers with: `FileCache` plus the two members only that shape carries, the cache's
    /// tags and whether they are copied to its data repository associations.
    pub fn to_file_cache_creating(&self) -> FileCacheCreating {
        let reported = self.to_file_cache();
        FileCacheCreating {
            owner_id: reported.owner_id,
            creation_time: reported.creation_time,
            file_cache_id: reported.file_cache_id,
            file_cache_type: reported.file_cache_type,
            file_cache_type_version: reported.file_cache_type_version,
            lifecycle: reported.lifecycle,
            failure_details: reported.failure_details,
            storage_capacity: reported.storage_capacity,
            vpc_id: reported.vpc_id,
            subnet_ids: reported.subnet_ids,
            network_interface_ids: reported.network_interface_ids,
            dns_name: reported.dns_name,
            kms_key_id: reported.kms_key_id,
            resource_arn: reported.resource_arn,
            tags: tag_list(&self.tags),
            copy_tags_to_data_repository_associations: Some(
                self.copy_tags_to_data_repository_associations,
            ),
            lustre_configuration: reported.lustre_configuration,
            data_repository_association_ids: reported.data_repository_association_ids,
        }
    }

}

impl ComAmazonawsFsxAwssimbaapiserviceV20180301State {
    /// Apply every cache lifecycle transition the clock has already made due. Called from
    /// [`ComAmazonawsFsxAwssimbaapiserviceV20180301State::settle_due_transitions`], which
    /// every handler runs.
    pub(super) fn settle_due_file_cache_transitions(&mut self, now: Instant) {
        let mut removed: Vec<String> = Vec::new();
        for (id, record) in &mut self.file_caches {
            let Some(pending) = record.pending else {
                continue;
            };
            if pending.due > now {
                continue;
            }
            match pending.target {
                TransitionTarget::Available => {
                    record.lifecycle = FILE_CACHE_LIFECYCLE_AVAILABLE.to_string();
                    record.pending = None;
                }
                TransitionTarget::Removed => removed.push(id.clone()),
            }
        }
        for id in removed {
            self.file_caches.remove(&id);
        }
    }

    /// Store a newly created cache, refusing once the store holds [`MAX_FILE_CACHES`].
    ///
    /// The ONE write path for a new record, so the bound cannot be bypassed by a later
    /// operation that also creates caches. Replacing a record that is already stored is not
    /// growth, so it is always allowed.
    pub fn insert_file_cache(
        &mut self,
        record: FileCacheRecord,
    ) -> Result<(), FileCacheCountLimitReached> {
        let replaces_existing = self.file_caches.contains_key(&record.file_cache_id);
        if !replaces_existing && self.file_caches.len() >= MAX_FILE_CACHES {
            return Err(FileCacheCountLimitReached);
        }
        self.file_caches.insert(record.file_cache_id.clone(), record);
        Ok(())
    }

    /// Mint the next `FileCacheId`.
    ///
    /// Shaped to the modelled `FileCacheId` pattern `^(fc-[0-9a-f]{8,})$` with
    /// `length 11..21`: `fc-` plus 17 lowercase hex digits, the 20-character form this model
    /// documents every FSx resource id in.
    pub fn mint_file_cache_id(&mut self) -> String {
        self.next_file_cache_id_counter += 1;
        format!("fc-{:017x}", self.next_file_cache_id_counter)
    }
}

/// [`ComAmazonawsFsxAwssimbaapiserviceV20180301State::insert_file_cache`] refused the record:
/// the store already holds [`MAX_FILE_CACHES`]. The caller answers with the modelled
/// `ServiceLimitExceeded`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileCacheCountLimitReached;

/// The `FileCacheNotFound$Message` for a cache id this store holds nothing for.
///
/// ENTIRELY fixed text, as AWS words this error class: "No caches were found based upon
/// supplied parameters" (`com.amazonaws.fsx#FileCacheNotFound`). The lookup is reported
/// against the supplied parameters as a whole — a describe is asked about a LIST of ids — so
/// no identifier of the request reaches the `Message`, the same reading as the other
/// not-found families of this store whose refusal is one sentence. Clamped to the modelled
/// `ErrorMessage` `length 1..256`.
pub fn file_cache_not_found_message() -> String {
    within_error_message_length("No caches were found based upon supplied parameters".to_string())
}

/// The `ServiceLimitExceeded$Message` for a create that would take the account past
/// [`MAX_FILE_CACHES`], worded once beside the bound itself.
pub fn file_cache_count_limit_message() -> String {
    within_error_message_length(format!(
        "this account already has the maximum of {MAX_FILE_CACHES} caches in this Region"
    ))
}

/// The `StorageCapacity` values a cache may be created with, from
/// `CreateFileCache$StorageCapacity`: "Valid values are 1200 GiB, 2400 GiB, and increments of
/// 2400 GiB." The modelled `range 0..2147483647` admits far more, so a value outside this set
/// reaches the handler and is refused there.
const FILE_CACHE_BASE_STORAGE_CAPACITY: i32 = 1200;
/// See [`FILE_CACHE_BASE_STORAGE_CAPACITY`]: every capacity above the base one is a whole
/// number of these increments.
const FILE_CACHE_STORAGE_CAPACITY_INCREMENT: i32 = 2400;

/// Whether `storage_capacity` is one of the values a cache may be created with (see
/// [`FILE_CACHE_BASE_STORAGE_CAPACITY`]): the base value, or a whole number of increments.
pub fn file_cache_storage_capacity_is_valid(storage_capacity: i32) -> bool {
    storage_capacity == FILE_CACHE_BASE_STORAGE_CAPACITY
        || (storage_capacity >= FILE_CACHE_STORAGE_CAPACITY_INCREMENT
            && storage_capacity % FILE_CACHE_STORAGE_CAPACITY_INCREMENT == 0)
}

/// The `BadRequest$Message` for a create stating a capacity no cache has, worded once beside
/// the rule itself from the sentence AWS states it in.
pub fn invalid_file_cache_storage_capacity_message(storage_capacity: i32) -> String {
    within_error_message_length(format!(
        "Storage capacity {storage_capacity} is invalid. Valid values are \
         {FILE_CACHE_BASE_STORAGE_CAPACITY} GiB, {FILE_CACHE_STORAGE_CAPACITY_INCREMENT} GiB, \
         and increments of {FILE_CACHE_STORAGE_CAPACITY_INCREMENT} GiB."
    ))
}

/// The `InvalidNetworkSettings$Message` for a create that names no subnet at all.
///
/// The modelled `SubnetIds` list declares `length min 0`, so an EMPTY list satisfies the
/// boundary validator and reaches the handler, but a cache has to be reachable from a subnet
/// — AWS documents the member as "a list of subnet IDs that the cache will be accessible
/// from".
pub fn file_cache_needs_a_subnet_message() -> String {
    within_error_message_length("SubnetIds must specify at least one subnet".to_string())
}

/// The `InvalidNetworkSettings$Message` for a create naming more than one subnet, in AWS's
/// own words on `CreateFileCache$SubnetIds`: "You can specify only one subnet ID in a call to
/// the CreateFileCache operation."
pub fn one_subnet_per_file_cache_message() -> String {
    within_error_message_length(
        "You can specify only one subnet ID in a call to the CreateFileCache operation."
            .to_string(),
    )
}

/// The `MissingFileCacheConfiguration$Message` for a create that states no cache
/// configuration: "A cache configuration is required for this operation"
/// (`com.amazonaws.fsx#MissingFileCacheConfiguration`), which for the one modelled
/// `FileCacheType` is the Lustre configuration.
pub fn missing_file_cache_configuration_message() -> String {
    within_error_message_length(
        "A cache configuration is required for this operation.".to_string(),
    )
}

/// The pagination scope of one `DescribeFileCaches` listing, from the shared
/// [`super::filtered_page_scope`] under this listing's own name: a token minted for one
/// selection of ids is not accepted for another.
pub fn file_caches_page_scope(selected: &[String]) -> String {
    super::filtered_page_scope("file-caches", selected, &[])
}

/// The ARN of a stored cache, through the one canonical builder ([`super::fsx_arn`]).
pub fn file_cache_arn(region: &str, file_cache_id: &str) -> String {
    fsx_arn(region, FILE_CACHE_RESOURCE_TYPE, file_cache_id)
}

/// The DNS name a cache is reached at.
///
/// The same form this service mints a file system's by, so the two cannot drift: the modelled
/// `DNSName` pattern `^((fs|fc)i?-[0-9a-f]{8,}\..{4,253})$` admits both id prefixes, so the
/// one builder this crate has for that form answers for a cache too.
pub fn file_cache_dns_name(file_cache_id: &str, region: &str) -> String {
    super::file_system_dns_name(file_cache_id, region)
}

/// The stored Lustre configuration of a cache, from the `CreateFileCacheLustreConfiguration`
/// the create states.
///
/// `MountName` is server-generated and `LogConfiguration` is not a member of the create
/// configuration at all, so both stay absent rather than invented — the same reading as a
/// file system's stored Lustre configuration ([`super::stored_lustre_configuration`]).
pub fn stored_file_cache_lustre_configuration(
    requested: &CreateFileCacheLustreConfiguration,
) -> FileCacheLustreConfiguration {
    FileCacheLustreConfiguration {
        per_unit_storage_throughput: Some(requested.per_unit_storage_throughput),
        deployment_type: Some(requested.deployment_type.clone()),
        mount_name: None,
        weekly_maintenance_start_time: requested.weekly_maintenance_start_time.clone(),
        metadata_configuration: Some(FileCacheLustreMetadataConfiguration {
            storage_capacity: requested.metadata_configuration.storage_capacity,
        }),
        log_configuration: None,
    }
}
