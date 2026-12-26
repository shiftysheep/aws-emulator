// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS a value one of its enumerated types does not admit.
//!
//! # The rule
//!
//! The framework walks the modelled constraints and hands `service.rs` the refusal
//! STRUCTURALLY — one [`Violation`] per offending value, carrying the path it sits at, what it
//! failed and what it held — and leaves the words to the service, because no model records
//! them. Every clause this service states is the framework's own but ONE: a value outside an
//! enumerated type's value set is refused with this service's own requirement,
//! `Member must be one of: [<the values it advertises>]`, and nothing else about the refusal
//! moves — not the envelope, not the member path, not the echoed value, not the clauses of any
//! other constraint class. That requirement is the only thing spelled here: the clause it sits
//! in, the order the set is restated in and the envelope the clauses are joined by are all the
//! shared reading's ([`::service_common::validation_message`]), so none of them can drift from
//! what the rest of the tree states.
//!
//! Nothing here is keyed to an operation or to one request: the rule is applied to whatever
//! violation the walk produces, so it holds for every enumerated member of every operation of
//! this service — a `CreateConnection`'s or a `CreateHost`'s `ProviderType`, a
//! `ListConnections`' `ProviderTypeFilter`, a sync blocker's own status alike.

use ::service_common::validation_message;
use smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

/// The error code this service answers an input-constraint violation with.
///
/// This service's model declares no `ValidationException` of its own
/// (`smithy_query(query="digest")` lists none among its errors), so the code is the synthetic
/// `smithy.framework#ValidationException` the framework already names for a boundary refusal —
/// restated because `override_refusal` replaces code and message TOGETHER, and matching
/// `crate::scaffolded::Scaffolded::validation`, which is how a handler of this crate answers the
/// same refusal class.
pub(crate) const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The members of its `ProviderType` value set this service ADVERTISES, in the order it
/// advertises them in.
///
/// The sequence inside the brackets is FIXED TEXT of the refusal rather than a rendering of the
/// model: this service states these members in this order, which is not the order the model
/// declares them in (`smithy_query(query="shape", shape="ProviderType")` gives `Bitbucket,
/// GitHub, GitHubEnterpriseServer, GitLab, GitLabSelfManaged`). A caller that reads the
/// bracketed list back to offer a user the values it may send has to be given the list the
/// service states, so the list is stated here beside the wording rather than taken from the
/// shape's declaration.
///
/// What a member ADMITS is still the model's: a value the shipped enum does not declare is
/// refused by the boundary walk before any handler runs, and this only decides what the refusal
/// SAYS the service accepts. It is matched on the value SET — every member targeting the type (a
/// `ProviderType`, a `ProviderTypeFilter`, a provider named on any operation of this service)
/// advertises one sequence — and a type whose declared set ever stops being exactly these values
/// falls back to the order the walk reports, rather than advertising a value the same request
/// would be refused for.
const PROVIDER_TYPE_ADVERTISED_ORDER: &[&str] = &[
    "GitLab",
    "GitHub",
    "GitLabSelfManaged",
    "GitHubEnterpriseServer",
    "Bitbucket",
];

/// Every value set this service advertises in an order of its own, as the shared reading of that
/// choice takes them: the values the MODEL declares beside the values this service states, in the
/// order it states them.
///
/// A set that is not listed here is advertised in the order the walk reports it, which is the
/// model's declaration order.
const ADVERTISED_ENUM_VALUE_SETS: &validation_message::StatedEnumValueSets<'static> = &[(
    crate::ops::types::PROVIDER_TYPE_VALUES,
    PROVIDER_TYPE_ADVERTISED_ORDER,
)];

/// The requirement this service states for a value outside an enumerated type's set, over the
/// values as it advertises them. The ONE sentence this module owns.
fn advertised_value_set_requirement(advertised: &[String]) -> String {
    format!("Member must be one of: [{}]", advertised.join(", "))
}

