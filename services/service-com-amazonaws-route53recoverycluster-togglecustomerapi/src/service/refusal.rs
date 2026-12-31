// SPDX-License-Identifier: CC0-1.0

//! How this service words a request the framework refused BEFORE any handler ran — the
//! `override_refusal` seam of [`crate::service::EmulatedService`] — and the ONE place this
//! API's wording for a refused input member is written, whether the boundary or a handler
//! answers it.
//!
//! The framework's own wording for a value outside a declared bound is a constraint report:
//! it quotes the value the request sent, the member path it sat at — in the lowerCamel
//! spelling the constraint walk builds, which is not how a model names a member — and the
//! model's own `@length`/`@range`/`@pattern`/value-set text. Route 53 ARC's cluster API does
//! not state its refusals that way. It answers a short sentence per refused member, carrying
//! only the one token that sentence names and nothing else of the request:
//!
//! * a member documenting an ARN whose value this API cannot READ as a resource ARN — the
//!   member absent, a value carrying characters the member's modelled character set excludes,
//!   a value that is not the six-field `arn:` form, another vendor's ARN or another resource
//!   type's — is refused with the one fixed sentence for a resource ARN that is missing or
//!   invalid ([`MISSING_OR_INVALID_RESOURCE_ARN`]);
//! * a member documenting an ARN whose value IS read and DOES address the resource that
//!   member documents, while not being a well-formed ARN of one (a length outside the
//!   modelled bound, an empty id, a path running on past it), is refused with
//!   `Invalid <Resource> arn`, whose only variable part is WHICH resource that is
//!   ([`super::resource_arn::Kind::resource`]) — so WHAT the request put at the member, not
//!   which constraint it broke, decides which of the two the caller reads ([`arn_message`]);
//! * `MaxResults` outside the range the model declares on it — one fixed sentence that names
//!   the member as the MODEL spells it ([`page_size_outside_range_message`]);
//! * `RoutingControlState` outside the modelled value set — `Unexpected state <token>`
//!   ([`unexpected_state_message`]), whose only variable part is the rejected token, taken
//!   verbatim from the request: the sentence names neither the member path nor the position
//!   of the batch entry the value sat in, nor the value set it is outside of.
//!
//! So those refusals are reworded here, where the service owns the words, rather than left to
//! the generic reporter — and the code stays the `ValidationException` (HTTP 400) the model
//! declares for a validation error on the request.
//!
//! A member this API is not observed to word itself — a `NextToken` outside its pattern or
//! its length bounds — keeps the framework's wording, because nothing observed says this API
//! states that one any differently.
//!
//! The handlers state the same sentences from here, so the boundary's refusal of a member and
//! a handler's refusal of the same member cannot drift apart: [`super::resource_arn`] reads
//! every ARN-bearing member against the resource it documents, and
//! [`super::handler_refusal::routing_control_state`] reads every `RoutingControlState`
//! member.

use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};
use ::smithy_server_runtime::{Refusal, Refused};

use super::resource_arn::{Kind, CONTROL_PANEL, ROUTING_CONTROL, SAFETY_RULE};

/// The modelled error a validation failure on the request is reported as: "There was a
/// validation error on the request", a client error at HTTP 400
/// (`smithy_query(query="operation", operation="GetRoutingControlState", model_path="services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/smithy-model/com-amazonaws-route53recoverycluster-togglecustomerapi.json")`).
/// It is the code the framework would answer anyway; it is named with the message because a
/// client branches on the code, so the two are chosen together.
pub const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The input members of this model that carry an ARN — each named as a violation path spells
/// them (lowerCamel) — and the resource each one's value must be an ARN of.
///
/// Source: the members targeting the `Arn` string shape and the `Arns` list of it
/// (`smithy_query(query="operation", operation="GetRoutingControlState,ListRoutingControls,UpdateRoutingControlState,UpdateRoutingControlStates", model_path="services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/smithy-model/com-amazonaws-route53recoverycluster-togglecustomerapi.json")`
/// and `smithy_query(query="shape", shape="Arns,UpdateRoutingControlStateEntry", …)`):
/// `RoutingControlArn` (the get and both updates, the latter inside a batch entry),
/// `ControlPanelArn` (the listing's filter) and `SafetyRulesToOverride` (a list whose
/// elements are ARNs).
const ARN_MEMBERS: &[(&str, Kind)] = &[
    ("routingControlArn", ROUTING_CONTROL),
    ("controlPanelArn", CONTROL_PANEL),
    ("safetyRulesToOverride", SAFETY_RULE),
];

