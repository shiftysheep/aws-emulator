// SPDX-License-Identifier: CC0-1.0

//! Amazon Lookout for Vision's published default-quota catalog.

use super::*;

/// Amazon Lookout for Vision's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `lookoutvision` service code, which
/// states the `QuotaCode` each quota is published under, the name AWS words it with, its
/// limit, its adjustability, the window a rate row is published over and the sentence
/// published under it.
///
/// Every row is published under the `L-` code AWS mints for it. The rest of that listing's
/// codes name no quota whose published name and limit are among the data available here, so
/// they are left to the default-quota-set gap rather than bound to a fact guessed at here
/// (see the module header of [`super`]).
pub(in crate::state) fn lookoutvision_quotas() -> Vec<QuotaRow> {
    // The rows whose own published sentence the evidence behind this catalog leaves withheld
    // are described in the wording of their CLASS — the most of a thing one account, one
    // dataset or one job plane may carry, as this service's sourced sentences word it — built
    // once here with the counted phrase of the row: a choice of this catalog rather than a
    // published fact, replaced the moment the row's own sentence can be sourced.
    let described = |code: &str, name: &str, counted: &str, limit: f64| {
        quota(name, limit)
            .code(code)
            .describe(&format!("{}.", maximum_number_phrase(counted)))
    };
    vec![
        // A counted plane of the account: the projects it may hold, whose sentence names the
        // service's own product name before the counted resource.
        quota("Maximum number of projects", 100.0)
            .code("L-64685F61")
            .describe(
                "The maximum number of Amazon Lookout for Vision projects per AWS account.",
            ),
        // A RATE: the anomaly-detection requests per second, published over the one-second
        // window the recorded listing carries on this row, whose sentence words the plane by
        // the requests a caller may MAKE per second in the account's current Region.
        quota("Maximum number of DetectAnomalies API requests per second", 10.0)
            .code("L-9A58AC7A")
            .period(1, "SECOND")
            .describe(
                "The maximum number of DetectAnomalies API requests that you can make, per \
                 second, in this AWS account in the current AWS Region.",
            ),
        // The model-packaging jobs that may run AT ONCE, which AWS publishes as adjustable,
        // and the two DATASET-size planes, which it publishes as hard limits: the images a
        // test dataset and a trial-detection dataset may hold, the validation boundaries a
        // training job is accepted against.
        described(
            "L-A2F581AB",
            "Maximum number of concurrent model packaging jobs",
            "concurrent model packaging jobs",
            3.0,
        ),
        described(
            "L-D146B80F",
            "Maximum number of images in a test dataset",
            "images in a test dataset",
            4000.0,
        )
        .fixed(),
        described(
            "L-C19F11D8",
            "Maximum number of images in a trial detection dataset",
            "images in a trial detection dataset",
            2000.0,
        )
        .fixed(),
    ]
}
