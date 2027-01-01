// SPDX-License-Identifier: CC0-1.0

//! How this service states a request its MODEL refused before any handler ran — and why the
//! answer depends on WHERE in the request the refused value travelled.
//!
//! The framework finds the refusal and describes it structurally (which member, which
//! constraint, what it held); the words are the service's own, because two services refusing
//! the same value answer with unrelated prose and no model records either. This service's
//! recordings show TWO wordings, one per layer that READ the value:
//!
//! * a value the request carried in its JSON BODY is reported by the body-schema validator
//!   that stands in front of the service, which LISTS what it found: one bracketed list of
//!   validation events, each stating what that layer found about one value — the expression it
//!   had to match and the string it was given, the bound it is past — and nothing else: no
//!   member name, no count, and none of the "N validation error(s) detected" framing. Recorded
//!   for a `CreateConnector` whose `CertificateAuthorityArn` is not an ARN, and for a
//!   `CreateChallenge` whose `ConnectorArn` is not one. A value sent inside a member the model
//!   types as a UNION is reported as the CHOICE it failed rather than by a finding about the
//!   value, recorded for a `CreateConnector` whose Intune domain is outside its expression.
//! * a value the request carried on its REQUEST LINE — an `@httpLabel` path segment, an
//!   `@httpQuery` parameter — is in no body, so that validator never sees it: it is refused in
//!   the standard validation envelope, `N validation error(s) detected:` over one clause per
//!   violated member, naming the member in lowerCamel and quoting a `@pattern` requirement
//!   WITHOUT the anchors that wrap it. Recorded for `GetConnector`'s and `DeleteConnector`'s
//!   `ConnectorArn` path segment and for `ListConnectors`'s `NextToken` query parameter.
//!
//! Which of the two a refusal takes therefore cannot be decided from the violated member
//! alone: this model binds `ConnectorArn` to the BODY of `CreateChallenge`, to the PATH of
//! `GetConnector` and `DeleteConnector`, and to the QUERY STRING of `ListChallengeMetadata`
//! (`smithy_query(query="operation",operation="CreateChallenge,GetConnector,DeleteConnector,ListChallengeMetadata",model_path="services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/smithy-model/com-amazonaws-pcaconnectorscep-pcaconnectorscep.json")`),
//! so one member name takes all three bindings. That is why neither wording lives in
//! [`smithy_server_runtime::Service::override_refusal`], which is handed the violations ALONE
//! — no operation, no request: both are attached to the front door each operation is served
//! behind ([`service_common::front_door::FrontDoor`]), which reads each violated member's HTTP
//! binding off THAT operation's own input schema.
//!
//! Neither sentence is written here. Both are the tree's shared statements of them
//! ([`service_common::validation_message`]), so two crates cannot word one refusal
//! differently, and this module chooses only which of them each half of a request takes.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_schema::{Schema, ShapeType};
use ::service_common::validation::SubmittedEcho;
use ::service_common::validation_message::{
    aws_validation_refusal, bracketed_findings, instance_matched_not_exactly_one_schema,
    schema_finding,
};
use ::smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

/// The error code a refused BODY carries, which is what a client branches on. The
/// request-line half carries the same code, chosen by the shared statement of that envelope.
const CODE: &str = "ValidationException";

