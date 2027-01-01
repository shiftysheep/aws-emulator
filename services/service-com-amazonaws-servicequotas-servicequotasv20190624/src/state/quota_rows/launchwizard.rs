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
/// is what that listing states for the class.
///
/// THE SENTENCE each code publishes is stated by that listing too, and each row carries its
/// own: the class is worded as the plane counted in this account in the current Region, and
/// the two DEPLOYMENT planes are told apart by the deployment statuses their sentence names —
/// which is the only thing that tells a caller what each of these four numbers counts.
pub(in crate::state) fn launchwizard_quotas() -> Vec<QuotaRow> {
    vec![
        quota("Settings Set", 50.0).code("L-B644EE89").describe(
            "The maximum number of settings sets that you can create in this account in the \
             current Region.",
        ),
        quota("Active deployments", 75.0)
            .code("L-E64920AC")
            .describe(
                "The maximum number of deployments with a status other than DELETED in this \
                 account in the current Region.",
            ),
        quota("In-Progress Deployments", 10.0)
            .code("L-0DE2E185")
            .describe(
                "The maximum number of in-progress deployments with a status of IN_PROGRESS or \
                 DELETE_IN_PROGRESS in this account in the current Region.",
            ),
        quota("Deployments", 300.0).code("L-067B0AC5").describe(
            "The maximum number of deployments that you can have in this account in the current \
             Region.",
        ),
    ]
}
