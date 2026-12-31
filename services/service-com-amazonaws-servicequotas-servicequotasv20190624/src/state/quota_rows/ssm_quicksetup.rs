// SPDX-License-Identifier: CC0-1.0

//! AWS Systems Manager - Quicksetup's published default-quota catalog.

use super::*;

/// The `AWS/Usage` display name AWS Systems Manager - Quicksetup publishes its call counts
/// under, which is the `Service` dimension of every metered row of this catalog.
///
/// SOURCE: the `MetricDimensions` of the `UsageMetric` the recorded default-quota listing of
/// this service code carries on its rate rows, which is the dimension VALUE a client puts in
/// the `GetMetricData` query that reads the usage. For this service that value coincides with
/// the display name the integrated-service inventory registers for the code, which is the
/// published name rather than the code leaking in.
const SSM_QUICKSETUP_USAGE_SERVICE: &str = "AWS Systems Manager - Quicksetup";

/// One per-API REQUEST-RATE quota of this service: the requests it accepts for one operation.
///
/// SOURCE: the recorded default-quota listing of this service code, which words such a quota
/// as `Rate of <Api> API requests`, publishes every row of the class as NOT adjustable, and
/// meters it by the `AWS/Usage` `CallCount` of the `API` usage type under this service's
/// display name — taken at its LARGEST over the series rather than added up, which is the
/// statistic that listing recommends for this class. One constructor fills the class, so two
/// rows of it cannot drift apart.
///
/// The `Resource` dimension is the operation the count is published under, as every
/// `AWS/Usage` call count of this catalog identifies its series
/// ([`call_count_metric`]); the row publishes no `Period`, because that listing states no
/// window of this service's own.
fn api_request_rate(code: &str, api_name: &str, requests_per_second: f64) -> QuotaRow {
    quota(
        format!("Rate of {api_name} API requests"),
        requests_per_second,
    )
    .code(code)
    .fixed()
    .metric_without_period(aws_usage_metric(
        "CallCount",
        "Maximum",
        SSM_QUICKSETUP_USAGE_SERVICE,
        &[("Class", "None"), ("Resource", api_name), ("Type", "API")],
    ))
}

/// The requests per second AWS Systems Manager - Quicksetup publishes the rate of one of its
/// API operations at.
///
/// SOURCE: the recorded default-quota listing of this service code, which states this figure
/// for the rows of the class whose own figure it states — the configuration read
/// (`L-4BC9630F`) and the service-settings update (`L-F5453BBF`). It is the figure the class
/// is published at rather than one row's own limit, so a row whose own figure that evidence
/// does not state carries it, marked where it is built, and is replaced the moment its own
/// figure can be sourced.
const SSM_QUICKSETUP_REQUEST_RATE: f64 = 5.0;

/// AWS Systems Manager - Quicksetup's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `ssm-quicksetup` service code, which
/// states the `QuotaCode` each quota is published under, the name AWS words it with, its
/// limit, its adjustability and the `AWS/Usage` series its usage is read from.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. The rest of
/// that listing's codes name no operation this catalog can cite — this service publishes one
/// rate row per API operation and the code is the only thing that says which operation a row
/// is for — so they are left to the default-quota-set gap rather than bound to an operation
/// guessed at here (see the module header of [`super`]).
///
/// No row publishes a `Description`, because this service words no sentence among the data
/// available here — not for these rows and not for a row of their class, so there is no class
/// wording to carry either.
pub(in crate::state) fn ssm_quicksetup_quotas() -> Vec<QuotaRow> {
    vec![
        // The CONFIGURATION-MANAGER create.
        // UNSOURCED MEMBER: the recorded listing states this code's operation but no figure of
        // its own for it, so the row carries the rate this service publishes the rest of the
        // class at ([`SSM_QUICKSETUP_REQUEST_RATE`]) rather than a number chosen here.
        api_request_rate(
            "L-08FD86E5",
            "CreateConfigurationManager",
            SSM_QUICKSETUP_REQUEST_RATE,
        ),
        // The CONFIGURATION read and the SERVICE-SETTINGS update, the two rows of the class
        // whose operation, limit, adjustability and series that listing states member for
        // member.
        api_request_rate("L-4BC9630F", "GetConfiguration", 5.0),
        api_request_rate("L-F5453BBF", "UpdateServiceSettings", 5.0),
    ]
}
