// SPDX-License-Identifier: CC0-1.0

//! The modelled `@pattern` of a prose member, held to where the request boundary cannot
//! apply it.
//!
//! The boundary validator compiles each member's `@pattern` with the `regex` crate, which
//! has no look-around, and an expression it cannot compile is treated there as satisfied —
//! so a member whose pattern forbids a fragment with `(?!…)` reaches the handler unchecked.
//! The requirement still stands, so the handler that stores such a value holds it to the
//! expression, the way every handler of this crate restates an enum's value set.
//!
//! The CHECK is not written here: `service_common::unapplied_patterns` is the tree's home
//! for it, and it evaluates the MODEL'S OWN expression text with a look-around-capable
//! engine under its own budget, so nothing in this crate can drift from what the model
//! spells. This module only names the expression each member carries and the sentence a
//! refusal states.

/// `PutAgentRecommendationFeedbackRequest$comments`: "optional comments providing
/// additional context about the feedback" (`smithy_query(query="operation",
/// operation="PutAgentRecommendationFeedback")`), which admits every character outside the
/// Unicode `Other` category plus the two line breaks, and no `${name:` variable reference.
///
/// The expression AS THE MODEL WRITES IT, which is what the check evaluates.
pub const COMMENTS_PATTERN: &str = r"^(?:(?!\$\{[a-zA-Z]+:)[\P{C}\r\n])+$";

/// The constraint sentence a member-constraint refusal states for a value outside its
/// member's `@pattern`: the expression the model declares, with the value WITHHELD — the
/// requirement is the pattern, and the members that carry one of these patterns are
/// `@sensitive`.
pub fn pattern_constraint(pattern: &str) -> String {
    format!("Member must satisfy regular expression pattern: {pattern}")
}

/// Whether `comments` is a value [`COMMENTS_PATTERN`] admits.
pub fn comments_admitted(comments: &str) -> bool {
    service_common::unapplied_patterns::modelled_pattern_admits(COMMENTS_PATTERN, comments)
}

/// `CreateAgentContextRequest$title` / `UpdateAgentContextRequest$title` and the other
/// SINGLE-LINE prose members of the agent plane (`smithy_query(query="operation",
/// operation="CreateAgentContext")`): every character outside the Unicode `Other` category,
/// and no `${name:` variable reference. The expression AS THE MODEL WRITES IT.
pub const SINGLE_LINE_PROSE_PATTERN: &str = r"^(?:(?!\$\{[a-zA-Z]+:)[\P{C}])+$";

/// The `@pattern` of the prose members of a context's content (`ContextContent$…`,
/// `smithy_query(query="shape", shape="ContextContent")`): the same, with the two line breaks
/// also admitted and the empty value admitted. The expression AS THE MODEL WRITES IT.
pub const CONTEXT_PROSE_PATTERN: &str = r"^(?:(?!\$\{[a-zA-Z]+:)[\P{C}\r\n])*$";

/// The members a finding about one of these values names, as `ValidationExceptionField$Name`
/// and this service's member-constraint sentence name a top-level member: the member the
/// request carried the value in, spelled as the model declares it. Shared by every agent
/// write surface that carries one, so two of them cannot name one member differently.
pub const TITLE_MEMBER: &str = "title";
/// See [`TITLE_MEMBER`].
pub const DESCRIPTION_MEMBER: &str = "description";
/// See [`TITLE_MEMBER`].
pub const DISPLAY_NAME_MEMBER: &str = "displayName";
/// See [`TITLE_MEMBER`].
pub const BUSINESS_OVERVIEW_MEMBER: &str = "businessOverview";

/// The prose members of a context's content, each paired with the path
/// `ValidationExceptionField$Name` reports it under — the input member the value arrived in
/// and then the member of `ContextContent` that carried it. In the order the model declares
/// them, so a request that breaks the rule in more than one place is reported in the order a
/// walk of the request would find them.
const CONTEXT_PROSE_MEMBERS: [&str; 4] = [
    "content.applicationOverview",
    "content.industry",
    "content.architectureOverview",
    "content.additionalContext",
];

