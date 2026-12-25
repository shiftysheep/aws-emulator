// SPDX-License-Identifier: CC0-1.0

//! The shape of every sentence this service refuses an ARN-bearing parameter in: one
//! clause naming the resource that parameter identifies, then the ARN exactly as the
//! request supplied it, then a single terminating full stop — no second sentence and
//! no label before the ARN.
//!
//! The catalog is checked here rather than over the wire because it covers parameters
//! of several resources at once ([`crate::state::ARN_PARAMETER_SENTENCES`]), and the
//! rule is about the sentence each one is stated in, whichever operation reaches a
//! resource through it.

use super::{
    arn_parameter_message, invalid_resource_arn_message, ARN_PARAMETER_SENTENCES, GENERIC_RESOURCE,
};

/// The values a refusal echoes, spanning what the sentence generalises over: a
/// regional ARN, a global one whose Region field is empty (as a license and a grant
/// carry it), a long id, a value whose own text carries full stops, a value that is
/// no ARN at all, and the empty value.
fn refused_values() -> Vec<(&'static str, String)> {
    vec![
        (
            "a regional configuration ARN",
            format!(
                "arn:aws:license-manager:us-west-2:000000000000:license-configuration:lic-{}",
                "0".repeat(32)
            ),
        ),
        (
            "a global license ARN",
            format!("arn:aws:license-manager::123456789012:license:l-{}", "f".repeat(32)),
        ),
        (
            "a grant ARN in another partition",
            format!("arn:aws-us-gov:license-manager::210987654321:grant:g-{}", "1".repeat(32)),
        ),
        (
            "a value carrying full stops",
            "arn:aws:license-manager:eu-west-1:000000000000:license-configuration:a.b.c".to_string(),
        ),
        ("a value that is no ARN", "not-an-arn".to_string()),
        ("the empty value", String::new()),
    ]
}

#[test]
fn every_arn_parameter_is_refused_in_one_clause_ending_in_the_value_and_a_full_stop() {
    for (parameter, sentence) in ARN_PARAMETER_SENTENCES {
        for (label, value) in refused_values() {
            let case = format!("{parameter} with {label}");
            let stated = sentence(&value);
            let tail = format!(" ARN {value}.");
            assert!(
                stated.starts_with("Invalid ") && stated.ends_with(&tail),
                "case {case:?}: expected a sentence of the form \"Invalid <resource>{tail}\", \
                 got {stated:?}"
            );
            let resource = &stated["Invalid ".len()..stated.len() - tail.len()];
            assert!(
                !resource.is_empty() && !resource.contains('.') && !resource.contains(':'),
                "case {case:?}: expected one resource name before the ARN, got {resource:?} \
                 in {stated:?}"
            );
            // The whole sentence is that one clause: nothing explains it further and
            // nothing labels the value.
            assert!(
                !stated.contains("ARN:") && !stated.contains("does not exist"),
                "case {case:?}: expected no added clause or label, got {stated:?}"
            );
            assert_eq!(
                arn_parameter_message(parameter, &value).as_deref(),
                Some(stated.as_str()),
                "case {case:?}: the catalog lookup stated a different sentence"
            );
        }
    }
}

#[test]
fn the_tagging_parameter_names_the_resource_generically() {
    // The tagging operations are modelled against a generic `ResourceArn`, so their
    // sentence names no one resource kind
    // (`smithy_query(query="operation",operation="ListTagsForResource")`).
    for (label, value) in refused_values() {
        let case = format!("resourceArn with {label}");
        assert_eq!(
            invalid_resource_arn_message(&value),
            format!("Invalid {GENERIC_RESOURCE} ARN {value}."),
            "case {case:?}: unexpected refusal sentence"
        );
    }
}

#[test]
fn a_parameter_outside_the_catalog_states_no_sentence() {
    for parameter in ["ResourceArn", "licenseArn", "name", ""] {
        let stated = arn_parameter_message(parameter, "arn:aws:license-manager:::license:l-0");
        assert!(
            stated.is_none(),
            "case {parameter:?}: expected no sentence for a parameter outside the catalog, \
             got {stated:?}"
        );
    }
}
