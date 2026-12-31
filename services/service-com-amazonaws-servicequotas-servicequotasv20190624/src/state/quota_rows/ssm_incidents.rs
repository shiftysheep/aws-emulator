// SPDX-License-Identifier: CC0-1.0

//! AWS Systems Manager Incident Manager's published default-quota catalog.

use super::*;

/// The `AWS/Usage` display name AWS Systems Manager Incident Manager publishes its call
/// counts under, which is the `Service` dimension of every metered quota of this service.
///
/// SOURCE: the `MetricDimensions` of the `UsageMetric` the recorded default-quota listing of
/// this service code carries on its tag-request rate row. It is the dimension VALUE a client
/// puts in the `GetMetricData` query that reads the usage, so it is this string rather than
/// the display name the integrated-service inventory reports for the code.
const SSM_INCIDENTS_USAGE_SERVICE: &str = "SSM Incidents";

/// One per-API REQUEST-RATE quota of this service: the requests per second it accepts for one
/// operation.
///
/// SOURCE: the recorded default-quota listing of this service code, which words such a quota
/// as the operation's own name followed by `requests per second`, publishes it over a
/// one-second window and meters it by that operation's `AWS/Usage` `CallCount` — the `None`
/// usage class, the operation the count is published under and the `API` usage type, added up
/// over the window rather than taken at its largest. One constructor fills the class, so two
/// rows of it cannot drift apart.
fn api_request_rate(code: &str, api_name: &str, requests_per_second: f64) -> QuotaRow {
    quota(
        format!("{api_name} requests per second"),
        requests_per_second,
    )
    .code(code)
    .period(1, "SECOND")
    .metric(call_count_metric(SSM_INCIDENTS_USAGE_SERVICE, api_name))
}

/// AWS Systems Manager Incident Manager's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `ssm-incidents` service code, which
/// states the `QuotaCode` each quota is published under, the name AWS words it with, its
/// limit, its adjustability, the window it is published over and the `AWS/Usage` series its
/// usage is read from.
///
/// Every row is published under the `L-` code AWS mints for it, in the order that listing
/// publishes them. The rest of that listing's codes name no quota whose published name and
/// limit are among the data available here, so they are left to the default-quota-set gap
/// rather than bound to a fact guessed at here; and no row publishes a `Description`, because
/// this service words no sentence among that data — not for these rows and not for a row of
/// their class, so there is no class wording to carry either (see the module header of
/// [`super`]).
pub(in crate::state) fn ssm_incidents_quotas() -> Vec<QuotaRow> {
    vec![
        // Two rows of the per-API rate class: the tag write and the incident START, both at
        // the rate the recorded listing states for their own codes and both published as
        // adjustable.
        api_request_rate("L-32C59404", "TagResource", 5.0),
        api_request_rate("L-5964C1A6", "StartIncident", 5.0),
        // The incident records ONE response plan may open in a month: a plane counted per
        // response plan over a month, which is not a window `QuotaPeriod` can state
        // (`smithy_query(query="shape", shape="PeriodUnit")` runs from MICROSECOND to WEEK),
        // so the month is stated by the quota's own name and the row publishes no period. The
        // recorded listing publishes it as NOT adjustable.
        quota("Incidents per response plan per month", 200.0)
            .code("L-65614EA3")
            .fixed(),
    ]
}
