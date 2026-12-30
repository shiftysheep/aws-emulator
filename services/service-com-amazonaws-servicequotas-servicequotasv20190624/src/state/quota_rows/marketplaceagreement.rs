// SPDX-License-Identifier: CC0-1.0

//! AWS Marketplace Agreement Service's published default-quota catalog.

use super::*;

/// The sentence this service publishes for a plane counted PER RESOURCE of an account: the
/// counted-plane form with what the row counts in it, closed on the resource and the account
/// the plane is counted for.
///
/// SOURCE: the recorded default-quota listing of `marketplaceagreement`, which states exactly
/// this sentence for its active-agreement plane with `active agreements` in it. It is the
/// wording of the whole per-resource class this service publishes, so one constructor fills it
/// and two rows of the class cannot drift apart.
fn per_resource_plane(code: &str, quota_name: &str, counted: &str, limit: f64) -> QuotaRow {
    quota(quota_name, limit).code(code).describe(&format!(
        "The maximum number of {counted} that you can create per resource per account."
    ))
}

/// One PROPOSAL CEILING of this service: the largest agreement value, in US dollars, an
/// account may specify for a proposal of one kind.
///
/// A ceiling is a VALUE rather than a count of resources, and this service publishes the two of
/// them with one sentence — the ceiling, the currency it is stated in and the kind of proposal
/// it applies to — so one constructor fills the sentence and the two rows cannot drift apart.
///
/// SOURCE: the recorded default-quota listing of `marketplaceagreement`, which states exactly
/// this sentence for both ceilings, with that row's own kind of proposal in it.
fn proposal_ceiling(code: &str, proposal_kind: &str, ceiling: f64) -> QuotaRow {
    quota(format!("Agreement value for {proposal_kind} proposal"), ceiling)
        .code(code)
        .describe(&format!(
            "The maximum agreement value (in USD) that you can specify for {proposal_kind} \
             proposal."
        ))
}

/// AWS Marketplace Agreement Service's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `marketplaceagreement` service code
/// (what `aws service-quotas list-aws-default-service-quotas --service-code
/// marketplaceagreement` reports), and the recorded default-quota listing of that code for
/// which `QuotaCode` each quota is published under, the name AWS words it with, its limit, its
/// `None` unit, that it is counted per Region rather than account-wide, which of the rows is
/// published as NOT adjustable, and the sentence published under each of its four codes.
///
/// Every row is published under the `L-` code AWS mints for it, in the order the recorded
/// listing publishes them: the agreement plane of one resource, the two proposal CEILINGS and
/// the free-trial plane of one resource.
pub(in crate::state) fn marketplaceagreement_quotas() -> Vec<QuotaRow> {
    vec![
        // The agreement plane of ONE resource: the agreements that may be active against a
        // resource at a time, published with the sentence this service words that class with.
        per_resource_plane(
            "L-F1BF419D",
            "Active agreements per resource",
            "active agreements",
            100.0,
        ),
        // The two proposal CEILINGS — the value an agreement reached from a targeted proposal
        // may carry, and the value one reached from a general proposal may carry. They are a
        // VALUE rather than a count of resources, so neither takes the counted-plane sentence
        // of the class above: each publishes the sentence its own code carries, which states
        // the currency the ceiling is specified in and the kind of proposal it applies to.
        proposal_ceiling("L-A67D6489", "targeted", 1_000_000_000.0),
        proposal_ceiling("L-C00A36D2", "general", 1_000_000.0),
        // The free-trial plane of ONE resource, which this service publishes as NOT
        // adjustable. Its own sentence words the plane as ALLOWED per resource per account
        // rather than as created there, which is how it differs from the agreement plane's
        // sentence above, so this row publishes its own rather than the class's.
        quota("Free trials per resource", 1.0)
            .code("L-1D52CF88")
            .fixed()
            .describe("The maximum number of free trials allowed per resource per account."),
    ]
}
