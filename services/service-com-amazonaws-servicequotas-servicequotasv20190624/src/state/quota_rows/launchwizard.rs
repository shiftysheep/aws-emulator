// SPDX-License-Identifier: CC0-1.0

//! AWS Launch Wizard's published default-quota catalog.

use super::*;

/// AWS Launch Wizard's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `launchwizard` service code, which
/// states the `QuotaCode` each of these planes is published under, the name AWS words it
/// with, its limit and its adjustability, in the order that listing publishes them: the
/// SETTINGS SETS the account may hold, the deployments that may be active at once, the
/// deployments that may be in progress at once, and the deployments the account may have in
/// total.
///
/// Every row of that listing is published here, each under the `L-` code AWS mints for it,
/// and every row of this catalog is one of the counted planes of this service: a count with
/// `Unit` `None`, published as adjustable, over no window and against no usage series, which
/// is what that listing states for the class. The sentence published under each code is not
/// among the data available here, and this service has no SOURCED sentence of the class to
/// take the wording from, so the rows publish none rather than a wording chosen here (see the
/// module header of [`super`]).
pub(in crate::state) fn launchwizard_quotas() -> Vec<QuotaRow> {
    vec![
        quota("Settings Set", 50.0).code("L-B644EE89"),
        quota("Active deployments", 75.0).code("L-E64920AC"),
        quota("In-Progress Deployments", 10.0).code("L-0DE2E185"),
        quota("Deployments", 300.0).code("L-067B0AC5"),
    ]
}
