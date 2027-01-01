// SPDX-License-Identifier: CC0-1.0

//! AWS License Manager's published default-quota catalog.

use super::*;

/// The sentence this service publishes for a COUNTED plane: `Total number of <the plane the
/// row counts>.`
///
/// SOURCE: the recorded default-quota listing of this service code, which words the rules of
/// one custom license asset ruleset in exactly this form around that plane's own counted
/// phrase — this service counts a TOTAL where most services publish a maximum.
fn total_number_description(counted: &str) -> String {
    format!("Total number of {counted}.")
}

/// The sentence this service publishes for a plane counted on the ACCOUNT, worded by what may
/// be CREATED there: `Total number of <counted> that can be created per account.`
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes the custom
/// license asset RULESETS of an account and its license asset GROUPS in exactly this form
/// around each plane's own counted phrase.
fn created_per_account_description(counted: &str) -> String {
    format!("Total number of {counted} that can be created per account.")
}

/// The sentence this service publishes for the instances one license asset group AGGREGATES
/// usage data for, on the plane the row is counted on.
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes the
/// per-organization and the per-account aggregation planes in exactly this form around the
/// scope each is counted on.
fn aggregation_description(scope: &str) -> String {
    format!(
        "Total number of instances each license asset group can aggregate usage data for each \
         {scope}."
    )
}

/// The sentence this service publishes for the instances one license asset group TRACKS AND
/// EVALUATES in a Region, on the plane the row is counted on.
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes the
/// per-organization tracking plane in exactly this form; the per-account plane of the same
/// class, whose own sentence is not among the data available here, carries it around the scope
/// its own name states (see the module header of [`super`]).
fn tracking_description(scope: &str) -> String {
    format!(
        "Total number of instances each license asset group can track and evaluate for each \
         {scope} in a region."
    )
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
        // The instances one license asset group aggregates, across an ORGANIZATION and for one
        // ACCOUNT: one class worded by what each group does with the instances rather than by
        // the counted phrase its name states, published at the scope's own limit.
        quota(
            "Number of instances aggregated per license asset group per organization",
            50_000.0,
        )
        .code("L-30F617EC")
        .describe(&aggregation_description("organization")),
        quota(
            "Number of instances aggregated per license asset group per account",
            10_000.0,
        )
        .code("L-252E35E9")
        .describe(&aggregation_description("account")),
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
        // them, and the license asset GROUPS of the account, which AWS publishes as a hard
        // limit too: both are worded by what may be created per account.
        quota("Custom license asset rulesets per account", 25.0)
            .code("L-9FC671A7")
            .fixed()
            .describe(&created_per_account_description(
                "custom license asset rulesets",
            )),
        quota("License asset groups per account", 25.0)
            .code("L-D603D41E")
            .fixed()
            .describe(&created_per_account_description("license asset groups")),
        // The instances one group TRACKS AND EVALUATES in a Region, per ORGANIZATION and per
        // ACCOUNT. The per-organization sentence is the one the recorded listing states under
        // its code; the per-account row's own sentence is not among the data available here, so
        // it carries that class around the scope its own name states and is replaced the moment
        // its own sentence can be sourced (see the module header).
        quota(
            "Number of instances tracked per license asset group per organization per region",
            25_000.0,
        )
        .code("L-46604BA1")
        .describe(&tracking_description("organization")),
        quota(
            "Number of instances tracked per license asset group per account per region",
            5_000.0,
        )
        .code("L-F6FC7130")
        .describe(&tracking_description("account")),
        // The RULESETS of one asset group, published as a hard limit the way the account's own
        // ruleset plane is, and the license-configuration ASSOCIATIONS of one resource, which
        // AWS publishes as adjustable. Each row's name, limit, adjustability and sentence are
        // the ones the recorded listing states for its code: the ruleset plane is worded by
        // what may be ATTACHED to a license asset group and the association plane by what may
        // be ASSOCIATED with a resource, neither in this service's counted-TOTAL voice.
        quota("License asset rulesets per asset group", 5.0)
            .code("L-60C1FE55")
            .fixed()
            .describe(
                "Total number of license asset rulesets that can attached to a license asset \
                 group.",
            ),
        quota("License configuration associations per resource", 10.0)
            .code("L-0B08C8C5")
            .describe("Number of license configurations that can be associated with a resource."),
        // The ACCOUNTS one organization may have under License Manager — the largest limit this
        // catalog publishes — and the UPDATES one report generator may take in a day. Both are
        // published as NOT adjustable: these are the capacities of the service itself rather
        // than of the account, so no increase can be requested for either. Each row's name,
        // limit, adjustability and sentence are the ones the recorded listing states for its
        // code, and both sentences are worded as a MAXIMUM rather than in this service's
        // counted-TOTAL voice.
        quota("Number of accounts per organization for License Manager", 15_000.0)
            .code("L-FD8F1E79")
            .fixed()
            .describe(
                "The maximum number of accounts within your organization that License Manager \
                 can support.",
            ),
        quota("Number of updates for a report generator per day", 25.0)
            .code("L-908B54DF")
            .fixed()
            .describe("The maximum number of updates per day for a given report generator."),
        // The license CONVERSION TASKS one resource may take in a day and the counted
        // ENTITLEMENTS of one license, at the names and limits the recorded listing states for
        // their codes. Neither sentence nor adjustability is among the data available here, so
        // each row carries this service's counted-TOTAL wording around the plane its own name
        // states and the adjustability this catalog's per-resource and per-license planes are
        // published at, and is replaced the moment its own are sourced (see the module header
        // of [`super`]).
        quota("License conversion tasks per resource per day", 5.0)
            .code("L-6FD36464")
            .describe(&total_number_description(
                "license conversion tasks per resource per day",
            )),
        quota("Total number counted entitlements per license", 25.0)
            .code("L-D92A2CE4")
            .describe(&total_number_description("counted entitlements per license")),
    ]
}
