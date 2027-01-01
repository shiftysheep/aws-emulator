// SPDX-License-Identifier: CC0-1.0

//! The ORDER this service lists an enumerated type's admissible values in when a refusal
//! states the set a value was outside of.
//!
//! # The rule
//!
//! A value outside an enumerated type earns the constraint clause the framework writes —
//! `Member must satisfy enum value set: [<values>]` — and that bracketed set is the only
//! machine-readable statement of what the member admits, so a caller reads the permitted
//! values out of it. The front door in front of this service lists them in an order of its
//! own, which is NOT the order the model declares its members in, and a listing is a fact
//! about the TYPE rather than about the member, the operation or the request that carried the
//! value: every member targeting one enumerated type is stated alike.
//!
//! So the order is held here, as one row per enumerated type this service publishes an order
//! for, and applied to every violation of that type through the shared entry point for exactly
//! that ([`::service_common::validation_message::in_stated_enum_order`], driven for both of
//! this service's refusal paths by [`super::list_element_clauses`]). Nothing else about the
//! refusal is this module's: the clause, the member path, the quoted value, the requirement's
//! wording, the error code and the status stay where they already are, so only which value
//! comes first can differ. A type with no row here keeps the order the model declares.
//!
//! # Which types are here
//!
//! The ones whose listing this service's recorded refusals show. `webIdentityTokenSubjectModeType`
//! — the type `GetWebIdentityToken`'s `SubjectMode` targets
//! (`smithy_query(query="shape",shape="webIdentityTokenSubjectModeType",model_path="services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/smithy-model/com-amazonaws-sts-awssecuritytokenservicev20110615.json")`
//! declares `AWSIdentity`, `OriginIdentity`) — is listed the other way round, the origin
//! identity first. Every other enumerated type of this model keeps its declared order until a
//! refusal of it shows otherwise.

/// Every enumerated type this service lists in an order of its own: the values as the MODEL
/// declares them, and the values in the order this service STATES them.
///
/// The two halves of a row are matched as sets by the shared reader, so the model half may be
/// written in any order and a row is found for a member targeting that type wherever it is
/// carried.
pub(super) const STATED_ENUM_VALUE_SETS: &::service_common::validation_message::StatedEnumValueSets<
    'static,
> = &[(
    // `webIdentityTokenSubjectModeType`.
    &["AWSIdentity", "OriginIdentity"],
    &["OriginIdentity", "AWSIdentity"],
)];

#[cfg(test)]
mod tests {
    use super::*;
    use ::aws_smithy_schema_server::{Violation, ViolationKind};
    use ::service_common::validation_message::in_stated_enum_order;

    /// RULE: a violation of an enumerated type this service publishes an order for states that
    /// order, and one of any other type keeps the order it reached the clause in.
    ///
    /// The rows span what the rule generalises over: the published type presented in either
    /// order (a row is matched as a SET, so the schema's own presentation does not decide), an
    /// enumerated type with no row, and a violation that is no enum violation at all.
    #[test]
    fn a_published_value_set_is_listed_in_this_services_order() {
        let subject_mode = ["AWSIdentity", "OriginIdentity"];
        let stated = ["OriginIdentity", "AWSIdentity"];
        // (case, the values as they reach the clause, the values the clause must state)
        let rows: [(&str, &[&str], &[&str]); 3] = [
            (
                "the published type as the model declares it",
                &subject_mode,
                &stated,
            ),
            (
                "the published type presented the other way round",
                &stated,
                &stated,
            ),
            (
                "an enumerated type this service publishes no order for",
                &["Public", "Private"],
                &["Public", "Private"],
            ),
        ];

        for (case, declared, expected) in rows {
            let violation = Violation {
                path: "subjectMode".to_string(),
                kind: ViolationKind::EnumValue(
                    declared.iter().map(|value| (*value).to_string()).collect(),
                ),
                value: Some("CallerIdentity".to_string()),
                sensitive: false,
            };
            let listed = in_stated_enum_order(&violation, STATED_ENUM_VALUE_SETS);
            let ViolationKind::EnumValue(values) = listed.kind else {
                panic!("case {case:?}: expected an enum violation to stay one");
            };
            let expected: Vec<String> = expected.iter().map(|value| (*value).to_string()).collect();
            assert_eq!(
                values, expected,
                "case {case:?}: expected the set stated as {expected:?}, got {values:?}"
            );
        }

        // A violation that is not about an enumerated type is handed back untouched.
        let pattern = Violation {
            path: "roleArn".to_string(),
            kind: ViolationKind::Pattern("^a+$".to_string()),
            value: Some("b".to_string()),
            sensitive: false,
        };
        let listed = in_stated_enum_order(&pattern, STATED_ENUM_VALUE_SETS);
        assert_eq!(
            listed, pattern,
            "case \"a violation of another constraint class\": expected it untouched, got {listed:?}"
        );
    }
}
