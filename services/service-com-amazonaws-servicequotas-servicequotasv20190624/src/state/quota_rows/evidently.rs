// SPDX-License-Identifier: CC0-1.0

//! Amazon CloudWatch Evidently's published default-quota catalog.

use super::*;

/// The sentence this service publishes for a REQUEST-RATE plane, with the operation it
/// bounds named in it.
///
/// SOURCE: the recorded default-quota listing of this service code, which words EVERY
/// request-rate row — the event ingestion of a project, the batch feature evaluation and the
/// single one alike — as exactly this sentence around that operation's own name, the BURST
/// clause included.
fn request_rate_description(api_name: &str) -> String {
    format!(
        "The maximum number of {api_name} requests per second (RPS) that you can send in one \
         burst in this account in the current Region."
    )
}

/// The sentence this service publishes for a plane counted on ONE PROJECT, with what the
/// plane counts named in it.
///
/// SOURCE: the recorded default-quota listing of this service code, which words the LAUNCH
/// and EXPERIMENT planes of a project as exactly this sentence around that plane's own
/// counted phrase.
fn per_project_description(counted: &str) -> String {
    format!("The maximum number of {counted} that you can have per project.")
}

/// The sentence this service publishes for a plane counted on one project that bounds what
/// may run AT ONCE, with what the plane counts named in it.
///
/// SOURCE: the recorded default-quota listing of this service code, which words the RUNNING
/// launch plane of a project as exactly this sentence around that plane's own counted phrase:
/// the per-project sentence closed by the simultaneity clause rather than by the plane's own
/// stop. The RUNNING EXPERIMENT plane's own published sentence is stated where that row is
/// built instead, because this service publishes it with a spacing of its own rather than in
/// this form.
fn running_per_project_description(counted: &str) -> String {
    format!(
        "The maximum number of running {counted} that you can have per project at the same \
         time."
    )
}

/// Amazon CloudWatch Evidently's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `evidently` service code, which states
/// the `QuotaCode` each quota is published under, the name AWS words it with, its limit and
/// the sentence published under each code, in the order that listing publishes them. Where
/// that listing leaves a row's own sentence withheld, the row carries the form of its CLASS,
/// marked where it is built (see the module header).
///
/// Every row is published under the `L-` code AWS mints for it. The other quotas that
/// listing carries — the ones under a code whose published name and limit no source
/// available here states — are left to the default-quota-set gap rather than published
/// under a guessed fact, the way [`super::access_analyzer_quotas`] leaves the rest of that
/// service's catalog: a code identifies ONE quota, so a row whose own published facts this
/// catalog cannot cite is not published at all.
pub(in crate::state) fn evidently_quotas() -> Vec<QuotaRow> {
    vec![
        // The EVENT-INGESTION rate of the account: the requests this service takes a
        // project's events on.
        quota("Rate of PostProjectEvents requests", EVENT_REQUEST_RATE)
            .code("L-2992F357")
            .describe(&request_rate_description("PostProjectEvents")),
        // The per-PROJECT planes: the launches, the experiments and the features one project
        // may hold. The launch plane's own sentence is published with the counted word
        // doubled (`launchess`), which is the text this service serves under that code and is
        // served here letter for letter rather than corrected.
        quota("Total launches per project", 500.0)
            .code("L-63083ACB")
            .describe(&per_project_description("launchess")),
        quota("Total experiments per project", 500.0)
            .code("L-E477E349")
            .describe(&per_project_description("experiments")),
        quota("Features per project", 100.0)
            .code("L-E6200B63")
            .describe("The maximum number of features you can have per project."),
        // The account's PROJECT plane, which this service words as a plane of the account
        // rather than of a project.
        quota("Projects per AWS account", 50.0)
            .code("L-B63A538F")
            .describe("The maximum number of projects you can have in this account."),
        // The RUNNING launches and the RUNNING experiments of one project, as against the
        // launches and experiments it may hold at all. The running-experiment plane's own
        // published figure is not among the data available here, so it carries the figure this
        // service publishes its RUNNING planes at ([`RUNNING_PER_PROJECT`], the sourced figure
        // of the running-launch plane beside it) rather than a number chosen here, and it is
        // replaced the moment the row's own can be sourced (see the module header).
        quota("Running launches per project", RUNNING_PER_PROJECT)
            .code("L-DA4D659A")
            .describe(&running_per_project_description("launches")),
        // This service publishes the running-experiment sentence with TWO spaces before the
        // simultaneity clause, which is the text it serves under that code and is served here
        // letter for letter rather than normalised: a client that snapshots or diffs the
        // catalog compares the sentence verbatim.
        quota("Running experiments per project", RUNNING_PER_PROJECT)
            .code("L-738C873C")
            .describe(
                "The maximum number of running experiments that you can have per project  at \
                 the same time.",
            ),
        // The two FEATURE-EVALUATION planes, the plane a client reads a variation on: the
        // batch read and the single one, both published with this service's request-rate
        // sentence.
        quota("Rate of BatchEvaluateFeature requests", 50.0)
            .code("L-ECD3E408")
            .describe(&request_rate_description("BatchEvaluateFeature")),
        quota("Rate of EvaluateFeature requests", EVENT_REQUEST_RATE)
            .code("L-4F58F1DC")
            .describe(&request_rate_description("EvaluateFeature")),
    ]
}

/// The requests of ONE of this service's operations it serves per second.
///
/// SOURCE: the recorded default-quota listing of this service code, which states this figure
/// for the event-ingestion rate and for the single-feature evaluation rate alike, so it is
/// the figure this service publishes a sustained request rate at.
const EVENT_REQUEST_RATE: f64 = 1000.0;

/// The resources of ONE of this service's RUNNING planes a project may hold at once.
///
/// SOURCE: the recorded default-quota listing of this service code, which states this figure
/// for the running-launch plane of a project, so it is the limit the class is published at
/// rather than one row's own.
const RUNNING_PER_PROJECT: f64 = 50.0;
