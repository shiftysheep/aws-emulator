// SPDX-License-Identifier: CC0-1.0

//! The not-applicable DECISIONS a project declares on a control or on one of its
//! requirements, and the effective status those decisions combine into.
//!
//! A decision "applies only to the specified project and framework version"
//! (`smithy_query(query="doc",shape="PutControlStatusOverride")`), so it is held under the
//! PROJECT it was declared for, keyed by the framework version and the control it is about:
//! two projects of one environment decide the same control independently, and a deleted
//! project takes its decisions with it.
//!
//! One control carries at most one decision of its own plus at most one per requirement, and
//! "if a decision already exists, the new justification replaces it"
//! (`PutControlStatusOverrideInput$type`), so a redeclaration rewrites the record in place
//! rather than appending a second one. The store is therefore bounded by the controls and the
//! requirements the framework version already holds, which are bounded themselves.

use std::collections::BTreeMap;

use crate::ops::types::{Requirement, RequirementStatus, StatusOverride};

/// The decision that EXCLUDES the control or requirement from the project's outcome.
///
/// `StatusOverrideType$NOT_APPLICABLE` (`smithy_query(query="shape",shape="StatusOverrideType")`):
/// "Excludes the control or requirement from the project's outcome. Requires a justification."
pub const TYPE_NOT_APPLICABLE: &str = "NOT_APPLICABLE";

/// The decision that REMOVES whatever decision is currently declared.
///
/// `StatusOverrideType$NONE`: "Removes the current decision on the specified control or
/// requirement", so it is the absence of a decision rather than a decision this store holds.
pub const TYPE_NONE: &str = "NONE";

/// The effective compliance status of a control no finished assessment has produced an outcome
/// for.
///
/// `ComplianceStatus$NOT_ASSESSED` (`GetControlStatusOutput$status`): "The most recent
/// assessment hasn't finished, ended in an error, or found no outcome for any applicable
/// requirement."
pub const STATUS_NOT_ASSESSED: &str = "NOT_ASSESSED";

/// The effective compliance status of a control that does not apply to the project at all.
///
/// `GetControlStatusOutput$status`: "NOT_APPLICABLE – The control, or every one of its
/// requirements, is not applicable to the project."
pub const STATUS_NOT_APPLICABLE: &str = "NOT_APPLICABLE";

/// The effective outcome of a requirement that does not apply to the project.
///
/// `RequirementStatus$status`: "The outcome is `not_applicable` when the requirement or its
/// control is declared not applicable."
pub const REQUIREMENT_NOT_APPLICABLE: &str = "not_applicable";

/// The effective outcome of a requirement no assessment has produced an outcome for.
///
/// `RequirementStatus$status`: "It's `unable_to_assess` when no assessment produced an outcome
/// for the requirement."
pub const REQUIREMENT_UNABLE_TO_ASSESS: &str = "unable_to_assess";

/// The length a justification is held to
/// (`smithy_query(query="shape",shape="Justification")`: `@length` min 1, max 1024), named here
/// because the refusal of a declaration that carries no usable justification states the same
/// bound.
pub const JUSTIFICATION_LENGTH: (usize, usize) = (1, 1024);

/// One decision as this store holds it: the reason it was declared for, who declared it and
/// when.
///
/// Only `NOT_APPLICABLE` is ever held — [`TYPE_NONE`] removes the record instead of storing one
/// — so the type is not a member here; every reader reports it as [`TYPE_NOT_APPLICABLE`].
#[derive(Debug, Clone)]
pub struct Decision {
    /// "The justification supplied with the decision" (`StatusOverride$justification`), as the
    /// declaration supplied it.
    pub justification: String,
    /// "The principal who declared the decision" (`StatusOverride$declaredBy`).
    pub declared_by: String,
    /// "The time when the decision was declared. AWS Assurance sets this value and updates it
    /// each time you declare the decision again" (`StatusOverride$declaredAt`).
    pub declared_at: ::aws_smithy_types::DateTime,
}

impl Decision {
    /// The decision as every reader reports it.
    pub fn reported(&self) -> StatusOverride {
        StatusOverride {
            r#type: TYPE_NOT_APPLICABLE.to_string(),
            justification: self.justification.clone(),
            declared_by: self.declared_by.clone(),
            declared_at: self.declared_at,
        }
    }
}

/// Every decision one project holds about one control of one framework version.
///
/// The control's own decision and its requirements' are held apart because they are declared,
/// reported and removed apart: "If you remove the decision on a control, the decisions on its
/// individual requirements stay in place" (`PutControlStatusOverrideInput$type`).
#[derive(Debug, Clone, Default)]
pub struct ControlDecisions {
    /// The decision declared on the control itself, absent when none is.
    pub control: Option<Decision>,
    /// The decision declared on each requirement of the control, keyed by `requirementId`.
    pub requirements: BTreeMap<String, Decision>,
}

