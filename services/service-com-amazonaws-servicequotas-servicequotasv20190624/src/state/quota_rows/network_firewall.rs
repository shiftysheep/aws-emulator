// SPDX-License-Identifier: CC0-1.0

//! AWS Network Firewall's published default-quota catalog.

use super::*;

/// AWS Network Firewall's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `network-firewall` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code network-firewall`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode` each
/// quota is published under, the name AWS words it with, its limit, the sentence it is
/// described by and, where the listing states it, its adjustability.
///
/// Every row is published under the `L-` code AWS mints for it, in the order the recorded
/// listing publishes them. This service's catalog runs far past these rows, and the rest of
/// it names no code this catalog can cite for the quota it names, so those rows are left to
/// the default-quota-set gap rather than published under a code guessed at here.
pub(in crate::state) fn network_firewall_quotas() -> Vec<QuotaRow> {
    vec![
        // The SIZE of one rule group's Suricata rules, which this service publishes as NOT
        // adjustable and as a plain count of characters rather than measured in bytes — the
        // largest limit of this catalog by far.
        quota("Suricata rules string size", 2_000_000.0)
            .code("L-9E55B2E0")
            .fixed()
            .describe(
                "The maximum size of a Suricata-compatible rules string for a rule group, in \
                 bytes.",
            ),
        // The inspection plane of ONE firewall policy: a policy carries one TLS inspection
        // configuration, and this service publishes the plane as NOT adjustable.
        quota("TLS inspection configurations per policy", 1.0)
            .code("L-4F6C862E")
            .fixed()
            .describe("The maximum number of TLS inspection configurations per policy."),
        // The two SHARING planes, each counted on the resource that may be reused rather
        // than on the account: how many policies may reference one rule group, and how many
        // firewalls may reference one policy. Both are published as NOT adjustable.
        quota("Number of policies that can use the same rule group", 1000.0)
            .code("L-9B5B9EFB")
            .fixed()
            .describe(
                "The maximum number of firewall policies that can use the same rule group.",
            ),
        quota("Number of firewalls that can use the same policy", 1000.0)
            .code("L-00042DEC")
            .fixed()
            .describe(
                "The maximum number of firewalls that can use the same firewall policy.",
            ),
        // The resource-filter plane and the TLS configuration plane of the account, each with
        // the sentence the recorded listing states under its code: this service's
        // per-account-per-Region wording around the plane the row counts.
        quota("Resource filters", 50.0)
            .code("L-DBC1A782")
            .describe("The maximum number of resource filters per account per Region."),
        quota("TLS configurations", 20.0)
            .code("L-801F8132")
            .describe("The maximum number of TLS configurations per account per Region."),
        // The VPC ENDPOINT ASSOCIATIONS of one Availability Zone of one firewall, which this
        // service publishes as NOT adjustable, at the name, limit and sentence the recorded
        // listing states for its code: that sentence states the parents the other way round
        // from the row's own name — the associations OF A FIREWALL, counted per Availability
        // Zone.
        quota("VPC endpoint associations per Availability Zone per Firewall", 50.0)
            .code("L-5BF9763F")
            .fixed()
            .describe(
                "The maximum number of VPC endpoint associations for a firewall per \
                 Availability Zone.",
            ),
        // The CHARACTER LENGTH of one Suricata rule: a size of the same rule text the
        // rules-string plane above measures, so it carries that class's adjustability (a hard
        // limit), with the sentence the recorded listing states under its code — which states
        // the length in CHARACTERS and then what else counts toward the limit, a second
        // sentence no other row of this catalog carries.
        quota("Suricata rule character length", 8192.0)
            .code("L-A364946C")
            .fixed()
            .describe(
                "The maximum character length of a Suricata rule. Each variable value in the \
                 rule counts toward this limit.",
            ),
        // The third SHARING plane: how many firewall policies may reference one TLS inspection
        // configuration, published at the same limit and with the same class sentence as the
        // rule-group and policy sharing planes above, around the resource this row is shared
        // on.
        quota("Number of policies using a TLS inspection configuration", 1000.0)
            .code("L-4BA822BD")
            .fixed()
            .describe(
                "The maximum number of firewall policies that can use the same TLS inspection \
                 configuration.",
            ),
        // The CONTAINER ASSOCIATIONS and the STATELESS RULE GROUPS of the account, each at the
        // name and limit the recorded listing states for its code and published as adjustable.
        // The container plane's sentence is the one that listing states under its code; the
        // rule-group plane's own sentence is not among the data available here, so it carries
        // the wording of its CLASS — this service's per-account-per-Region form, which the
        // resource-filter, TLS-configuration and container planes are all published in — and is
        // replaced the moment its own sentence can be sourced (see the module header of
        // [`super`]).
        quota("Container associations", 100.0)
            .code("L-56D4232F")
            .describe("The maximum number of container associations per account per Region."),
        quota("Stateless rulegroups", 50.0)
            .code("L-EAE8E19E")
            .describe("The maximum number of stateless rulegroups per account per Region."),
        // The CA CERTIFICATES of one TLS configuration, which this service publishes as NOT
        // adjustable, at the name and limit the recorded listing states for its code. Its own
        // sentence is not among the data available here, so it carries this service's
        // per-parent wording — the form of the TLS-inspection plane of a policy above — around
        // the plane its own name states (see the module header of [`super`]).
        quota("CA certificates per TLS configuration", 1.0)
            .code("L-52ACCE4C")
            .fixed()
            .describe("The maximum number of CA certificates per TLS configuration."),
    ]
}
