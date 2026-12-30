// SPDX-License-Identifier: CC0-1.0

//! AWS Outposts' published default-quota catalog.

use super::*;

/// AWS Outposts' published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `outposts` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code outposts` reports), and
/// the recorded default-quota listing of that code for which `QuotaCode` each quota is published
/// under, the name AWS words it with, its limit, its `None` unit, that the planes are counted
/// per Region rather than account-wide and that both are adjustable.
///
/// Both rows are published under the `L-` code AWS mints for them, in the order the recorded
/// listing publishes them, each with the sentence published under its own code as the evidence
/// behind this catalog states it: that evidence states the OPENING of each of the two sentences
/// — the plane the row counts and where it is counted — and nothing past it, so each row
/// publishes that opening rather than nothing at all (a row that publishes no sentence makes a
/// quota AWS describes look undescribed) and is replaced the moment the whole sentence published
/// under its code can be sourced.
pub(in crate::state) fn outposts_quotas() -> Vec<QuotaRow> {
    vec![
        // The SITE plane of the account: the sites an account may register for its Outposts,
        // counted in this account in the current region.
        quota("Outpost sites", 100.0).code("L-3D389D34").describe(
            "The maximum number of Outpost sites that you can create in this account in the \
             current region.",
        ),
        // The Outpost plane of ONE site, counted on the site rather than on the account, which
        // is what that row's own sentence words.
        quota("Outposts per site", 10.0)
            .code("L-0B277C74")
            .describe("The maximum number of Outposts that you can create per site."),
    ]
}
