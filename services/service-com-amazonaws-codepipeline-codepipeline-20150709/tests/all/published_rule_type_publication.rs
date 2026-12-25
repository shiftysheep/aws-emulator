// SPDX-License-Identifier: CC0-1.0

//! The laws the published rule-type catalog obeys as a WHOLE, over the wire the service
//! actually speaks: `awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.ListRuleTypes`.
//!
//! These are properties of the page rather than of one entry, so nothing here restates the
//! per-entry catalog `published_rule_type_detail` pins — it holds the one written-out table
//! of providers, links, parameters and counts, and this suite asserts what no row of a table
//! can say:
//!
//! * `RuleType$settings` ("[r]eturns information about the settings for a rule type") is
//!   reported by EVERY entry, carrying only members `RuleTypeSettings` declares, so a client
//!   reading `ruleTypes[i].settings.<member>` off any entry reads an absent LINK rather than
//!   an absent structure — a rule whose provider publishes no page reports an empty one;
//! * `RuleType$inputArtifactDetails` reports the artifact counts the CATALOG publishes for
//!   that rule. Those counts are the service's own rule rather than a caller's input, so the
//!   page is observed to publish one above the `@range(min: 0, max: 5)` that
//!   `ArtifactDetails$minimumCount`/`$maximumCount` hold a SUBMITTED artifact count to
//!   (`smithy_query(query="shape",shape="ArtifactDetails")`), and the read reports it rather
//!   than cutting it down to that bound;
//! * the catalog is the SERVICE's, so the same page comes back whichever Region a read is
//!   signed for and whichever of the two filters narrow it.
//!
//! Every assertion goes through the router, so nothing here can pass by reading a handler's
//! internals.

use serde_json::{json, Value};

use crate::pipeline_lifecycle::Emulator;

/// The members `RuleTypeSettings` declares — the only members an entry's settings may carry
/// (`smithy_query(query="shape",shape="RuleTypeSettings")`).
const SETTINGS_MEMBERS: [&str; 4] = [
    "entityUrlTemplate",
    "executionUrlTemplate",
    "revisionUrlTemplate",
    "thirdPartyConfigurationUrl",
];

/// The largest artifact count a SUBMITTED `ArtifactDetails` is held to
/// (`@range(min: 0, max: 5)`), which a count the catalog publishes is not cut down to.
const SUBMITTED_ARTIFACT_MAXIMUM: i64 = 5;

/// The reads every law is checked over: the Region a read is signed for, and each filter
/// the operation takes (`ruleOwnerFilter` -> the one `RuleOwner` value, `regionFilter` ->
/// a Region the read was not signed for).
fn reads() -> [(&'static str, &'static str, Value); 4] {
    [
        ("unfiltered", "us-east-1", json!({})),
        ("another Region", "eu-west-1", json!({})),
        (
            "the one owner",
            "ap-southeast-2",
            json!({"ruleOwnerFilter": "AWS"}),
        ),
        (
            "a Region filter",
            "us-west-2",
            json!({"regionFilter": "eu-central-1"}),
        ),
    ]
}

/// `ListRuleTypes`'s page, as the read `case` asks for it.
async fn page(emulator: &Emulator, case: &str, region: &str, body: &Value) -> Vec<Value> {
    let (status, response) = emulator.call_in(region, "ListRuleTypes", body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {response}"
    );
    response["ruleTypes"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: ruleTypes is a list, got {response}"))
        .clone()
}

#[tokio::test]
async fn every_entry_reports_a_settings_structure_of_its_own_links() {
    let emulator = Emulator::new();

    for (case, region, body) in reads() {
        let listed = page(&emulator, case, region, &body).await;
        assert!(
            !listed.is_empty(),
            "case {case:?}: the page reports the published catalog"
        );
        for entry in listed {
            let settings = entry
                .get("settings")
                .and_then(Value::as_object)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: every entry reports its settings structure, got {entry}")
                });
            for (member, link) in settings {
                assert!(
                    SETTINGS_MEMBERS.contains(&member.as_str()),
                    "case {case:?}: {member} is not a settings member, got {entry}"
                );
                assert!(
                    link.as_str().is_some_and(|template| !template.is_empty()),
                    "case {case:?}: {member} carries the link it reports, got {entry}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_published_artifact_count_is_reported_rather_than_cut_to_the_submitted_bound() {
    let emulator = Emulator::new();

    for (case, region, body) in reads() {
        let mut above_the_bound = 0;
        for entry in page(&emulator, case, region, &body).await {
            let counts = &entry["inputArtifactDetails"];
            let count = |member: &str| {
                counts[member].as_i64().unwrap_or_else(|| {
                    panic!("case {case:?}: {member} is an integer, got {entry}")
                })
            };
            let (minimum, maximum) = (count("minimumCount"), count("maximumCount"));
            assert!(
                minimum >= 0 && minimum <= maximum,
                "case {case:?}: unexpected inputArtifactDetails, got {entry}"
            );
            if maximum > SUBMITTED_ARTIFACT_MAXIMUM {
                above_the_bound += 1;
            }
        }
        // The published catalog carries a rule whose input-artifact count is above the
        // bound a SUBMITTED count is held to, so a read that cut counts down to that bound
        // reports none here.
        assert_eq!(
            above_the_bound, 1,
            "case {case:?}: exactly the one rule the catalog publishes above \
             {SUBMITTED_ARTIFACT_MAXIMUM} input artifacts reports a count above it"
        );
    }
}

#[tokio::test]
async fn the_service_owned_catalog_is_the_same_page_for_every_read() {
    let emulator = Emulator::new();
    let mut published: Option<(String, Vec<Value>)> = None;

    for (case, region, body) in reads() {
        let listed = page(&emulator, case, region, &body).await;
        match &published {
            None => published = Some((case.to_string(), listed)),
            Some((first, expected)) => assert_eq!(
                &listed, expected,
                "case {case:?}: reports the same catalog as the {first:?} read"
            ),
        }
    }
}
