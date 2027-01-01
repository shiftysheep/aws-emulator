// SPDX-License-Identifier: CC0-1.0

//! AWS Elemental MediaPackage's published default-quota catalog.

use super::*;

/// One TRACK ceiling of this service: how many tracks one ingest stream of a workflow may
/// carry.
///
/// Every member of such a row but the workflow it bounds and the ceiling is the same across
/// the class — named for that workflow's ingest stream, published as a quota that cannot be
/// raised, and described by the sentence this service publishes for the class — so one
/// constructor fills it and the two rows of the class cannot drift apart.
///
/// SOURCE: the recorded default-quota listing of `mediapackage`, which publishes the VOD and
/// the LIVE track ceiling with exactly this sentence and states both as quotas that cannot be
/// raised.
fn mediapackage_track_ceiling(code: &str, workflow: &str, tracks: f64) -> QuotaRow {
    quota(format!("Tracks per ingest stream ({workflow})"), tracks)
        .code(code)
        .fixed()
        .describe("The maximum number of tracks per stream that you can ingest.")
}

/// AWS Elemental MediaPackage's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `mediapackage` service code, which
/// states the `QuotaCode` each of these quotas is published under, the name AWS words it
/// with, its limit, its adjustability and the sentence published under it, in the order that
/// listing publishes them: the tracks one VOD ingest stream may carry, the tracks one LIVE
/// ingest stream may carry, the packaging groups of the account, the manifest egress requests
/// served per asset, the length of a live manifest and the rate of live REST API requests.
///
/// Every row is published under the `L-` code AWS mints for it. The further rows that listing
/// carries, under a code whose published name and limit no source available here states, are
/// left to the default-quota-set gap rather than published under a guessed fact.
///
/// ADJUSTABILITY is per ROW, as that listing states it: the per-stream track ceilings and the
/// per-asset egress rate are published as quotas that cannot be raised, the account's
/// packaging-group plane and the live manifest length as adjustable, and the live REST API
/// rate as fixed.
///
/// THE SENTENCE of a row is the one that listing publishes under its code. The two rows whose
/// own sentence no source available here states publish none rather than a wording chosen here
/// (see the module header of [`super`]).
pub(in crate::state) fn mediapackage_quotas() -> Vec<QuotaRow> {
    vec![
        mediapackage_track_ceiling("L-81A8E99B", "VOD", 10.0),
        mediapackage_track_ceiling("L-258E8DBA", "Live", 10.0),
        quota("Packaging groups", 10.0).code("L-66FFDBE4").describe(
            "The maximum number of packaging groups that you can create in this account in the \
             current Region.",
        ),
        quota("Rate of manifest egress requests per asset", 1000.0)
            .code("L-1E11547D")
            .fixed()
            .describe(
                "The maximum number of manifest egress requests per second allowed per asset.",
            ),
        quota("Live manifest length", 5.0).code("L-F7CB14AC"),
        quota("Rate of REST API requests (Live)", 5.0)
            .code("L-2FF063D2")
            .fixed(),
    ]
}
