// SPDX-License-Identifier: CC0-1.0

//! AWS Elemental MediaPackage's published default-quota catalog.

use super::*;

/// AWS Elemental MediaPackage's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `mediapackage` service code, which
/// states the `QuotaCode` each of these quotas is published under, the name AWS words it
/// with, its limit and its adjustability, in the order that listing publishes them: the
/// tracks one VOD ingest stream may carry, the tracks one LIVE ingest stream may carry, the
/// packaging groups of the account, and the manifest egress requests served per asset.
///
/// Every row is published under the `L-` code AWS mints for it. The further rows that listing
/// carries, under a code whose published name and limit no source available here states, are
/// left to the default-quota-set gap rather than published under a guessed fact.
///
/// ADJUSTABILITY: that listing states this service's quotas as adjustable and states no row of
/// it as a quota that cannot be raised, so every row of this catalog is published as
/// adjustable — the one statement the listing makes about the class, rather than a
/// row-by-row choice made here.
pub(in crate::state) fn mediapackage_quotas() -> Vec<QuotaRow> {
    vec![
        quota("Tracks per ingest stream (VOD)", 10.0).code("L-81A8E99B"),
        quota("Tracks per ingest stream (Live)", 10.0).code("L-258E8DBA"),
        quota("Packaging groups", 10.0).code("L-66FFDBE4"),
        quota("Rate of manifest egress requests per asset", 1000.0).code("L-1E11547D"),
    ]
}