impl ControlDecisions {
    /// Whether no decision is declared on the control or on any of its requirements, so the
    /// record holds nothing and the project need not keep it.
    pub fn holds_nothing(&self) -> bool {
        self.control.is_none() && self.requirements.is_empty()
    }
}

/// What a project holds one control's decisions under: the framework name, its version and the
/// control's own identifier — the identity every control operation names one by.
pub type ControlKey = (String, String, String);

/// That key, from the members a request carries.
pub fn control_key(framework: &str, version: &str, control_id: &str) -> ControlKey {
    (
        framework.to_string(),
        version.to_string(),
        control_id.to_string(),
    )
}

/// The effective status of one control in one project, as `GetControlStatus` reports it.
#[derive(Debug, Clone)]
pub struct ControlStatus {
    /// `GetControlStatusOutput$status`.
    pub status: String,
    /// "The number of the control's requirements that apply to the project"
    /// (`GetControlStatusOutput$applicableRequirementCount`).
    pub applicable_requirement_count: i32,
    /// "The number of the control's requirements whose status is not_applicable"
    /// (`GetControlStatusOutput$excludedRequirementCount`).
    pub excluded_requirement_count: i32,
    /// "The effective status of each of the control's requirements, including requirements
    /// that are not applicable" (`GetControlStatusOutput$requirementStatuses`).
    pub requirement_statuses: Vec<RequirementStatus>,
    /// "The decision declared on the control itself"
    /// (`GetControlStatusOutput$statusOverride`).
    pub status_override: Option<StatusOverride>,
}

/// The effective status the decisions `decisions` holds give the control whose requirements are
/// `requirements`.
///
/// The status "combines the most recent assessment of the control with the not-applicable
/// decisions that you declare" (`smithy_query(query="doc",shape="GetControlStatus")`), and a
/// control no assessment has produced an outcome for contributes nothing to it: every
/// requirement that still applies is `unable_to_assess` and the control is
/// [`STATUS_NOT_ASSESSED`], while a control declared not applicable — or one every requirement
/// of which is — is [`STATUS_NOT_APPLICABLE`].
pub fn control_status(
    requirements: &[Requirement],
    decisions: Option<&ControlDecisions>,
) -> ControlStatus {
    let control_decision = decisions.and_then(|held| held.control.as_ref());
    let excluded_by_control = control_decision.is_some();

    let requirement_statuses: Vec<RequirementStatus> = requirements
        .iter()
        .map(|requirement| {
            // The decision declared DIRECTLY on this requirement, which is the only one it
            // reports: `RequirementStatus$statusOverride` is "Absent when no decision is
            // declared on the requirement, including when the requirement is not applicable
            // only because its control is declared not applicable".
            let declared = decisions.and_then(|held| held.requirements.get(&requirement.id));
            let excluded = excluded_by_control || declared.is_some();
            RequirementStatus {
                requirement_id: requirement.id.clone(),
                description: requirement.description.clone(),
                status: if excluded {
                    REQUIREMENT_NOT_APPLICABLE.to_string()
                } else {
                    REQUIREMENT_UNABLE_TO_ASSESS.to_string()
                },
                status_override: declared.map(Decision::reported),
                // The explanation and the remediation task both come from an assessment, and
                // no assessment of this control has produced either.
                rationale: None,
                task_id: None,
            }
        })
        .collect();

    let excluded = requirement_statuses
        .iter()
        .filter(|status| status.status == REQUIREMENT_NOT_APPLICABLE)
        .count();
    let applicable = requirement_statuses.len().saturating_sub(excluded);
    // A control is not applicable when it is declared so, or when it has requirements and every
    // one of them is excluded; a control with no requirements at all has none excluded, so a
    // decision on the control itself is the only thing that can exclude it.
    let status = if excluded_by_control || (!requirement_statuses.is_empty() && applicable == 0) {
        STATUS_NOT_APPLICABLE
    } else {
        STATUS_NOT_ASSESSED
    };

    ControlStatus {
        status: status.to_string(),
        applicable_requirement_count: i32::try_from(applicable).unwrap_or(i32::MAX),
        excluded_requirement_count: i32::try_from(excluded).unwrap_or(i32::MAX),
        requirement_statuses,
        status_override: control_decision.map(Decision::reported),
    }
}

