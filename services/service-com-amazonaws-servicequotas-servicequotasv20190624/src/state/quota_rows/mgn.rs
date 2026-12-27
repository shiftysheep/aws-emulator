// SPDX-License-Identifier: CC0-1.0

//! AWS Application Migration Service's published default-quota catalog.

use super::*;

/// AWS Application Migration Service's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `mgn` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code mgn` reports), and the
/// recorded default-quota listing of that code for which `QuotaCode` each quota is published
/// under, the name AWS words it with — this service abbreviates "maximum" to `Max` on every
/// one of them — its limit and, where the listing states it, its adjustability.
///
/// Every row is published under the `L-` code AWS mints for it, in the order the recorded
/// listing publishes them. This service's catalog runs far past these rows, and the rest of
/// it names no code this catalog can cite for the quota it names, so those rows are left to
/// the default-quota-set gap rather than published under a code guessed at here. The sentence
/// AWS publishes under each of the codes below is not among the data available here, and this
/// service has no sourced row whose class could word one, so these rows publish none rather
/// than a sentence worded in this file.
pub(in crate::state) fn mgn_quotas() -> Vec<QuotaRow> {
    vec![
        // The application plane of the account, which this service publishes as NOT
        // adjustable: no increase can be requested for the applications a migration may
        // have active at once.
        quota("Max active applications", 200.0).code("L-D5507441").fixed(),
        // The network-migration plane, counted per account per Region, and the rule plane
        // of ONE network migration definition.
        quota(
            "Max network migration definitions per account per Region",
            5.0,
        )
        .code("L-D617A7E7"),
        quota(
            "Max NSX security policy rules per network migration definition",
            2500.0,
        )
        .code("L-866BF8B4"),
        // The archived-wave plane, and the source-server plane of the whole account — the
        // largest limit this service publishes.
        quota("Max archived waves", 10_000.0).code("L-BB9C7114"),
        quota("Max Total Source Servers Per AWS Account", 50_000.0).code("L-967C958D"),
    ]
}
