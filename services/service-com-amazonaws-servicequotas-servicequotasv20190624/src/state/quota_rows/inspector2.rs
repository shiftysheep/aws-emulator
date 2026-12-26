// SPDX-License-Identifier: CC0-1.0

//! Amazon Inspector's published default-quota catalog, for the `inspector2` service code.

use super::*;

/// Amazon Inspector's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `inspector2` service code, which states
/// the `QuotaCode` each quota is published under, the name AWS words it with, its limit and
/// its adjustability.
///
/// Every row is published under the `L-` code AWS mints for it, with the sentence that
/// listing publishes under it. The rest of that listing's codes name no quota whose published
/// name and limit are among the data available here, so they are left to the
/// default-quota-set gap rather than bound to a fact guessed at here (see the module header of
/// [`super`]).
///
/// The CLASSIC plane of the service is a service code of its own (`inspector`) with a
/// catalog of its own, so no row of that code is published here.
pub(in crate::state) fn inspector2_quotas() -> Vec<QuotaRow> {
    // The suppression rules of the account, which the recorded listing publishes as NOT
    // adjustable: the allowance is fixed, so no increase can be requested for it.
    vec![quota("Number of Suppression Rules", 500.0)
        .code("L-3CFEE10A")
        .fixed()
        .describe("The maximum number of Suppression Rules allowed per account.")]
}
