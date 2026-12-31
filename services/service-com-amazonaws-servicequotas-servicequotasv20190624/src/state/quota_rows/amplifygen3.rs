// SPDX-License-Identifier: CC0-1.0

//! AWS Amplify Gen3's published default-quota catalog.

use super::*;

/// The `AWS/Usage` display name AWS Amplify Gen3 publishes its usage under, which is the
/// `Service` dimension of every metered quota of this service.
///
/// SOURCE: the `MetricDimensions` of the `UsageMetric` the recorded default-quota listing of
/// this service code carries on its source-upload storage row, which name the service as one
/// word. It is the dimension VALUE a client puts in the `GetMetricData` query that reads the
/// usage, so it is this string rather than the display name the integrated-service inventory
/// reports for the code.
const AMPLIFY_GEN3_USAGE_SERVICE: &str = "AmplifyGen3";

/// The sentence AWS Amplify Gen3 words a published quota with, for a row whose OWN sentence
/// no source available here states.
///
/// SOURCE for the class: the two sentences the recorded default-quota listing of this service
/// code states — the timeout per hosting compute function invocation and the total source
/// upload storage per account — which both word the quota as the maximum of what the row's own
/// name names, counted on the plane that name ends with. So the class's wording is the row's
/// published `QuotaName` with its `Max` opened out into `The maximum`, closed with a full stop.
///
/// Such a sentence is a choice of this catalog rather than a published fact (see the module
/// header of [`super`]), so it is marked at every row that carries it and replaced the moment
/// that row's own sentence can be sourced.
fn class_sentence(quota_name: &str) -> String {
    format!(
        "The maximum{}.",
        quota_name.strip_prefix("Max").unwrap_or(quota_name)
    )
}

/// AWS Amplify Gen3's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `amplifygen3` service code, which
/// states the `QuotaCode` each quota is published under, the name AWS words it with, the
/// `Unit` it is measured in, its limit, its adjustability, the window it is published over,
/// the `AWS/Usage` series its usage is read from and the sentence it is described by.
///
/// Every row is published under the `L-` code AWS mints for it. The rest of that listing's
/// codes name no quota whose published name and limit are among the data available here, so
/// they are left to the default-quota-set gap rather than bound to a fact guessed at here
/// (see the module header of [`super`]).
pub(in crate::state) fn amplifygen3_quotas() -> Vec<QuotaRow> {
    vec![
        // The timeout of ONE hosting-compute function invocation: a MEASURED quota, in the
        // seconds the recorded listing states as its unit rather than a count, and one the
        // listing publishes as NOT adjustable — the timeout is fixed, so no increase can be
        // requested for it. Its sentence states the unit the limit is measured in, which the
        // quota's own name leaves out.
        quota("Max timeout per hosting compute function invocation", 60.0)
            .code("L-2C5A1F23")
            .unit("Seconds")
            .fixed()
            .describe("The maximum timeout in seconds per hosting compute function invocation."),
        // The source-upload storage of the ACCOUNT, measured in gigabytes and published
        // over the five-minute window the recorded listing carries on this row, metered by
        // the `AWS/Usage` resource count of that storage: the `None` usage class, the series
        // the storage is published under and the `Resource` usage type, at the largest count
        // seen over the window.
        quota("Max total source upload storage per account", 50.0)
            .code("L-886D63B5")
            .unit("Gigabytes")
            .period(5, "MINUTE")
            .metric(usage_metric(
                AMPLIFY_GEN3_USAGE_SERVICE,
                &[
                    ("Class", "None"),
                    ("Resource", "TotalSourceUploadStorageGB"),
                    ("Type", "Resource"),
                ],
            ))
            .describe("The maximum total storage, in GB, for source uploads per account."),
        // The build duration of ONE app build, which the recorded listing publishes as
        // adjustable at the limit stated here.
        // UNSOURCED MEMBER: that listing states this row's name, limit and adjustability but
        // neither the unit it is measured in nor its sentence, so the row carries the
        // countable class's unit and the sentence of its own class ([`class_sentence`]).
        quota("Max build duration per app build", 60.0)
            .code("L-7E47F9D1")
            .describe(&class_sentence("Max build duration per app build")),
        // The authorization requests ONE environment serves per second: a RATE, so it is
        // published over the one-second window its own name states, and one the recorded
        // listing publishes as NOT adjustable.
        // UNSOURCED MEMBER: the sentence of this row is stated by no source available here,
        // so it carries the sentence of its own class.
        quota("Max authorization requests per second per environment", 200.0)
            .code("L-5FEEFB67")
            .fixed()
            .period(1, "SECOND")
            .describe(&class_sentence(
                "Max authorization requests per second per environment",
            )),
        // The length an incremental-static-regeneration cache tag may reach.
        // UNSOURCED MEMBER: the recorded listing states this row's name and limit but not its
        // sentence, so it carries the sentence of its own class.
        quota("Max ISR cache tag length", 256.0)
            .code("L-96137B65")
            .describe(&class_sentence("Max ISR cache tag length")),
    ]
}
