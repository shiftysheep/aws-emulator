// SPDX-License-Identifier: CC0-1.0

//! AWS Mainframe Modernization's published default-quota catalog, for the `m2` service code.

use super::*;

/// AWS Mainframe Modernization's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `m2` service code, which states the
/// `QuotaCode` each quota is published under, the name AWS words it with and its limit.
///
/// Every row is published under the `L-` code AWS mints for it. The rest of that listing's
/// codes name no quota whose published name and limit are among the data available here, so
/// they are left to the default-quota-set gap rather than bound to a fact guessed at here;
/// and no row publishes a `Description`, because the sentence this service words its quotas
/// with is not among that data either (see the module header of [`super`]).
pub(in crate::state) fn m2_quotas() -> Vec<QuotaRow> {
    vec![
        // The file systems ONE environment may mount, the smallest limit of this catalog's
        // rows.
        quota("Max number of EFS filesystems per environment", 1.0).code("L-5D943D0B"),
        // The instances of ONE high-availability environment, which this service names in
        // title case.
        quota("Max Instances Per High Availability Environment", 12.0).code("L-24ACBEAE"),
        // The applications of the ACCOUNT.
        quota("Max Applications Per AWS Account", 20.0).code("L-00464274"),
    ]
}
