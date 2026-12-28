// SPDX-License-Identifier: CC0-1.0

//! The CENSUS the rule-404 suites are split by, read from the model the crate
//! ships.
//!
//! The rule under test: the operations of the rule family — the ones whose ARN
//! input member targets `RuleArn` — are split by WHAT THE CALL DOES, and the
//! model states that for each of them in its input: an operation that changes
//! the rule requires `ruleRevision`, the rule's optimistic-concurrency token,
//! and an operation that only reports on it does not. That is the split the two
//! wordings of a rule's `ResourceNotFoundException` follow — a mutation names
//! the ARN it was sent, a report answers the fixed, resource-independent
//! sentence — so the censuses
//! [`crate::not_found_wording::RULE_MUTATIONS`] and
//! [`crate::not_found_wording::RULE_REPORTS`] the suites iterate are asserted
//! here against the model rather than against a sentence in a doc comment.
//!
//! The `@readonly` trait is NOT that criterion and cannot stand in for it: a
//! model may leave a read unmarked, and of this family it marks only the tag
//! read, so sizing the family on the trait puts the rule READ on the mutation
//! side — neither the census the suites hold nor the wording the service
//! answers. What is asserted of the trait is only that it never contradicts the
//! criterion: where the model does carry it, that operation takes no token.
//!
//! The wire half drives every operation the model puts in the family — not a
//! hand-written list — against a rule the store does not hold, so the census,
//! the criterion it is derived from and the answer a caller really gets are
//! pinned to each other.

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizerautomation_computeoptimizerautomationservice::state;

use crate::automation_rule_lifecycle::{call, call_ok, create_rule, emulator};
use crate::gated_operation_census::{modelled_operations, MODEL};
use crate::not_found_wording::{
    assert_not_found, expected_mutation_message, mutation_request, report_request,
    FIXED_NOT_FOUND_MESSAGE, RULE_MUTATIONS, RULE_REPORTS,
};

/// One operation of the rule family, as the model defines it.
#[derive(Debug, Clone)]
struct RuleOperation {
    /// The name the wire addresses the operation under.
    name: String,
    /// Whether its input REQUIRES `ruleRevision`, the rule's
    /// optimistic-concurrency token — the model's own statement that the call
    /// changes the rule.
    takes_the_revision_token: bool,
    /// Whether the model marks the operation `@readonly`.
    readonly: bool,
}

/// Every operation whose input carries a member targeting `RuleArn`, in
/// ascending name order, each paired with the two facts above.
///
/// The operations are the ones the service BINDS
/// ([`modelled_operations`]); the members come from each one's input structure
/// in the shipped model, so nothing here restates a table of this crate.
fn modelled_rule_operations() -> Vec<RuleOperation> {
    let model: Value = serde_json::from_str(MODEL).expect("this service's model parses as JSON");
    let shapes = model["shapes"]
        .as_object()
        .expect("a Smithy model declares shapes");

    modelled_operations()
        .into_iter()
        .filter_map(|name| {
            let (_, shape) = shapes
                .iter()
                .find(|(id, _)| id.split('#').nth(1) == Some(name.as_str()))?;
            let input = shape["input"]["target"].as_str()?;
            let members = shapes.get(input)?["members"].as_object()?;
            let targets_rule_arn = members.values().any(|member| {
                member["target"]
                    .as_str()
                    .and_then(|target| target.split('#').nth(1))
                    == Some("RuleArn")
            });
            if !targets_rule_arn {
                return None;
            }
            Some(RuleOperation {
                name,
                takes_the_revision_token: members
                    .get("ruleRevision")
                    .is_some_and(|member| member["traits"]["smithy.api#required"].is_object()),
                readonly: shape["traits"]["smithy.api#readonly"].is_object(),
            })
        })
        .collect()
}

/// The names of the family's operations that take the revision token, and of
/// those that do not, each sorted here so a census is compared with it as a set
/// rather than in whatever order either side happens to list its rows.
fn modelled_split() -> (Vec<String>, Vec<String>) {
    let family = modelled_rule_operations();
    let mut mutations: Vec<String> = family
        .iter()
        .filter(|operation| operation.takes_the_revision_token)
        .map(|operation| operation.name.clone())
        .collect();
    let mut reports: Vec<String> = family
        .iter()
        .filter(|operation| !operation.takes_the_revision_token)
        .map(|operation| operation.name.clone())
        .collect();
    mutations.sort();
    reports.sort();
    (mutations, reports)
}

