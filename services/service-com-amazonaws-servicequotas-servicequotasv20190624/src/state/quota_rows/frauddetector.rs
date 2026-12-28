// SPDX-License-Identifier: CC0-1.0

//! Amazon Fraud Detector's published default-quota catalog.

use super::*;

/// `name` with its first character in lower case, the rest as written.
///
/// This service's published sentence states the plane the row's own `QuotaName` names, in the
/// sentence's own case: the name starts a title and the sentence states it mid-phrase. The
/// sentence is therefore derived from the name the row already carries rather than kept as a
/// second spelling of it.
fn lower_cased(name: &str) -> String {
    let mut letters = name.chars();
    match letters.next() {
        Some(first) => first.to_lowercase().collect::<String>() + letters.as_str(),
        None => String::new(),
    }
}

/// One plane this service publishes as a COUNT, with the sentence the class is published
/// with: `Maximum number of <the plane the row names>.`
///
/// Every member of such a row but the plane's own name and the limit is the same across the
/// class — counted and published as a quota that cannot be raised — so one constructor fills
/// them and two rows of the class cannot drift apart.
///
/// SOURCE: the recorded default-quota listing of this service code, which words its counted
/// planes — per account, per model and per detector version alike — as exactly this sentence
/// around the plane that row's own name states.
fn counted_plane(code: &str, quota_name: &str, limit: f64) -> QuotaRow {
    quota(quota_name, limit)
        .code(code)
        .fixed()
        .describe(&format!("Maximum number of {}.", lower_cased(quota_name)))
}

/// One plane this service publishes as a SIZE rather than a count, with the sentence that
/// class is published with: `Maximum size of <what is measured>.`
///
/// `measured` is what the size is OF, as the published sentence words it; `unit` the unit the
/// plane is measured in, which such a row publishes rather than the countable `None` the rest
/// of this catalog carries.
///
/// SOURCE: the recorded default-quota listing of this service code, which words both of its
/// size planes as exactly this sentence and publishes each in its own unit.
fn size_plane(code: &str, quota_name: &str, measured: &str, limit: f64, unit: &str) -> QuotaRow {
    quota(quota_name, limit)
        .code(code)
        .fixed()
        .unit(unit)
        .describe(&format!("Maximum size of {measured}."))
}

/// Amazon Fraud Detector's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `frauddetector` service code, which
/// states the `QuotaCode` each quota is published under, the name AWS words it with, its
/// limit, the unit it is measured in, its adjustability and the sentences its classes are
/// published with, in the order that listing publishes them. This service publishes every
/// one of its counted and size planes as a quota that cannot be raised, and the prediction
/// RATE below as one that can.
///
/// Every row is published under the `L-` code AWS mints for it. The other quotas that
/// listing carries — the ones under a code whose published name and limit no source
/// available here states — are left to the default-quota-set gap rather than published
/// under a guessed fact, the way [`super::access_analyzer_quotas`] leaves the rest of that
/// service's catalog: a code identifies ONE quota, so a row whose own published facts this
/// catalog cannot cite is not published at all — which is why the DRAFT-version plane of a
/// detector is published under no row: the name the recorded listing states under the code
/// that plane is published with is not among the data available here.
pub(in crate::state) fn frauddetector_quotas() -> Vec<QuotaRow> {
    vec![
        // The account's rule-engine planes: the outcomes a rule may return, the detectors
        // that hold the rules, the rules themselves and the variables they read.
        counted_plane("L-A8E1A12A", "Outcomes per account", 5000.0),
        counted_plane("L-EB925C6F", "Detectors per account", 100.0),
        counted_plane("L-6A39223B", "Variables per account", 5000.0),
        // The VERSIONS of ONE model, counted on the model rather than on the account, and
        // the versions of ONE DETECTOR, counted on the detector.
        counted_plane("L-17F80A78", "Versions per model", 200.0),
        counted_plane("L-10D6B82C", "Versions per detector", 100.0),
        counted_plane("L-4CB84A5D", "Rules per account", 5000.0),
        // The TRAINING planes: how many model trainings run at once for the whole account,
        // and how many run at once for ONE model. The account plane's sentence states the
        // plane its total is counted on, which is what the recorded listing publishes under
        // its code, so the row states that sentence rather than the counted class's form
        // around its own name.
        quota("Total concurrent training jobs", 3.0)
            .code("L-9729D5BB")
            .fixed()
            .describe("Maximum total number of concurrent training jobs per account."),
        counted_plane("L-46EB4650", "Concurrent training jobs per model", 1.0),
        // The PREDICTION rate: the requests of one operation a caller may make per second,
        // at the limit a source available here states for this code, and published as
        // ADJUSTABLE — the one row of this catalog that is, which is what that source states
        // for it. This service publishes no SOURCED rate sentence, so the row carries its
        // counted class's wording around the plane its own name states, marked here and
        // replaced the moment its own sentence can be sourced (see the module header); the
        // WINDOW AWS publishes the rate over is not among that data either, so the row
        // publishes none rather than one named in this file.
        quota("Rate of GetPrediction requests", 200.0)
            .code("L-7D855745")
            .describe("Maximum number of GetPrediction requests per second."),
        // The account's MODEL plane, and the models ONE detector version may hold.
        counted_plane("L-A499790A", "Models per account", 50.0),
        counted_plane(
            "L-A9872AF8",
            "Models including external models per detector version",
            10.0,
        ),
        // The two planes this service publishes as a SIZE rather than a count: the training
        // data a model may take in, and the payload of one prediction request — each
        // described as the recorded listing words what its own size is OF.
        size_plane(
            "L-FD6E2577",
            "Training data size",
            "Fraud Detector model training data",
            5.0,
            "Gigabytes",
        ),
        size_plane(
            "L-B866C3AA",
            "Size of GetPrediction requests",
            "payload per GetPrediction API call",
            256.0,
            "Kilobytes",
        ),
    ]
}
