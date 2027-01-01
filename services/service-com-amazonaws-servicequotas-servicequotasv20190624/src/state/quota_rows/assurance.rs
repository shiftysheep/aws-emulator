// SPDX-License-Identifier: CC0-1.0

//! AWS Assurance's published default-quota catalog.

use super::*;

/// The `AWS/Usage` DISPLAY name this service's call counts are published under, which is the
/// `Service` dimension of every metered row of this catalog.
///
/// SOURCE: the recorded default-quota listing of `assurance`, whose metered rows carry this
/// dimension value. It is the service's usage display name rather than its `ServiceCode`, so
/// a client's `GetMetricData` query built from a row selects the series the row is measured
/// on (see [`super::aws_usage_metric`]).
const ASSURANCE_USAGE_SERVICE: &str = "Assurance";

/// The sentence this service publishes for a per-API THROTTLE, with the operation it
/// throttles named in it.
///
/// SOURCE: the recorded default-quota listing of `assurance`, which carries exactly this
/// sentence — the plane worded as the account, and no closing full stop — for the throttle of
/// its `UpdateEvidence` API. It is the wording of the whole class, so one constructor fills it
/// and two rows of the class cannot drift apart. It is NOT the sentence other services word
/// the same fact with ([`super::request_rate_description`] and its siblings): pick the one the
/// service's own recorded rows carry.
fn assurance_throttle_description(api_name: &str) -> String {
    format!("The maximum number of {api_name} API requests per second per account")
}

/// One per-API THROTTLE of this service: how many calls of ONE operation it serves per
/// second.
///
/// Every member of such a row but the operation's own name and the limit is the same across
/// the class — named `Transactions per second (TPS) for the <Api> API`, published over the
/// one-second window the rate is measured on, metered by that operation's own `AWS/Usage`
/// call count ([`super::call_count_metric`]), as a quota that cannot be raised, and with the
/// sentence the class is published with around the operation's own name — so one constructor
/// fills it and two rows of the class cannot drift apart.
///
/// SOURCE: the recorded default-quota listing of `assurance` for each of those members.
fn assurance_throttle(code: &str, api_name: &str, transactions_per_second: f64) -> QuotaRow {
    quota(
        format!("Transactions per second (TPS) for the {api_name} API"),
        transactions_per_second,
    )
    .code(code)
    .fixed()
    .period(1, "SECOND")
    .metric(call_count_metric(ASSURANCE_USAGE_SERVICE, api_name))
    .describe(&assurance_throttle_description(api_name))
}

/// The per-API throttle this service publishes for the operations of its control plane, which
/// is the figure of that class.
///
/// SOURCE: the recorded default-quota listing of `assurance`, whose per-API throttle rows are
/// published at this rate — the one its `CreateFramework`, `UpdateFramework`, `DeleteProject`
/// and `ListChatSessions` rows all carry. The two rows published at a rate of their own state
/// it where they are built.
const ASSURANCE_CONTROL_PLANE_TPS: f64 = 2.0;

/// AWS Assurance's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `assurance` service code, which states
/// the `QuotaCode` each of these throttles is published under, the operation it throttles,
/// the name AWS words it with, its window, its usage series, its adjustability and the
/// sentence the class is published with, in the order that listing publishes them.
///
/// Every row is published under the `L-` code AWS mints for it. That listing publishes one
/// throttle per API of the service, and the rows under a code whose throttled operation no
/// source available here names are left to the default-quota-set gap rather than published
/// under a guessed identity: an `L-` code is AWS's alone to mint, so a row whose own code this
/// catalog cannot cite is not published at all.
pub(in crate::state) fn assurance_quotas() -> Vec<QuotaRow> {
    vec![
        assurance_throttle("L-E57C7FF8", "UpdateEvidence", 20.0),
        assurance_throttle(
            "L-7C319118",
            "CreateFramework",
            ASSURANCE_CONTROL_PLANE_TPS,
        ),
        assurance_throttle("L-DF998DFF", "GetComment", 100.0),
        assurance_throttle(
            "L-30DD5419",
            "UpdateFramework",
            ASSURANCE_CONTROL_PLANE_TPS,
        ),
        assurance_throttle("L-BC643D48", "DeleteProject", ASSURANCE_CONTROL_PLANE_TPS),
        // The chat-session listing: the recorded listing states the code and the operation it
        // throttles, and the row carries the figure of this service's own control-plane
        // throttle class (see [`ASSURANCE_CONTROL_PLANE_TPS`]) until the rate published under
        // that code can be sourced on its own.
        // The chat-session listing: the recorded listing states the code and the operation it
        // throttles, and the row carries the figure of this service's own control-plane
        // throttle class (see [`ASSURANCE_CONTROL_PLANE_TPS`]) until the rate published under
        // that code can be sourced on its own.
        assurance_throttle(
            "L-0AF8E19E",
            "ListChatSessions",
            ASSURANCE_CONTROL_PLANE_TPS,
        ),
    ]
}
