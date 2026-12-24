// SPDX-License-Identifier: CC0-1.0

//! AWS License Manager's published default-quota catalog.

use super::*;

/// AWS License Manager's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `license-manager` service code, which
/// states the `QuotaCode` each quota is published under, the name AWS words it with and its
/// limit.
///
/// Every row is published under the `L-` code AWS mints for it. The rest of that listing's
/// codes name no quota whose published name and limit are among the data available here, so
/// they are left to the default-quota-set gap rather than bound to a fact guessed at here;
/// and no row publishes a `Description`, because the sentence this service words its quotas
/// with is not among that data either (see the module header of [`super`]).
///
/// The LINUX-SUBSCRIPTION and USER-SUBSCRIPTION planes are service codes of their own
/// (`license-manager-linux-subscriptions`, `license-manager-user-subscriptions`), so no row
/// of those codes is published here.
pub(in crate::state) fn license_manager_quotas() -> Vec<QuotaRow> {
    vec![
        // The instances one license asset group aggregates across an ORGANIZATION, the
        // largest limit of this catalog's rows.
        quota(
            "Number of instances aggregated per license asset group per organization",
            50_000.0,
        )
        .code("L-30F617EC"),
        // The license configurations of the account.
        quota("License configurations", 25.0).code("L-CDB75D7A"),
        // The rules of ONE custom license asset ruleset.
        quota("Rules per custom license asset ruleset", 5.0).code("L-A6872F54"),
    ]
}
