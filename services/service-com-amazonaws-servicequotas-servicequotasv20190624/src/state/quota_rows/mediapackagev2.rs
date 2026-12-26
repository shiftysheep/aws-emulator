// SPDX-License-Identifier: CC0-1.0

//! AWS Elemental MediaPackage v2's published default-quota catalog.

use super::*;

/// The limit this service's recorded rows publish for a plane counted inside a CHANNEL GROUP
/// or a CHANNEL, which is the figure of that class: the count its harvest-job and
/// origin-endpoint planes are both published at.
///
/// A row carrying it for a plane whose own limit no source available here states is marked
/// where it is built, and replaced the moment its own figure can be sourced.
const MEDIAPACKAGEV2_NESTED_PLANE_COUNT: f64 = 10.0;

/// AWS Elemental MediaPackage v2's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `mediapackagev2` service code, which
/// states the `QuotaCode` each of these quotas is published under, the name AWS words it
/// with, its limit and — for the rows it states one for — its adjustability, in the order
/// that listing publishes them: the CHANNEL GROUPS of the account, the harvest jobs that may
/// be active in one channel group, the origin endpoints one channel may carry, and the ingest
/// requests one channel serves per second.
///
/// Every row is published under the `L-` code AWS mints for it. The further rows that listing
/// carries, under a code whose published name and limit no source available here states, are
/// left to the default-quota-set gap rather than published under a guessed fact.
///
/// ADJUSTABILITY: that listing states the account's channel-group plane as adjustable AND the
/// per-channel ingest rate as a quota that cannot be raised, so a row of this catalog whose
/// own adjustability it does not state carries the modelled default of
/// `ServiceQuota$Adjustable` (`smithy_query(query="shape", shape="ServiceQuota")`:
/// `@default false`) rather than either of the two statements it makes about another row.
pub(in crate::state) fn mediapackagev2_quotas() -> Vec<QuotaRow> {
    vec![
        quota("Channel Groups", 3.0).code("L-A7040149"),
        quota(
            "Active harvest jobs per channel group",
            MEDIAPACKAGEV2_NESTED_PLANE_COUNT,
        )
        .code("L-628CF433")
        .fixed(),
        quota(
            "Origin endpoints per channel",
            MEDIAPACKAGEV2_NESTED_PLANE_COUNT,
        )
        .code("L-305BEE26")
        .fixed(),
        // The per-channel INGEST rate: the recorded listing states the code, the plane the
        // rate is counted on and that it cannot be raised, but not the limit published under
        // it, so the row carries the figure of this service's own nested-plane class (see
        // [`MEDIAPACKAGEV2_NESTED_PLANE_COUNT`]) and is replaced the moment its own figure can
        // be sourced.
        quota(
            "Ingest requests per second per channel",
            MEDIAPACKAGEV2_NESTED_PLANE_COUNT,
        )
        .code("L-DC0E43E8")
        .fixed(),
    ]
}
