// SPDX-License-Identifier: CC0-1.0

//! AWS Elemental MediaTailor's published default-quota catalog.

use super::*;

/// AWS Elemental MediaTailor's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `mediatailor` service code, which states
/// the `QuotaCode` each of these quotas is published under, the name AWS words it with, its
/// limit, its adjustability and the sentence published under it, in the order that listing
/// publishes them: the SESSION expiration, the source locations of the account, the programs
/// one channel may carry, the channel manifest requests served, the package configurations and
/// the configurations of the account.
///
/// Every row is published under the `L-` code AWS mints for it. The further rows that listing
/// carries, under a code whose published name and limit no source available here states, are
/// left to the default-quota-set gap rather than published under a guessed fact.
///
/// ADJUSTABILITY is per ROW, as that listing states it: the session expiration and the
/// account's configuration plane are published as quotas that cannot be raised, and the
/// account's source-location plane, the per-channel program plane and the channel manifest
/// rate as adjustable. A row of this catalog whose own adjustability that listing does not
/// state carries the adjustability of its CLASS, which is what the sourced rows of that class
/// are published with.
///
/// THE SENTENCE of a row is the one that listing publishes under its code; the rows whose own
/// sentence no source available here states publish none rather than a wording chosen here
/// (see the module header of [`super`]).
pub(in crate::state) fn mediatailor_quotas() -> Vec<QuotaRow> {
    vec![
        quota("Session expiration", 10.0).code("L-BE3CDF89").fixed(),
        quota("Source Locations", 100.0).code("L-2290981E"),
        quota("Programs Per Channel", 400.0)
            .code("L-7946CFE6")
            .describe("The maximum number of programs per channel."),
        quota("Channel Manifest Requests", 50.0)
            .code("L-C13EFDBD")
            .describe(
                "The maximum number of manifest requests per second for any single Channel \
                 Assembly channel. This is an account-level quota.",
            ),
        // The PACKAGE-CONFIGURATION plane: the recorded listing states the code, the name and
        // the limit published under it, but not its adjustability, so the row carries the
        // adjustability of its CLASS — the account planes and per-channel planes this service
        // publishes as raisable — and is replaced the moment its own statement can be sourced.
        quota("Package configurations", 5.0).code("L-0F7265C4"),
        quota("Configurations", 1000.0).code("L-F60EC97B").fixed(),
    ]
}
