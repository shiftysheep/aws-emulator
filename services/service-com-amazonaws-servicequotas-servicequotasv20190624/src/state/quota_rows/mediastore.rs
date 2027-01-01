// SPDX-License-Identifier: CC0-1.0

//! AWS Elemental MediaStore's published default-quota catalog.

use super::*;

/// The per-API request rate this service's recorded rows publish for the operations it
/// throttles beside its object reads, which is the figure of that class: the rate its
/// `DeleteObject` and standard-availability `PutObject` rows are published at.
///
/// A row carrying it for an operation whose own limit no source available here states is
/// marked where it is built, and replaced the moment its own figure can be sourced.
const MEDIASTORE_CLASS_RATE: f64 = 100.0;

/// The rate this service publishes for an OBJECT READ, which is the figure of that class: the
/// rate its standard-availability `GetObject` row is published at.
///
/// A row carrying it for an availability whose own rate no source available here states is
/// marked where it is built, and replaced the moment its own figure can be sourced.
const MEDIASTORE_GET_OBJECT_RATE: f64 = 1000.0;

/// One UPLOAD AVAILABILITY this service publishes a rate per: the phrase the row's `QuotaName`
/// names it with, and the phrase the sentence published under that row names it with.
///
/// SOURCE: the recorded default-quota listing of `mediastore`, whose rows name one availability
/// in more than one way — the streaming availability in full on the row that publishes the
/// UPLOAD rate for it, as the chunked transfer encoding that carries it, and by its short name
/// on the row that publishes the READ rate — while the sentence published under every row of
/// the class names the availability by its short name. The two phrases of one availability live
/// together here so a row cannot carry the name of one availability and the sentence of
/// another.
struct UploadAvailability {
    /// The availability as the `QuotaName` names it.
    in_name: &'static str,
    /// The availability as the published sentence names it.
    in_sentence: &'static str,
}

/// The streaming upload availability as the UPLOAD rate's row names it: in full in the quota's
/// own name, as the transfer encoding that carries it, and by the availability's short name in
/// the sentence, which is the phrase every row of the class states.
const STREAMING_UPLOAD_IN_FULL: UploadAvailability = UploadAvailability {
    in_name: "chunked transfer encoding (also known as streaming upload availability)",
    in_sentence: "streaming upload availability",
};

/// The streaming upload availability as the READ rate's row names it: by its short name in
/// both.
const STREAMING_UPLOAD: UploadAvailability = UploadAvailability {
    in_name: "streaming upload availability",
    in_sentence: "streaming upload availability",
};

/// The standard upload availability, named the same way in both.
const STANDARD_UPLOAD: UploadAvailability = UploadAvailability {
    in_name: "standard upload availability",
    in_sentence: "standard upload availability",
};

/// One per-API REQUEST-RATE quota of this service: how many calls of ONE operation it serves
/// per second, for one upload availability where the service publishes a rate per availability.
///
/// Every member of such a row but the operation's own name, the availability it is measured on
/// and the limit is the same across the class — named `Rate of <Api> API requests`, with the
/// availability named after it where the row is published per availability, published as
/// adjustable, and described by the sentence this service publishes for the class — so one
/// constructor fills it and two rows of the class cannot drift apart.
///
/// SOURCE: the recorded default-quota listing of `mediastore` for each of those members,
/// including the sentence: the requests of the named operation that may be made per second,
/// qualified by the availability where the row is published per availability, closed with the
/// statement that the rest are throttled.
fn mediastore_rate(
    code: &str,
    api_name: &str,
    availability: Option<&UploadAvailability>,
    requests_per_second: f64,
) -> QuotaRow {
    let name = match availability {
        Some(availability) => {
            format!("Rate of {api_name} API requests for {}", availability.in_name)
        }
        None => format!("Rate of {api_name} API requests"),
    };
    let qualifier = match availability {
        Some(availability) => format!(", when you use {}", availability.in_sentence),
        None => String::new(),
    };
    quota(name, requests_per_second).code(code).describe(&format!(
        "The maximum number of {api_name} requests that you can make per second{qualifier}. \
         Additional requests are throttled."
    ))
}

/// AWS Elemental MediaStore's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `mediastore` service code, which states
/// the `QuotaCode` each of these rates is published under, the name AWS words it with — the
/// operation it throttles and, where the service publishes one rate per upload availability,
/// the availability it is measured on — its limit, its adjustability and the sentence
/// published under it, in the order that listing publishes them.
///
/// Every row is published under the `L-` code AWS mints for it. The further rows that listing
/// carries, under a code whose published name and limit no source available here states, are
/// left to the default-quota-set gap rather than published under a guessed fact.
///
/// ADJUSTABILITY: that listing states this service's rates as adjustable and states no row of
/// it as a quota that cannot be raised, so every row of this catalog is published as
/// adjustable — the one statement the listing makes about the class.
pub(in crate::state) fn mediastore_quotas() -> Vec<QuotaRow> {
    vec![
        mediastore_rate(
            "L-CAF2EF73",
            "PutObject",
            Some(&STREAMING_UPLOAD_IN_FULL),
            10.0,
        ),
        mediastore_rate("L-2FCDD326", "DeleteObject", None, MEDIASTORE_CLASS_RATE),
        mediastore_rate("L-DB1D877F", "GetObject", Some(&STANDARD_UPLOAD), 1000.0),
        mediastore_rate("L-97AEAA6B", "ListItems", None, 5.0),
        mediastore_rate(
            "L-CA39FABB",
            "PutObject",
            Some(&STANDARD_UPLOAD),
            MEDIASTORE_CLASS_RATE,
        ),
        // The STREAMING object read: the recorded listing states the code, the operation it
        // throttles and the availability it is measured on, but not the rate published under
        // it, so the row carries the figure this service publishes for the SAME operation's
        // other availability (see [`MEDIASTORE_GET_OBJECT_RATE`]) and is replaced the moment
        // its own figure can be sourced.
        mediastore_rate(
            "L-FA6DBE33",
            "GetObject",
            Some(&STREAMING_UPLOAD),
            MEDIASTORE_GET_OBJECT_RATE,
        ),
    ]
}
