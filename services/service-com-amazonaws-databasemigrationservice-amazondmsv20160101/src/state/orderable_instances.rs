// SPDX-License-Identifier: CC0-1.0

//! The replication instances a caller can ORDER in a Region, which is what
//! `DescribeOrderableReplicationInstances` reports: one entry per replication engine
//! version, replication instance class and storage type this service offers, carrying the
//! storage an instance ordered from it is given.
//!
//! An entry describes something that can be ORDERED NOW, so it is built from what this
//! service currently offers: the engine versions it runs ([`ENGINE_VERSIONS`], whose newest
//! is the version a create that names none runs) and the instance classes those versions are
//! offered on ([`orderable_replication_instance_classes`], the CURRENT generations of the
//! class catalog [`super::replication_instance_classes`]). A previous generation class is
//! still a value a create accepts — the `ReplicationInstanceClass` doc's own example,
//! `dms.c4.large`, is one — but it is no longer offered for a new instance, so the report
//! does not publish it.
//!
//! The AVAILABILITY ZONES an entry offers are not part of this catalog: the zones of a
//! Region are a fact of the account's network, read from the service that owns them
//! ([`super::region_availability_zones`]) and passed to [`OrderableInstanceRecord::to_shape`]
//! by the handler.

use crate::ops::types::OrderableReplicationInstance;

/// The release status of an engine version that is still in test: "The value returned when
/// the specified `EngineVersion` of the replication instance is in Beta or test mode. This
/// indicates some features might not work as expected" (`ReleaseStatus`, whose
/// `ReleaseStatusValues` enum publishes `beta | prod`).
pub const RELEASE_STATUS_BETA: &str = "beta";

/// The release status of a generally available engine version: NONE. DMS publishes the
/// member only for a version "in Beta or test mode" (`ReleaseStatus`), so a row offering a
/// released version carries no release status at all.
pub const GENERALLY_AVAILABLE: Option<&str> = None;

/// One replication engine version this service offers, and the release status DMS publishes
/// for it.
#[derive(Debug, Clone)]
pub struct OfferedEngineVersion {
    /// The version, as `OrderableReplicationInstance$EngineVersion` reports it.
    pub version: &'static str,
    /// `Some(`[`RELEASE_STATUS_BETA`]`)` while the version is in test, and
    /// [`GENERALLY_AVAILABLE`] once it is released.
    pub release_status: Option<&'static str>,
}

/// One row of [`ENGINE_VERSIONS`], written as a function so the table reads as a table.
const fn offered(
    version: &'static str,
    release_status: Option<&'static str>,
) -> OfferedEngineVersion {
    OfferedEngineVersion {
        version,
        release_status,
    }
}

/// The replication engine versions this service offers, NEWEST first — the order the report
/// publishes them in.
///
/// `ReplicationInstanceClass` has a published catalog but `EngineVersion` is a plain
/// string in the model with no catalog at all, so these are the versions THIS emulator
/// offers for a new replication instance: the releases DMS currently runs them on. The
/// NEWEST is first, which is what a create that names no version runs
/// ([`super::DEFAULT_ENGINE_VERSION`]: "if an engine version number is not specified when a
/// replication instance is created, the default is the latest engine version available").
pub const ENGINE_VERSIONS: &[OfferedEngineVersion] = &[
    offered("3.6.1", GENERALLY_AVAILABLE),
    offered("3.5.4", GENERALLY_AVAILABLE),
];

/// The storage types a replication instance's data is held on, which is what
/// `OrderableReplicationInstance$StorageType` reports, in the order the report publishes
/// them: an offered class is published once per General Purpose SSD type DMS runs a
/// replication instance on, `gp2` before `gp3`.
pub const ORDERABLE_STORAGE_TYPES: &[&str] = &["gp2", "gp3"];

/// The least storage a replication instance can be ordered with, in gigabytes
/// (`MinAllocatedStorage`), from the storage range the DMS user guide publishes for a
/// replication instance.
pub const MIN_ORDERABLE_STORAGE: i32 = 5;

/// The most storage a replication instance can be ordered with, in gigabytes
/// (`MaxAllocatedStorage`) — the top of that same published range, 6 TiB.
pub const MAX_ORDERABLE_STORAGE: i32 = 6144;

/// The storage an order that asks for none is given, and the storage included with the
/// instance, in gigabytes (`DefaultAllocatedStorage` and `IncludedAllocatedStorage`), for a
/// class of a compute- or memory-optimized family.
///
/// Recorded behaviour for the figure: an offered class carries the same allowance as its
/// default, and an optimized class is offered 100 GB.
pub const DEFAULT_ORDERABLE_STORAGE: i32 = 100;

/// The same two figures for a class of a BURSTABLE family, in gigabytes: DMS includes less
/// storage with a burstable replication instance than with an optimized one, and gives an
/// order that asks for no storage that smaller allowance
/// ([`super::BURSTABLE_CLASS_FAMILIES`]).
pub const BURSTABLE_ORDERABLE_STORAGE: i32 = 50;

