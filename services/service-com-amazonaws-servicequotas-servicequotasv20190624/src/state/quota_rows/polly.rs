// SPDX-License-Identifier: CC0-1.0

//! Amazon Polly's published default-quota catalog.

use super::*;

/// The name `AWS/Usage` publishes this service's call counts under, which is the `Service`
/// dimension of its metered rate row.
///
/// SOURCE: the `Service` dimension of the `AWS/Usage` `CallCount` metric the recorded
/// default-quota listing of `polly` carries on the standard task rate. It is the service's
/// `AWS/Usage` DISPLAY name (see [`aws_usage_metric`]), which for this service is the product
/// name alone.
const POLLY_USAGE_SERVICE: &str = "Polly";

/// The requests per second Amazon Polly publishes for a rate of its task plane.
///
/// SOURCE: the recorded default-quota listing of `polly`, which publishes the standard
/// synthesis-task rate at this figure. It is held once here so a rate row whose own figure that
/// evidence does not state carries the rate this service publishes for its stated rate row
/// rather than a number chosen per row, and such a row is replaced the moment its own figure can
/// be sourced.
const POLLY_TASK_REQUEST_RATE: f64 = 10.0;

/// Amazon Polly's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `polly` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code polly` reports), and the
/// recorded default-quota listing of that code for which `QuotaCode` each quota is published
/// under, the name AWS words it with, its limit, its `None` unit, that these planes are
/// published as adjustable and — for the standard task rate — its one-second window and the
/// `AWS/Usage` call count it is metered by.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. The rows publish
/// NO sentence: the text AWS publishes under these codes is not among the data available here
/// and the billed-character and rate planes word nothing in common, so each row carries the
/// members that are sourced rather than a sentence worded in this file.
///
/// This service's catalog runs past these rows, and the rest of it names no code this catalog
/// can cite for the quota it publishes, so those rows are left to the default-quota-set gap
/// rather than published under a guessed binding.
pub(in crate::state) fn polly_quotas() -> Vec<QuotaRow> {
    vec![
        // The BILLED CHARACTERS of one asynchronous synthesis task, counted far above the
        // characters a single synchronous call is billed for.
        quota("StartSpeechSynthesisTask billed characters count", 100_000.0).code("L-4F5CB3F8"),
        // The combined rate of the two TASK READS — the single read and the listing — which this
        // catalog publishes under one code. Its own figure is not among the data available here,
        // so it carries the rate this service publishes for its stated task rate
        // ([`POLLY_TASK_REQUEST_RATE`]) rather than a number chosen here, and the row is replaced
        // the moment its own figure can be sourced.
        quota(
            "Rate of GetSpeechSynthesisTask and ListSpeechSynthesisTasks requests",
            POLLY_TASK_REQUEST_RATE,
        )
        .code("L-5C825113")
        .period(1, "SECOND"),
        // The rate of the STANDARD synthesis task, metered by the call-count series CloudWatch
        // publishes that engine's task calls under rather than by the operation's own name.
        quota(
            "Rate of StartSpeechSynthesisTask (standard) requests",
            POLLY_TASK_REQUEST_RATE,
        )
        .code("L-BE18DBC0")
        .period(1, "SECOND")
        .metric(call_count_metric(
            POLLY_USAGE_SERVICE,
            "StartSpeechSynthesisTaskStandard",
        )),
        // The BILLED CHARACTERS of one synchronous synthesis call.
        quota("SynthesizeSpeech billed character count", 3000.0).code("L-E5FC9343"),
    ]
}
