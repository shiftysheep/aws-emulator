// SPDX-License-Identifier: CC0-1.0

//! The clause this service states for a value outside a member's modelled FORM.
//!
//! # The rule
//!
//! A constraint refusal of this service states the requirement the value missed and, for most
//! members, quotes the value — `Value '<value>' at '<member path>' failed to satisfy
//! constraint: <requirement>`. One member is refused differently: a value outside the FORM the
//! ARN of a WORKLOAD IDENTITY TEMPLATE is declared in is answered by naming the member and
//! nothing else, `Invalid value at '<member path>'`, with neither the expression the value had
//! to match nor the value that missed it. The requirement there is the shape of the ARN —
//! "the ARN of a template that an organization owns contains the organization ID in place of
//! the account ID" (`smithy_query(query="doc",
//! shape="IssueWorkloadIdentityContextRequest", member="WorkloadIdentityTemplateArn")`), which
//! the model states as a form rather than as one repeated character class
//! ([`super::applied_patterns`] reads the same distinction off that expression) — so the
//! refusal reports that the value is not one, and no part of what it was.
//!
//! # Where it stops
//!
//! At that member and at the `@pattern` class it declares. Every OTHER member of this model
//! states its expression and its value in the standard clause — the ARN character class of a
//! SAML provider, a session name's word class, a scoped session's printable range, a session
//! tag's Unicode categories — and so does every other constraint class of this same member: a
//! length bound names the bound it broke, which is a bound on the form and not the form
//! itself. So the decision is made from the violation: the member path it is about and the
//! class it is of, both of which it carries.
//!
//! Nothing else about the refusal is this module's: the clause's one sentence is the shared
//! one ([`::service_common::validation_message::invalid_value_clause`]), and the envelope, the
//! count, the error code and every other clause stay where they already live
//! ([`super::list_element_clauses`], which asks this).

use aws_smithy_schema_server::constraints::ViolationKind;
use smithy_server_runtime::Violation;

/// The member path whose declared FORM is stated this way, spelled as the validating walk
/// spells it: `IssueWorkloadIdentityContextRequest$WorkloadIdentityTemplateArn`, the one member
/// of this model that targets `workloadIdentityTemplateArnType`
/// (`smithy_query(query="shape", shape="workloadIdentityTemplateArnType")`).
const TEMPLATE_ARN_MEMBER: &str = "workloadIdentityTemplateArn";

/// The clause `violation` earns where this service words one itself, and `None` where the
/// clause is the shared renderer's — which is every violation but a value outside the template
/// ARN's declared form.
pub(crate) fn stated_clause(violation: &Violation) -> Option<String> {
    if !matches!(violation.kind, ViolationKind::Pattern(_)) {
        return None;
    }
    names_the_template_arn(&violation.path)
        .then(|| ::service_common::validation_message::invalid_value_clause(&violation.path))
}

/// Whether `member_path` names the template ARN, read segment by segment so the member is
/// answered for wherever a refusal found it.
fn names_the_template_arn(member_path: &str) -> bool {
    member_path
        .split('.')
        .any(|segment| segment == TEMPLATE_ARN_MEMBER)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A violation of `kind` about `path`, as the walk reports one over `value`.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// RULE: a value outside the template ARN's declared form earns the clause naming the
    /// member alone, whatever the value was; every other member and every other constraint
    /// class of that member keeps the shared renderer's clause.
    ///
    /// The rows span what the rule generalises over: which member the violation is about,
    /// which class it is of, and what the value was (another resource's ARN, a value that is no
    /// ARN at all, one too short for the member's bound).
    #[test]
    fn only_a_value_outside_the_template_arns_form_earns_the_member_named_clause() {
        let form = ViolationKind::Pattern(
            r"^arn:[^:]+:iam::(\d{12}|o-[a-z0-9]{10,32}):workload-identity-template/[\w+=,.@/-]+$"
                .to_string(),
        );
        // (case, the violation, the clause it earns)
        let rows: Vec<(&str, Violation, Option<String>)> = vec![
            (
                "the ARN of another resource of the same service",
                violation(
                    "workloadIdentityTemplateArn",
                    form.clone(),
                    Some("arn:aws:iam::000000000000:role/builders"),
                ),
                Some("Invalid value at 'workloadIdentityTemplateArn'".to_string()),
            ),
            (
                "a value that is no ARN at all",
                violation("workloadIdentityTemplateArn", form.clone(), Some("builders")),
                Some("Invalid value at 'workloadIdentityTemplateArn'".to_string()),
            ),
            (
                "the same member under its length floor, a bound on the form",
                violation(
                    "workloadIdentityTemplateArn",
                    ViolationKind::MinLength(20),
                    Some("arn:aws:iam"),
                ),
                None,
            ),
            (
                "another member's expression, which states its characters outright",
                violation(
                    "roleSessionName",
                    ViolationKind::Pattern(r"[\w+=,.@-]*".to_string()),
                    Some("hop one"),
                ),
                None,
            ),
            (
                "a list element's expression of another operation",
                violation(
                    "policyArns.1.member.arn",
                    ViolationKind::Pattern(r"[\u0009-\u00FF]+".to_string()),
                    Some("arn:aws:iam::000000000000:policy/p"),
                ),
                None,
            ),
        ];

        for (case, violation, expected) in rows {
            let stated = stated_clause(&violation);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected the clause {expected:?}, got {stated:?}"
            );
        }
    }
}
