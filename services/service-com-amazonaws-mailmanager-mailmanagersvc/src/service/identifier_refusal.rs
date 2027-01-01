// SPDX-License-Identifier: CC0-1.0

//! How this service words a request it refuses BEFORE any handler runs.
//!
//! Three classes of value are refused by the framework's own deserialize-and-validate walk —
//! which words every service's refusal alike (`1 validation error detected: Value '…' at '…'
//! failed to satisfy constraint: …`) in an envelope whose only members are `__type` and a
//! lowercase `message` — where this service's recorded wire answers its OWN
//! `ValidationException`, whose `Message` carries a sentence of its own:
//!
//! * a request that does not identify the JOB the operation acts on — an archive export's
//!   `ExportId`, an archive search's `SearchId`, an address-list import job's `JobId`
//!   ([`super::job_identifier`]): `Invalid ` followed by the member's name as the model spells
//!   it ([`crate::state::invalid_identifier_message`]) for a value this service will not take,
//!   and [`crate::state::NO_RESOURCE_IDENTIFIER`] when the request carries no value at all;
//! * a request naming an ADD ON resource by a value that is not a well-formed id for it
//!   ([`crate::state::INVALID_RESOURCE_ID`]): this surface reads the id itself, for every value
//!   the member's modelled MAXIMUM length admits, so a value that is no id but is within that
//!   length is answered with that sentence rather than with the counted report;
//! * a rule set whose action names a role that is not an IAM role ARN
//!   ([`crate::state::rule_action_role`]): the role is likewise read itself, for every value the
//!   member's modelled `@pattern` admits, and the sentence names the value it will not take as a
//!   role. The handler states the same refusal for a value the walk admitted, so the two halves of
//!   one rule answer alike.
//!
//! WHICH of a member's modelled constraints the request-validation layer refuses a value on, and
//! which values this service's own reading answers for, is a property of the MEMBER: a value that
//! layer refuses travels in the counted report, naming every constraint that value broke, and only
//! a value it admits reaches the reading above and the sentence that reading words. The two
//! carve-outs named there are what the recordings of these members show, so every other violation
//! of them — an add-on id past its maximum length, a role outside the expression its member
//! declares — is stated as [`super::constraint_refusal`] states every other constraint refusal.
//!
//! The handlers already state the first of each pair for a value that reaches them; this seam
//! is the other half, for a value the framework refuses first.
//!
//! Every OTHER value outside a modelled constraint keeps the counted report that layer travels
//! in, worded as [`super::constraint_refusal`] words it — this service names the position and the
//! requirement, and never the value the request carried.
//!
//! Two things are needed to say that, and both are reached through the workspace's own
//! plumbing rather than inlined here:
//!
//! * the WORDS, chosen at the framework's refusal seam
//!   ([`smithy_server_runtime::Service::override_refusal`], which is handed the violations
//!   alone) from the violation and the operation being served
//!   (`service_common::restated_refusal::served_operation`), and recorded for this request
//!   with `note_refusal`; and
//! * the ENVELOPE, which only the rendered response can state: the text moves from the
//!   framework's synthetic `message` member into the `Message` the model declares, through
//!   `service_common::error_detail_member::with_restated_detail_member`, called by
//!   `service_common::restated_refusal::RestatedRefusalOperation` — the wrapper this service
//!   serves its routable requests through.
//!
//! Only a failure body whose `__type` names the one shape this rule owns is rewritten, and
//! only when words were noted for that request, so every other answer of every other
//! operation is returned byte for byte as the renderer wrote it.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema_server::{constraints, constraints::Violation, ViolationKind};
use ::smithy_server_runtime::{Refusal, Refused};

/// The wire error code of the shape this refusal travels as, as its model declares it
/// (`smithy_query(query="shape",shape="ValidationException")`:
/// `com.amazonaws.mailmanager#ValidationException`, `@error client`, `@httpError 400`).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The error shapes whose rendered body this rule rewrites: the one class it words.
const RESTATED_SHAPES: [&str; 1] = [VALIDATION_EXCEPTION];

/// The member the framework's own pre-handler renderer writes a failure's text in.
const FRAMEWORK_DETAIL_MEMBER: &str = "message";

/// The member this service's model declares that text in
/// (`ValidationException$Message`), and so the one its wire carries.
const MODELLED_DETAIL_MEMBER: &str = "Message";

/// How this service words `refusal`, when it is one of the classes this service states in its
/// own envelope: the code the shape renders under and the sentence the condition carries, noted
/// for the response that follows.
///
/// Which member each operation addresses its job by is [`super::job_identifier`]'s to state,
/// and which members name an Add On resource or a rule action's role is stated beside it.
///
/// `None` for every other refusal — one of another member, of an operation that takes none of
/// these, or raised before any operation was served (the authentication refusal, where
/// `served_operation` names none) — which keeps the framework's own wording.
pub(super) fn restated(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    if let Some(operation) = ::service_common::restated_refusal::served_operation() {
        if let Some(message) = job_identifier_message(&operation, violations)
            .or_else(|| addon_resource_id_message(&operation, violations))
            .or_else(|| role_arn_message(&operation, violations))
        {
            // Recorded for the response the framework is about to render, which is where the
            // envelope this service answers these three classes in can be stated.
            ::service_common::restated_refusal::note_refusal(&message);
            return Some(Refused {
                code: VALIDATION_EXCEPTION.to_string(),
                message,
            });
        }
    }
    // Every other value outside a modelled constraint keeps the counted report — and the member
    // the framework writes it in, so nothing is noted — but states its clauses the way this
    // service states them ([`super::constraint_refusal`]).
    super::constraint_refusal::restated(refusal)
}

