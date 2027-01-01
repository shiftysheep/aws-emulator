// SPDX-License-Identifier: CC0-1.0

//! Amazon Personalize's published default-quota catalog.

use super::*;

/// The requests per second Amazon Personalize publishes its per-API rates at.
///
/// SOURCE: the recorded default-quota listing of `personalize`, which publishes every rate row
/// it states a figure for at this rate. It is held once here so a row of the class whose own
/// figure that evidence does not state carries the class's rate rather than a number chosen per
/// row, and such a row is replaced the moment its own figure can be sourced.
const PERSONALIZE_REQUEST_RATE: f64 = 1.0;

/// One per-API REQUEST-RATE quota of Amazon Personalize: the requests per second it serves calls
/// of one operation at.
///
/// Every member of such a row but the operation's own name is the same across the class — the
/// name is `Rate of <Api> requests`, the rate is [`PERSONALIZE_REQUEST_RATE`], the window is one
/// second, the unit is the countable `None` and this service publishes the class as NOT
/// adjustable — so one constructor fills them and two rows of the class cannot drift apart, the
/// way [`super::request_rate`] does for the services whose rate rows word the same fact their
/// own way.
///
/// The row publishes NO sentence and no usage series: neither the text AWS publishes under these
/// codes nor the `AWS/Usage` series their calls are counted on is among the data available here,
/// so a row of the class carries the members that are sourced rather than a sentence or a series
/// another service's class is built with.
fn personalize_request_rate(code: &str, api_name: &str) -> QuotaRow {
    quota(
        format!("Rate of {api_name} requests"),
        PERSONALIZE_REQUEST_RATE,
    )
    .code(code)
    .period(1, "SECOND")
    .fixed()
}

/// Amazon Personalize's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `personalize` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code personalize` reports), and
/// the recorded default-quota listing of that code for which `QuotaCode` throttles which
/// operation, the rate published under it, its one-second window, its `None` unit and that the
/// class is published as NOT adjustable.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. This service's
/// catalog runs far past these rows, and the rest of it names no code this catalog can cite for
/// the operation it throttles — the throttled operation is what every member of a row of this
/// class is built from — so those rows are left to the default-quota-set gap rather than
/// published under a guessed operation.
pub(in crate::state) fn personalize_quotas() -> Vec<QuotaRow> {
    vec![
        // The SOLUTION VERSION this service trains, which is the one row of the class whose own
        // figure the evidence does not state: it carries the rate the class is published at
        // ([`PERSONALIZE_REQUEST_RATE`]) rather than a number chosen here.
        personalize_request_rate("L-1B982452", "CreateSolutionVersion"),
        // The RECIPE and CAMPAIGN listings, the ALGORITHM read and the EVENT TRACKER write.
        personalize_request_rate("L-3A79BA38", "ListRecipes"),
        personalize_request_rate("L-AE7FD4E5", "ListCampaigns"),
        personalize_request_rate("L-D1699476", "CreateEventTracker"),
        personalize_request_rate("L-D551DB19", "DescribeAlgorithm"),
    ]
}