/// A census spelled as a sorted `Vec`, so the two can be compared whatever order
/// the suites list their rows in.
fn sorted(names: &[&str]) -> Vec<String> {
    let mut sorted: Vec<String> = names.iter().map(|name| (*name).to_string()).collect();
    sorted.sort();
    sorted
}

/// The model really defines a family with both halves in it — the precondition
/// the guards below are asserted against, so a reader that found nothing cannot
/// make them pass vacuously — and every operation the model DOES mark
/// `@readonly` is on the reporting side of the token split, so the trait, where
/// the model carries it, never contradicts the criterion the censuses are
/// derived from.
///
/// What the trait cannot do is SELECT the split: the model marking fewer
/// operations than the criterion covers is upstream's business and is not
/// asserted here, which is why the censuses below are derived from the token
/// alone.
#[test]
fn the_model_defines_the_family_the_censuses_split() {
    let family = modelled_rule_operations();
    let (mutations, reports) = modelled_split();
    assert!(
        mutations.len() > 1 && reports.len() > 1,
        "case \"modelled\": the model must bind the rule operations these censuses are about, \
         with both halves in the family, got {family:?}"
    );

    let bound = modelled_operations();
    for operation in &family {
        assert!(
            bound.contains(&operation.name),
            "case {:?}: a rule operation must be one the service binds, got {bound:?}",
            operation.name
        );
        assert!(
            !(operation.readonly && operation.takes_the_revision_token),
            "case {:?}: an operation the model marks @readonly must take no revision token, \
             got {operation:?}",
            operation.name
        );
    }
}

/// The two censuses the rule-404 suites iterate are exactly the two halves of
/// the family, split by the revision token: in both directions, so neither an
/// operation missing from a census nor a row the model does not put in that half
/// can pass unnoticed.
#[test]
fn the_censuses_are_the_family_split_by_the_revision_token() {
    let (mutations, reports) = modelled_split();

    let census = sorted(&RULE_MUTATIONS);
    assert_eq!(
        census.len(),
        RULE_MUTATIONS.len(),
        "case \"duplicate-mutations\": each mutation belongs in the census once, got {:?}",
        RULE_MUTATIONS
    );
    assert_eq!(
        census, mutations,
        "case \"mutations\": the mutation census must be every rule operation whose input \
         requires ruleRevision; add a name for each one it is missing. Got {census:?} against \
         {mutations:?}"
    );

    let reported = sorted(&RULE_REPORTS);
    assert_eq!(
        reported.len(),
        RULE_REPORTS.len(),
        "case \"duplicate-reports\": each report belongs in the census once, got {:?}",
        RULE_REPORTS
    );
    assert_eq!(
        reported, reports,
        "case \"reports\": the report census must be the rest of the family, the rule operations \
         that take no revision token; add a name for each one it is missing. Got {reported:?} \
         against {reports:?}"
    );
}

/// Every operation the MODEL puts in the family answers the wording its own
/// input selects: the ones that require the revision token name the ARN the
/// request was sent, the ones that do not answer the fixed sentence — for a rule
/// the store never held and for one it held and no longer does.
///
/// Driven over the operations read from the model rather than over a list, so an
/// operation that fell out of a census, or one a model refresh adds to the
/// family, is answered for here too.
#[tokio::test]
async fn every_rule_operation_words_its_404_by_the_token_its_input_takes() {
    // A rule id of the modelled `RuleId` form and one of the wider `RuleArn`
    // class (`[a-zA-Z0-9_-]+`); the forms an ARN can take are spanned by
    // `crate::not_found_wording`, which this suite shares its censuses with.
    let absent = ["0f1e2d3c4b5a6978", "never-created_rule"];

    for operation in modelled_rule_operations() {
        let router = emulator();
        let name = operation.name.as_str();

        // The store HELD this one: created and deleted through the wire, so the
        // store's own ARN form is one of the cases and the revision the
        // mutations present is one the service really issued.
        let (held, revision) = create_rule(&router, "census", "Active", &json!([]), name).await;
        call_ok(
            &router,
            "DeleteAutomationRule",
            &json!({"ruleArn": &held, "ruleRevision": revision}),
            name,
        )
        .await;

        let mut arns = vec![held];
        arns.extend(absent.iter().map(|id| state::rule_arn(id)));

        for arn in &arns {
            let case = format!("{name} on {arn}");
            let (request, expected) = if operation.takes_the_revision_token {
                (
                    mutation_request(name, arn, revision),
                    expected_mutation_message(arn),
                )
            } else {
                (
                    report_request(name, arn),
                    FIXED_NOT_FOUND_MESSAGE.to_string(),
                )
            };
            let response = call(&router, name, &request).await;
            assert_not_found(&response, &expected, &case);
        }
    }
}