/// The sentence a refusal of the member `operation` addresses its JOB by carries, or `None`
/// when the operation addresses no job or no violation names that member.
fn job_identifier_message(operation: &str, violations: &[Violation]) -> Option<String> {
    let member = super::job_identifier::member_of(operation)?;
    // A violation names the member in the lowerCamel path spelling both the deserializer and
    // the constraint walk build (`constraints::path`), so the model's own spelling of the
    // member is converted to it rather than compared as written.
    let path = constraints::path::member(member);
    let violation = violations
        .iter()
        .find(|violation| violation.path == path)?;
    Some(match violation.kind {
        // The request carried no value for the member at all: a different statement from a
        // value this service will not take.
        ViolationKind::MissingRequiredMember => crate::state::NO_RESOURCE_IDENTIFIER.to_string(),
        _ => crate::state::invalid_identifier_message(member),
    })
}

/// The sentence a refusal of the member `operation` names an ADD ON resource by carries, or
/// `None` when the operation names none or no violation names that member.
///
/// A request that carries no value for the member at all is left to the framework: what this
/// sentence states is that the value it was handed is not an id, which is not what an absent
/// member failed.
///
/// So is a value LONGER than the member admits: the request-validation layer refuses that one
/// before this surface reads it, in the counted report naming every constraint the value broke —
/// the maximum and the expression an id is written with — which is the refusal the recordings of
/// such a value show ([`super::constraint_refusal`] words it). Every value within that maximum is
/// this reading's to answer.
fn addon_resource_id_message(operation: &str, violations: &[Violation]) -> Option<String> {
    let member = super::job_identifier::addon_resource_member_of(operation)?;
    let path = constraints::path::member(member);
    let stated = || violations.iter().filter(|violation| violation.path == path);
    if stated().any(|violation| matches!(violation.kind, ViolationKind::MaxLength(_))) {
        return None;
    }
    stated()
        .find(|violation| !matches!(violation.kind, ViolationKind::MissingRequiredMember))
        .map(|_| crate::state::INVALID_RESOURCE_ID.to_string())
}

/// The sentence a refusal of the ROLE a rule action assumes carries, or `None` when
/// `operation` carries no rule and no violation names a role.
///
/// The member sits inside the rule tree, so the violation is found by the LAST segment of its
/// path — the member the walk ended at — rather than by a whole path, of which there is one
/// per rule, per action and per action variant.
///
/// A value LONGER than the member admits is refused as a value the service's resource-ARN
/// reader cannot read at all ([`crate::state::INVALID_RESOURCE_ARN`]), which states nothing of
/// it; a value outside the EXPRESSION the member declares is refused by the request-validation
/// layer instead, in the counted report quoting that expression
/// ([`super::constraint_refusal`]), which is the refusal the recordings of such a value show.
/// Every other value is read exactly as the handler reads one the walk admitted
/// (`crate::state::rule_action_role::role_arn_refusal`), under the sentence the ACTION it sits
/// in words such a refusal with — which is read off the path segment ahead of the member, the
/// `RuleAction` variant the walk descended through.
fn role_arn_message(operation: &str, violations: &[Violation]) -> Option<String> {
    if !super::job_identifier::carries_rule_actions(operation) {
        return None;
    }
    let member = constraints::path::member(crate::state::rule_action_role::ROLE_ARN_MEMBER);
    let violation = violations.iter().find(|violation| {
        violation.path.split('.').next_back() == Some(member.as_str())
    })?;
    if matches!(violation.kind, ViolationKind::MaxLength(_)) {
        return Some(crate::state::INVALID_RESOURCE_ARN.to_string());
    }
    if matches!(violation.kind, ViolationKind::Pattern(_)) {
        return None;
    }
    let submitted = violation.value.as_deref()?;
    // The segment ahead of the member names the action variant; a path that carries none
    // states the service's general sentence, which is what every action but one words.
    let action_member = violation
        .path
        .rsplit('.')
        .nth(1)
        .filter(|segment| {
            *segment
                == constraints::path::member(
                    crate::state::rule_action_role::PUBLISH_TO_SNS_MEMBER,
                )
        })
        .map_or("", |_| crate::state::rule_action_role::PUBLISH_TO_SNS_MEMBER);
    Some(
        crate::state::rule_action_role::role_arn_refusal(submitted)
            .unwrap_or(crate::state::rule_action_role::RoleArnRefusal::NotAnArn)
            .message(action_member, submitted),
    )
}

/// How this service answers one served request: the response as the framework rendered it,
/// with a refusal this service worded ([`restated`]) moved into the body member its model
/// declares the text in.
///
/// Nothing else is touched: a response for which no words were noted — every success, and
/// every failure this rule does not word — is returned exactly as it was rendered.
pub(super) fn restate(
    _req: &RtRequest,
    resp: RtResponse,
    noted: Option<String>,
) -> RtResponse {
    match noted {
        Some(words) => ::service_common::error_detail_member::with_restated_detail_member(
            resp,
            &RESTATED_SHAPES,
            FRAMEWORK_DETAIL_MEMBER,
            MODELLED_DETAIL_MEMBER,
            &words,
        ),
        None => resp,
    }
}
