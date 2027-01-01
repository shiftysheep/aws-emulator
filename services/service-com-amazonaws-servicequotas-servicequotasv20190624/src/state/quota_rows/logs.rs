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

/// The limit this service publishes a per-operation API BURST at, in transactions per second.
///
/// SOURCE: the recorded default-quota listing of this service code, which states this figure
/// for the bearer-token authentication burst and for the import-task read burst alike, so it
/// is the rate the burst class is published at rather than one row's own.
const BURST_TRANSACTIONS_PER_SECOND: f64 = 10.0;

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
    throttle_description_of_call(&hyphenated(api_name), in_a_burst)
}

/// The same sentence with the throttled call named as the recorded listing names it in that
/// row's own sentence.
///
/// SOURCE: the recorded default-quota listing of this service code, which words most of its
/// throttle rows around the operation's hyphenated name ([`throttle_description`]) but states
/// the import-task read's burst around the operation's own spelling. Which spelling a row's
/// sentence carries is therefore a fact of the code rather than of the class, so each row
/// names the one its own listing states.
fn throttle_description_of_call(call: &str, in_a_burst: bool) -> String {
    let burst = if in_a_burst { " in a burst" } else { "" };
    format!("The maximum number of {call} calls per second per account/per region{burst}")
}

/// The sentence this service publishes for a plane it measures as a SIZE rather than counting:
/// the largest the thing the quota bounds may be, in the unit the row is measured in.
///
/// `bounded` is the thing whose size the quota bounds, as a sentence names it, and `unit` the
/// unit the row's own `Unit` member measures it in, in the lower case a sentence states it in.
/// The two size planes of this catalog are published with no sentence among the data available
/// here, so they carry this one class wording around their own plane and unit and are replaced
/// the moment their own sentences can be sourced (see the module header of [`super`]).
fn measured_plane_description(bounded: &str, unit: &str) -> String {
    format!("The maximum size of {bounded}, in {unit}")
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

/// One Amazon CloudWatch Logs API BURST quota: `<api> throttle limit in transactions per
/// second in a burst`, the calls of that one operation that may arrive AT ONCE rather than the
/// rate the service keeps up over a window.
///
/// Every member of such a row but the operation's own name and the limit is the same across the
/// class: the burst wording of the name, the countable `None` unit, NO window and NO usage
/// series of its own, a hard limit, and this service's throttle sentence with the burst clause
/// in it. Those are the quota's PUBLISHED members, so one constructor fills them and two rows
/// of the class cannot drift apart.
///
/// SOURCE: the recorded default-quota listing of `logs`, which states this name form, this
/// adjustability, the absence of a window and this sentence on the bearer-token authentication
/// burst below. A row whose sentence that listing states around the operation's OWN spelling
/// rather than its hyphenated form overrides the sentence ([`throttle_description_of_call`]).
fn logs_throttle_burst(api_name: &str, transactions_per_second: f64) -> QuotaRow {
    quota(
        format!("{api_name} throttle limit in transactions per second in a burst"),
        transactions_per_second,
    )
    .fixed()
    .describe(&throttle_description(api_name, true))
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
        logs_throttle_burst(
            "PutBearerTokenAuthentication",
            BURST_TRANSACTIONS_PER_SECOND,
        )
        .code("L-FB8CE9B0"),
        // The BURST plane of the import-task read, published at the same rate and in the same
        // shape, with the call named in its sentence as the recorded listing states it under
        // this code: the operation's own spelling rather than the hyphenated form its siblings
        // carry.
        logs_throttle_burst("DescribeImportTasks", BURST_TRANSACTIONS_PER_SECOND)
            .code("L-AF821D83")
            .describe(&throttle_description_of_call("DescribeImportTasks", true)),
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
        // The sustained rates of the log-group tag read and of the metric-filter delete, each
        // at the limit the recorded listing states for its code, over the one-second window and
        // metered by that operation's own call count.
        logs_throttle_limit("ListTagsLogGroup", THROTTLE_TRANSACTIONS_PER_SECOND)
            .code("L-3E4C85B1"),
        logs_throttle_limit("DeleteMetricFilter", THROTTLE_TRANSACTIONS_PER_SECOND)
            .code("L-363FC8B0"),
        // The log groups ONE Live Tail session may scan: a counted plane of a session rather
        // than a throttled call, so it publishes no window and no series, and AWS publishes it
        // as a hard limit of the session. The recorded listing states its sentence under the
        // code, and that sentence is the catalog's counted-plane phrase with NO closing stop,
        // which is the form the row is built in.
        quota("Log groups scanned per Live Tail session", 10.0)
            .code("L-4A1D48B1")
            .fixed()
            .describe(&maximum_number_phrase(
                "log groups that can be scanned per Live Tail session",
            )),
        // The sustained rates of the retention-policy write and of the metric-filter test: the
        // first at the limit the recorded listing states for its code, the second whose own
        // figure is not among the data available here and which therefore carries the rate this
        // service publishes the class at ([`THROTTLE_TRANSACTIONS_PER_SECOND`]), replaced the
        // moment its own figure can be sourced (see the module header).
        logs_throttle_limit("PutRetentionPolicy", THROTTLE_TRANSACTIONS_PER_SECOND)
            .code("L-0397E41F"),
        logs_throttle_limit("TestMetricFilter", THROTTLE_TRANSACTIONS_PER_SECOND)
            .code("L-1CD226BD"),
        // The BURST plane of the import-task cancel, which the recorded listing publishes BELOW
        // the rate the burst class carries, and the burst plane of the S3-table-integration
        // disassociation, at the rate the class is published at. Each names its call in its
        // sentence in the operation's OWN spelling, the form the recorded listing states for
        // this service's import and integration bursts ([`throttle_description_of_call`]).
        logs_throttle_burst("CancelImportTask", 1.0)
            .code("L-F28F0852")
            .describe(&throttle_description_of_call("CancelImportTask", true)),
        logs_throttle_burst(
            "DisassociateSourceFromS3TableIntegration",
            BURST_TRANSACTIONS_PER_SECOND,
        )
        .code("L-035ED7CA")
        .describe(&throttle_description_of_call(
            "DisassociateSourceFromS3TableIntegration",
            true,
        )),
        // The sustained rate of the log-group UNTAG, over the one-second window and metered by
        // that operation's own call count, at the limit the recorded listing states for its
        // code.
        logs_throttle_limit("UntagLogGroup", THROTTLE_TRANSACTIONS_PER_SECOND).code("L-EEEC3365"),
        // The two SIZE planes of a log-event write: the batch one request may carry and the
        // single event in it. Neither is a throttled call, so each publishes no window and no
        // usage series, and this service MEASURES them rather than counting them — the batch in
        // megabytes and the event in kilobytes, which is why their `Unit` members differ from
        // every other row of this catalog. AWS publishes both as hard limits (SOURCE for the
        // adjustability and for both figures: the "CloudWatch Logs quotas" page of the Amazon
        // CloudWatch Logs User Guide, whose `PutLogEvents` rows publish a batch size of 1 MB
        // and an event size that cannot be changed, and the recorded listing of this code for
        // the names, the units and the limits). Their sentences are not among the data
        // available here, so each carries this catalog's measured-plane wording around its own
        // plane and unit ([`measured_plane_description`]).
        quota("Batch size", 1.0)
            .code("L-29A639F6")
            .unit("Megabytes")
            .fixed()
            .describe(&measured_plane_description(
                "a batch of log events in one request",
                "megabytes",
            )),
        quota("Event size", 1024.0)
            .code("L-91470774")
            .unit("Kilobytes")
            .fixed()
            .describe(&measured_plane_description("one log event", "kilobytes")),
        // The Live Tail sessions that may run AT ONCE, the sibling of the log groups one such
        // session may scan above: a counted plane of the account rather than a throttled call,
        // so it publishes no window and no series either, at the name and limit the recorded
        // listing states for its code. Its own sentence is not among the data available here,
        // so it carries the wording of that sibling — this catalog's counted-plane phrase with
        // NO closing stop — around the plane its own name states.
        quota("Live Tail concurrent sessions limit", 15.0)
            .code("L-D6990B80")
            .fixed()
            .describe(&maximum_number_phrase(
                "Live Tail sessions that can run concurrently",
            )),
    ]
}
