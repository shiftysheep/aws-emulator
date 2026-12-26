// SPDX-License-Identifier: CC0-1.0

//! AWS Elemental MediaStore's published default-quota catalog.

use super::*;

/// The per-API request rate this service's recorded rows publish for the operations it
/// throttles beside its object reads, which is the figure of that class: the rate its
/// `DeleteObject` row is published at.
///
/// A row carrying it for an operation whose own limit no source available here states is
/// marked where it is built, and replaced the moment its own figure can be sourced.
const MEDIASTORE_CLASS_RATE: f64 = 100.0;

/// AWS Elemental MediaStore's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `mediastore` service code, which states
/// the `QuotaCode` each of these rates is published under, the name AWS words it with — the
/// operation it throttles and, where the service publishes one rate per upload availability,
/// the availability it is measured on — its limit and its adjustability, in the order that
/// listing publishes them.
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
        quota(
            "Rate of PutObject API requests for chunked transfer encoding (also known as \
             streaming upload availability)",
            10.0,
        )
        .code("L-CAF2EF73"),
        quota("Rate of DeleteObject API requests", MEDIASTORE_CLASS_RATE).code("L-2FCDD326"),
        quota(
            "Rate of GetObject API requests for standard upload availability",
            1000.0,
        )
        .code("L-DB1D877F"),
        // The ITEM listing: the recorded listing states the code and the operation it
        // throttles, but not the rate published under it, so the row carries the figure of
        // this service's own rate class (see [`MEDIASTORE_CLASS_RATE`]) and is replaced the
        // moment its own figure can be sourced.
        quota("Rate of ListItems API requests", MEDIASTORE_CLASS_RATE).code("L-97AEAA6B"),
    ]
}
