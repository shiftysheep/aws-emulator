// SPDX-License-Identifier: CC0-1.0

//! Amazon Macie's published default-quota catalog.

use super::*;

/// The `Unit`s this service publishes a MEASURED quota in: the volume of data it analyses per
/// month, and the size of one file it analyses.
///
/// SOURCE: the recorded default-quota listing of `macie2`, which publishes its monthly
/// discovery volume in terabytes and its per-file ceilings in megabytes. They are the units
/// of the quota itself, so a client reading a limit of 5 knows it is 5 TB rather than 5
/// bytes.
const TERABYTES: &str = "Terabytes";
const MEGABYTES: &str = "Megabytes";

/// Amazon Macie's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `macie2` service code, which states the
/// `QuotaCode` each of these quotas is published under, the name AWS words it with, its
/// limit, its `Unit` and — for the rows it states one for — its adjustability, in the order
/// that listing publishes them.
///
/// Every row is published under the `L-` code AWS mints for it. The further rows that listing
/// carries, under a code whose published name and limit no source available here states, are
/// left to the default-quota-set gap rather than published under a guessed fact.
///
/// ADJUSTABILITY. That listing states this service's monthly discovery volume as adjustable
/// and its preventative-control monitoring as a quota that cannot be raised. The per-file
/// ceiling and the finding-occurrence ceiling are ceilings of the same CLASS as that
/// monitoring row — a published maximum of the analysis itself rather than an allowance of
/// the account — and no source available here states an adjustability of their own, so they
/// carry the modelled default of `ServiceQuota$Adjustable`
/// (`smithy_query(query="shape", shape="ServiceQuota")`: `@default false`), which is also
/// what the sourced row of their class carries.
pub(in crate::state) fn macie2_quotas() -> Vec<QuotaRow> {
    vec![
        quota("Preventative control monitoring", 10_000.0)
            .code("L-08803FD0")
            .fixed(),
        quota("Sensitive data discovery per month per account", 5.0)
            .code("L-FEB8D34D")
            .unit(TERABYTES),
        quota("Portable Document Format (.pdf) file size", 1024.0)
            .code("L-6C7B3990")
            .unit(MEGABYTES)
            .fixed(),
        quota("Sensitive data finding occurrences", 15.0)
            .code("L-A8D2158C")
            .fixed(),
    ]
}