/// One violation as a clause of the envelope: the framework's own clause, with its requirement
/// half replaced by this service's for a value outside an enumerated type's set.
///
/// The value half, the member path and the punctuation around them are never spelled here — they
/// are taken from the clause the framework wrote, with the requirement it wrote stripped off its
/// end — so a clause of this service reads as every other clause of the tree does.
fn clause(violation: &Violation) -> String {
    // The set is restated in the order this service advertises it before the clause is rendered,
    // which is the shared reading of that choice; a violation of any other class comes back
    // unchanged.
    let stated = validation_message::in_stated_enum_order(violation, ADVERTISED_ENUM_VALUE_SETS);
    let ViolationKind::EnumValue(advertised) = &stated.kind else {
        return violation.message();
    };
    let framework_requirement = validation_message::requirement(stated.kind.clone());
    let framework_clause = stated.message();
    match framework_clause.strip_suffix(&framework_requirement) {
        Some(head) => format!("{head}{}", advertised_value_set_requirement(advertised)),
        // The framework worded that clause some other way than requirement-last: leave it as it
        // wrote it rather than assembling one here.
        None => framework_clause,
    }
}

/// The `ValidationException` message for a refused request: AWS's envelope
/// (`N validation error(s) detected: `) over one clause per violation, in the order the walk
/// found them — the framework's own envelope, joined by the shared reading of it, so a refusal
/// naming no enumerated member reads exactly as it did.
fn envelope(violations: &[Violation]) -> Option<String> {
    let clauses: Vec<String> = violations.iter().map(clause).collect();
    validation_message::envelope_over(&clauses)
}

