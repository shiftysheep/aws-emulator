// SPDX-License-Identifier: CC0-1.0

//! The ONE sentence this service refuses an identifier with when its store holds
//! no entry under it, driven over HTTP through the same `MultiServiceRouter` the
//! emulator serves with, through EVERY operation that resolves an identifier.
//!
//! The refusal is worded from the kind of entry the identifier would have named
//! and from the identifier the request carried: `no <noun> with the identifier
//! <identifier>`, where `<noun>` is what this service calls that kind of stored
//! entry — one noun per kind, not one per operation. Two operations resolving
//! the same identifier (the single read, each listing and the lifecycle update
//! of one recommendation) therefore answer one absent entry alike.
//!
//! Each row below drives one operation with one identifier that names nothing,
//! and the expected sentence is built HERE from the row's noun and identifier,
//! so a handler wording the refusal itself would have to word it identically to
//! pass. The rows span the three kinds of stored entry this service resolves an
//! identifier to — the account-level recommendation, the organization-level one
//! and a recommendation resource — and, per kind, the operations that resolve
//! it, the method (GET and PUT), where the identifier travels (a path label and
//! a member of a batch's request body), and what makes the identifier name
//! nothing (an id no seed produced, an all-zeros id, a seeded id in another
//! partition, and a seeded id of the other level).
//!
//! The nouns are written out by hand — their source is `NamedResource` in
//! `src/state.rs`, which declares one per kind of stored entry — and the status
//! and error shape come from the model:
//! `smithy_query(query="shape",shape="ResourceNotFoundException",
//! model_path="services/service-com-amazonaws-trustedadvisor-trustedadvisor/smithy-model/com-amazonaws-trustedadvisor-trustedadvisor.json")`
//! — `@error("client")`, `@httpError(404)`, one `@required` member `message`.
//! `BatchUpdateRecommendationResourceExclusion` is modelled to report a failed
//! ENTRY rather than to fail, so its row is read out of the per-entry error list
//! of a 200 (`smithy_query(query="operation",
//! operation="BatchUpdateRecommendationResourceExclusion")`).

use serde_json::{json, Value};
use service_com_amazonaws_trustedadvisor_trustedadvisor::state::SupportPlan;
use smithy_server_runtime::MultiServiceRouter;

use crate::recommendation_loop::{
    call, emulator_on_plan, error_code, label, recommendation_arn, resource_arn,
};

/// A seeded check whose recommendation is prioritized, so it has an
/// organization-level recommendation too, and one whose recommendation is not.
/// Their source is the `SEED` table in `src/state.rs`, shared with the sibling
/// suites through `tests/all/recommendation_loop.rs`.
const PRIORITY_CHECK: &str = "low-utilization-ec2-instances";
const STANDARD_CHECK: &str = "amazon-ebs-snapshots";

/// The path `BatchUpdateRecommendationResourceExclusion` binds.
const BATCH_PATH: &str = "/v1/batch-update-recommendation-resource-exclusion";

/// The kind of stored entry an identifier would have named, and the noun this
/// service calls it by in the refusal. Written out by hand; the source is
/// `NamedResource` in `src/state.rs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Recommendation,
    OrganizationRecommendation,
    RecommendationResource,
}

impl Kind {
    fn noun(self) -> &'static str {
        match self {
            Self::Recommendation => "recommendation",
            Self::OrganizationRecommendation => "organization recommendation",
            Self::RecommendationResource => "recommendation resource",
        }
    }
}

/// One row: the operation, the request that reaches it with an identifier the
/// store holds nothing under, and the kind of entry that identifier names.
struct Row {
    operation: &'static str,
    kind: Kind,
    method: &'static str,
    path_and_query: String,
    body: Option<Value>,
    identifier: String,
    /// What makes this identifier name nothing — part of the case name, so a
    /// failure says which identifier the operation disagreed about.
    why_unknown: &'static str,
}

fn emulator() -> MultiServiceRouter {
    emulator_on_plan(SupportPlan::Business).0
}

/// `arn:aws:trustedadvisor:::organization-recommendation/<id>` — the ARN form
/// `OrganizationRecommendationIdentifier` declares (no account segment).
fn organization_recommendation_arn(id: &str) -> String {
    format!("arn:aws:trustedadvisor:::organization-recommendation/{id}")
}

