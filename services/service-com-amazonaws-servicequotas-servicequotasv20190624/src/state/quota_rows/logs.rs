// SPDX-License-Identifier: CC0-1.0

//! Amazon CloudWatch Logs's published default-quota catalog.

use super::*;

/// The `AWS/Usage` display name CloudWatch publishes Amazon CloudWatch Logs's call counts
/// under, which is the `Service` dimension of every metered quota of this service.
///
/// It is the dimension VALUE a client puts in the `GetMetricData` query that reads the usage,
/// which the recorded default-quota listing of this code states on its metered throttle row:
/// the service's own short name, neither the `ServiceCode` nor the two-word display name the
/// integrated-service inventory reports for the code — a metric built from either of those
/// would select no data at all.
const LOGS_USAGE_SERVICE: &str = "Logs";

/// The limit this service publishes a per-operation API throttle at, in transactions per
/// second.
///
/// SOURCE: the recorded default-quota listing of this service code, which states this figure
/// for the subscription-filter read and for the data-protection-policy delete alike, so it is
/// the rate the class is published at rather than one row's own.
const THROTTLE_TRANSACTIONS_PER_SECOND: f64 = 5.0;

/// One of this service's API operation names, hyphenated and in lower case, as its published
/// sentences name the calls they bound.
///
/// SOURCE: the recorded default-quota listing of this service code, which words the calls of
/// both of its sourced throttle rows in exactly this form — the operation's name with a
/// hyphen before each word.
fn hyphenated(api_name: &str) -> String {
    let mut hyphenated = String::with_capacity(api_name.len() + 4);
    for (index, letter) in api_name.char_indices() {
        if index > 0 && letter.is_ascii_uppercase() {
            hyphenated.push('-');
        }
        hyphenated.extend(letter.to_lowercase());
    }
    hyphenated
}

/// The sentence this service publishes for an API THROTTLE-LIMIT quota: the calls of that one
/// operation it serves per second, for the account in the Region.
///
/// SOURCE: the recorded default-quota listing of this service code, which words the
/// subscription-filter read's sustained rate and the bearer-token burst in exactly this form
/// around that operation's own hyphenated name, the BURST clause included and with no closing
/// stop.
fn throttle_description(api_name: &str, in_a_burst: bool) -> String {
    let burst = if in_a_burst { " in a burst" } else { "" };
    format!(
        "The maximum number of {} calls per second per account/per region{burst}",
        hyphenated(api_name)
    )
}

/// One Amazon CloudWatch Logs API THROTTLE-LIMIT quota: `<api> throttle limit in transactions
/// per second`, the most calls of that one operation the service serves per second.
///
/// CloudWatch Logs publishes a throttle limit for each of its API operations, and every
/// member of such a row but the operation's own name and the limit is the same across the
/// class: the `QuotaName` is the operation's name followed by `throttle limit in transactions
/// per second`, the limit is counted in the countable `None` unit, the window is one second,
/// the rate is published as NOT adjustable, the sentence is the one form this service words a
/// throttled call with and the usage is read from that operation's `AWS/Usage` `CallCount`
/// series. Those are the quota's PUBLISHED members, so one constructor fills them and two
/// rows of the class cannot drift apart.
///
/// SOURCE: the recorded default-quota listing of `logs`, which states this name form, this
/// one-second window, this adjustability, this sentence and that `CallCount` series on the
/// subscription-filter read below.
fn logs_throttle_limit(api_name: &str, transactions_per_second: f64) -> QuotaRow {
    quota(
        format!("{api_name} throttle limit in transactions per second"),
        transactions_per_second,
    )
    .fixed()
    .period(1, "SECOND")
    .metric(call_count_metric(LOGS_USAGE_SERVICE, api_name))
    .describe(&throttle_description(api_name, false))
}

/// Amazon CloudWatch Logs's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `logs` service code, which states the
/// `QuotaCode` each quota is published under, the name AWS words it with, its limit, its
/// adjustability, the window it is published over, the `AWS/Usage` series its usage is read
/// from and the sentence published under it.
///
/// Every row is published under the `L-` code AWS mints for it. The rest of that listing's
/// codes name no operation this catalog can cite — this service publishes one throttle row
/// per API operation and per throttle PLANE, and the code is the only thing that says which
/// operation and which plane a row is for — so they are left to the default-quota-set gap
/// rather than bound to an operation guessed at here (see the module header of [`super`]).
pub(in crate::state) fn logs_quotas() -> Vec<QuotaRow> {
    vec![
        // The BURST plane of one authentication operation: the calls that may arrive at
        // once rather than a rate kept up over a window, so the row publishes the burst
        // wording of the name and of the sentence and no window of its own, which is what the
        // recorded listing carries for it.
        quota(
            "PutBearerTokenAuthentication throttle limit in transactions per second in a burst",
            10.0,
        )
        .code("L-FB8CE9B0")
        .fixed()
        .describe(&throttle_description("PutBearerTokenAuthentication", true)),
        // The SUSTAINED rate of the subscription-filter read, over the one-second window
        // and metered by that operation's own call count.
        logs_throttle_limit("DescribeSubscriptionFilters", THROTTLE_TRANSACTIONS_PER_SECOND)
            .code("L-9D43025B"),
        // The sustained rate of the data-protection-policy delete, at the limit the recorded
        // listing states for its code, and of the subscription-filter delete, whose own figure
        // is not among the data available here and which therefore carries the rate this
        // service publishes the class at ([`THROTTLE_TRANSACTIONS_PER_SECOND`]) rather than a
        // number chosen here, replaced the moment its own figure can be sourced (see the
        // module header).
        logs_throttle_limit("DeleteDataProtectionPolicy", THROTTLE_TRANSACTIONS_PER_SECOND)
            .code("L-F738B5C5"),
        logs_throttle_limit("DeleteSubscriptionFilter", THROTTLE_TRANSACTIONS_PER_SECOND)
            .code("L-56B91A0A"),
        // The log groups ONE Live Tail session may scan: a counted plane of a session rather
        // than a throttled call, so it publishes no window and no series, and AWS publishes it
        // as a hard limit of the session. Its own sentence is in neither this service's
        // throttle form nor any other form available here, so the row carries none rather than
        // a sentence worded here.
        quota("Log groups scanned per Live Tail session", 10.0)
            .code("L-4A1D48B1")
            .fixed(),
    ]
}
