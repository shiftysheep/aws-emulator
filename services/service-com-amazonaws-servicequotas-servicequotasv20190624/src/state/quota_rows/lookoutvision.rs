// SPDX-License-Identifier: CC0-1.0

//! Amazon Lookout for Vision's published default-quota catalog.

use super::*;

/// The sentence this service publishes for a plane counted on one of its own resources: `The
/// maximum number of Amazon Lookout for Vision <counted>.`
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes the
/// PROJECTS of an account in exactly this form — this service names its own product in the
/// sentence before the resource counted, which is the voice its concurrency planes below are
/// published in too.
fn product_plane_description(counted: &str) -> String {
    format!("The maximum number of Amazon Lookout for Vision {counted}.")
}

/// The sentence this service publishes for a plane of things running AT ONCE in the account:
/// `The maximum number of concurrently running Amazon Lookout for Vision <counted> per AWS
/// account.`
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes the
/// running MODELS and the running model PACKAGING JOBS of an account in exactly this form
/// around each plane's own counted phrase — the product-naming voice of
/// [`product_plane_description`] with what runs at once stated before the product.
fn concurrently_running_description(counted: &str) -> String {
    format!(
        "The maximum number of concurrently running Amazon Lookout for Vision {counted} per AWS \
         account."
    )
}

/// The sentence this service publishes for the images one TEST dataset may hold.
///
/// SOURCE: the recorded default-quota listing of this service code, which states this sentence
/// under that row's code. It is NOT the form of a class: the trial-detection dataset beside it
/// is published in the catalog's plain counted-plane form, without the clause this one carries,
/// so each dataset row carries the sentence its own code states.
const IMAGES_IN_TEST_DATASET: &str = "The maximum number of images that you can have in a test \
                                      dataset.";

/// The sentence this service publishes for an API REQUEST RATE: the requests a caller may MAKE
/// per second in the account's current Region.
///
/// `requests` is the requests phrase as the row's own name states it, punctuated to sit in the
/// sentence — the anomaly-detection row names the one operation it bounds, the row that bounds
/// the rest of the API names the exception it leaves out.
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes the
/// anomaly-detection rate in exactly this form; the rate of the rest of the API, whose own
/// sentence is not among the data available here, carries it around the requests its own name
/// states (see the module header of [`super`]).
fn api_requests_per_second_description(requests: &str) -> String {
    format!(
        "The maximum number of {requests} that you can make, per second, in this AWS account in \
         the current AWS Region."
    )
}

/// The sentence this service publishes for the rate of the rest of its API: the requests a
/// caller may make PER API, per second, in the account's current Region.
///
/// SOURCE: the recorded default-quota listing of this service code, which states this sentence
/// under that row's code. It is NOT the anomaly-detection row's sentence
/// ([`api_requests_per_second_description`]): this one scopes the rate PER API and brackets the
/// operation it leaves out, so each rate row carries the sentence its own code states.
const API_REQUESTS_EXCLUDING_DETECT_ANOMALIES: &str =
    "The maximum number of API requests (excluding DetectAnomalies) that you can make, per \
     API, per second, in this AWS account, in the current AWS Region.";

/// Amazon Lookout for Vision's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `lookoutvision` service code, which
/// states the `QuotaCode` each quota is published under, the name AWS words it with, its
/// limit, its adjustability, the window a rate row is published over and the sentence
/// published under it.
///
/// Every row is published under the `L-` code AWS mints for it. That listing also states the
/// sentence published under `L-6C6DBBAE` — which scopes that rate PER API as well as per
/// second — and the quotas published under `L-2489F742` (the CONCURRENT TRAINING JOBS of the
/// account, two), `L-65CC6428` (the maximum image dimension of a training or test image, 4096
/// pixels) and `L-DAB2DC95` (the minimum image dimension, 64). The rest of that listing's
/// codes name no quota whose published name and limit are among the data available here, so
/// they are left to the default-quota-set gap rather than bound to a fact guessed at here
/// (see the module header of [`super`]).
pub(in crate::state) fn lookoutvision_quotas() -> Vec<QuotaRow> {
    vec![
        // A counted plane of the account: the projects it may hold, whose sentence names the
        // service's own product name before the counted resource.
        quota("Maximum number of projects", 100.0)
            .code("L-64685F61")
            .describe(&product_plane_description("projects per AWS account")),
        // Two RATES, each published over the one-second window the recorded listing carries on
        // it: the anomaly-detection requests, and the requests of the rest of this service's
        // API, which AWS publishes as a plane of its own with that operation left out.
        quota("Maximum number of DetectAnomalies API requests per second", 10.0)
            .code("L-9A58AC7A")
            .period(1, "SECOND")
            .describe(&api_requests_per_second_description(
                "DetectAnomalies API requests",
            )),
        quota(
            "Maximum number of API requests per second, excluding DetectAnomalies",
            5.0,
        )
        .code("L-6C6DBBAE")
        .period(1, "SECOND")
        .describe(API_REQUESTS_EXCLUDING_DETECT_ANOMALIES),
        // The models and the model-packaging jobs that may run AT ONCE, which AWS publishes as
        // adjustable, and the two DATASET-size planes, which it publishes as hard limits: the
        // images a test dataset and a trial-detection dataset may hold, the validation
        // boundaries a training job is accepted against. The test dataset's sentence carries a
        // clause the trial-detection dataset's does not, so each is published as its own code
        // states it rather than from one shared form.
        quota("Maximum number of running models", 2.0)
            .code("L-82DA2ABD")
            .describe(&concurrently_running_description("models")),
        quota("Maximum number of concurrent model packaging jobs", 3.0)
            .code("L-A2F581AB")
            .describe(&concurrently_running_description("model packaging jobs")),
        quota("Maximum number of images in a test dataset", 4000.0)
            .code("L-D146B80F")
            .fixed()
            .describe(IMAGES_IN_TEST_DATASET),
        quota("Maximum number of images in a trial detection dataset", 2000.0)
            .code("L-C19F11D8")
            .fixed()
            .describe(&format!(
                "{}.",
                maximum_number_phrase("images in a trial detection dataset")
            )),
        // The models one PROJECT may hold, at the limit the recorded listing states for its
        // code. Its own sentence is not among the data available here, so the row carries this
        // service's product-naming wording around the plane its own name states, and is
        // replaced the moment its own sentence can be sourced (see the module header of
        // [`super`]).
        quota("Maximum number of models per project", 100.0)
            .code("L-1B1011CA")
            .describe(&product_plane_description("models per project")),
        // The TRAINING plane of the account and the two IMAGE DIMENSION bounds a training or
        // test image is accepted against, which the recorded listing publishes under these
        // codes at the figures it states for them — the upper bound in pixels, the lower bound
        // beside it, both as ceilings that cannot be lifted, like the dataset-size planes above.
        // The concurrency row carries this service's concurrently-running wording
        // with the plane its own name states; the sentence published under each dimension row
        // is not among the data available here and no class of this service words a measured
        // bound, so those two rows publish none rather than a sentence worded in this file.
        quota("Maximum number of concurrent training jobs", 2.0)
            .code("L-2489F742")
            .describe(&concurrently_running_description("training jobs")),
        quota(
            "Maximum image dimension for a training or test image (in pixels)",
            4096.0,
        )
        .code("L-65CC6428")
        .fixed(),
        quota(
            "Minimum image dimension (in pixels) for a training or test image",
            64.0,
        )
        .code("L-DAB2DC95")
        .fixed(),
    ]
}