/// Whether `justification` is a reason at all, rather than whitespace standing in for one.
///
/// `PutControlStatusOverrideInput$justification`: it "must contain 1–1,024 characters that
/// aren't all whitespace". The declared length is applied to the request before a handler runs,
/// so what is left to judge is whether anything but whitespace is in it.
pub fn justification_is_blank(justification: &str) -> bool {
    justification.trim().is_empty()
}

/// How this service states that a decision excluding a control or requirement was declared
/// without a usable reason for it.
///
/// One sentence answers the whole requirement, so it is stated the same way whether the
/// declaration carried no justification at all or one that is nothing but whitespace: both break
/// the single rule `PutControlStatusOverrideInput$justification` states for this decision
/// ("Required when type is NOT_APPLICABLE, and must contain 1–1,024 characters that aren't all
/// whitespace"). The decision the rule belongs to is [`TYPE_NOT_APPLICABLE`] and the bound is
/// [`JUSTIFICATION_LENGTH`], the member's modelled `@length` — every part of the sentence is
/// fixed text, so nothing of the request is echoed back, which matters because the member is
/// `@sensitive`.
pub fn justification_required_message() -> String {
    let (min, max) = JUSTIFICATION_LENGTH;
    format!(
        "A {TYPE_NOT_APPLICABLE} override requires a justification of {min} to {max} characters"
    )
}

/// How this service states that a declaration REMOVING a decision carried a reason anyway.
///
/// `PutControlStatusOverrideInput$justification`: "Omit it when type is NONE", because there is
/// no decision left for a reason to belong to. The sentence names the decision the rule belongs
/// to, as the refusals of this member do, and echoes nothing of the request. Its FORM is taken
/// from the refusal above, which is the one this service has an observed answer for; the wording
/// of this half has not been observed, so it is the inference to revisit if one turns up.
pub fn justification_not_allowed_message() -> String {
    format!("A {TYPE_NONE} override must not include a justification")
}

/// How this service states that the requirement a declaration named is not one of the control's.
///
/// `PutControlStatusOverrideInput$requirementId`: "If the requirement doesn't belong to the
/// control, AWS Assurance returns a ValidationException." The sentence names both halves of
/// what the request got wrong — the requirement it named and the control it named it under —
/// each taken from the request.
pub fn requirement_not_in_control_message(requirement_id: &str, control_id: &str) -> String {
    format!("Requirement {requirement_id} does not belong to control {control_id}")
}

