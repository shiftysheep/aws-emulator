// SPDX-License-Identifier: CC0-1.0

//! Amazon Kendra Intelligent Ranking's published default-quota catalog.

use super::*;

/// Amazon Kendra Intelligent Ranking's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `kendra-ranking` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code kendra-ranking`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode`
/// publishes which quota, the name AWS words it with, its limit, its `Unit` (`None` for every
/// row of this catalog), its adjustability and the sentence published under it.
///
/// Six rows: the tokens one document's BODY (`L-C0B580BB`) and TITLE (`L-B329A296`) may
/// carry, the documents one GROUP of a `Rescore` request may carry (`L-287E18CF`), the
/// UNIQUE DOCUMENTS of such a request (`L-B524EEB2`) and the capacity units one EXECUTION
/// PLAN may carry (`L-B4084F86`) — the hard limits of the request shape and of a plan, which
/// AWS publishes as not adjustable — beside the RESCORE CAPACITY UNITS the account may
/// provision (`L-B6E8F579`), the one row of this catalog AWS publishes as adjustable, whose
/// own published sentence words the plane by the rescore EXECUTION PLANS of the account.
pub(in crate::state) fn kendra_ranking_quotas() -> Vec<QuotaRow> {
    // The rows whose own published sentence the evidence behind this catalog leaves withheld
    // are described in the wording of its CLASS — the most of a thing one request, one
    // document or one account may carry, as the sourced sentences of this catalog word it —
    // built once here with the counted phrase of the row: a choice of this catalog rather than
    // a published fact, replaced the moment the row's own sentence can be sourced.
    let described = |code: &str, name: &str, counted: &str, limit: f64| {
        quota(name, limit)
            .code(code)
            .describe(&format!("{}.", maximum_number_phrase(counted)))
    };
    vec![
        described(
            "L-C0B580BB",
            "Maximum tokens per document body",
            "tokens in the body of a single document",
            200.0,
        )
        .fixed(),
        described(
            "L-B329A296",
            "Maximum tokens per document title",
            "tokens in the title of a single document",
            100.0,
        )
        .fixed(),
        described(
            "L-287E18CF",
            "Maximum documents per group per Rescore request",
            "documents per group per Rescore request",
            3.0,
        )
        .fixed(),
        // The UNIQUE DOCUMENTS one Rescore request may carry, at the limit the recorded
        // listing states for the row: a hard limit of the request shape, like the three above,
        // so it is published as not adjustable. Its published sentence states what the limit
        // counts in the alternative AWS words it — unique documents OR unique groups — which
        // is the text this service serves under the code.
        quota("Maximum unique documents per Rescore request", 25.0)
            .code("L-B524EEB2")
            .fixed()
            .describe(
                "The maximum number of unique documents (or unique groups) per Rescore request.",
            ),
        // The rescore capacity the ACCOUNT may provision. Its published sentence words the
        // plane by the rescore EXECUTION PLANS of the account rather than by the capacity units
        // the row's own name counts, which is the text this service serves under the code.
        quota("Rescore capacity units per account", 50.0)
            .code("L-B6E8F579")
            .describe("The maximum number of rescore execution plans per account."),
        // The capacity units ONE execution plan may carry, at the limit the recorded listing
        // states for the row, and as NOT adjustable: the capacity of a plan is fixed where the
        // capacity the ACCOUNT may provision is the plane an increase is asked for. Its own
        // sentence is not among the data available here, so it carries this catalog's class
        // wording around the plane its own name states.
        described(
            "L-B4084F86",
            "Maximum rescore capacity units per execution plan",
            "rescore capacity units per execution plan",
            1000.0,
        )
        .fixed(),
    ]
}