/// How this service states a value its request carried in the JSON BODY: the body-schema
/// validator's bracketed list of findings, one per value it refused.
///
/// Each finding is the sentence that layer states for the CLASS of rule the value broke
/// ([`schema_finding`]) — the expression a string is outside, the bound a string is past —
/// against the schema of the member the value was sent for. A value that breaks SEVERAL of its
/// member's constraints is reported by one finding per constraint, in that layer's class order
/// ([`finding_order`]), and the findings about one value stay together: the values follow the
/// order the validating walk reached them in.
///
/// A value sent at a member the model types as a UNION is judged as a CHOICE instead: the
/// alternatives are what the value had to satisfy, and a value that satisfies none of them is
/// reported by the clause for that class — how many of the union's schemas it matched, out of
/// how many the model declares ([`choice_alternatives`]) — and by NO clause about the member
/// inside it, because the finding is about the choice rather than about the value that failed
/// it. Several refused values inside one union are therefore the ONE clause.
///
/// ALL OR NOTHING: a body carrying a value whose class this layer states no finding for keeps
/// the framework's whole wording rather than being reported half in this layer's voice. A
/// value the boundary WITHHELD — a member the model marks `@sensitive` — is one such class
/// ([`schema_finding`] states no finding about it), so this layer never becomes the place a
/// withheld value reaches a response.
pub fn body_refusal(
    refused: &[(Violation, SubmittedEcho)],
    _req: &RtRequest,
    input_schema: &'static Schema,
) -> Option<Refused> {
    if refused.is_empty() {
        return None;
    }
    let mut findings: Vec<String> = Vec::new();
    // The values already reported, so the findings about one value are stated once and
    // together, and the union positions already reported as a choice, so several refused
    // values inside one union are the one clause.
    let mut stated: Vec<&str> = Vec::new();
    let mut choices: Vec<&str> = Vec::new();
    for (met, _) in refused {
        let at = met.path.as_str();
        if stated.contains(&at) {
            continue;
        }
        stated.push(at);
        if let Some((position, alternatives)) = choice_alternatives(input_schema, at) {
            if choices.contains(&position) {
                continue;
            }
            choices.push(position);
            // A violation found INSIDE the union means no alternative of it was satisfied
            // whole, so the count of matched schemas is none of them.
            findings.push(instance_matched_not_exactly_one_schema(0, alternatives));
            continue;
        }
        for class in 0..=LAST_FINDING_CLASS {
            for (violation, echo) in refused {
                if violation.path != at || finding_order(&violation.kind) != class {
                    continue;
                }
                findings.push(schema_finding(violation, echo)?);
            }
        }
    }
    Some(Refused {
        code: CODE.to_string(),
        message: bracketed_findings(&findings),
    })
}

/// Where the finding for one constraint class sits among the findings about ONE value.
///
/// A value can break several of its member's constraints at once — a string outside a length
/// bound is outside most expressions too — and that layer states the finding for each: the
/// minimum it is under first, then the expression it is outside, then the maximum it is past.
/// Recorded behaviour, from the refusals of a `VpcEndpointId` outside its `@length` bounds,
/// which its `@pattern` therefore refuses as well. Every other class comes last, in the order
/// the validating walk found it.
fn finding_order(kind: &ViolationKind) -> usize {
    match kind {
        ViolationKind::MinLength(_) => 0,
        ViolationKind::Pattern(_) => 1,
        ViolationKind::MaxLength(_) => 2,
        _ => LAST_FINDING_CLASS,
    }
}

/// The last class [`finding_order`] states, so a walk over the classes covers every one.
const LAST_FINDING_CLASS: usize = 3;

/// How many alternatives each union this model carries on a REQUEST declares, by the member
/// name the request states it under.
///
/// Source: `smithy_query(query="operation",operation="CreateConnector",model_path="services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/smithy-model/com-amazonaws-pcaconnectorscep-pcaconnectorscep.json")`
/// with `smithy_query(query="shape",shape="MobileDeviceManagement")` — `MobileDeviceManagement`
/// targets a union declaring the single alternative `Intune`, and no other member of any
/// operation's input is typed as a union (asserted over every input schema in this module's
/// tests). The count travels here rather than being read off the member's schema because
/// codegen emits a member schema without its target's own members, so only WHICH member is a
/// union can be read there.
const REQUEST_UNIONS: &[(&str, usize)] = &[("MobileDeviceManagement", 1)];

/// The UNION a refused value travelled through: the member position it is carried under and
/// how many alternatives that union declares, or `None` for a value that travelled through no
/// union.
///
/// WHICH member is a union is read off the operation's own input schema rather than listed per
/// operation, so every operation whose input carries one — and any member the model later types
/// as one — is reported the same way: the outermost segment of the violation's path names a
/// member of that input, and the alternatives are the ones that union declares
/// ([`REQUEST_UNIONS`]).
fn choice_alternatives<'p>(input_schema: &Schema, path: &'p str) -> Option<(&'p str, usize)> {
    let outermost = path.split('.').next()?;
    let member = input_schema.members().iter().copied().find(|member| {
        member.member_name().is_some_and(|name| {
            ::aws_smithy_schema_server::constraints::path::member(name) == outermost
        })
    })?;
    if member.shape_type() != ShapeType::Union {
        return None;
    }
    let named = member.member_name()?;
    REQUEST_UNIONS
        .iter()
        .find(|(member, _)| *member == named)
        .map(|(_, alternatives)| (outermost, *alternatives))
}