/// The storage allowance `class` is offered with, in gigabytes — its
/// `DefaultAllocatedStorage` and its `IncludedAllocatedStorage`, which are one figure.
///
/// The allowance follows the class's FAMILY, as the capacity of a class does: a burstable
/// family carries [`BURSTABLE_ORDERABLE_STORAGE`] and every other family
/// [`DEFAULT_ORDERABLE_STORAGE`]. A value that does not name a class at all is offered the
/// optimized allowance, which is what the report publishes for every class it lists.
pub fn orderable_storage_allowance(class: &str) -> i32 {
    match super::replication_instance_class_family(class) {
        Some(family) if super::BURSTABLE_CLASS_FAMILIES.contains(&family) => {
            BURSTABLE_ORDERABLE_STORAGE
        }
        _ => DEFAULT_ORDERABLE_STORAGE,
    }
}

/// One replication instance a caller can order: an engine version on an instance class with
/// a storage type, and the storage that offer carries.
#[derive(Debug, Clone)]
pub struct OrderableInstanceRecord {
    /// This entry's place in the catalog, which is what a `Marker` resumes a paged report
    /// at. It is the entry's own identity — its engine version, class and storage type —
    /// so a marker one page hands out resumes at the same entry on the next call.
    pub key: String,
    /// The replication engine version the entry offers.
    pub engine_version: String,
    /// The replication instance class the entry offers that version on.
    pub replication_instance_class: String,
    /// The storage type an instance ordered from this entry holds its data on.
    pub storage_type: String,
    /// The least storage an instance ordered from this entry can be given, in gigabytes.
    pub min_allocated_storage: i32,
    /// The most storage it can be given, in gigabytes.
    pub max_allocated_storage: i32,
    /// The storage an order that names none is given, in gigabytes.
    pub default_allocated_storage: i32,
    /// The storage included with an instance of this class, in gigabytes.
    pub included_allocated_storage: i32,
    /// The release status of this entry's engine version, carried only while that version is
    /// in test ([`RELEASE_STATUS_BETA`]) and absent for a released one.
    pub release_status: Option<&'static str>,
}

impl OrderableInstanceRecord {
    /// The entry as the report answers with it, offered in `availability_zones` — the
    /// zones of the Region the request was signed for, as the service that owns them
    /// reports them.
    pub fn to_shape(&self, availability_zones: &[String]) -> OrderableReplicationInstance {
        OrderableReplicationInstance {
            engine_version: Some(self.engine_version.clone()),
            replication_instance_class: Some(self.replication_instance_class.clone()),
            storage_type: Some(self.storage_type.clone()),
            min_allocated_storage: self.min_allocated_storage,
            max_allocated_storage: self.max_allocated_storage,
            default_allocated_storage: self.default_allocated_storage,
            included_allocated_storage: self.included_allocated_storage,
            availability_zones: Some(availability_zones.to_vec()),
            // Only a version in test carries one, so a generally available offer leaves the
            // member off rather than reporting a status for it.
            release_status: self.release_status.map(str::to_string),
        }
    }
}

/// The replication instance classes the report publishes, in the order it publishes them:
/// the classes of the CURRENT generations, by class name.
///
/// A class of a previous generation stays in [`super::replication_instance_classes`], the
/// catalog a create is resolved against, because DMS still accepts it for an instance; it is
/// simply not one a new instance is offered on any more. The same holds for a class of a
/// current family DMS has stopped offering ([`super::UNOFFERED_CURRENT_CLASSES`]): being
/// accepted and being offered are two different things, and this report publishes the
/// offered ones.
pub fn orderable_replication_instance_classes() -> Vec<String> {
    let mut classes: Vec<String> = super::replication_instance_classes()
        .into_iter()
        .filter(|class| {
            super::replication_instance_class_family(class)
                .is_some_and(|family| super::CURRENT_CLASS_FAMILIES.contains(&family))
                && !super::UNOFFERED_CURRENT_CLASSES.contains(&class.as_str())
        })
        .collect();
    classes.sort();
    classes
}

