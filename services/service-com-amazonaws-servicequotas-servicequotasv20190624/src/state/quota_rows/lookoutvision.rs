// SPDX-License-Identifier: CC0-1.0

//! Amazon Lookout for Vision's published default-quota catalog.

use super::*;

/// Amazon Lookout for Vision's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `lookoutvision` service code, which
/// states the `QuotaCode` each quota is published under, the name AWS words it with, its
/// limit and the window a rate row is published over.
///
/// Every row is published under the `L-` code AWS mints for it. The rest of that listing's
/// codes name no quota whose published name and limit are among the data available here, so
/// they are left to the default-quota-set gap rather than bound to a fact guessed at here;
/// and no row publishes a `Description`, because the sentence this service words its quotas
/// with is not among that data either (see the module header of [`super`]).
pub(in crate::state) fn lookoutvision_quotas() -> Vec<QuotaRow> {
    vec![
        // A counted plane of the account: the projects it may hold.
        quota("Maximum number of projects", 100.0).code("L-64685F61"),
        // A RATE: the anomaly-detection requests per second, published over the one-second
        // window the recorded listing carries on this row.
        quota("Maximum number of DetectAnomalies API requests per second", 10.0)
            .code("L-9A58AC7A")
            .period(1, "SECOND"),
    ]
}