/// The TAG members of a context's content, which carry the same two expressions
/// (`ContextResourceTag$key` the single-line one, `$value` the one that also admits the empty
/// value): the path a finding about one names is the member the list arrived in, the POSITION
/// the element was sent at (counted from one), the collection step the walk takes into an
/// element, and then the member of the element that carried the value — the form every
/// per-member finding of this service's agent plane takes.
const CONTEXT_RESOURCE_TAGS_MEMBER: &str = "content.resourceTags";

/// The FREE-TEXT list members of a context's content, whose elements carry the expression
/// that admits every character outside the Unicode `Other` category
/// (`ContextAwsServiceList` / `ContextResourceTypeList`, `smithy_query(query="shape",
/// shape="ContextContent")`), each paired with the path a finding about one of its elements
/// names: the member the list arrived in, and nothing below it — an element has no member of
/// its own to name, so a value the list carried that its elements' expression does not admit
/// is reported against the list member the caller sent, exactly as the boundary reports one
/// ([`crate::service::INVALID_VALUE_FIELD_DIAGNOSTIC`]).
const CONTEXT_FREE_TEXT_LISTS: [&str; 2] = ["content.awsServices", "content.resourceTypes"];

/// The expression the elements of those lists carry: every character outside the Unicode
/// `Other` category, at least one of them. The expression AS THE MODEL WRITES IT.
pub const CONTEXT_FREE_TEXT_ELEMENT_PATTERN: &str = r"^[\P{C}]+$";

/// The `(member, diagnostic)` findings a context write reports for the prose members whose
/// `@pattern` the request boundary could not apply, in the order the model declares them, or
/// an empty list when every value the request carried is one its member's own expression
/// admits.
///
/// WHY A HANDLER MEASURES THIS: the boundary validator compiles each member's `@pattern` with
/// an engine that has no look-around and treats an expression it cannot compile as satisfied,
/// so these members reach the handler unchecked (see this module's own docs). The requirement
/// still stands, and it is a statement about a FIELD of the request: it is therefore answered
/// before anything the request names is resolved, so a request whose own payload is at fault
/// is never reported as a resource that is not there.
///
/// The diagnostic is the one the boundary states for a value outside its member's `@pattern`
/// ([`crate::service::FORMAT_FIELD_DIAGNOSTIC`]), so a value held to the expression here
/// reads exactly as one the boundary could compile.
pub fn context_prose_findings(
    title: Option<&str>,
    content: Option<&crate::ops::types::ContextContent>,
) -> Vec<(String, String)> {
    let mut findings: Vec<(String, String)> = Vec::new();
    hold(
        &mut findings,
        TITLE_MEMBER.to_string(),
        SINGLE_LINE_PROSE_PATTERN,
        title,
    );
    // The members of `ContextContent`, in the order the model declares them, so a request
    // that breaks the rule in more than one place is reported in the order a walk of the
    // request would find them.
    for (member, elements) in [
        (
            CONTEXT_FREE_TEXT_LISTS[0],
            content.and_then(|content| content.aws_services.as_deref()),
        ),
        (
            CONTEXT_FREE_TEXT_LISTS[1],
            content.and_then(|content| content.resource_types.as_deref()),
        ),
    ] {
        // ONE finding per list however many of its elements carry a value the expression does
        // not admit: the finding names the member that carried them.
        let unadmitted = elements.unwrap_or_default().iter().any(|element| {
            !service_common::unapplied_patterns::modelled_pattern_admits(
                CONTEXT_FREE_TEXT_ELEMENT_PATTERN,
                element.as_str(),
            )
        });
        if unadmitted {
            findings.push((
                member.to_string(),
                crate::service::INVALID_VALUE_FIELD_DIAGNOSTIC.to_string(),
            ));
        }
    }
    for (position, tag) in content
        .and_then(|content| content.resource_tags.as_deref())
        .unwrap_or_default()
        .iter()
        .enumerate()
    {
        let position = position + 1;
        hold(
            &mut findings,
            format!("{CONTEXT_RESOURCE_TAGS_MEMBER}.{position}.member.key"),
            SINGLE_LINE_PROSE_PATTERN,
            Some(tag.key.as_str()),
        );
        hold(
            &mut findings,
            format!("{CONTEXT_RESOURCE_TAGS_MEMBER}.{position}.member.value"),
            CONTEXT_PROSE_PATTERN,
            Some(tag.value.as_str()),
        );
    }
    for (member, value) in [
        (
            CONTEXT_PROSE_MEMBERS[0],
            content.and_then(|content| content.application_overview.as_deref()),
        ),
        (
            CONTEXT_PROSE_MEMBERS[1],
            content.and_then(|content| content.industry.as_deref()),
        ),
        (
            CONTEXT_PROSE_MEMBERS[2],
            content.and_then(|content| content.architecture_overview.as_deref()),
        ),
        (
            CONTEXT_PROSE_MEMBERS[3],
            content.and_then(|content| content.additional_context.as_deref()),
        ),
    ] {
        hold(
            &mut findings,
            member.to_string(),
            CONTEXT_PROSE_PATTERN,
            value,
        );
    }
    findings
}

