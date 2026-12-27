// SPDX-License-Identifier: CC0-1.0

//! AWS Network Security Manager's published default-quota catalog.

use super::*;

/// AWS Network Security Manager's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `network-security-manager` service
/// code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code network-security-manager`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode` each
/// quota is published under, the name AWS words it with, its limit and, where the listing
/// states it, its adjustability.
///
/// Every row is published under the `L-` code AWS mints for it, in the order the recorded
/// listing publishes them. This service's catalog runs past these rows, and the rest of it
/// names no code this catalog can cite for the quota it names, so those rows are left to the
/// default-quota-set gap rather than published under a code guessed at here. The sentence AWS
/// publishes under each of the codes below is not among the data available here, and this
/// service has no sourced row whose class could word one, so these rows publish none rather
/// than a sentence worded in this file.
pub(in crate::state) fn network_security_manager_quotas() -> Vec<QuotaRow> {
    vec![
        // How deeply ONE scope's expression may nest, which this service publishes as NOT
        // adjustable.
        quota("Scope expression depth", 2.0).code("L-9E165C73").fixed(),
        // The two per-DEPLOYMENT planes: the policies and the scopes one deployment may
        // carry.
        quota("Policies per deployment", 2.0).code("L-52A995F6"),
        quota("Scopes per deployment", 1.0).code("L-3B39598A"),
        // The template plane of the account, the largest limit this catalog publishes.
        quota("Templates per account", 100.0).code("L-B9F0D15B"),
    ]
}
