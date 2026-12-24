// SPDX-License-Identifier: CC0-1.0

//! AWS Elemental MediaConnect's published default-quota catalog.

use super::*;

/// AWS Elemental MediaConnect's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `mediaconnect` service code, which
/// states the `QuotaCode` each quota is published under, the name AWS words it with, its
/// limit and its adjustability.
///
/// Every row is published under the `L-` code AWS mints for it. The rest of that listing's
/// codes name no quota whose published name and limit are among the data available here, so
/// they are left to the default-quota-set gap rather than bound to a fact guessed at here;
/// and no row publishes a `Description`, because the sentence this service words its quotas
/// with is not among that data either (see the module header of [`super`]).
pub(in crate::state) fn mediaconnect_quotas() -> Vec<QuotaRow> {
    vec![
        // The flows of the account, which the recorded listing publishes as adjustable.
        quota("Flows", 20.0).code("L-A99016A8"),
        // Two planes this service names as one word apiece, each at the limit the recorded
        // listing states for its own code: the router network interfaces, and the
        // standard-type destination endpoints.
        quota("RouterNetworkInterfaces", 10.0).code("L-6C50CD26"),
        quota("StandardTypeDestinationEndpoints", 1000.0).code("L-1D9B2049"),
    ]
}
