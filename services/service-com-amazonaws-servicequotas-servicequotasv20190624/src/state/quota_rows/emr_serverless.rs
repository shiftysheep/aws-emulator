// SPDX-License-Identifier: CC0-1.0

//! Amazon EMR Serverless's published default-quota catalog.

use super::*;

/// The `AWS/Usage` display name Amazon EMR Serverless publishes its usage under, which is
/// the `Service` dimension of every metered quota of this service.
///
/// SOURCE: the `MetricDimensions` of the `UsageMetric` the recorded default-quota listing of
/// this service code carries on its concurrency row, which name the service as its two words
/// without the `Amazon` prefix. It is the dimension VALUE a client puts in the
/// `GetMetricData` query that reads the usage, so it is this string rather than the display
/// name the integrated-service inventory reports for the code.
const EMR_SERVERLESS_USAGE_SERVICE: &str = "EMR Serverless";

/// Amazon EMR Serverless's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `emr-serverless` service code, which
/// states the `QuotaCode` each quota is published under, the name AWS words it with, its
/// limit, its adjustability and the `AWS/Usage` series its usage is read from.
///
/// Every row is published under the `L-` code AWS mints for it. The rest of that listing's
/// codes name no quota whose published name and limit are among the data available here, so
/// they are left to the default-quota-set gap rather than bound to a fact guessed at here;
/// and no row publishes a `Description`, because the sentence this service words its quotas
/// with is not among that data either (see the module header of [`super`]).
pub(in crate::state) fn emr_serverless_quotas() -> Vec<QuotaRow> {
    vec![
        // The vCPUs an account may run at once, metered by the resource count the recorded
        // listing names on this row: that series is published with `Sum` as its recommended
        // statistic rather than the `Maximum` a resource count is usually read at, and with no
        // window of its own, so the row states the statistic the recording carries instead of
        // the catalog's counted-plane class. Its dimensions are the class's: the `None` usage
        // class, the resource the count is published under and the `Resource` usage type.
        quota("Max concurrent vCPUs per account", 16.0)
            .code("L-D05C8A75")
            .metric_without_period(aws_usage_metric(
                "ResourceCount",
                "Sum",
                EMR_SERVERLESS_USAGE_SERVICE,
                &[("Class", "None"), ("Resource", "vCPU"), ("Type", "Resource")],
            )),
        // The FLEX capacity plane of the same account, at the limit the recorded listing
        // states for it. The listing carries no usage series on this row, so it publishes
        // none rather than the neighbouring row's.
        quota("Max concurrent flex vCPUs per account", 16.0).code("L-1F2073CE"),
    ]
}