/// Every operation's input schema, for the reads that are about the MODEL rather than about one
/// operation: which of its members are typed as a union ([`REQUEST_UNIONS`]).
#[cfg(test)]
fn input_schemas() -> Vec<&'static Schema> {
    use crate::ops::types;
    vec![
        types::CREATE_CHALLENGE_INPUT_SCHEMA,
        types::CREATE_CONNECTOR_INPUT_SCHEMA,
        types::DELETE_CHALLENGE_INPUT_SCHEMA,
        types::DELETE_CONNECTOR_INPUT_SCHEMA,
        types::GET_CHALLENGE_METADATA_INPUT_SCHEMA,
        types::GET_CHALLENGE_PASSWORD_INPUT_SCHEMA,
        types::GET_CONNECTOR_INPUT_SCHEMA,
        types::LIST_CHALLENGE_METADATA_INPUT_SCHEMA,
        types::LIST_CONNECTORS_INPUT_SCHEMA,
        types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
        types::TAG_RESOURCE_INPUT_SCHEMA,
        types::UNTAG_RESOURCE_INPUT_SCHEMA,
    ]
}

/// How this service states a value its request carried on the REQUEST LINE: the standard
/// validation envelope over the framework's own clauses, with a `@pattern` requirement quoted
/// the way AWS quotes it — without the anchors a whole-value expression wraps it in.
///
/// Every constraint class is stated, not only `@pattern`: the envelope, the member paths and
/// each requirement are the framework's, so the only class whose wording this changes is the
/// one a recording shows AWS writing differently.
pub fn request_line_refusal(refused: &[(Violation, SubmittedEcho)]) -> Option<Refused> {
    let violations = refused
        .iter()
        .map(|(violation, _)| violation.clone())
        .collect();
    aws_validation_refusal(&Refusal::Invalid(violations))
}

#[cfg(test)]
mod tests {
    //! Which positions of this service's requests are judged as a CHOICE, read off the
    //! operations' own input schemas.

    use super::*;

    /// The alternatives `MobileDeviceManagement` declares, from the query [`REQUEST_UNIONS`]
    /// cites.
    const INTUNE_ALTERNATIVES: usize = 1;

    /// One row: why it is here, the path the validating walk spells, and the union position
    /// and alternatives the clause for it is to name.
    type Row = (&'static str, &'static str, Option<(&'static str, usize)>);

    /// RULE: a value sent at or inside a union-typed member is judged against that union's
    /// alternatives, and one sent at any other member of the same input is not.
    #[test]
    fn a_value_inside_a_union_member_is_judged_as_a_choice() {
        let rows: &[Row] = &[
            (
                "a value inside the union member",
                "mobileDeviceManagement.intune.domain",
                Some(("mobileDeviceManagement", INTUNE_ALTERNATIVES)),
            ),
            (
                "another value inside it",
                "mobileDeviceManagement.intune.azureApplicationId",
                Some(("mobileDeviceManagement", INTUNE_ALTERNATIVES)),
            ),
            (
                "the union member itself",
                "mobileDeviceManagement",
                Some(("mobileDeviceManagement", INTUNE_ALTERNATIVES)),
            ),
            ("a patterned top-level member", "vpcEndpointId", None),
            ("the referenced CA", "certificateAuthorityArn", None),
            ("the idempotency token", "clientToken", None),
            ("a member this input does not declare", "connectorArn", None),
        ];
        for (case, path, expected) in rows {
            let alternatives =
                choice_alternatives(crate::ops::types::CREATE_CONNECTOR_INPUT_SCHEMA, path);
            assert_eq!(
                alternatives, *expected,
                "case {case:?}: expected {expected:?} alternatives for {path:?}, got \
                 {alternatives:?}"
            );
        }
    }

    /// Every union-typed member of EVERY operation's input is one [`REQUEST_UNIONS`] states the
    /// alternatives of, so a member the model later types as a union is not reported with a
    /// count nothing supplied.
    #[test]
    fn every_union_a_request_carries_has_its_alternatives_stated() {
        for input in input_schemas() {
            for member in input.members() {
                if member.shape_type() != ShapeType::Union {
                    continue;
                }
                let named = member.member_name().unwrap_or_default();
                assert!(
                    REQUEST_UNIONS.iter().any(|(member, _)| *member == named),
                    "case {named:?}: a union-typed request member must have its alternatives \
                     stated, got {REQUEST_UNIONS:?}"
                );
            }
        }
    }
}
