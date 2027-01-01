// SPDX-License-Identifier: CC0-1.0

//! AWS Application Migration Service's published default-quota catalog.

use super::*;

/// One plane of AWS Application Migration Service, described as this service describes every
/// one of its quotas.
///
/// SOURCE: the recorded default-quota listing of `mgn`, which publishes the SAME text as a
/// row's `QuotaName` and as its `Description` on every row it states — this service names a
/// plane with the sentence it describes it by — so one constructor fills both members and no
/// row of this catalog can word the two differently.
fn mgn_plane(code: &str, plane: &'static str, limit: f64) -> QuotaRow {
    quota(plane, limit).code(code).describe(plane)
}

/// AWS Application Migration Service's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `mgn` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code mgn` reports), and the
/// recorded default-quota listing of that code for which `QuotaCode` each quota is published
/// under, the name AWS words it with — this service abbreviates "maximum" to `Max` on every
/// one of them, and publishes that same text as the quota's `Description` — its limit and,
/// where the listing states it, its adjustability.
///
/// Every row is published under the `L-` code AWS mints for it, in the order the recorded
/// listing publishes them. This service's catalog runs far past these rows, and the rest of
/// it names no code this catalog can cite for the quota it names, so those rows are left to
/// the default-quota-set gap rather than published under a code guessed at here.
pub(in crate::state) fn mgn_quotas() -> Vec<QuotaRow> {
    vec![
        // The application plane of the account, which this service publishes as NOT
        // adjustable: no increase can be requested for the applications a migration may
        // have active at once.
        mgn_plane("L-D5507441", "Max active applications", 200.0).fixed(),
        // The network-migration plane, counted per account per Region, and the rule plane
        // of ONE network migration definition.
        mgn_plane(
            "L-D617A7E7",
            "Max network migration definitions per account per Region",
            5.0,
        ),
        mgn_plane(
            "L-866BF8B4",
            "Max NSX security policy rules per network migration definition",
            2500.0,
        ),
        // The archived-wave plane and the source-server plane of the whole account — the
        // largest limit this service publishes — both of which this service publishes as NOT
        // adjustable.
        mgn_plane("L-BB9C7114", "Max archived waves", 10_000.0).fixed(),
        mgn_plane("L-967C958D", "Max Total Source Servers Per AWS Account", 50_000.0).fixed(),
        // The action planes, of ONE source server and of ONE launch template, published at
        // the same limit as each other and NOT adjustable.
        mgn_plane("L-0E532B45", "Max actions per source server", 100.0).fixed(),
        // The template plane's adjustability is not among the data available here, so the row
        // carries the adjustability this service publishes its action class at — the flag its
        // per-source-server sibling states — rather than one chosen here, and it is replaced
        // the moment its own flag can be sourced.
        mgn_plane("L-322CA331", "Max actions per template", 100.0).fixed(),
        // The ACTIVE wave plane, the sibling of the archived one above. Its adjustability is
        // likewise not stated here, so it carries the flag this service publishes its wave
        // and active-resource classes at.
        mgn_plane("L-9FD6E875", "Max active waves", 200.0).fixed(),
        // The ACTIVE source servers of the account, which this service publishes as adjustable
        // — the one plane of this catalog an increase can be asked for — and the source servers
        // of ONE application, published as a hard limit. Both names and limits are the ones the
        // recorded listing states for their codes, and this service publishes each name as the
        // quota's own sentence.
        mgn_plane("L-9A599620", "Max Active Source Servers", 150.0),
        mgn_plane("L-90A3F9F5", "Max source servers per application", 200.0).fixed(),
        // The NSX GATEWAY policy rules of one network migration definition, the sibling of the
        // security policy rules above and published as adjustable like it; the applications of
        // ONE wave, which carries the adjustability this service publishes its application class
        // at (the flag its active-application row states); and the target FSx file systems of
        // the account, which the recorded listing publishes as adjustable.
        mgn_plane(
            "L-13A5D930",
            "Max NSX gateway policy rules per network migration definition",
            2500.0,
        ),
        mgn_plane("L-CBE9E36A", "Max applications per wave", 1000.0).fixed(),
        mgn_plane("L-DC1BBA2A", "Max target FSx file systems per account", 5.0),
        // The ARCHIVED application plane of the account, the sibling of the archived waves
        // above and published as NOT adjustable like it, at the name and limit the recorded
        // listing states for its code.
        mgn_plane("L-391504A2", "Max archived applications", 10_000.0).fixed(),
        // The JOB planes: the source servers a job may take and the jobs a source server may
        // be in, each at the name and limit the recorded listing states for its code. Their
        // adjustability is not among the data available here, so each carries the flag this
        // service publishes its catalog at — the hard limit nine of its ten stated planes
        // state — and is replaced the moment its own flag can be sourced (see the module
        // header of [`super`]).
        mgn_plane("L-4FF77426", "Max Source Servers in all Jobs", 200.0).fixed(),
        mgn_plane("L-F1FD732F", "Max Source Servers in a single Job", 200.0).fixed(),
        mgn_plane("L-615F978B", "Max concurrent Jobs per Source Server", 1.0).fixed(),
        mgn_plane("L-FE2EBE17", "Concurrent jobs in progress", 20.0).fixed(),
    ]
}