/// How this service states `refusal`, or `None` to keep the framework's wording.
///
/// Only an input-constraint refusal is reworded, and only one naming a value outside an
/// enumerated type's set at that: every other refusal is already worded as this service words it,
/// and an authentication refusal is a different failure with a different code and status, nothing
/// about which is this service's to word.
pub(crate) fn refused(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    if !violations
        .iter()
        .any(|violation| matches!(violation.kind, ViolationKind::EnumValue(_)))
    {
        return None;
    }
    Some(Refused {
        code: VALIDATION_EXCEPTION.to_string(),
        message: envelope(violations)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every value this service advertises for a type is one that type DECLARES, so no clause
    /// offers a caller a value the same request would be refused for.
    #[test]
    fn every_advertised_value_is_one_the_model_declares() {
        for value in PROVIDER_TYPE_ADVERTISED_ORDER {
            assert!(
                crate::ops::types::PROVIDER_TYPE_VALUES.contains(value),
                "case {value:?}: expected an advertised value the model declares, it declares \
                 {:?}",
                crate::ops::types::PROVIDER_TYPE_VALUES
            );
        }
        assert_eq!(
            PROVIDER_TYPE_ADVERTISED_ORDER.len(),
            crate::ops::types::PROVIDER_TYPE_VALUES.len(),
            "expected every declared provider to be advertised, got {:?} against {:?}",
            PROVIDER_TYPE_ADVERTISED_ORDER,
            crate::ops::types::PROVIDER_TYPE_VALUES
        );
    }

    /// A value set this service advertises in a sequence of its own is stated as that sequence,
    /// and any other set in the order the walk reports it. The rows differ in the set the walk
    /// reports: the type's own, one missing a value the sequence states, one carrying a value the
    /// sequence does not, and a set no sequence claims.
    #[test]
    fn an_advertised_value_set_is_stated_as_this_service_states_it() {
        let rows: [(&str, &[&str], &[&str]); 4] = [
            (
                "ProviderType, which this service advertises in an order of its own",
                crate::ops::types::PROVIDER_TYPE_VALUES,
                PROVIDER_TYPE_ADVERTISED_ORDER,
            ),
            (
                "a set missing one value the sequence states, which keeps the walk's order",
                &["Bitbucket", "GitHub"],
                &["Bitbucket", "GitHub"],
            ),
            (
                "a set carrying a value the sequence does not, which keeps the walk's order too",
                &[
                    "Bitbucket",
                    "GitHub",
                    "GitHubEnterpriseServer",
                    "GitLab",
                    "GitLabSelfManaged",
                    "AzureDevOps",
                ],
                &[
                    "Bitbucket",
                    "GitHub",
                    "GitHubEnterpriseServer",
                    "GitLab",
                    "GitLabSelfManaged",
                    "AzureDevOps",
                ],
            ),
            (
                "a set this service pins no order of",
                &["ACTIVE", "RESOLVED"],
                &["ACTIVE", "RESOLVED"],
            ),
        ];
        for (case, reported, expected) in rows {
            let violation = Violation {
                path: "providerType".to_string(),
                kind: ViolationKind::EnumValue(
                    reported.iter().map(|value| (*value).to_string()).collect(),
                ),
                value: Some("NotARealProvider".to_string()),
                sensitive: false,
            };
            let stated =
                validation_message::in_stated_enum_order(&violation, ADVERTISED_ENUM_VALUE_SETS);
            let ViolationKind::EnumValue(actual) = &stated.kind else {
                panic!("case {case:?}: expected an enum violation to stay one, got {stated:?}")
            };
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// The clause for a value outside an enumerated set names the value, the member path the walk
    /// spelled and this service's own requirement; a clause of any other class is the
    /// framework's, unchanged. The rows differ in the constraint class, in whether the value is
    /// withheld and in how many clauses the envelope carries.
    #[test]
    fn only_the_enum_requirement_is_this_services_own() {
        let enum_violation = Violation {
            path: "providerType".to_string(),
            kind: ViolationKind::EnumValue(
                crate::ops::types::PROVIDER_TYPE_VALUES
                    .iter()
                    .map(|value| (*value).to_string())
                    .collect(),
            ),
            value: Some("NotARealProvider".to_string()),
            sensitive: false,
        };
        let length_violation = Violation {
            path: "connectionName".to_string(),
            kind: ViolationKind::MinLength(1),
            value: Some(String::new()),
            sensitive: false,
        };
        let rows: [(&str, Vec<Violation>, Option<String>); 4] = [
            (
                "a provider outside the value set",
                vec![enum_violation.clone()],
                Some(
                    "1 validation error detected: Value 'NotARealProvider' at 'providerType' \
                     failed to satisfy constraint: Member must be one of: [GitLab, GitHub, \
                     GitLabSelfManaged, GitHubEnterpriseServer, Bitbucket]"
                        .to_string(),
                ),
            ),
            (
                "the value withheld as a sensitive member's is, which states no value at all",
                vec![Violation {
                    value: None,
                    sensitive: true,
                    ..enum_violation.clone()
                }],
                Some(
                    "1 validation error detected: Value at 'providerType' failed to satisfy \
                     constraint: Member must be one of: [GitLab, GitHub, GitLabSelfManaged, \
                     GitHubEnterpriseServer, Bitbucket]"
                        .to_string(),
                ),
            ),
            (
                "a length violation beside it, stated as the framework states it",
                vec![length_violation.clone(), enum_violation.clone()],
                Some(format!(
                    "2 validation errors detected: {}; Value 'NotARealProvider' at \
                     'providerType' failed to satisfy constraint: Member must be one of: \
                     [GitLab, GitHub, GitLabSelfManaged, GitHubEnterpriseServer, Bitbucket]",
                    length_violation.message()
                )),
            ),
            (
                "a refusal naming no enumerated member at all, which this service does not reword",
                vec![length_violation.clone()],
                None,
            ),
        ];
        for (case, violations, expected) in rows {
            let actual = refused(&Refusal::Invalid(violations)).map(|refused| {
                assert_eq!(
                    refused.code, VALIDATION_EXCEPTION,
                    "case {case:?}: expected the code {VALIDATION_EXCEPTION:?}, got {:?}",
                    refused.code
                );
                refused.message
            });
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// An authentication refusal is none of this service's wording.
    #[test]
    fn an_authentication_refusal_keeps_the_frameworks_wording() {
        let actual = refused(&Refusal::Unauthenticated);
        assert!(
            actual.is_none(),
            "expected an authentication refusal to be left alone, got {actual:?}"
        );
    }
}
