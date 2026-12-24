// SPDX-License-Identifier: CC0-1.0

//! Amazon CloudWatch Logs's published default-quota catalog.

use super::*;

/// The `AWS/Usage` display name CloudWatch publishes Amazon CloudWatch Logs's call counts
/// under, which is the `Service` dimension of every metered quota of this service.
///
/// It is the dimension VALUE a client puts in the `GetMetricData` query that reads the usage
/// — the service's own two-word display name without the `Amazon` prefix the
/// integrated-service inventory reports for the code — so a metric built from the
/// `ServiceCode` would select no data at all.
const LOGS_USAGE_SERVICE: &str = "CloudWatch Logs";

/// One Amazon CloudWatch Logs API THROTTLE-LIMIT quota: `<api> throttle limit in transactions
/// per second`, the most calls of that one operation the service serves per second.
///
/// CloudWatch Logs publishes a throttle limit for each of its API operations, and every
/// member of such a row but the operation's own name and the limit is the same across the
/// class: the `QuotaName` is the operation's name followed by `throttle limit in transactions
/// per second`, the limit is counted in the countable `None` unit, the window is one second
/// and the usage is read from that operation's `AWS/Usage` `CallCount` series. Those are the
/// quota's PUBLISHED members, so one constructor fills them and two rows of the class cannot
/// drift apart.
///
/// SOURCE: the recorded default-quota listing of `logs`, which states this name form, this
/// one-second window and that `CallCount` series on the subscription-filter read below.
fn logs_throttle_limit(api_name: &str, transactions_per_second: f64) -> QuotaRow {
    quota(
        format!("{api_name} throttle limit in transactions per second"),
        transactions_per_second,
    )
    .period(1, "SECOND")
    .metric(call_count_metric(LOGS_USAGE_SERVICE, api_name))
}

/// Amazon CloudWatch Logs's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `logs` service code, which states the
/// `QuotaCode` each quota is published under, the name AWS words it with, its limit, the
/// window it is published over and the `AWS/Usage` series its usage is read from.
///
/// Every row is published under the `L-` code AWS mints for it. The rest of that listing's
/// codes name no operation this catalog can cite — this service publishes one throttle row
/// per API operation and per throttle PLANE, and the code is the only thing that says which
/// operation and which plane a row is for — so they are left to the default-quota-set gap
/// rather than bound to an operation guessed at here; and no row publishes a `Description`,
/// because the sentence this service words its quotas with is not among the data available
/// here (see the module header of [`super`]).
pub(in crate::state) fn logs_quotas() -> Vec<QuotaRow> {
    vec![
        // The BURST plane of one authentication operation: the calls that may arrive at
        // once rather than a rate kept up over a window, so the row publishes the burst
        // wording of the name and no window of its own, which is what the recorded listing
        // carries for it.
        quota(
            "PutBearerTokenAuthentication throttle limit in transactions per second in a burst",
            10.0,
        )
        .code("L-FB8CE9B0"),
        // The SUSTAINED rate of the subscription-filter read, over the one-second window
        // and metered by that operation's own call count.
        logs_throttle_limit("DescribeSubscriptionFilters", 5.0).code("L-9D43025B"),
    ]
}