/// The page-size member, as a violation path spells it.
const PAGE_SIZE_MEMBER: &str = "maxResults";

/// The same member as the MODEL spells it, which is how the sentence below names it
/// (`smithy_query(query="shape", shape="ListRoutingControlsRequest", model_path="services/service-com-amazonaws-route53recoverycluster-togglecustomerapi/smithy-model/com-amazonaws-route53recoverycluster-togglecustomerapi.json")`).
const PAGE_SIZE_MODEL_MEMBER: &str = "MaxResults";

/// The routing-control state member, as a violation path spells it — the same last segment
/// whether the value sat on the input itself or inside a batch entry.
const STATE_MEMBER: &str = "routingControlState";

/// How this API words a request whose member documenting an ARN carries nothing it can read
/// as an ARN of one of this API's resources: the member was left out, the value carries
/// characters the member's modelled character set excludes, the value is not the six-field
/// `arn:` form a resource ARN is written in, or it is an ARN of another vendor or of another
/// resource type altogether.
///
/// The WHOLE string is fixed text — it states that the resource ARN was missing or invalid
/// and nothing else, so it carries neither the value, nor the member, nor the kind of
/// resource that member documents.
pub const MISSING_OR_INVALID_RESOURCE_ARN: &str = "Missing or invalid resource arn";

/// How this API words a request whose member documenting an ARN of `kind` carries `value` —
/// `None` for a member the request left out — which is not an ARN of that resource.
///
/// WHAT the request put at the member decides the sentence, not which modelled constraint it
/// broke: a value that addresses a resource of that kind at all
/// ([`super::resource_arn::Kind::addresses`]) is answered the sentence naming the resource,
/// since what the caller got wrong is that resource's ARN; a value that addresses none of this
/// API's resources is answered the one fixed sentence above. So an ARN of the documented
/// resource with an empty id and an ARN of some other resource are two different refusals, and
/// the SAME value is refused identically whether the boundary's constraint walk caught it or a
/// handler read it.
#[must_use]
pub fn arn_message(kind: Kind, value: Option<&str>) -> String {
    if value.is_some_and(|value| kind.addresses(value)) {
        return format!("Invalid {} arn", kind.resource());
    }
    MISSING_OR_INVALID_RESOURCE_ARN.to_string()
}

/// How this API words a `MaxResults` outside the range the model declares on it
/// (`@range {min: 1}`, so the admitted values are exactly the positive integers).
///
/// The WHOLE sentence is fixed text, including the member name as the model spells it: the
/// value the request sent is not echoed.
#[must_use]
pub fn page_size_outside_range_message() -> String {
    format!(
        "The number of objects specified for {PAGE_SIZE_MODEL_MEMBER} must be a positive \
         integer."
    )
}

/// How this API words a `RoutingControlState` member whose value is outside the modelled
/// value set, `value` being the token the request sent.
///
/// The fixed text is the lead-in and the rejected token is the one variable part, carried
/// verbatim as the request wrote it — the sentence names neither the member that carried it,
/// nor the entry of a batch it sat in, nor the value set it is outside of.
#[must_use]
pub fn unexpected_state_message(value: &str) -> String {
    format!("Unexpected state {value}")
}

/// The resource a member documents an ARN of, or `None` for a member that carries no ARN.
fn arn_resource(member: &str) -> Option<Kind> {
    ARN_MEMBERS
        .iter()
        .find(|(name, _)| *name == member)
        .map(|(_, kind)| *kind)
}