/// The whole orderable catalog, in the one order every page of it is served in: engine
/// version as [`ENGINE_VERSIONS`] publishes them (newest first), then instance class as
/// [`orderable_replication_instance_classes`] publishes them, then storage type as
/// [`ORDERABLE_STORAGE_TYPES`] publishes them.
///
/// Reference data, computed from what this service offers, so two calls answer the same
/// thing and reporting it writes nothing.
pub fn orderable_replication_instances() -> Vec<OrderableInstanceRecord> {
    let mut catalog = Vec::new();
    for engine_version in ENGINE_VERSIONS {
        for class in orderable_replication_instance_classes() {
            for storage_type in ORDERABLE_STORAGE_TYPES {
                catalog.push(OrderableInstanceRecord {
                    key: format!("{}|{class}|{storage_type}", engine_version.version),
                    engine_version: engine_version.version.to_string(),
                    storage_type: (*storage_type).to_string(),
                    min_allocated_storage: MIN_ORDERABLE_STORAGE,
                    max_allocated_storage: MAX_ORDERABLE_STORAGE,
                    // The value a create of this class that names no `AllocatedStorage`
                    // allocates, so the catalog and the create cannot disagree about what
                    // ordering an instance without asking for storage gives.
                    default_allocated_storage: orderable_storage_allowance(&class),
                    included_allocated_storage: orderable_storage_allowance(&class),
                    release_status: engine_version.release_status,
                    replication_instance_class: class.clone(),
                });
            }
        }
    }
    catalog
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The newest version the catalog offers is the one a create that names none runs:
    /// the report cannot offer a version the service would not give a caller by default.
    #[test]
    fn the_newest_offered_engine_version_is_the_one_a_create_defaults_to() {
        let newest = ENGINE_VERSIONS
            .first()
            .expect("the service offers at least one engine version");
        assert_eq!(
            newest.version,
            crate::state::DEFAULT_ENGINE_VERSION,
            "case \"newest offered version\": expected the catalog's first entry to be the \
             version a create defaults to, got {newest:?}"
        );
    }

    /// Every entry offers a class a create accepts, and storage bounds that hold together.
    #[test]
    fn every_entry_is_orderable_and_its_storage_bounds_hold() {
        let catalog = orderable_replication_instances();
        assert_eq!(
            catalog.len(),
            ENGINE_VERSIONS.len()
                * orderable_replication_instance_classes().len()
                * ORDERABLE_STORAGE_TYPES.len(),
            "case \"catalog size\": expected one entry per version, class and storage type, \
             got {}",
            catalog.len()
        );
        for entry in &catalog {
            assert!(
                crate::state::is_known_replication_instance_class(
                    &entry.replication_instance_class
                ),
                "case {:?}: expected an offered class to be one a create accepts",
                entry.key
            );
            assert!(
                entry.min_allocated_storage <= entry.default_allocated_storage
                    && entry.default_allocated_storage <= entry.max_allocated_storage,
                "case {:?}: expected min <= default <= max, got {} {} {}",
                entry.key,
                entry.min_allocated_storage,
                entry.default_allocated_storage,
                entry.max_allocated_storage
            );
            assert!(
                entry.included_allocated_storage <= entry.max_allocated_storage,
                "case {:?}: expected the included storage inside the offered range, got {}",
                entry.key,
                entry.included_allocated_storage
            );
        }
    }

    /// A release status is published for a version in test and for no other: every version
    /// this service offers is released, so no row of the report carries one, and a row for a
    /// version still in test carries `beta`.
    #[test]
    fn a_release_status_is_published_only_for_a_version_in_test() {
        let zones = vec!["us-east-1a".to_string()];
        for entry in orderable_replication_instances() {
            let shape = entry.to_shape(&zones);
            assert_eq!(
                shape.release_status, None,
                "case {:?}: expected a generally available offer to publish no release \
                 status, got {:?}",
                entry.key, shape.release_status
            );
        }

        let mut in_test = orderable_replication_instances()
            .into_iter()
            .next()
            .expect("the catalog offers an entry");
        in_test.release_status = Some(RELEASE_STATUS_BETA);
        assert_eq!(
            in_test.to_shape(&zones).release_status.as_deref(),
            Some(RELEASE_STATUS_BETA),
            "case \"a version in test\": expected the offer to publish the beta release \
             status, got {in_test:?}"
        );
    }

    /// The report publishes the current generations and not the previous ones, and each
    /// class it publishes is one a create accepts.
    #[test]
    fn the_report_publishes_the_classes_currently_offered() {
        let offered = orderable_replication_instance_classes();
        for (case, class, published) in [
            ("a current burstable class", "dms.t3.medium", true),
            ("a current compute-optimized class", "dms.c5.12xlarge", true),
            (
                "the newest current compute-optimized class",
                "dms.c7i.48xlarge",
                true,
            ),
            ("a current memory-optimized class", "dms.r5.24xlarge", true),
            (
                "the newest current memory-optimized class",
                "dms.r7i.48xlarge",
                true,
            ),
            (
                "a class of a current family no longer offered",
                "dms.t3.micro",
                false,
            ),
            ("a previous generation burstable class", "dms.t2.micro", false),
            (
                "a previous generation compute-optimized class",
                "dms.c4.large",
                false,
            ),
            (
                "a previous generation memory-optimized class",
                "dms.r4.8xlarge",
                false,
            ),
        ] {
            assert_eq!(
                offered.iter().any(|offer| offer == class),
                published,
                "case {case:?}: expected {class:?} to be published: {published}, got \
                 {offered:?}"
            );
            assert!(
                crate::state::is_known_replication_instance_class(class),
                "case {case:?}: expected {class:?} to stay a class a create accepts"
            );
        }
    }

    /// A key names one entry: no two entries of the catalog share one, so a `Marker`
    /// resumes at exactly one place.
    #[test]
    fn every_catalog_key_names_one_entry() {
        let catalog = orderable_replication_instances();
        let distinct: ::std::collections::BTreeSet<&str> =
            catalog.iter().map(|entry| entry.key.as_str()).collect();
        assert_eq!(
            distinct.len(),
            catalog.len(),
            "case \"distinct keys\": expected one key per entry, got {} for {} entries",
            distinct.len(),
            catalog.len()
        );
    }
}
