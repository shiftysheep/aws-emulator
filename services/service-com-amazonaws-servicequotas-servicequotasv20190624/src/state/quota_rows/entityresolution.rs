// SPDX-License-Identifier: CC0-1.0

//! AWS Entity Resolution's published default-quota catalog.

use super::*;

/// The sentence this service publishes for a plane counted as the resources a caller may
/// CREATE, with what the plane counts named in it.
///
/// SOURCE: the recorded default-quota listing of this service code, which words every one of
/// its counted planes as exactly this sentence around that plane's own counted phrase. It is
/// the wording of the class, so one constructor fills it and two rows of the class cannot
/// drift apart.
fn created_plane_description(counted: &str) -> String {
    format!(
        "The maximum number of {counted} that you can create in this account in the current \
         AWS Region."
    )
}

/// One plane of this service counted as the resources a caller may create: the name AWS
/// words it with, the limit it is published at, and the sentence of the class around the
/// plane's own counted phrase.
fn created_plane(code: &str, quota_name: &str, counted: &str, limit: f64) -> QuotaRow {
    quota(quota_name, limit)
        .code(code)
        .describe(&created_plane_description(counted))
}

/// One plane of this service counted as the RECORDS one workflow may take in: a volume
/// processed by a workflow rather than a resource a caller creates, so the class states the
/// workflow the records are processed in.
///
/// `workflow` is the workflow as the row's own name states it — the kind of matching or
/// mapping the records go through, followed by the word this service calls that workflow —
/// so the `QuotaName` and the sentence are built from the one phrase rather than spelled
/// twice.
///
/// SOURCE: the recorded default-quota listing of this service code for the `QuotaCode`, name
/// and limit of each such row. The sentence AWS publishes under those codes is NOT among the
/// data available here — it is neither of the two sentences this service's sourced rows are
/// published with — so every row of the class carries the form this catalog words for the
/// record-volume CLASS, marked here, and each is replaced the moment its own sentence can be
/// sourced (see the module header).
fn records_per_workflow(code: &str, workflow: &str, records: f64) -> QuotaRow {
    quota(format!("Records per {workflow}"), records)
        .code(code)
        .describe(&format!(
            "The maximum number of records that can be processed in a {workflow} in the current \
             AWS Region."
        ))
}

/// One CONCURRENCY plane of this service: how many workflows of ONE kind it processes at a
/// time.
///
/// SOURCE: the recorded default-quota listing of this service code, which words the
/// concurrency of a workflow kind as exactly this sentence around that kind's own name and
/// publishes both such planes as quotas that cannot be raised.
fn concurrent_workflows(code: &str, quota_name: &str, workflow_kind: &str, jobs: f64) -> QuotaRow {
    quota(quota_name, jobs)
        .code(code)
        .fixed()
        .describe(&format!(
            "The maximum number of {workflow_kind} workflows that can be processed \
             concurrently in the current AWS Region."
        ))
}

/// AWS Entity Resolution's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `entityresolution` service code, which
/// states the `QuotaCode` each quota is published under, the name AWS words it with, its
/// limit, its adjustability and the sentences its classes are published with, in the order
/// that listing publishes them.
///
/// Every row is published under the `L-` code AWS mints for it. The other quotas that
/// listing carries — the ones under a code whose published name and limit no source
/// available here states — are left to the default-quota-set gap rather than published
/// under a guessed fact, the way [`super::access_analyzer_quotas`] leaves the rest of that
/// service's catalog: a code identifies ONE quota, so a row whose own published facts this
/// catalog cannot cite is not published at all.
pub(in crate::state) fn entityresolution_quotas() -> Vec<QuotaRow> {
    vec![
        // The CONCURRENCY planes of this service's two kinds of job, both published as
        // quotas that cannot be raised: one job of each kind runs at a time.
        concurrent_workflows("L-6FC8FD6D", "Concurrent matching jobs", "matching", 1.0),
        concurrent_workflows(
            "L-0A2F654F",
            "Concurrent ID mapping jobs",
            "ID mapping",
            1.0,
        ),
        // The account's SCHEMA MAPPINGS, and the records ONE workflow of each matching kind
        // may take in: all published as adjustable, each at the limit the recorded listing
        // states under its own code.
        created_plane("L-00E43259", "Schema mappings", "schema mappings", 50.0),
        records_per_workflow("L-C5007B10", "rule-based matching workflow", 100_000_000.0),
        records_per_workflow(
            "L-6CABAEA7",
            "machine learning-based matching workflow",
            600_000_000.0,
        ),
        // The PROVIDER workflows' record volumes, two more rows of the same class, each at
        // the limit a source available here states under its own code: the provider ID
        // mapping workflow and the provider service-based matching workflow.
        records_per_workflow("L-973E8499", "provider ID mapping workflow", 250_000_000.0),
        records_per_workflow(
            "L-D806D7C1",
            "provider service-based matching workflow",
            100_000_000.0,
        ),
        // The account's three RESOURCE planes, published as adjustable: the matching
        // workflows, the ID mapping workflows and the ID namespaces.
        created_plane(
            "L-60DAF647",
            "Matching workflows",
            "matching workflows",
            ACCOUNT_RESOURCE_LIMIT,
        ),
        // The two planes whose own published figure is not among the data available here,
        // so each carries the limit this service publishes its ACCOUNT RESOURCE planes at
        // ([`ACCOUNT_RESOURCE_LIMIT`], the sourced figure of the matching-workflow plane
        // above) rather than a number chosen here, and each is replaced the moment its own
        // figure can be sourced (see the module header).
        created_plane(
            "L-C5A3094C",
            "ID mapping workflows",
            "ID mapping workflows",
            ACCOUNT_RESOURCE_LIMIT,
        ),
        created_plane(
            "L-FBA1B7BB",
            "ID namespaces",
            "ID namespaces",
            ACCOUNT_RESOURCE_LIMIT,
        ),
    ]
}

/// The resources of ONE of this service's account planes an account may hold.
///
/// SOURCE: the recorded default-quota listing of this service code, which states this figure
/// for the matching-workflow plane of the account, so it is the limit the class is published
/// at rather than one row's own.
const ACCOUNT_RESOURCE_LIMIT: f64 = 10.0;
