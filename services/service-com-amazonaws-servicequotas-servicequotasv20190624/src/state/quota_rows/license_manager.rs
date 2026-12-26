// SPDX-License-Identifier: CC0-1.0

//! AWS License Manager's published default-quota catalog.

use super::*;

/// The sentence this service publishes for a COUNTED plane: `Total number of <the plane the
/// row counts>.`
///
/// SOURCE: the recorded default-quota listing of this service code, which words the
/// instances a license asset group aggregates, the license configurations of an account and
/// the rules of one custom license asset ruleset in exactly this form around that plane's own
/// counted phrase — this service counts a TOTAL where most services publish a maximum.
fn total_number_description(counted: &str) -> String {
    format!("Total number of {counted}.")
}

/// AWS License Manager's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `license-manager` service code, which
/// states the `QuotaCode` each quota is published under, the name AWS words it with, its
/// limit, its adjustability and the sentence published under it.
///
/// Every row is published under the `L-` code AWS mints for it. The rest of that listing's
/// codes name no quota whose published name and limit are among the data available here, so
/// they are left to the default-quota-set gap rather than bound to a fact guessed at here
/// (see the module header of [`super`]).
///
/// The LINUX-SUBSCRIPTION and USER-SUBSCRIPTION planes are service codes of their own
/// (`license-manager-linux-subscriptions`, `license-manager-user-subscriptions`), so no row
/// of those codes is published here.
pub(in crate::state) fn license_manager_quotas() -> Vec<QuotaRow> {
    vec![
        // The instances one license asset group aggregates across an ORGANIZATION, the
        // largest limit of this catalog's rows, worded by what each group does with the
        // instances rather than by the counted phrase its name states.
        quota(
            "Number of instances aggregated per license asset group per organization",
            50_000.0,
        )
        .code("L-30F617EC")
        .describe(
            "Total number of instances each license asset group can aggregate usage data for \
             each organization.",
        ),
        // The license configurations of the account, worded by what may be CREATED in one.
        quota("License configurations", 25.0)
            .code("L-CDB75D7A")
            .describe("Total number of license configurations that can be created in an account."),
        // The rules of ONE custom license asset ruleset, which AWS publishes as a HARD limit:
        // the ruleset's shape is fixed, so no increase can be requested for it.
        quota("Rules per custom license asset ruleset", 5.0)
            .code("L-A6872F54")
            .fixed()
            .describe(&total_number_description(
                "rules per custom license asset ruleset",
            )),
        // The RULESETS of the account, published as a hard limit beside the rules of one of
        // them, and the license asset GROUPS of the account. Neither row's own sentence is
        // among the data available here, so each carries this service's counted-plane form
        // around the plane its own name states, and is replaced the moment its own sentence can
        // be sourced (see the module header).
        quota("Custom license asset rulesets per account", 25.0)
            .code("L-9FC671A7")
            .fixed()
            .describe(&total_number_description(
                "custom license asset rulesets per account",
            )),
        quota(
            "Number of instances tracked per license asset group per organization per region",
            25_000.0,
        )
        .code("L-46604BA1")
        // The instances one group TRACKS per organization per Region, the plane counted
        // alongside the aggregation plane above. Its own sentence is not among the data
        // available here (three candidate wordings were tried against the recorded listing and
        // none is its text), so it carries that plane's form around what its own name states.
        .describe(
            "Total number of instances each license asset group can track usage data for each \
             organization for each region.",
        ),
        quota("License asset groups per account", 25.0)
            .code("L-D603D41E")
            .describe(&total_number_description("license asset groups per account")),
    ]
}
