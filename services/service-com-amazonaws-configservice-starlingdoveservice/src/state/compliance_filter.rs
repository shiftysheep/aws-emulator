// SPDX-License-Identifier: CC0-1.0

//! Which `ComplianceType` values an operation ALLOWS, and the one sentence Config
//! refuses a value outside that set with.
//!
//! `ComplianceType` publishes four values, and no operation that takes one accepts all
//! four: what an operation allows is the set of verdicts the data type it reads or writes
//! CARRIES, minus `INSUFFICIENT_DATA` where that value is Config's own derivation rather
//! than one a caller may name. A compliance SUMMARY reports the `Compliance` data type,
//! for which "Config supports only COMPLIANT, NON_COMPLIANT, and INSUFFICIENT_DATA
//! values. Config does not support the NOT_APPLICABLE value for the Compliance data type"
//! (`smithy_query(query="doc", shape="Compliance", member="ComplianceType")`), so its
//! filter admits [`SUMMARY_FILTERABLE_COMPLIANCE_TYPES`]; an evaluation-RESULTS read
//! reports the per-resource verdicts, which include `NOT_APPLICABLE`, so its filter admits
//! [`FILTERABLE_COMPLIANCE_TYPES`]. Either way `INSUFFICIENT_DATA` is out: "INSUFFICIENT_DATA
//! is a valid ComplianceType that is returned when an Config rule cannot be evaluated.
//! However, INSUFFICIENT_DATA cannot be used as a ComplianceType for filtering results"
//! (`GetComplianceDetailsByResourceRequest$ComplianceTypes`).
//!
//! A value outside the set an operation allows is refused with ONE sentence
//! ([`compliance_type_not_allowed_message`]), whose only variable part is that operation's
//! own allowed list.

use super::{
    COMPLIANCE_TYPE_COMPLIANT, COMPLIANCE_TYPE_NON_COMPLIANT, COMPLIANCE_TYPE_NOT_APPLICABLE,
};

/// Every `ComplianceType` an evaluation-RESULTS filter may name: the published
/// `ComplianceType` values (`com.amazonaws.configservice#ComplianceType`) MINUS
/// `INSUFFICIENT_DATA`, which the filter members exclude
/// (`GetComplianceDetailsByConfigRuleRequest$ComplianceTypes`: "INSUFFICIENT_DATA is a
/// valid ComplianceType that is returned when an Config rule cannot be evaluated.
/// However, INSUFFICIENT_DATA cannot be used as a ComplianceType for filtering
/// results").
///
/// The values are in the ORDER Config lists them in the refusal of a value outside the
/// set ([`compliance_type_not_allowed_message`]), which is the one place this set is
/// rendered into text.
pub const FILTERABLE_COMPLIANCE_TYPES: [&str; 3] = [
    COMPLIANCE_TYPE_NOT_APPLICABLE,
    COMPLIANCE_TYPE_COMPLIANT,
    COMPLIANCE_TYPE_NON_COMPLIANT,
];

/// Every `ComplianceType` a compliance SUMMARY read's filter may name: what the
/// `Compliance` data type those reads report carries ("Config does not support the
/// NOT_APPLICABLE value for the Compliance data type", `Compliance$ComplianceType`) minus
/// `INSUFFICIENT_DATA`, which no filter may name — so a summary read admits one value
/// fewer than an evaluation-results read does ([`FILTERABLE_COMPLIANCE_TYPES`]).
///
/// Ordered as the refusal lists it, like [`FILTERABLE_COMPLIANCE_TYPES`].
pub const SUMMARY_FILTERABLE_COMPLIANCE_TYPES: [&str; 2] =
    [COMPLIANCE_TYPE_COMPLIANT, COMPLIANCE_TYPE_NON_COMPLIANT];

/// How Config words `InvalidParameterValueException` for a `ComplianceType` the operation
/// does not allow, whichever member carried it.
///
/// FIXED text whose ONE variable part is `allowed` — the values that operation does admit,
/// in the order it lists them — because an allow-list of the operation's own is what the
/// value failed, not the published type: the value the caller sent is not echoed, and no
/// member is named. RECORDED behaviour, answered the same way by the reads that filter by
/// compliance type and by the writes that carry a delivered verdict.
pub fn compliance_type_not_allowed_message(allowed: &[&str]) -> String {
    format!(
        "The provided compliance type is not allowed. The valid values allowed are: [{}]. \
         Provide a valid compliance type.",
        allowed.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The refusal is one frame around the operation's own allowed list, and it quotes
    /// nothing else.
    #[test]
    fn the_refusal_frames_the_operations_allowed_list() {
        // Rows differ along the allowed list the operation carries: the summary reads'
        // two values, the evaluation-results reads' three, and a single-valued list —
        // the frame is the same for all of them.
        let single = [COMPLIANCE_TYPE_COMPLIANT];
        for (case, allowed, expected) in [
            (
                "a summary read",
                SUMMARY_FILTERABLE_COMPLIANCE_TYPES.as_slice(),
                "The provided compliance type is not allowed. The valid values allowed \
                 are: [COMPLIANT, NON_COMPLIANT]. Provide a valid compliance type.",
            ),
            (
                "an evaluation-results read",
                FILTERABLE_COMPLIANCE_TYPES.as_slice(),
                "The provided compliance type is not allowed. The valid values allowed \
                 are: [NOT_APPLICABLE, COMPLIANT, NON_COMPLIANT]. Provide a valid \
                 compliance type.",
            ),
            (
                "one allowed value",
                single.as_slice(),
                "The provided compliance type is not allowed. The valid values allowed \
                 are: [COMPLIANT]. Provide a valid compliance type.",
            ),
        ] {
            let stated = compliance_type_not_allowed_message(allowed);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// Neither allowed set carries the one value no filter may name, and the summary set
    /// is the results set without the verdict the `Compliance` data type cannot carry.
    #[test]
    fn the_allowed_sets_leave_out_what_their_data_types_cannot_carry() {
        for (case, allowed) in [
            ("an evaluation-results read", FILTERABLE_COMPLIANCE_TYPES.as_slice()),
            ("a summary read", SUMMARY_FILTERABLE_COMPLIANCE_TYPES.as_slice()),
        ] {
            assert!(
                !allowed.contains(&super::super::COMPLIANCE_TYPE_INSUFFICIENT_DATA),
                "case {case:?}: no filter may name INSUFFICIENT_DATA, got {allowed:?}"
            );
        }
        assert!(
            !SUMMARY_FILTERABLE_COMPLIANCE_TYPES.contains(&COMPLIANCE_TYPE_NOT_APPLICABLE)
                && FILTERABLE_COMPLIANCE_TYPES.contains(&COMPLIANCE_TYPE_NOT_APPLICABLE),
            "the Compliance data type carries no NOT_APPLICABLE while an evaluation \
             result does, got {SUMMARY_FILTERABLE_COMPLIANCE_TYPES:?} and \
             {FILTERABLE_COMPLIANCE_TYPES:?}"
        );
    }
}