/// Hold one value to the expression its member declares, recording the FORMAT finding for
/// that member when the expression does not admit it.
///
/// A member whose value is absent is held to nothing: these members are all optional, so a
/// value that was not sent broke no rule.
fn hold(
    findings: &mut Vec<(String, String)>,
    member: String,
    pattern: &'static str,
    value: Option<&str>,
) {
    if let Some(value) = value {
        if !service_common::unapplied_patterns::modelled_pattern_admits(pattern, value) {
            findings.push((member, crate::service::FORMAT_FIELD_DIAGNOSTIC.to_string()));
        }
    }
}

/// The modelled `ValidationException` a context write answers for those findings, or `None`
/// when there are none: the refusal stated as one DIAGNOSTIC per offending member
/// ([`super::field_diagnostics_exception`]), which is the envelope this surface's recorded
/// refusal of a member's format carries.
pub fn context_prose_exception(
    title: Option<&str>,
    content: Option<&crate::ops::types::ContextContent>,
) -> Option<crate::ops::types::ValidationException> {
    let findings = context_prose_findings(title, content);
    (!findings.is_empty()).then(|| super::field_diagnostics_exception(&findings))
}

/// The `@pattern` of the prose members a write of an agent PROFILE carries that admit the
/// empty value (`CreateAgentProfileRequest$description` / `$businessOverview` and their
/// update counterparts): the single-line expression, zero or more times. The expression AS
/// THE MODEL WRITES IT.
pub const OPTIONAL_SINGLE_LINE_PROSE_PATTERN: &str = r"^(?:(?!\$\{[a-zA-Z]+:)[\P{C}])*$";

/// The refusal a write answers for the FIRST of `members` whose value its own expression does
/// not admit, or `None` when every value the request carried is admitted.
///
/// For the surfaces that state the RULE that was broken rather than one diagnostic per member
/// ([`super::member_constraint_exception`], the form `PutAgentRecommendationFeedback` answers
/// for exactly this class): the member that carried the value and the expression the model
/// declares for it, with the value withheld — every member that carries one of these
/// expressions is `@sensitive`.
///
/// Each entry is `(member, the expression the model declares for it, the value as sent)`; the
/// expressions are MODEL CONSTANTS, so a value is held to the requirement the model publishes
/// for that member and to nothing else. Called by the handler BEFORE anything the request
/// names is resolved, for the reason [`context_prose_findings`] gives.
pub fn unadmitted_prose_member(
    members: &[(&str, &'static str, Option<&str>)],
) -> Option<crate::ops::types::ValidationException> {
    members.iter().find_map(|(member, pattern, value)| {
        let value = (*value)?;
        (!service_common::unapplied_patterns::modelled_pattern_admits(pattern, value)).then(|| {
            super::member_constraint_exception(member, &pattern_constraint(pattern))
        })
    })
}
