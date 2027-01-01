// SPDX-License-Identifier: CC0-1.0

//! Connect AI agent's (the `wisdom` service code's) published default-quota catalog.

use super::*;

/// The name Connect AI agent rejects requests under, which is the name its own published
/// sentence states.
///
/// SOURCE: the sentence the recorded default-quota listing of this service code carries on its
/// content-read rate row, which names the service that rejects the requests over the remainder
/// of the interval.
const WISDOM_REJECTING_SERVICE: &str = "Connect AI agent";

/// The sentence Connect AI agent publishes on EVERY row of its per-API request-rate class,
/// with the operation it throttles named in it.
///
/// SOURCE: the recorded default-quota listing of this service code, which carries this exact
/// sentence for the rate of its content-read operation. The class words the rate as the
/// CONCURRENT requests of that operation allowed per second and closes on what the service
/// does once the quota is reached, so one constructor fills it and two rows of the class
/// cannot drift apart. It is NOT the sentence other services word a rate with (the rate
/// classes in [`super`]): a service's rows carry the sentence that service's own recorded rows
/// carry.
fn api_rate_sentence(api_name: &str) -> String {
    format!(
        "The maximum number of concurrent {api_name} API requests allowed per second. When you \
         reach this quota, {WISDOM_REJECTING_SERVICE} rejects requests for this operation for \
         the remainder of the interval."
    )
}

/// One per-API REQUEST-RATE quota of this service: the requests per second it serves for one
/// operation before it rejects the rest of the interval's.
///
/// SOURCE: the recorded default-quota listing of this service code, which words such a quota
/// as `Rate of API requests for <Api>`, publishes it as NOT adjustable — a per-second request
/// rate is a property of the service rather than a ceiling an account can have raised — and
/// states it over the one-second window its own sentence names. One constructor fills the
/// class, so two rows of it cannot drift apart.
fn api_request_rate(code: &str, api_name: &str, requests_per_second: f64) -> QuotaRow {
    quota(
        format!("Rate of API requests for {api_name}"),
        requests_per_second,
    )
    .code(code)
    .fixed()
    .period(1, "SECOND")
    .describe(&api_rate_sentence(api_name))
}

/// Connect AI agent's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `wisdom` service code, which states the
/// `QuotaCode` each quota is published under, the name AWS words it with, its limit, its
/// adjustability, the sentence of its per-API rate class and the sentence of its version plane.
///
/// Every row is published under the `L-` code AWS mints for it, in the order that listing
/// publishes them. The rest of that listing's codes name no quota whose published name and
/// limit are among the data available here, so they are left to the default-quota-set gap
/// rather than bound to a fact guessed at here (see the module header of [`super`]).
///
/// The catalog is dominated by the per-API rate class [`api_request_rate`] builds: this
/// service publishes a rate per operation, so a client reads the ceiling of one operation by
/// its own code rather than an allowance shared across the API.
pub(in crate::state) fn wisdom_quotas() -> Vec<QuotaRow> {
    vec![
        // The CONTENT READ rate, the row the recorded listing states member by member.
        api_request_rate("L-B5D9B610", "GetContent", 10.0),
        // The versions ONE message template may hold, at the limit the recorded listing states
        // for this code and published as NOT adjustable — a version count is a property of the
        // template rather than a ceiling an account can have raised — with the sentence that
        // listing states under this code.
        quota("Maximum number of versions per message template", 20.0)
            .code("L-F84C0EB2")
            .fixed()
            .describe("The maximum number of versions per message template."),
        // Five further rows of the rate class: the assistant-association DELETE, the session
        // SEARCH, the import-job START, the message-template VERSION listing and the
        // quick-response READ, each at the rate the recorded listing publishes the class at.
        // UNSOURCED MEMBER: that listing does not state the rate of the session search on its
        // own, so that row carries the rate the rest of the class is published at rather than a
        // figure chosen here.
        api_request_rate("L-869A5CB8", "DeleteAssistantAssociation", 10.0),
        api_request_rate("L-CBEEAAE4", "SearchSessions", 10.0),
        api_request_rate("L-64F4F8A4", "StartImportJob", 10.0),
        api_request_rate("L-FBCC7857", "ListMessageTemplateVersions", 10.0),
        api_request_rate("L-C9B885FB", "GetQuickResponse", 10.0),
    ]
}
