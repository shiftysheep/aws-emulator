// SPDX-License-Identifier: CC0-1.0

//! AWS Proton's published default-quota catalog.

use super::*;

/// AWS Proton's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `proton` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code proton` reports), and the
/// recorded default-quota listing of that code for which `QuotaCode` each quota is published
/// under, the name AWS words it with, its limit, its `None` unit and that every plane of this
/// catalog is published as adjustable and counted per Region.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. The rows publish
/// NO sentence: the text AWS publishes under these codes is not among the data available here,
/// so each row carries the members that are sourced rather than a sentence worded in this file,
/// and is replaced the moment its own sentence can be sourced.
///
/// This service's catalog runs past these rows — the ENVIRONMENT planes beside them — and the
/// rest of it names no code this catalog can cite for the quota it publishes, so those rows are
/// left to the default-quota-set gap rather than published under a guessed binding: a code
/// identifies ONE quota, and a row bound to a code AWS publishes another quota under would
/// misstate that quota's limit.
pub(in crate::state) fn proton_quotas() -> Vec<QuotaRow> {
    vec![
        // The SERVICE plane of the account, and the TEMPLATE planes beside it: the templates of
        // the account and the versions of ONE template, all counted at the same allowance.
        quota("Services per account", 1000.0).code("L-1C8983C3"),
        quota("Templates per account", 1000.0).code("L-405DC02B"),
        // The COMPONENT plane of the account, counted at that same allowance.
        quota("Components per account", 1000.0).code("L-8FBB60E3"),
        quota("Template versions per template", 1000.0).code("L-A1B6A95A"),
        // The INSTANCE plane of ONE service, which this service publishes far below the planes
        // counted for the whole account.
        quota("Service instances per service", 20.0).code("L-E8182F7E"),
    ]
}
