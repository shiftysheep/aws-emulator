// SPDX-License-Identifier: CC0-1.0

//! `BatchUpdateRecommendationResourceExclusion` over an entry whose stored
//! resource names a recommendation the store holds nothing under, driven over
//! HTTP through the same `MultiServiceRouter` the emulator serves with.
//!
//! The RULE: when an operation of this service resolves an identifier in its
//! store and the store holds no entry of that kind under it, the refusal states
//! the crate's ONE sentence for that decision — `no <noun> with the identifier
//! <identifier>`, worded from the kind of entry the FAILED lookup was for and
//! naming the identifier THAT lookup failed on — whether the refusal travels as
//! the modelled `ResourceNotFoundException` or, as here, as a per-entry code and
//! message of a batch's error list. This operation resolves TWO identifiers per
//! entry: the entry's own `arn`, which names a
//! `RecommendationResource`, and the stored resource's owning recommendation
//! ARN, which names a `Recommendation`; each lookup that fails is worded from
//! its own kind and its own identifier.
//!
//! The nouns are written out by hand — their source is `NamedResource` in
//! `src/state.rs`, which declares one per kind of stored entry — and the error
//! code is the one a single-resource operation refuses an absent entry with
//! (`smithy_query(query="shape",shape="ResourceNotFoundException",
//! model_path="services/service-com-amazonaws-trustedadvisor-trustedadvisor/smithy-model/com-amazonaws-trustedadvisor-trustedadvisor.json")`).
//! This operation is modelled to report a failed ENTRY rather than to fail
//! (`smithy_query(query="operation",
//! operation="BatchUpdateRecommendationResourceExclusion")`), and its
//! `batchUpdateRecommendationResourceExclusionErrors` is "A list of
//! recommendation resource ARNs whose exclusion status failed to update": each
//! entry is named by the resource ARN the REQUEST carried, whichever of the two
//! lookups failed.
//!
//! The rows span what makes the owning recommendation absent (the recommendation
//! removed from the store under a standard and under a prioritized check, and a
//! stored resource pointed at an id no seed produced, at one in another
//! partition and at an all-zeros id), and are sent in ONE batch beside an entry
//! whose own ARN names no stored resource at all (the other lookup) and an entry
//! that applies in full.
//!
//! Every call is made as an account whose support plan includes the Trusted
//! Advisor API; that gate is pinned in `tests/all/support_level_gate.rs`.

use serde_json::{json, Value};
use service_com_amazonaws_trustedadvisor_trustedadvisor::state::{service_state, SupportPlan};

use crate::recommendation_loop::{
    call, emulator_on_plan, label, recommendation_arn, resource_arn,
};

/// The path this operation binds (`PUT /v1/batch-update-recommendation-resource-exclusion`).
const BATCH_PATH: &str = "/v1/batch-update-recommendation-resource-exclusion";

/// What this service calls a stored recommendation, and a stored recommendation
/// resource, in the refusal. Written out by hand; the source is `NamedResource`
/// in `src/state.rs`.
const RECOMMENDATION_NOUN: &str = "recommendation";
const RESOURCE_NOUN: &str = "recommendation resource";

/// How a row makes the recommendation that owns a stored resource absent.
#[derive(Debug, Clone, Copy)]
enum Orphaning {
    /// Remove the owning recommendation from the store, leaving the resources
    /// it owned keyed under their own ARNs.
    DropTheRecommendation,
    /// Leave every seeded recommendation in place and point the stored resource
    /// at an ARN no recommendation is stored under.
    RepointTheResource,
}

/// One entry of the batch whose owning-recommendation lookup must fail: the
/// stored resource the entry names, the recommendation ARN that resource is
/// stored against (the identifier the failed lookup carries), how the row makes
/// that recommendation absent, the `isExcluded` the entry asks for and the
/// exclusion status the seed stored for the resource — which must still hold
/// after the refusal.
struct Row {
    why: &'static str,
    resource: String,
    owning: String,
    orphaning: Orphaning,
    is_excluded: bool,
    seeded_exclusion: &'static str,
}