/// The lifecycle both `Update…Lifecycle` operations take, so a row that reaches
/// one of them carries a request body the framework accepts and the refusal is
/// the handler's lookup and not a validation failure.
fn lifecycle_body() -> Value {
    json!({
        "lifecycleStage": "resolved",
        "updateReason": "no longer applicable",
        "updateReasonCode": "other",
    })
}

/// The rows for one account-level recommendation identifier: the three
/// operations that resolve it.
fn account_rows(identifier: &str, why_unknown: &'static str) -> Vec<Row> {
    let labelled = label(identifier);
    vec![
        Row {
            operation: "GetRecommendation",
            kind: Kind::Recommendation,
            method: "GET",
            path_and_query: format!("/v1/recommendations/{labelled}"),
            body: None,
            identifier: identifier.to_string(),
            why_unknown,
        },
        Row {
            operation: "ListRecommendationResources",
            kind: Kind::Recommendation,
            method: "GET",
            path_and_query: format!("/v1/recommendations/{labelled}/resources"),
            body: None,
            identifier: identifier.to_string(),
            why_unknown,
        },
        Row {
            operation: "UpdateRecommendationLifecycle",
            kind: Kind::Recommendation,
            method: "PUT",
            path_and_query: format!("/v1/recommendations/{labelled}/lifecycle"),
            body: Some(lifecycle_body()),
            identifier: identifier.to_string(),
            why_unknown,
        },
    ]
}

/// The rows for one organization-level recommendation identifier: the four
/// operations that resolve it.
fn organization_rows(identifier: &str, why_unknown: &'static str) -> Vec<Row> {
    let labelled = label(identifier);
    vec![
        Row {
            operation: "GetOrganizationRecommendation",
            kind: Kind::OrganizationRecommendation,
            method: "GET",
            path_and_query: format!("/v1/organization-recommendations/{labelled}"),
            body: None,
            identifier: identifier.to_string(),
            why_unknown,
        },
        Row {
            operation: "ListOrganizationRecommendationAccounts",
            kind: Kind::OrganizationRecommendation,
            method: "GET",
            path_and_query: format!("/v1/organization-recommendations/{labelled}/accounts"),
            body: None,
            identifier: identifier.to_string(),
            why_unknown,
        },
        Row {
            operation: "ListOrganizationRecommendationResources",
            kind: Kind::OrganizationRecommendation,
            method: "GET",
            path_and_query: format!("/v1/organization-recommendations/{labelled}/resources"),
            body: None,
            identifier: identifier.to_string(),
            why_unknown,
        },
        Row {
            operation: "UpdateOrganizationRecommendationLifecycle",
            kind: Kind::OrganizationRecommendation,
            method: "PUT",
            path_and_query: format!("/v1/organization-recommendations/{labelled}/lifecycle"),
            body: Some(lifecycle_body()),
            identifier: identifier.to_string(),
            why_unknown,
        },
    ]
}

