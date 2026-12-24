// SPDX-License-Identifier: CC0-1.0

//! What `GetSearchSuggestions` answers for a resource type: the property names the account's
//! stored resources of that type really carry.
//!
//! RULE: the property names answered for a resource type are the INDEXED ones — for every key
//! the account's stored resources of that type carry in a KEYED member of that type's
//! `SearchRecord` entity, the dotted PATH that key sits at with the containing member
//! LOWERCASED (`parameters.<key>`, `tags.<key>`, `inputartifacts.<key>`) — never the bare key,
//! never a FIXED member of the entity (that is schema, not an indexed property), and never a
//! name no stored resource of that type carries. A hint is text that BEGINS a property name,
//! compared without regard to case.
//!
//! The rows span what the rule generalises over: which keyed member the key sits in
//! (`Parameters`, `Tags`, `InputArtifacts`), the hint's shape (a bare key, a dotted prefix, a
//! whole container, a fixed member, text from the middle of a name, a name nothing carries) and
//! its case.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! through the same `MultiServiceRouter` the production router uses, reusing the harness in
//! [`crate::inference_deployment_lifecycle`], so what these tests exercise is what a real SDK
//! client gets.
//!
//! This rule used to be driven from `core/router/tests/all/`, beside the SageMaker METRICS
//! endpoint, because the two services share the SigV4 signing name `sagemaker`. Nothing the
//! rule asserts reads that endpoint's store — a trial component's metric series live in the
//! metrics service's own state and the control plane stores none, which that suite recorded as
//! a known gap and asserted nothing about — so the rule belongs to the crate that owns the
//! operation, and the two services' coexistence under one signing name is pinned where it
//! belongs, by `core/router/tests/all/sagemaker_signing_name_routing.rs`.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::Emulator;

/// The resource type the rows are asked about: the searchable entity whose keyed members carry
/// the property names under test.
const RESOURCE: &str = "ExperimentTrialComponent";

/// The property names `GetSearchSuggestions` answers for [`RESOURCE`] and `hint`.
async fn suggestions(emulator: &Emulator, hint: &str) -> Vec<String> {
    let answered = emulator
        .ok(
            "GetSearchSuggestions",
            &json!({
                "Resource": RESOURCE,
                "SuggestionQuery": { "PropertyNameQuery": { "PropertyNameHint": hint } },
            }),
        )
        .await;
    answered
        .get("PropertyNameSuggestions")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {hint:?}: expected a suggestion list, got {answered}"))
        .iter()
        .map(|suggestion| {
            suggestion
                .get("PropertyName")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {hint:?}: a suggestion with no PropertyName"))
                .to_string()
        })
        .collect()
}

/// RULE: the suggestions for a resource type are the dotted paths of the keys its stored
/// resources carry in a keyed member of its searchable entity, the facet segment lowercased —
/// never the bare key, never a fixed member of the entity, and never a name no stored resource
/// of that type carries.
#[tokio::test]
async fn property_name_suggestions_are_the_keys_the_stored_resources_carry() {
    let emulator = Emulator::new();

    // Nothing is stored yet, so NOTHING can be answered: a suggestion is an indexed property of
    // a resource the account holds, and the entity's own fixed members are schema rather than
    // indexed properties.
    let before = suggestions(&emulator, "Parameters").await;
    assert!(
        before.is_empty(),
        "case empty-store: an account holding no trial component has no indexed property to \
         suggest, got {before:?}"
    );

    let component = "suggestions-tc";
    emulator
        .ok(
            "CreateTrialComponent",
            &json!({
                "TrialComponentName": component,
                "Parameters": {
                    "learning_rate": { "NumberValue": 0.01 },
                    "optimiser": { "StringValue": "adamw" },
                },
                "InputArtifacts": { "dataset": { "Value": "s3://bucket/train.csv" } },
                "Tags": [{ "Key": "Project", "Value": "forecasting" }],
            }),
        )
        .await;

    // Rows: the hint, the names it must answer, and the names it must not. A stored key is
    // answered as the PATH it sits at, the form `Filter`'s `Name` accepts — never bare — and a
    // hint that begins no property name answers nothing.
    let cases: Vec<(&str, &str, &[&str], &[&str])> = vec![
        (
            "parameter-key",
            "learning",
            &["parameters.learning_rate"],
            &["learning_rate"],
        ),
        (
            "parameter-path-prefix",
            "parameters.opt",
            &["parameters.optimiser"],
            &["parameters.learning_rate", "optimiser"],
        ),
        ("tag-key-case-folded", "PROJ", &["tags.Project"], &["Project"]),
        (
            "input-artifact-key",
            "datas",
            &["inputartifacts.dataset"],
            &["dataset"],
        ),
        (
            "facet-hint-answers-every-key-under-it-but-not-the-member",
            "Parameters",
            &["parameters.learning_rate", "parameters.optimiser"],
            &["Parameters", "tags.Project"],
        ),
        // A fixed member of the entity is schema, not an indexed property, so the hint that
        // begins it answers nothing.
        ("fixed-member", "TrialComponentA", &[], &["TrialComponentArn"]),
        // A hint is text that BEGINS a property's name, so text from the middle of one begins
        // nothing.
        (
            "substring-not-a-prefix",
            "rate",
            &[],
            &["parameters.learning_rate"],
        ),
        ("unmatched", "zzzz-no-such-name", &[], &[]),
    ];

    for (case, hint, present, absent) in &cases {
        let answered = suggestions(&emulator, hint).await;
        for name in *present {
            assert!(
                answered.iter().any(|suggested| suggested == name),
                "case {case}: expected {name} among the suggestions for {hint:?}, got {answered:?}"
            );
        }
        for name in *absent {
            assert!(
                !answered.iter().any(|suggested| suggested == name),
                "case {case}: {name} must not be suggested for {hint:?}, got {answered:?}"
            );
        }
        if present.is_empty() {
            assert!(
                answered.is_empty(),
                "case {case}: {hint:?} begins no property name, got {answered:?}"
            );
        }
    }
}