/// The request body for a list of `(arn, isExcluded)` entries.
fn body(entries: &[(String, bool)]) -> Value {
    json!({
        "recommendationResourceExclusions": entries
            .iter()
            .map(|(arn, is_excluded)| json!({"arn": arn, "isExcluded": is_excluded}))
            .collect::<Vec<Value>>(),
    })
}

#[tokio::test]
async fn a_batch_entry_whose_owning_recommendation_is_not_stored_names_that_recommendation() {
    let (router, engine) = emulator_on_plan(SupportPlan::Business);

    let rows = vec![
        Row {
            why: "the owning recommendation of a standard check removed from the store",
            resource: resource_arn("iam-access-key-rotation", "res-iam-0001"),
            owning: recommendation_arn("iam-access-key-rotation"),
            orphaning: Orphaning::DropTheRecommendation,
            is_excluded: true,
            seeded_exclusion: "included",
        },
        Row {
            why: "the owning recommendation of a prioritized check removed from the store",
            resource: resource_arn("low-utilization-ec2-instances", "res-ec2-0001"),
            owning: recommendation_arn("low-utilization-ec2-instances"),
            orphaning: Orphaning::DropTheRecommendation,
            is_excluded: true,
            seeded_exclusion: "included",
        },
        Row {
            why: "a stored resource owned by a recommendation id no seed produced",
            resource: resource_arn("amazon-ebs-snapshots", "res-ebs-0002"),
            owning: recommendation_arn("not-a-seeded-check"),
            orphaning: Orphaning::RepointTheResource,
            // The seed stored this one EXCLUDED, so a wrongly applied write
            // would show as a change here too.
            is_excluded: false,
            seeded_exclusion: "excluded",
        },
        Row {
            why: "a stored resource owned by a recommendation in another partition",
            resource: resource_arn("rds-idle-db-instances", "res-rds-0001"),
            owning: recommendation_arn("rds-idle-db-instances")
                .replace("arn:aws:", "arn:aws-us-gov:"),
            orphaning: Orphaning::RepointTheResource,
            is_excluded: true,
            seeded_exclusion: "included",
        },
        Row {
            why: "a stored resource owned by an all-zeros recommendation id",
            resource: resource_arn("rds-idle-db-instances", "res-rds-0002"),
            owning: format!(
                "arn:aws:trustedadvisor::{}:recommendation/00000000-0000-0000-0000-000000000000",
                engine::EMULATOR_ACCOUNT_ID
            ),
            orphaning: Orphaning::RepointTheResource,
            is_excluded: true,
            seeded_exclusion: "included",
        },
    ];

    // An entry whose own ARN names no stored resource at all — the OTHER lookup
    // this operation makes — and one that applies in full, both in the same
    // batch, so the two refusals are read side by side and the refusals do not
    // stop the entries beside them.
    let unknown_resource = resource_arn("amazon-ebs-snapshots", "res-ebs-9999");
    let applicable = resource_arn("amazon-ebs-snapshots", "res-ebs-0001");

    // Put the store in the state each row describes, the way something outside
    // the API would: no modelled operation creates or deletes a recommendation,
    // so a resource whose owning recommendation is absent is arranged in
    // process, as the support plan is.
    {
        let state = service_state(&*engine).expect("the in-memory engine carries this state");
        let mut store = state.lock();
        for row in &rows {
            match row.orphaning {
                Orphaning::DropTheRecommendation => {
                    assert!(
                        store.recommendations.remove(&row.owning).is_some(),
                        "case {}: expected the seed to hold the recommendation {}",
                        row.why,
                        row.owning
                    );
                }
                Orphaning::RepointTheResource => {
                    let resource = store
                        .recommendation_resources
                        .get_mut(&row.resource)
                        .unwrap_or_else(|| {
                            panic!(
                                "case {}: expected the seed to hold the resource {}",
                                row.why, row.resource
                            )
                        });
                    resource.recommendation_arn.clone_from(&row.owning);
                }
            }
            assert!(
                !store.recommendations.contains_key(&row.owning),
                "case {}: expected no recommendation stored under {}",
                row.why,
                row.owning
            );
        }
    }

    let mut entries: Vec<(String, bool)> = rows
        .iter()
        .map(|row| (row.resource.clone(), row.is_excluded))
        .collect();
    entries.push((unknown_resource.clone(), true));
    entries.push((applicable.clone(), true));

    let (status, response) = call(&router, "PUT", BATCH_PATH, Some(body(&entries))).await;
    assert_eq!(
        status, 200,
        "expected the batch to answer 200 and report the entries it could not apply, got \
         {status} with {response}"
    );
    let errors = response["batchUpdateRecommendationResourceExclusionErrors"]
        .as_array()
        .unwrap_or_else(|| panic!("no per-entry error list in {response}"))
        .clone();
    assert_eq!(
        errors.len(),
        rows.len() + 1,
        "expected one per-entry error per entry whose lookup failed, got {errors:?}"
    );

    // One row per entry whose owning recommendation is absent: the entry is
    // named by the resource ARN the request carried, and worded from the
    // recommendation noun and the recommendation ARN whose lookup failed.
    for (index, row) in rows.iter().enumerate() {
        let case = format!(
            "BatchUpdateRecommendationResourceExclusion with {}",
            row.why
        );
        let entry = &errors[index];
        assert_eq!(
            entry["arn"].as_str(),
            Some(row.resource.as_str()),
            "case {case}: expected the error entry to name {}, got {entry}",
            row.resource
        );
        assert_eq!(
            entry["errorCode"].as_str(),
            Some("ResourceNotFoundException"),
            "case {case}: expected a per-entry ResourceNotFoundException, got {entry}"
        );
        let expected = format!(
            "no {RECOMMENDATION_NOUN} with the identifier {}",
            row.owning
        );
        assert_eq!(
            entry["errorMessage"].as_str(),
            Some(expected.as_str()),
            "case {case}: expected the per-entry refusal {expected:?}, got {entry}"
        );
    }

    // The entry whose own ARN names no stored resource is worded from the OTHER
    // kind and the OTHER identifier, in the same request.
    let unknown_entry = &errors[rows.len()];
    let expected_unknown = format!("no {RESOURCE_NOUN} with the identifier {unknown_resource}");
    assert_eq!(
        unknown_entry["errorMessage"].as_str(),
        Some(expected_unknown.as_str()),
        "case an ARN naming no stored resource: expected the per-entry refusal \
         {expected_unknown:?}, got {unknown_entry}"
    );

    // No refused entry was applied, and the applicable one was.
    {
        let state = service_state(&*engine).expect("the in-memory engine carries this state");
        let store = state.lock();
        for row in &rows {
            let resource = store
                .recommendation_resources
                .get(&row.resource)
                .unwrap_or_else(|| panic!("the store still holds {}", row.resource));
            assert_eq!(
                resource.exclusion_status, row.seeded_exclusion,
                "case {}: expected the refused entry to leave the exclusion status at {}, got {}",
                row.why, row.seeded_exclusion, resource.exclusion_status
            );
        }
    }
    let (list_status, listed) = call(
        &router,
        "GET",
        &format!(
            "/v1/recommendations/{}/resources",
            label(&recommendation_arn("amazon-ebs-snapshots"))
        ),
        None,
    )
    .await;
    assert_eq!(
        list_status, 200,
        "expected 200 reading the applicable entry's recommendation back, got {list_status} \
         with {listed}"
    );
    let applied = listed["recommendationResourceSummaries"]
        .as_array()
        .unwrap_or_else(|| panic!("no recommendationResourceSummaries in {listed}"))
        .iter()
        .find(|summary| summary["arn"].as_str() == Some(applicable.as_str()))
        .unwrap_or_else(|| panic!("the applicable resource is not reported: {listed}"));
    assert_eq!(
        applied["exclusionStatus"].as_str(),
        Some("excluded"),
        "expected the applicable entry to have been applied, got {applied}"
    );
}
