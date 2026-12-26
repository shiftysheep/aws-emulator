// SPDX-License-Identifier: CC0-1.0

//! AWS Elemental MediaTailor's published default-quota catalog.

use super::*;

/// AWS Elemental MediaTailor's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `mediatailor` service code, which states
/// the `QuotaCode` each of these quotas is published under, the name AWS words it with, its
/// limit and — for the rows it states one for — its adjustability, in the order that listing
/// publishes them: the SESSION expiration, the source locations of the account, the programs
/// one channel may carry, and the channel manifest requests served.
///
/// Every row is published under the `L-` code AWS mints for it. The further rows that listing
/// carries, under a code whose published name and limit no source available here states, are
/// left to the default-quota-set gap rather than published under a guessed fact.
///
/// ADJUSTABILITY: that listing states the session expiration as a quota that cannot be raised
/// AND the account's source-location plane as adjustable, so a row of this catalog whose own
/// adjustability it does not state carries the modelled default of `ServiceQuota$Adjustable`
/// (`smithy_query(query="shape", shape="ServiceQuota")`: `@default false`) rather than either
/// of the two statements it makes about another row.
pub(in crate::state) fn mediatailor_quotas() -> Vec<QuotaRow> {
    vec![
        quota("Session expiration", 10.0).code("L-BE3CDF89").fixed(),
        quota("Source Locations", 100.0).code("L-2290981E"),
        quota("Programs Per Channel", 400.0)
            .code("L-7946CFE6")
            .fixed(),
        quota("Channel Manifest Requests", 50.0)
            .code("L-C13EFDBD")
            .fixed(),
    ]
}