/// This API's wording for ONE violation the constraint walk reported, or `None` where it
/// states none of its own and the framework's constraint report stands.
fn wording(violation: &Violation) -> Option<String> {
    let member = addressed_member(&violation.path);
    match &violation.kind {
        // A member the request left out carries nothing to read, and a value carrying
        // characters the member's modelled character set excludes cannot be read as a resource
        // ARN at all — so neither names a resource for the sentence to be about.
        ViolationKind::MissingRequiredMember | ViolationKind::Pattern(_) => {
            arn_resource(member).map(|_| MISSING_OR_INVALID_RESOURCE_ARN.to_string())
        }
        // A value inside that character set IS read, and what it addresses decides the
        // sentence, whether it was its length that the model refused or the handler that
        // found it names no such resource.
        ViolationKind::MinLength(_) | ViolationKind::MaxLength(_) => {
            arn_resource(member).map(|kind| arn_message(kind, violation.value.as_deref()))
        }
        ViolationKind::MinValue(_) | ViolationKind::MaxValue(_) if member == PAGE_SIZE_MEMBER => {
            Some(page_size_outside_range_message())
        }
        // The rejected token is the sentence's one variable part, so a value the walk does not
        // carry (a `@sensitive` member's) keeps the framework's wording rather than being
        // stated as a state this API never read.
        ViolationKind::EnumValue(_) if member == STATE_MEMBER => {
            violation.value.as_deref().map(unexpected_state_message)
        }
        _ => None,
    }
}

/// The member a violation path addresses: its last segment that names a MEMBER.
///
/// A path into a collection ends in the element's position and the collection step (an ARN
/// at `safetyRulesToOverride.1.member`, a batch entry's at
/// `updateRoutingControlStateEntries.1.member.routingControlArn`), so those segments are
/// stepped over to reach the member that carries the value.
fn addressed_member(path: &str) -> &str {
    path.rsplit('.')
        .find(|segment| {
            *segment != "member" && !segment.chars().all(|c| c.is_ascii_digit()) && !segment.is_empty()
        })
        .unwrap_or(path)
}

