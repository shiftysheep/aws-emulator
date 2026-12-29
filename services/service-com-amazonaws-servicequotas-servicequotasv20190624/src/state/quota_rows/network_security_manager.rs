// SPDX-License-Identifier: CC0-1.0

//! AWS Network Security Manager's published default-quota catalog.

use super::*;

/// AWS Network Security Manager's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `network-security-manager` service
/// code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code network-security-manager`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode` each
/// quota is published under, the name AWS words it with, its limit, the sentence it is
/// described by and, where the listing states it, its adjustability.
///
/// Every row is published under the `L-` code AWS mints for it, in the order the recorded
/// listing publishes them. This service's catalog runs past these rows, and the rest of it
/// names no code this catalog can cite for the quota it names, so those rows are left to the
/// default-quota-set gap rather than published under a code guessed at here.
pub(in crate::state) fn network_security_manager_quotas() -> Vec<QuotaRow> {
    vec![
        // How deeply ONE scope's expression may nest, which this service publishes as NOT
        // adjustable.
        quota("Scope expression depth", 2.0)
            .code("L-9E165C73")
            .fixed()
            .describe("The maximum number of nested levels in a scope expression."),
        // The two per-DEPLOYMENT planes: the policies and the scopes one deployment may
        // reference, both published as NOT adjustable. Their sentences are worded on what a
        // deployment REFERENCES rather than on what the account creates.
        quota("Policies per deployment", 2.0)
            .code("L-52A995F6")
            .fixed()
            .describe(
                "The maximum number of policies that each deployment in this account can \
                 reference.",
            ),
        quota("Scopes per deployment", 1.0)
            .code("L-3B39598A")
            .fixed()
            .describe(
                "The maximum number of scopes that each deployment in this account can \
                 reference.",
            ),
        // The template plane of the account, the largest limit this catalog publishes, also
        // published as NOT adjustable.
        quota("Templates per account", 100.0)
            .code("L-B9F0D15B")
            .fixed()
            .describe(
                "The maximum number of templates that you can create in this account in the \
                 current Region.",
            ),
        // The deployment plane of the account, likewise NOT adjustable. The sentence AWS
        // publishes under its code is not stated outright by the data available here, so the
        // row carries the sentence of its own CLASS — the form this service's stated account
        // plane (the template row above) is published in, with what this row counts in it —
        // which the recorded listing of the code bears out.
        quota("Deployments per account", 100.0)
            .code("L-8D39D572")
            .fixed()
            .describe(
                "The maximum number of deployments that you can create in this account in \
                 the current Region.",
            ),
        // The template plane of ONE AWS WAF policy, which this service publishes as NOT
        // adjustable. The sentence published under its code is not stated outright by the data
        // available here either, so the row carries the sentence of its own CLASS — the form
        // this service's stated per-parent planes are published in, with the parent this row
        // is counted on in it — which the recorded listing of the code bears out.
        quota("Templates per AWS WAF policy", 2.0)
            .code("L-948719E3")
            .fixed()
            .describe(
                "The maximum number of templates that each AWS WAF policy in this account can \
                 reference.",
            ),
    ]
}
