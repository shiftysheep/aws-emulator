// SPDX-License-Identifier: CC0-1.0

//! Amazon Interactive Video Service Chat's published default-quota catalog.

use super::*;

/// One Amazon IVS Chat API REQUEST-RATE quota: `Rate of <api> requests`, the most requests to
/// that one operation the service accepts in an account in a Region each second.
///
/// Every member of such a row but the operation's own name and the limit is the same across
/// the class — the `QuotaName` names the operation the rate is of, the window is one second,
/// the rate is published as adjustable, and the `Description` names the throttled operation —
/// so one constructor fills them and two rows of the class cannot drift apart.
///
/// SOURCE: the recorded default-quota listing of `ivschat` for the code, the name form, the
/// adjustability and the one-second window of the row this catalog publishes of this class,
/// for its limit and for the sentence published under it: this service words a per-operation
/// rate as the requests that may be made per second ACROSS ALL THE ACCOUNT'S ROOMS, which is
/// the plane a chat operation is throttled on, so one constructor fills it and two rows of the
/// class cannot drift apart.
fn ivschat_request_rate(code: &str, api_name: &str, requests_per_second: f64) -> QuotaRow {
    quota(format!("Rate of {api_name} requests"), requests_per_second)
        .code(code)
        .period(1, "SECOND")
        .describe(&format!(
            "The maximum number of {api_name} requests that can be made per second across all \
             your rooms."
        ))
}

/// The sentence this service publishes for an Amazon IVS Chat plane the account may CREATE in
/// a Region: the counted-plane form around that plane's own phrase, closed with the account
/// and the current AWS region the plane is counted on.
///
/// SOURCE: the recorded default-quota listing of `ivschat`, which words the room plane and the
/// logging-configuration plane with exactly this sentence around each plane's own phrase. It
/// is the wording of the whole class, so one constructor fills it and two rows of the class
/// cannot drift apart.
fn ivschat_created_plane(counted: &str) -> String {
    format!(
        "{} that can be created per account in the current AWS region.",
        maximum_number_phrase(counted)
    )
}

/// Amazon Interactive Video Service Chat's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `ivschat` service code (what `aws
/// service-quotas list-aws-default-service-quotas --service-code ivschat` reports), and the
/// recorded default-quota listing of that code for which `QuotaCode` publishes which quota,
/// the name AWS words it with, its limit, its `Unit`, its adjustability and the window it is
/// published over.
///
/// The rows this catalog publishes are the ones that evidence binds to a code: the
/// `DisconnectUser` request rate (`L-0CF8D910`), the chat-ROOM plane of the account
/// (`L-85B84D18`), the MESSAGE REVIEW HANDLER timeout (`L-12580D29`, the one row of this
/// catalog published in `Milliseconds` rather than as a count, and published as not
/// adjustable), the LOGGING CONFIGURATION plane of the account (`L-F87B0F22`) and the
/// CONCURRENT CONNECTION plane of the chat service (`L-2D7A45DA`, metered by this service's
/// `AWS/Usage` resource count). The rest of this service's published catalog names no code
/// this catalog can cite for the quota it publishes, so it is left to the default-quota-set
/// gap rather than published under a code this catalog would be guessing at.
pub(in crate::state) fn ivschat_quotas() -> Vec<QuotaRow> {
    vec![
        ivschat_request_rate("L-0CF8D910", "DisconnectUser", 100.0),
        quota("Rooms", 50_000.0)
            .code("L-85B84D18")
            .describe(&ivschat_created_plane("rooms")),
        // The handler timeout: a DURATION rather than a count, so it is published in
        // milliseconds and carries neither the created-plane sentence nor a window, at the
        // limit and the adjustability the recorded listing states for this code. Its sentence
        // names the `fallbackResult` the handler's configuration declares — what the service
        // applies to the message when the handler does not answer in time — because that is the
        // fact the evidence behind this catalog states about the text; the exact wording the
        // service publishes under the code is NOT among the data available here, so this
        // sentence is this catalog's form of it and is replaced the moment the published text
        // can be sourced. The suites that pin this row assert nothing about it.
        quota("Message review handler timeout period", 200.0)
            .code("L-12580D29")
            .unit("Milliseconds")
            .fixed()
            .describe(
                "The maximum time, in milliseconds, that a message review handler has to \
                 respond before the fallbackResult is applied to the message.",
            ),
        quota("Logging Configurations", 10.0)
            .code("L-F87B0F22")
            .describe(&ivschat_created_plane("logging configurations")),
        // The CONCURRENT CONNECTION plane of the chat service, under the code the recorded
        // listing binds that plane to and with the `AWS/Usage` resource count it states for
        // it, which is what sets the five-minute window those counts are published over: a
        // count of the connections in use rather than a rate, so it carries no one-second
        // window and no API call count. That listing states neither the row's own limit nor
        // its sentence. The limit is the one the "Amazon IVS Chat service quotas" page
        // publishes for the connections of ONE ROOM — a figure of a NEIGHBOURING plane rather
        // than of this row's own, which is this catalog's substitution and not a published
        // fact, kept only because a published quota cannot be served with no limit at all —
        // and the sentence is this service's counted-plane wording around the plane's own
        // phrase; both are replaced the moment the row's own can be sourced, and the suites
        // that pin this row assert nothing about either.
        quota("Concurrent chat connections", 1_000.0)
            .code("L-2D7A45DA")
            .metric(usage_metric(
                IVSCHAT_USAGE_SERVICE,
                &[
                    ("Class", "None"),
                    ("Resource", "ConcurrentChatConnections"),
                    ("Type", "Resource"),
                ],
            ))
            .describe(&format!(
                "{}.",
                maximum_number_phrase("concurrent chat connections")
            )),
    ]
}

/// The name `AWS/Usage` publishes Amazon IVS Chat's resource counts under, which is the
/// `Service` dimension of this service's metered row.
///
/// It is the dimension VALUE a client puts in the `GetMetricData` query it builds from
/// `UsageMetric`, so it is the service's `AWS/Usage` display name rather than its
/// `ServiceCode`, and it is held once here rather than spelled at the row.
const IVSCHAT_USAGE_SERVICE: &str = "IVS Chat";
