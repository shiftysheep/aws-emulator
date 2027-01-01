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

/// One per-FILE ceiling of this service: the largest single file of one format that Macie
/// analyses.
///
/// Every member of such a row but the format's own name and the ceiling is the same across the
/// class — the plane is named for the format whose files it bounds, published in megabytes as a
/// quota that cannot be raised, and described by the sentence this service publishes for the
/// class around that format's own name — so one constructor fills it and two rows of the class
/// cannot drift apart.
///
/// SOURCE: the recorded default-quota listing of `macie2`, which carries exactly this sentence
/// for its Portable Document Format ceiling; `format_phrase` is the format as that listing
/// names it, which is also the phrase the row's `QuotaName` is built from.
fn macie2_file_size_ceiling(code: &str, format_phrase: &str, megabytes: f64) -> QuotaRow {
    quota(format!("{format_phrase} file size"), megabytes)
        .code(code)
        .unit(MEGABYTES)
        .fixed()
        .describe(&format!(
            "The maximum size (in MB) of an individual {format_phrase} file that Macie can \
             analyze. If a file is larger, Macie doesn't analyze any data in the file."
        ))
}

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
/// ADJUSTABILITY. That listing states this service's monthly discovery volume as adjustable,
/// and its preventative-control monitoring and its member-account plane as quotas that cannot
/// be raised. The per-file ceiling and the finding-occurrence ceiling are ceilings of the same
/// CLASS as that monitoring row — a published maximum of the analysis itself rather than an
/// allowance of the account — and no source available here states an adjustability of their
/// own, so they carry the modelled default of `ServiceQuota$Adjustable`
/// (`smithy_query(query="shape", shape="ServiceQuota")`: `@default false`), which is also
/// what the sourced row of their class carries.
///
/// THE SENTENCE of a row is the one that listing publishes under its code: the per-file
/// ceiling carries the wording of its class ([`macie2_file_size_ceiling`]), and the rows whose
/// own sentence no source available here states publish none rather than a wording chosen here
/// or the sentence of another class (see the module header of [`super`]).
pub(in crate::state) fn macie2_quotas() -> Vec<QuotaRow> {
    vec![
        quota("Preventative control monitoring", 10_000.0)
            .code("L-08803FD0")
            .fixed(),
        quota("Sensitive data discovery per month per account", 5.0)
            .code("L-FEB8D34D")
            .unit(TERABYTES),
        macie2_file_size_ceiling("L-6C7B3990", "Portable Document Format (.pdf)", 1024.0),
        quota("Sensitive data finding occurrences", 15.0)
            .code("L-A8D2158C")
            .fixed(),
        quota("Member accounts by invitation", 1000.0)
            .code("L-7AF7F5C8")
            .fixed(),
        // The FINDINGS-RULE plane: the recorded listing states the code, the name and the
        // limit published under it, but not its adjustability, so the row carries the modelled
        // default of `ServiceQuota$Adjustable` and is replaced the moment its own statement can
        // be sourced.
        quota("Findings rules", 1000.0).code("L-E2FBEE6E").fixed(),
    ]
}
