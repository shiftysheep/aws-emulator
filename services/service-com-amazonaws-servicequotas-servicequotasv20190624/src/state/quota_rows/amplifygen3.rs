// SPDX-License-Identifier: CC0-1.0

//! AWS Amplify Gen3's published default-quota catalog.

use super::*;

/// AWS Amplify Gen3's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `amplifygen3` service code, which
/// states the `QuotaCode` each quota is published under, the name AWS words it with, the
/// `Unit` it is measured in, its limit and the window it is published over.
///
/// Every row is published under the `L-` code AWS mints for it. The rest of that listing's
/// codes name no quota whose published name and limit are among the data available here, so
/// they are left to the default-quota-set gap rather than bound to a fact guessed at here;
/// and no row publishes a `Description`, because the sentence this service words its quotas
/// with is not among that data either (see the module header of [`super`]).
pub(in crate::state) fn amplifygen3_quotas() -> Vec<QuotaRow> {
    vec![
        // The timeout of ONE hosting-compute function invocation: a MEASURED quota, in the
        // seconds the recorded listing states as its unit rather than a count, and one the
        // listing publishes as NOT adjustable — the timeout is fixed, so no increase can be
        // requested for it.
        quota("Max timeout per hosting compute function invocation", 60.0)
            .code("L-2C5A1F23")
            .unit("Seconds")
            .fixed(),
        // The source-upload storage of the ACCOUNT, measured in gigabytes and published
        // over the five-minute window the recorded listing carries on this row.
        quota("Max total source upload storage per account", 50.0)
            .code("L-886D63B5")
            .unit("Gigabytes")
            .period(5, "MINUTE"),
    ]
}
