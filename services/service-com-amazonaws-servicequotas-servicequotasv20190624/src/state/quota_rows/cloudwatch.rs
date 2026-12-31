// SPDX-License-Identifier: CC0-1.0

//! The CloudWatch Omni plane's published default-quota catalog, which the `cloudwatch`
//! service code publishes (Amazon CloudWatch itself is integrated under `monitoring`).

use super::*;

/// The `AWS/Usage` display name this plane publishes its usage under, which is the
/// `Service` dimension of its metered quota.
const CLOUDWATCH_OMNI_USAGE_SERVICE: &str = "CloudWatch Omni";

/// The resource type the per-space planes of this service are counted on, which is the
/// `ContextScopeType` every record of such a quota reports.
///
/// SOURCE: the recorded default-quota listing of the `cloudwatch` service code, which
/// publishes the per-space plane with this resource type beside the `RESOURCE` scope.
const CLOUDWATCH_SPACE: &str = "AWS::CloudWatch::Space";

/// One per-API REQUEST-RATE quota of this plane: the requests of one operation an account
/// may make per second, published as `Rate of <Api> requests`.
///
/// A rate is published OVER A WINDOW — the one second its own name counts the requests in —
/// which is the member that makes it a rate rather than a count, so the class carries it.
/// The sentence published under such a code is not among the data available here, so the row
/// carries the sentence AMAZON CLOUDWATCH words a per-API rate with — the one its own
/// recorded rate rows carry under the `monitoring` service code
/// ([`commas_request_rate_description`]), this plane being a plane of that service — marked
/// here as this catalog's choice rather than a fact published under the code, and replaced
/// the moment the row's own sentence can be sourced. The `AWS/Usage` series the calls are
/// counted in is no part of that class, so a row of it publishes none.
///
/// SOURCE: the recorded default-quota listing of the `cloudwatch` service code, which states
/// the name and the per-second limit published under each of these codes.
fn omni_api_rate(code: &str, api_name: &str, requests_per_second: f64) -> QuotaRow {
    quota(format!("Rate of {api_name} requests"), requests_per_second)
        .code(code)
        .period(1, "SECOND")
        .describe(&commas_request_rate_description(api_name))
}

/// The CloudWatch Omni plane's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `cloudwatch` service code, which
/// states which quota each `QuotaCode` names and the facts published under it.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. The rest of
/// this plane's published catalog names no code this catalog can cite for the quota it
/// names, so those rows are left to the default-quota-set gap rather than published under a
/// code this catalog would be guessing at: a code identifies ONE quota, and a row published
/// under another quota's code resolves a limit AWS never published there.
pub(in crate::state) fn cloudwatch_quotas() -> Vec<QuotaRow> {
    vec![
        // The agent CREDITS an account may spend in a billing month: AWS publishes it as
        // not adjustable, metered by the credits-used series CloudWatch publishes for
        // this plane, over the window that series is published on — an hour, which this
        // row states rather than the window a resource count is reported on. Its sentence
        // states the plane the credits are counted on — the account, in the Region, per
        // month — which is the month the row's own name names.
        quota("Monthly Omni agent credits", 100000.0)
            .code("L-111E0C2D")
            .fixed()
            .describe(
                "The maximum number of Omni agent credits per account per region per month.",
            )
            .period(1, "HOUR")
            .metric(usage_metric(
                CLOUDWATCH_OMNI_USAGE_SERVICE,
                &[
                    ("Class", "None"),
                    ("Resource", "OmniAgentCreditsUsed"),
                    ("Type", "Resource"),
                ],
            )),
        // The ALERTS one SPACE may hold: a quota counted on the space rather than on the
        // account, so every record of it reports the `RESOURCE` scope and names the space
        // resource type ([`CLOUDWATCH_SPACE`]) — a published fact of the quota, which is why
        // the row states it whatever level an increase may be asked for at. Its published
        // sentence is not among the data available here, so it carries this plane's
        // counted-plane voice around its own published name — the voice its sourced credits
        // row above is worded in, which names the plane the quota is counted on — marked here
        // as this catalog's rendering rather than a published fact.
        quota("Alerts per space", 500.0)
            .code("L-1ACFCDBB")
            .adjustable_at(LEVEL_ACCOUNT, CLOUDWATCH_SPACE)
            .counted_per_resource()
            .describe(&format!("{}.", maximum_number_phrase("alerts per space"))),
        // The per-API rates of this plane, each published under its own code at the
        // per-second limit the recorded listing states for it.
        omni_api_rate("L-8D3A55F3", "UpdateOmniDashboard", 5.0),
        omni_api_rate("L-911ED6CB", "ListExperiments", 20.0),
        // The SQL queries the account may have running at once in the Region: a concurrency
        // rather than a rate, so it carries no window. Its published sentence is not among
        // the data available here, so it too carries this plane's counted-plane voice around
        // its own published name, marked here.
        quota("Concurrent SQL queries per account per region", 400.0)
            .code("L-B41DDB9A")
            .describe(&format!(
                "{}.",
                maximum_number_phrase("concurrent SQL queries per account per region")
            )),
    ]
}