/// This service's wording for `refusal`, or `None` to keep the framework's.
#[must_use]
pub fn reworded(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    // ONE sentence for the whole request: this API states a refusal of the first member it
    // words, and the sentence names no member, so several failing members are the same
    // refusal as one.
    violations
        .iter()
        .find_map(wording)
        .map(|message| Refused {
            code: VALIDATION_EXCEPTION.to_string(),
            message,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pattern violation at `path` carrying `value`, as the constraint walk reports one.
    fn pattern_violation(path: &str, value: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::Pattern("^[A-Za-z0-9:.\\/_-]*$".to_string()),
            value: Some(value.to_string()),
            sensitive: false,
        }
    }

    /// A routing control ARN, as the control plane mints one, with `suffix` appended — so a
    /// row can present a value that still reads as a resource ARN while breaking a constraint.
    fn routing_control_arn(suffix: &str) -> String {
        format!(
            "arn:aws:route53-recovery-control::000000000000:controlpanel/p0/routingcontrol/r0{suffix}"
        )
    }

    /// RULE: the member a violation is about is the last segment of its path that names a
    /// member, whether the value sat directly on the input, inside a list, or inside a
    /// structure inside a list.
    #[test]
    fn the_addressed_member_steps_over_collection_segments() {
        // (case, the path, the member it addresses)
        let rows = [
            ("a member of the input", "routingControlArn", "routingControlArn"),
            (
                "an element of a list of ARNs",
                "safetyRulesToOverride.1.member",
                "safetyRulesToOverride",
            ),
            (
                "a member of a structure inside a list",
                "updateRoutingControlStateEntries.3.member.routingControlArn",
                "routingControlArn",
            ),
            ("a member that carries no ARN", "nextToken", "nextToken"),
        ];
        for (case, path, expected) in rows {
            let actual = addressed_member(path);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the member {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a refused input member is answered in this API's own wording for THAT member —
    /// the one fixed sentence for a value this API cannot read as an ARN of one of its
    /// resources, the resource an ARN member documents when the value is read and DOES address
    /// it, the fixed page-size sentence, or the rejected state token — and a member this API
    /// states no wording of keeps the framework's constraint report.
    ///
    /// The rows span what that generalises over: every ARN-bearing member of the model and
    /// every constraint one of them can fail (absent, both length bounds, the pattern), each
    /// crossed with a value that addresses the member's resource and one that does not (no ARN
    /// at all, another vendor's, another resource type's), whether the value sat on the input
    /// or inside a list or a batch entry, each bound of the page-size range, and the state
    /// member on both the input and a batch entry.
    #[test]
    fn each_refused_member_is_answered_in_this_apis_own_wording() {
        /// A violation of `kind` carrying `value` at `path`.
        fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
            Violation {
                path: path.to_string(),
                kind,
                value: value.map(str::to_string),
                sensitive: false,
            }
        }

        /// A value of `path` past the `Arn` shape's maximum length — the one modelled
        /// constraint a value INSIDE the member's character set can break, so these are the
        /// rows where what the value addresses is read.
        fn too_long(path: &str, value: &str) -> Violation {
            violation(path, ViolationKind::MaxLength(255), Some(value))
        }

        /// A safety rule ARN, as the control plane mints one, with `suffix` appended.
        fn safety_rule_arn(suffix: &str) -> String {
            format!(
                "arn:aws:route53-recovery-control::000000000000:controlpanel/p0/safetyrule/s0{suffix}"
            )
        }

        // The sentence a value this API cannot read as one of its resources' ARNs is refused
        // with, spelled out rather than taken from the constant under test.
        let unreadable = "Missing or invalid resource arn";

        // (case, the violations the walk reported, the sentence this API states — `None` to
        // keep the framework's wording)
        let rows: Vec<(&str, Vec<Violation>, Option<&str>)> = vec![
            (
                "a routing control ARN with a character the pattern excludes",
                vec![pattern_violation("routingControlArn", &routing_control_arn("!"))],
                Some(unreadable),
            ),
            (
                "a routing control member carrying no ARN at all",
                vec![pattern_violation("routingControlArn", "not an arn!")],
                Some(unreadable),
            ),
            (
                "a control panel filter carrying a character the pattern excludes",
                vec![pattern_violation("controlPanelArn", "arn:aws:route53-recovery-control::000000000000:controlpanel/p 0")],
                Some(unreadable),
            ),
            (
                "an ARN in an overridden-rules list with a character the pattern excludes",
                vec![pattern_violation(
                    "safetyRulesToOverride.2.member",
                    &safety_rule_arn("!"),
                )],
                Some(unreadable),
            ),
            (
                "a routing control ARN past the modelled length bound",
                vec![too_long("routingControlArn", &routing_control_arn(&"a".repeat(200)))],
                Some("Invalid RoutingControl arn"),
            ),
            (
                "a routing control ARN past the bound where a control panel's belongs",
                vec![too_long("controlPanelArn", &routing_control_arn(&"a".repeat(200)))],
                // A routing control's ARN is written under its control panel's, so it
                // addresses a control panel too.
                Some("Invalid ControlPanel arn"),
            ),
            (
                "a routing control ARN past the bound where a safety rule's belongs",
                vec![too_long(
                    "safetyRulesToOverride.2.member",
                    &routing_control_arn(&"a".repeat(200)),
                )],
                Some(unreadable),
            ),
            (
                "a safety rule ARN past the modelled length bound",
                vec![too_long(
                    "safetyRulesToOverride.2.member",
                    &safety_rule_arn(&"a".repeat(200)),
                )],
                Some("Invalid SafetyRule arn"),
            ),
            (
                "an ARN of another resource type past the bound, in a batch entry",
                vec![too_long(
                    "updateRoutingControlStateEntries.1.member.routingControlArn",
                    &format!(
                        "arn:aws:route53-recovery-control::000000000000:cluster/c{}",
                        "0".repeat(220)
                    ),
                )],
                Some(unreadable),
            ),
            (
                "a routing control ARN past the bound, in a batch entry",
                vec![too_long(
                    "updateRoutingControlStateEntries.1.member.routingControlArn",
                    &routing_control_arn(&"a".repeat(200)),
                )],
                Some("Invalid RoutingControl arn"),
            ),
            (
                "another vendor's ARN of the same resource path, past the bound",
                vec![too_long(
                    "routingControlArn",
                    &format!(
                        "arn:aws:route53:::controlpanel/p0/routingcontrol/r{}",
                        "0".repeat(220)
                    ),
                )],
                Some(unreadable),
            ),
            (
                "an absent required ARN",
                vec![violation(
                    "routingControlArn",
                    ViolationKind::MissingRequiredMember,
                    None,
                )],
                Some(unreadable),
            ),
            (
                "an empty ARN, below the modelled length bound",
                vec![violation(
                    "controlPanelArn",
                    ViolationKind::MinLength(1),
                    Some(""),
                )],
                Some(unreadable),
            ),
            (
                "a value past the modelled length bound that is no ARN",
                vec![too_long("routingControlArn", &"a".repeat(256))],
                Some(unreadable),
            ),
            (
                "a page size below the modelled minimum",
                vec![violation(
                    "maxResults",
                    ViolationKind::MinValue("1".to_string()),
                    Some("0"),
                )],
                Some(
                    "The number of objects specified for MaxResults must be a positive \
                     integer.",
                ),
            ),
            (
                "a page size far below the modelled minimum",
                vec![violation(
                    "maxResults",
                    ViolationKind::MinValue("1".to_string()),
                    Some(&i32::MIN.to_string()),
                )],
                Some(
                    "The number of objects specified for MaxResults must be a positive \
                     integer.",
                ),
            ),
            (
                "a state outside the enum, in a batch entry",
                vec![violation(
                    "updateRoutingControlStateEntries.1.member.routingControlState",
                    ViolationKind::EnumValue(vec!["Off".to_string(), "On".to_string()]),
                    Some("ON"),
                )],
                Some("Unexpected state ON"),
            ),
            (
                "another state outside the enum, on the input itself",
                vec![violation(
                    "routingControlState",
                    ViolationKind::EnumValue(vec!["Off".to_string(), "On".to_string()]),
                    Some("disabled"),
                )],
                Some("Unexpected state disabled"),
            ),
            (
                "an empty state",
                vec![violation(
                    "routingControlState",
                    ViolationKind::EnumValue(vec!["Off".to_string(), "On".to_string()]),
                    Some(""),
                )],
                Some("Unexpected state "),
            ),
            (
                "a page token outside its pattern",
                vec![pattern_violation("nextToken", "not a token")],
                None,
            ),
            (
                "a page token shorter than its length bound",
                vec![violation("nextToken", ViolationKind::MinLength(1), Some(""))],
                None,
            ),
        ];

        for (case, violations, expected) in rows {
            let chosen = reworded(&Refusal::Invalid(violations));
            match (expected, &chosen) {
                (Some(message), Some(refused)) => {
                    assert_eq!(
                        (refused.code.as_str(), refused.message.as_str()),
                        (VALIDATION_EXCEPTION, message),
                        "case {case:?}: expected this API's wording {message:?}, got {refused:?}"
                    );
                }
                (None, None) => {}
                _ => panic!("case {case:?}: expected {expected:?}, got {chosen:?}"),
            }
        }
        assert!(
            reworded(&Refusal::Unauthenticated).is_none(),
            "case \"an unauthenticated request\": expected the framework's wording, got a \
             rewording"
        );
    }
}
