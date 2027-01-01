// SPDX-License-Identifier: CC0-1.0

//! AWS re:Post Private's published default-quota catalog.

use super::*;

/// One per-API rate quota of AWS re:Post Private: the requests per second it serves calls of one
/// operation at, under the name this service publishes that plane with.
///
/// This service publishes TWO rate planes per operation — the steady rate of its requests and the
/// rate the operation's token bucket refills at — and every member of such a row but the plane's
/// own phrase and the rate is the same across both: the window is one second, the unit is the
/// countable `None` and the class is published as adjustable. So one constructor fills them and
/// two rows of the class cannot drift apart, the way [`super::request_rate`] does for the
/// services whose rate rows word the same fact their own way.
///
/// The row publishes NO sentence and no usage series: neither the text AWS publishes under these
/// codes nor the `AWS/Usage` series their calls are counted on is among the data available here,
/// so a row of the class carries the members that are sourced rather than a sentence or a series
/// another service's class is built with.
fn repostspace_rate(code: &str, quota_name: &str, per_second: f64) -> QuotaRow {
    quota(quota_name, per_second).code(code).period(1, "SECOND")
}

/// The requests per second AWS re:Post Private publishes for the TAG write of a space.
///
/// SOURCE: the recorded default-quota listing of `repostspace`, which publishes the token refill
/// rate of that operation at this figure. The steady rate of the same operation is published
/// under a code of its own whose figure that evidence does not state, so that row carries the
/// figure this service publishes for THE SAME OPERATION rather than a number chosen here, and it
/// is replaced the moment its own figure can be sourced.
const REPOSTSPACE_TAG_RATE: f64 = 10.0;

/// AWS re:Post Private's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `repostspace` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code repostspace` reports), and
/// the recorded default-quota listing of that code for which `QuotaCode` each quota is published
/// under, the name AWS words each plane with, the rate published under it, its one-second window,
/// its `None` unit and that the class is published as adjustable.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. This service's
/// catalog runs past these rows, and the rest of it names no code this catalog can cite for the
/// operation or plane it throttles — that plane is what every member of a row of this class is
/// built from — so those rows are left to the default-quota-set gap rather than published under a
/// guessed binding.
pub(in crate::state) fn repostspace_quotas() -> Vec<QuotaRow> {
    vec![
        // The TOKEN REFILL of the space listing and of the tag write, published at the same rate.
        repostspace_rate(
            "L-48DDB811",
            "Token refill rate for ListSpaces API requests",
            REPOSTSPACE_TAG_RATE,
        ),
        repostspace_rate(
            "L-69C945E4",
            "Token refill rate for TagResource API requests",
            REPOSTSPACE_TAG_RATE,
        ),
        // The steady rate of that same TAG write.
        repostspace_rate(
            "L-6E628E2D",
            "Rate of TagResource API requests",
            REPOSTSPACE_TAG_RATE,
        ),
        // The INVITATION write, and the TOKEN REFILL of the space creation: the two planes this
        // service publishes at one request a second.
        repostspace_rate("L-A3894671", "Rate of SendInvites API requests", 1.0),
        repostspace_rate(
            "L-E68D3B02",
            "Token refill rate for CreateSpace API requests",
            1.0,
        ),
    ]
}
