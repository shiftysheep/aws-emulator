// SPDX-License-Identifier: CC0-1.0

//! AWS Mainframe Modernization's published default-quota catalog, for the `m2` service code.

use super::*;

/// One AWS Mainframe Modernization plane: a row whose published sentence is its own NAME.
///
/// SOURCE: the recorded default-quota listing of this service code, which publishes the
/// filesystem, instance and application planes with a `Description` equal to the row's
/// `QuotaName`, letter for letter and with no closing stop — this service describes a quota
/// by naming it rather than with a sentence of its own — so one constructor fills both and
/// two rows of the class cannot drift apart.
fn named_plane(code: &str, name: &str, limit: f64) -> QuotaRow {
    quota(name, limit).code(code).describe(name)
}

/// AWS Mainframe Modernization's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `m2` service code, which states the
/// `QuotaCode` each quota is published under, the name AWS words it with, its limit, its
/// adjustability and the sentence published under it.
///
/// Every row is published under the `L-` code AWS mints for it. The rest of that listing's
/// codes name no quota whose published name and limit are among the data available here, so
/// they are left to the default-quota-set gap rather than bound to a fact guessed at here
/// (see the module header of [`super`]).
pub(in crate::state) fn m2_quotas() -> Vec<QuotaRow> {
    vec![
        // The file systems ONE environment may mount, of each of the two kinds this service
        // publishes a plane for, the smallest limits of this catalog's rows.
        named_plane("L-5D943D0B", "Max number of EFS filesystems per environment", 1.0),
        named_plane("L-C1C41257", "Max number of FSX filesystems per environment", 1.0),
        // The instances of ONE high-availability environment, which this service names in
        // title case.
        named_plane(
            "L-24ACBEAE",
            "Max Instances Per High Availability Environment",
            12.0,
        ),
        // The planes of the ACCOUNT: its applications, its environments and its data transfer
        // endpoints — the last published as a HARD limit, where the other two are adjustable.
        named_plane("L-00464274", "Max Applications Per AWS Account", 20.0),
        named_plane("L-6851C542", "Max Environments Per AWS Account", 20.0),
        named_plane(
            "L-536F13DF",
            "Max DataTransferEndpoints Per AWS Account",
            10.0,
        )
        .fixed(),
    ]
}
