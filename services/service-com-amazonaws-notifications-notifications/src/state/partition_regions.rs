// SPDX-License-Identifier: CC0-1.0

//! WHICH Regions exist, and WHICH partition this endpoint answers in — the two facts about
//! the endpoint that the Region checks in [`super::input_validation`] are decided by.
//!
//! Neither is this service's to invent. No operation of this model creates a Region and no
//! shape of it carries a Region catalog (`Region` is constrained by `@length(2..25)` and
//! `@pattern("^([a-z]{1,4})-([a-z]{1,15}-)+([0-9])$")` and by nothing else), so the catalog
//! is the one this tree already publishes and the partition is the one this emulator's own
//! ARNs carry. They live in their own file so the facts and the SENTENCES a refusal states
//! about them stay apart: the refusals, their `reason` and their `fieldList` are
//! [`super::input_validation`]'s, and a handler reaches both halves through
//! [`crate::state`].

use std::sync::OnceLock;

/// Every AWS Region that EXISTS, as opposed to text merely shaped like a Region code.
///
/// The catalog this tree publishes (`emulator_telemetry::policy::KNOWN_REGIONS`, "every AWS
/// region the wire may carry", already sorted for binary search) — the same source every
/// other service here checks a caller-supplied Region against, rather than a second
/// hand-written list that would drift from it.
pub const REGION_CATALOG: &[&str] = ::emulator_telemetry::policy::KNOWN_REGIONS;

/// Whether `region` names a Region of [`REGION_CATALOG`]. The catalog is sorted, so one
/// binary search answers it.
#[must_use]
pub fn is_catalog_region(region: &str) -> bool {
    REGION_CATALOG.binary_search(&region).is_ok()
}

/// The partition the endpoint this emulator serves belongs to, named as a refusal names it.
///
/// Read off the ARNs this emulator mints (`::engine::emulator_arn`, whose second segment is
/// the partition) rather than written here a second time, so the partition a refusal names
/// cannot disagree with the partition the resources it is refusing about live in.
#[must_use]
pub fn endpoint_partition() -> &'static str {
    static PARTITION: OnceLock<String> = OnceLock::new();
    PARTITION
        .get_or_init(|| {
            ::engine::emulator_arn("notifications", "", "partition")
                .split(':')
                .nth(1)
                .unwrap_or_default()
                .to_string()
        })
        .as_str()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the catalog is the shared one, sorted, so the lookup that reads it is a binary
    /// search and every entry of it is found.
    #[test]
    fn every_catalog_region_is_a_catalog_region() {
        let mut sorted = REGION_CATALOG.to_vec();
        sorted.sort_unstable();
        assert_eq!(
            sorted, REGION_CATALOG,
            "the catalog must stay sorted for the binary search that reads it"
        );
        for region in REGION_CATALOG {
            assert!(
                is_catalog_region(region),
                "case {region:?}: a catalog Region is a Region, got false"
            );
        }
    }

    /// RULE: text shaped like a Region code is not a Region: only the catalog decides.
    ///
    /// The rows differ in HOW a code fails to name one — a plausible index no Region
    /// carries, a geography no Region uses, and both extremes of the shape the modelled
    /// `Region` admits — beside Regions the catalog does hold, drawn from geographies no
    /// issue cited.
    #[test]
    fn only_a_catalog_region_is_a_region() {
        for (case, region, expected) in [
            ("a commonplace Region", "us-east-1", true),
            ("a Region no issue cited", "me-central-1", true),
            ("a Region of another partition", "us-gov-east-1", true),
            ("a plausible index no Region carries", "us-east-9", false),
            ("a geography no Region uses", "zz-nowhere-1", false),
            ("the shortest code the shape admits", "a-b-1", false),
            ("the longest code the shape admits", "abcd-efghijklmnop-opqrs-1", false),
            ("no Region at all", "", false),
        ] {
            let held = is_catalog_region(region);
            assert_eq!(
                held, expected,
                "case {case:?}: expected {region:?} to be a Region={expected}, got {held}"
            );
        }
    }

    /// RULE: the partition a refusal names is the one the emulator's own ARNs carry.
    #[test]
    fn the_partition_is_the_one_the_emulators_arns_carry() {
        let arn = ::engine::emulator_arn("notifications", "", "configuration/x");
        let stated = endpoint_partition();
        assert!(
            arn.starts_with(&format!("arn:{stated}:")),
            "the partition must be the one the minted arn {arn:?} carries, got {stated:?}"
        );
    }
}