/// How this service states that the framework version a request addressed is not enabled in the
/// project it addressed.
///
/// `PutControlStatusOverride`: the decision "applies only to the specified project and framework
/// version, which must be enabled in the project", and `GetControlStatus` states the same
/// precondition — so a call about a version the project does not assess against is refused, and
/// the sentence names the identity the request addressed and the enable that resolves it.
pub fn framework_not_enabled_message(framework: &str, version: &str, project: &str) -> String {
    format!(
        "Framework {framework} version {version} is not enabled in project {project}. Enable it \
         before declaring a decision on its controls."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One requirement of a control, by id.
    fn requirement(id: &str) -> Requirement {
        Requirement {
            id: id.to_string(),
            description: format!("what {id} checks"),
        }
    }

    /// One decision, as a declaration would have stored it.
    fn decision(justification: &str) -> Decision {
        Decision {
            justification: justification.to_string(),
            declared_by: "arn:aws:iam::000000000000:user/emulator".to_string(),
            declared_at: ::aws_smithy_types::DateTime::from_secs(1_700_000_000),
        }
    }

    /// RULE: a control is not applicable when it is declared so or when every requirement it has
    /// is excluded; otherwise no assessment has produced an outcome for it, so it is not
    /// assessed and each requirement that still applies cannot be assessed.
    ///
    /// The rows span what the rule generalises over: how many requirements the control has
    /// (none, one, several), where the decision was declared (the control, one requirement,
    /// every requirement, nowhere) and the counts each combination yields.
    #[test]
    fn the_effective_status_follows_the_decisions_the_project_holds() {
        /// One case: its name, the control's requirements, the decisions the project holds, the
        /// effective status, and the applicable and excluded requirement counts.
        type Case = (
            &'static str,
            Vec<Requirement>,
            ControlDecisions,
            &'static str,
            i32,
            i32,
        );

        let rows: Vec<Case> = vec![
            (
                "no requirements and no decision",
                Vec::new(),
                ControlDecisions::default(),
                STATUS_NOT_ASSESSED,
                0,
                0,
            ),
            (
                "requirements and no decision",
                vec![requirement("REQ-1"), requirement("REQ-2")],
                ControlDecisions::default(),
                STATUS_NOT_ASSESSED,
                2,
                0,
            ),
            (
                "a decision on the control excludes every requirement",
                vec![requirement("REQ-1"), requirement("REQ-2")],
                ControlDecisions {
                    control: Some(decision("outsourced to the processor")),
                    requirements: BTreeMap::new(),
                },
                STATUS_NOT_APPLICABLE,
                0,
                2,
            ),
            (
                "a decision on the control of a control with no requirements",
                Vec::new(),
                ControlDecisions {
                    control: Some(decision("outsourced to the processor")),
                    requirements: BTreeMap::new(),
                },
                STATUS_NOT_APPLICABLE,
                0,
                0,
            ),
            (
                "a decision on one requirement of several",
                vec![requirement("REQ-1"), requirement("REQ-2")],
                ControlDecisions {
                    control: None,
                    requirements: BTreeMap::from([(
                        "REQ-1".to_string(),
                        decision("no card data in scope"),
                    )]),
                },
                STATUS_NOT_ASSESSED,
                1,
                1,
            ),
            (
                "a decision on every requirement",
                vec![requirement("REQ-1")],
                ControlDecisions {
                    control: None,
                    requirements: BTreeMap::from([(
                        "REQ-1".to_string(),
                        decision("no card data in scope"),
                    )]),
                },
                STATUS_NOT_APPLICABLE,
                0,
                1,
            ),
        ];

        for (case, requirements, decisions, status, applicable, excluded) in rows {
            let reported = control_status(&requirements, Some(&decisions));
            assert_eq!(
                reported.status, status,
                "case {case:?}: expected status {status}, got {:?}",
                reported.status
            );
            assert_eq!(
                (
                    reported.applicable_requirement_count,
                    reported.excluded_requirement_count
                ),
                (applicable, excluded),
                "case {case:?}: expected {applicable} applicable and {excluded} excluded, got \
                 {:?} and {:?}",
                reported.applicable_requirement_count,
                reported.excluded_requirement_count
            );
            assert_eq!(
                reported.requirement_statuses.len(),
                requirements.len(),
                "case {case:?}: expected every requirement reported, got {:?}",
                reported.requirement_statuses
            );
        }
    }

    /// RULE: a requirement reports only the decision declared DIRECTLY on it, so a requirement
    /// excluded by its control's decision reports none while still being not applicable.
    #[test]
    fn a_requirement_reports_only_its_own_decision() {
        let requirements = vec![requirement("REQ-1")];
        let by_control = control_status(
            &requirements,
            Some(&ControlDecisions {
                control: Some(decision("outsourced to the processor")),
                requirements: BTreeMap::new(),
            }),
        );
        let reported = &by_control.requirement_statuses[0];
        assert_eq!(
            (reported.status.as_str(), reported.status_override.is_some()),
            (REQUIREMENT_NOT_APPLICABLE, false),
            "case \"excluded by its control\": expected not_applicable with no decision of its \
             own, got {reported:?}"
        );
        assert!(
            by_control.status_override.is_some(),
            "case \"excluded by its control\": expected the control to report its own decision, \
             got {:?}",
            by_control.status_override
        );

        let by_requirement = control_status(
            &requirements,
            Some(&ControlDecisions {
                control: None,
                requirements: BTreeMap::from([(
                    "REQ-1".to_string(),
                    decision("no card data in scope"),
                )]),
            }),
        );
        let reported = &by_requirement.requirement_statuses[0];
        assert_eq!(
            (
                reported.status.as_str(),
                reported
                    .status_override
                    .as_ref()
                    .map(|held| held.justification.as_str())
            ),
            (
                REQUIREMENT_NOT_APPLICABLE,
                Some("no card data in scope")
            ),
            "case \"declared on the requirement\": expected its own decision reported, got \
             {reported:?}"
        );
        assert!(
            by_requirement.status_override.is_none(),
            "case \"declared on the requirement\": expected no decision on the control, got {:?}",
            by_requirement.status_override
        );
    }

    /// RULE: a justification is a reason only when something in it is not whitespace.
    #[test]
    fn a_justification_of_whitespace_alone_is_blank() {
        // (case, the justification, whether it is blank)
        let rows = [
            ("a reason", "outsourced to the processor", false),
            ("one space", " ", true),
            ("spaces and tabs", " \t ", true),
            ("a newline", "\n", true),
            ("a reason padded with spaces", "  not in scope  ", false),
            ("a single character", "x", false),
        ];
        for (case, justification, blank) in rows {
            assert_eq!(
                justification_is_blank(justification),
                blank,
                "case {case:?}: expected blank={blank}, got {:?}",
                justification_is_blank(justification)
            );
        }
    }
}