#[tokio::test]
async fn every_operation_words_the_missing_resource_refusal_the_one_way() {
    let router = emulator();

    // The account-level identifiers, differing along what makes each name
    // nothing in the store.
    let account_unknown: &[(&str, String)] = &[
        (
            "an id no seed produced",
            recommendation_arn("not-a-seeded-check"),
        ),
        (
            "an all-zeros recommendation id",
            format!(
                "arn:aws:trustedadvisor::{}:recommendation/00000000-0000-0000-0000-000000000000",
                engine::EMULATOR_ACCOUNT_ID
            ),
        ),
        (
            "a seeded id in another partition",
            recommendation_arn(PRIORITY_CHECK).replace("arn:aws:", "arn:aws-us-gov:"),
        ),
    ];
    // The organization-level ones, including the ACCOUNT-level id of a seeded
    // recommendation written in the organization form: the store keys the two
    // levels apart, so it names no organization recommendation.
    let organization_unknown: &[(&str, String)] = &[
        (
            "an id no seed produced",
            organization_recommendation_arn("not-a-seeded-check-organization-recommendation"),
        ),
        (
            "an all-zeros organization recommendation id",
            organization_recommendation_arn("00000000-0000-0000-0000-000000000000"),
        ),
        (
            "a seeded id in another partition",
            organization_recommendation_arn(&format!(
                "{PRIORITY_CHECK}-organization-recommendation"
            ))
            .replace("arn:aws:", "arn:aws-us-gov:"),
        ),
        (
            "the account-level id of a seeded recommendation, in the organization form",
            organization_recommendation_arn(&format!("{PRIORITY_CHECK}-recommendation")),
        ),
    ];

    let mut rows: Vec<Row> = Vec::new();
    for (why_unknown, identifier) in account_unknown {
        rows.extend(account_rows(identifier, why_unknown));
    }
    for (why_unknown, identifier) in organization_unknown {
        rows.extend(organization_rows(identifier, why_unknown));
    }

    for Row {
        operation,
        kind,
        method,
        path_and_query,
        body,
        identifier,
        why_unknown,
    } in rows
    {
        let case = format!("{operation} with {why_unknown}");
        let (status, response) = call(&router, method, &path_and_query, body).await;
        assert_eq!(
            status, 404,
            "case {case}: expected HTTP 404, got {status} with {response}"
        );
        assert_eq!(
            error_code(&response),
            "ResourceNotFoundException",
            "case {case}: expected ResourceNotFoundException, got {response}"
        );
        let expected = format!("no {} with the identifier {identifier}", kind.noun());
        assert_eq!(
            response["message"].as_str(),
            Some(expected.as_str()),
            "case {case}: expected the refusal {expected:?}, got {response}"
        );
    }
}

#[tokio::test]
async fn a_batch_entry_naming_no_stored_resource_states_that_same_sentence() {
    let router = emulator();

    // The identifier of a recommendation RESOURCE travels in the request body
    // rather than in a path label, and the operation reports the entry it could
    // not apply instead of failing — but the sentence is the one above, with
    // this kind of entry's own noun. The entries differ along what makes each
    // name nothing: a resource id no seed produced, an all-zeros id, a seeded id
    // in another partition, and a seeded resource id under a recommendation that
    // never had it.
    let entries: &[(&str, String)] = &[
        (
            "a resource id no seed produced",
            resource_arn(STANDARD_CHECK, "res-ebs-9999"),
        ),
        (
            "an all-zeros resource id",
            resource_arn(STANDARD_CHECK, "00000000-0000-0000-0000-000000000000"),
        ),
        (
            "a seeded id in another partition",
            resource_arn(STANDARD_CHECK, "res-ebs-0001").replace("arn:aws:", "arn:aws-us-gov:"),
        ),
        (
            "a seeded resource id under another recommendation",
            resource_arn(PRIORITY_CHECK, "res-ebs-0001"),
        ),
    ];

    let body = json!({
        "recommendationResourceExclusions": entries
            .iter()
            .map(|(_, arn)| json!({"arn": arn, "isExcluded": true}))
            .collect::<Vec<Value>>(),
    });
    let (status, response) = call(&router, "PUT", BATCH_PATH, Some(body)).await;
    assert_eq!(
        status, 200,
        "expected the batch to answer 200 and report the entries it could not apply, got \
         {status} with {response}"
    );
    let errors = response["batchUpdateRecommendationResourceExclusionErrors"]
        .as_array()
        .unwrap_or_else(|| panic!("no per-entry error list in {response}"));
    assert_eq!(
        errors.len(),
        entries.len(),
        "expected one per-entry error per unknown ARN, got {errors:?}"
    );

    for (index, (why_unknown, arn)) in entries.iter().enumerate() {
        let case = format!("BatchUpdateRecommendationResourceExclusion with {why_unknown}");
        let entry = &errors[index];
        assert_eq!(
            entry["arn"].as_str(),
            Some(arn.as_str()),
            "case {case}: expected the error entry to name {arn}, got {entry}"
        );
        assert_eq!(
            entry["errorCode"].as_str(),
            Some("ResourceNotFoundException"),
            "case {case}: expected a per-entry ResourceNotFoundException, got {entry}"
        );
        let expected = format!(
            "no {} with the identifier {arn}",
            Kind::RecommendationResource.noun()
        );
        assert_eq!(
            entry["errorMessage"].as_str(),
            Some(expected.as_str()),
            "case {case}: expected the per-entry refusal {expected:?}, got {entry}"
        );
    }
}
