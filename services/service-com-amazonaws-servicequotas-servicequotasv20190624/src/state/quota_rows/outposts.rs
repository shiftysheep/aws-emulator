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
/// listing publishes them, each with the WHOLE sentence published under its own code: the
/// plane the row counts and where it is counted, followed by the sentences this service closes
/// each with — what an Outpost site is, and which of an account's Outpost resources the second
/// plane limits. Both are fixed text of the published sentence rather than anything derived
/// from a request or from state, so each row carries it in full; a row that published only its
/// opening would publish prose that is not the service's.
pub(in crate::state) fn outposts_quotas() -> Vec<QuotaRow> {
    vec![
        // The SITE plane of the account: the sites an account may register for its Outposts,
        // counted in this account in the current region, with the sentence that names what
        // such a site is.
        quota("Outpost sites", 100.0).code("L-3D389D34").describe(
            "The maximum number of Outpost sites that you can create in this account in the \
             current region. An Outpost site is the customer-managed physical building where \
             you power and attach your Outpost equipment to the network.",
        ),
        // The Outpost plane of ONE site, counted on the site rather than on the account, which
        // is what that row's own sentence words — and which names the VIRTUAL resources of the
        // account this plane limits.
        quota("Outposts per site", 10.0).code("L-0B277C74").describe(
            "The maximum number of Outposts that you can create per site. AWS Outposts \
             includes hardware and virtual resources known as Outposts. This quota limits \
             your Outpost virtual resources.",
        ),
    ]
}
