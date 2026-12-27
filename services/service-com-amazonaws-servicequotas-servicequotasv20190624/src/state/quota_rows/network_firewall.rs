// SPDX-License-Identifier: CC0-1.0

//! AWS Network Firewall's published default-quota catalog.

use super::*;

/// AWS Network Firewall's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `network-firewall` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code network-firewall`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode` each
/// quota is published under, the name AWS words it with, its limit and, where the listing
/// states it, its adjustability.
///
/// Every row is published under the `L-` code AWS mints for it, in the order the recorded
/// listing publishes them. This service's catalog runs far past these rows, and the rest of
/// it names no code this catalog can cite for the quota it names, so those rows are left to
/// the default-quota-set gap rather than published under a code guessed at here. The sentence
/// AWS publishes under each of the codes below is not among the data available here, and this
/// service has no sourced row whose class could word one, so these rows publish none rather
/// than a sentence worded in this file.
pub(in crate::state) fn network_firewall_quotas() -> Vec<QuotaRow> {
    vec![
        // The SIZE of one rule group's Suricata rules, which this service publishes as NOT
        // adjustable and as a plain count of characters rather than measured in bytes — the
        // largest limit of this catalog by far.
        quota("Suricata rules string size", 2_000_000.0)
            .code("L-9E55B2E0")
            .fixed(),
        // The inspection plane of ONE firewall policy: a policy carries one TLS inspection
        // configuration.
        quota("TLS inspection configurations per policy", 1.0).code("L-4F6C862E"),
        // The two SHARING planes, each counted on the resource that may be reused rather
        // than on the account: how many policies may reference one rule group, and how many
        // firewalls may reference one policy.
        quota("Number of policies that can use the same rule group", 1000.0)
            .code("L-9B5B9EFB"),
        quota("Number of firewalls that can use the same policy", 1000.0).code("L-00042DEC"),
    ]
}
