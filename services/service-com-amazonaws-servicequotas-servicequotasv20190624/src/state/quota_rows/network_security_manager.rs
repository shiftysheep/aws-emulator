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
        // The POLICY plane of the account, which this service publishes as NOT adjustable like
        // every other row of this catalog, at the name and limit the recorded listing states
        // for its code and with the sentence of its own CLASS — the form this service's stated
        // account planes (the template row above) are published in, with what this row counts
        // in it.
        quota("Policies per account", 100.0)
            .code("L-1561EEAA")
            .fixed()
            .describe(
                "The maximum number of policies that you can create in this account in the \
                 current Region.",
            ),
        // The administrator PRIORITY LEVELS and the SNAPSHOTS of one resource, at the names,
        // limits and sentences the recorded listing states for their codes, with the
        // adjustability this service publishes every plane of its catalog at. The priority
        // levels are worded by what they are ASSIGNED TO rather than as a maximum, and the
        // snapshot plane's sentence ENUMERATES the resources a snapshot is counted per and
        // scopes the count to this account in the current Region.
        quota("Administrator priority levels", 10.0)
            .code("L-1BA37BE6")
            .fixed()
            .describe(
                "The number of priority levels that you can assign to administrator accounts.",
            ),
        quota("Snapshots per resource", 10.0)
            .code("L-65C82484")
            .fixed()
            .describe(
                "The maximum number of snapshots that you can save for each rule, template, \
                 policy, scope, or deployment in this account in the current Region.",
            ),
        // The composition planes of ONE AWS WAF policy and of ONE template, and the BREADTH of
        // a scope expression beside the nesting depth above: each at the name and limit the
        // recorded listing states for its code and published as NOT adjustable, as every plane
        // of this catalog is. None of their sentences is among the data available here, so
        // each carries the wording of its own CLASS — this service's per-parent form for the
        // two composition planes, and the scope-expression form of the depth row for the
        // breadth — and is replaced the moment its own sentence can be sourced (see the module
        // header of [`super`]).
        quota("Rules and templates combined per AWS WAF policy", 100.0)
            .code("L-19B95F4A")
            .fixed()
            .describe(
                "The maximum number of rules and templates combined that each AWS WAF policy \
                 in this account can reference.",
            ),
        quota("Rules per template", 50.0)
            .code("L-83C7F613")
            .fixed()
            .describe(
                "The maximum number of rules that each template in this account can reference.",
            ),
        quota("Scope expression breadth", 20.0)
            .code("L-0074E90A")
            .fixed()
            .describe("The maximum number of expressions at one level of a scope expression."),
    ]
}
