// SPDX-License-Identifier: CC0-1.0

//! The identifier a request OFFERS for the global database it creates, joins or renames onto,
//! held to the rule the API publishes for one BEFORE the model's own constraints are read.
//!
//! Every member of this model that names a global database targets `GlobalClusterIdentifier`,
//! whose modelled `@length` (1..255) and `@pattern` (`^[A-Za-z][0-9A-Za-z-:._]*$`) are both
//! WIDER than the rule the API publishes for such an identifier — "must contain from 1 to 63
//! letters, numbers, or hyphens. The first character must be a letter. Can't end with a hyphen or
//! contain two consecutive hyphens" — which this service holds such a member to
//! ([`crate::state::check_identifier`], worded by the member's own subject). A value that breaks
//! the WIDER modelled rule breaks the published one too, but the request validator in front of
//! the operation finds it first and refuses it as the modelled constraint it broke, in the
//! framework's own clause — so the sentence this front door words that class with never reaches
//! the caller, and the clause it gets instead names an internal member path and the model's
//! regular expression.
//!
//! This module is where the published rule is applied ahead of that validator: a pre-dispatch
//! pass of this front door's envelope wrapper, beside the other refusals decided there
//! ([`super::unresolved_reference`], [`super::validator_enforced_members`]), which holds the
//! request and can read the value the caller actually sent — not the elided rendering a violation
//! carries, which for a long identifier is a prefix plus a byte count AWS never emits.
//!
//! The RULE and the SENTENCE are not restated here: both come from the one place every
//! identifier member of this front door is checked and worded from
//! ([`crate::state::check_identifier`]), so this pass and the handler behind it cannot disagree
//! about what the service accepts or about how it says so. A value the published rule admits is
//! handed on untouched, which is every request that reaches a handler today.
//!
//! WHICH members are held here is read off what the request DOES with the value: a CREATE and a
//! RENAME carry it as a parameter of the resource they are writing, and are refused for the
//! parameter before anything is resolved ([`NAMED_IDENTIFIERS`]); a call that ADDRESSES an
//! existing global database — to report it, fail it over, detach a cluster from it or delete it —
//! RESOLVES the identifier instead and is answered with that resource's own not-found fault,
//! which is what those operations answer today.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::Service;

/// The member every operation but the rename names a global database by.
const GLOBAL_CLUSTER_IDENTIFIER: &str = "GlobalClusterIdentifier";

/// The member `ModifyGlobalCluster` names the identifier a global database is RENAMED onto by,
/// which is a global database's identifier too and carries the same rule.
const NEW_GLOBAL_CLUSTER_IDENTIFIER: &str = "NewGlobalClusterIdentifier";

/// Which action names a global database it WRITES, and under which member, from
/// `smithy_query(query="operation",operation="CreateDBCluster,CreateGlobalCluster,ModifyGlobalCluster",
/// model_path="services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json")`:
/// the global database a cluster is created INTO, the one a create mints, and the identifier a
/// rename moves one onto.
///
/// Per ACTION rather than per member name alone, so a request to an operation that resolves such
/// an identifier rather than writing under it — and one to an operation that declares no such
/// member at all — is handed on exactly as before.
const NAMED_IDENTIFIERS: [(&str, &[&str]); 3] = [
    ("CreateDBCluster", &[GLOBAL_CLUSTER_IDENTIFIER]),
    ("CreateGlobalCluster", &[GLOBAL_CLUSTER_IDENTIFIER]),
    ("ModifyGlobalCluster", &[NEW_GLOBAL_CLUSTER_IDENTIFIER]),
];

/// The first member of `req` that names a global database with a value the published rule does
/// not admit, as the sentence this front door refuses it with — or `None` when the request names
/// no such value: another action, a request naming no global database, or one whose identifiers
/// the rule admits.
///
/// The members are walked in the order the action declares them, so a request breaking the rule
/// at two of them is refused for the first, exactly as the handler behind this pass would refuse
/// it.
fn refused_identifier(req: &RtRequest) -> Option<String> {
    let body = req.body().bytes()?;
    let action = aws_smithy_schema_server::extract_action(body)?;
    let (_, members) = NAMED_IDENTIFIERS
        .iter()
        .find(|(declared, _)| *declared == action)?;
    let pairs = aws_smithy_schema_server::parse_form_urlencoded(body);
    members.iter().find_map(|member| {
        let (_, value) = pairs.iter().find(|(name, _)| name == *member)?;
        crate::state::check_identifier(
            member,
            value,
            crate::state::MAX_GLOBAL_CLUSTER_IDENTIFIER_LEN,
        )
        .err()
    })
}

/// This front door's refusal of such a request, or `None` when there is nothing to refuse.
///
/// The CODE is the Query API's published code for a value its own parameter does not accept,
/// which is what every handler of this crate refuses one with
/// ([`crate::scaffolded::Scaffolded::invalid_parameter_value`]); the SENTENCE is the one
/// `crate::state::check_identifier` words this member's refusals with. Both are rendered by the
/// protocol from the same synthetic shape a handler's own refusal of this class is rendered
/// from, so this answer and the one the handler gives a value the validator lets through are the
/// same bytes.
pub fn refusal(svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
    let message = refused_identifier(req)?;
    svc.definition()
        .wire_protocol(req)
        .protocol()
        .serialize_error(
            &crate::scaffolded::ValidationException::new(message),
            &crate::scaffolded::INVALID_PARAMETER_VALUE_SCHEMA,
            super::INVALID_PARAMETER_VALUE,
            INVALID_PARAMETER_VALUE_STATUS,
        )
        .ok()
}

/// The status this front door answers a parameter value its member does not accept with, which is
/// the status the error channel every handler refuses one through renders
/// (`crate::scaffolded`): a client error the caller has to correct, never a retryable one.
const INVALID_PARAMETER_VALUE_STATUS: u16 = 400;

#[cfg(test)]
mod tests {
    use super::*;
    use aws_smithy_types::body::SdkBody;

    /// A form-encoded request naming `action` and carrying `fields`, as this wire arrives. The
    /// values every row below sends need no percent-encoding, so the body is the field text.
    fn request(action: &str, fields: &[(&str, &str)]) -> RtRequest {
        let mut body = format!("Action={action}&Version=2014-10-31");
        for (name, value) in fields {
            body.push('&');
            body.push_str(name);
            body.push('=');
            body.push_str(value);
        }
        RtRequest::new(SdkBody::from(body))
    }

    /// One row of the table below: the case, the action, the form field, the value it carries, and
    /// the sentence the pass refuses it with — or `None` where the pass hands the request on.
    type Row<'v> = (&'static str, &'static str, &'static str, &'v str, Option<String>);

    /// The identifier rule holds at every member a request NAMES a global database it writes by,
    /// for every clause of it, and the refusal is worded by the member's subject for a value that
    /// is no identifier token at all — while a member that RESOLVES one is handed on.
    #[test]
    fn a_value_the_published_rule_does_not_admit_is_refused_for_the_member_that_named_it() {
        let too_long = format!("g{}", "a".repeat(crate::state::MAX_GLOBAL_CLUSTER_IDENTIFIER_LEN));
        let past_the_modelled_bound = format!("g{}", "a".repeat(300));
        let rows: [Row<'_>; 12] = [
            (
                "a leading digit, which the modelled pattern also refuses",
                "CreateDBCluster",
                GLOBAL_CLUSTER_IDENTIFIER,
                "1emu-gc",
                Some("Invalid global cluster identifier:  1emu-gc".to_string()),
            ),
            (
                "a value past the published length bound",
                "CreateGlobalCluster",
                GLOBAL_CLUSTER_IDENTIFIER,
                too_long.as_str(),
                Some(format!("Invalid global cluster identifier:  {too_long}")),
            ),
            (
                "a value past the modelled length bound, quoted in full",
                "CreateDBCluster",
                GLOBAL_CLUSTER_IDENTIFIER,
                past_the_modelled_bound.as_str(),
                Some(format!(
                    "Invalid global cluster identifier:  {past_the_modelled_bound}"
                )),
            ),
            (
                "a character the modelled pattern admits and an identifier may not carry",
                "CreateGlobalCluster",
                GLOBAL_CLUSTER_IDENTIFIER,
                "emu.gc",
                Some("Invalid global cluster identifier:  emu.gc".to_string()),
            ),
            (
                "the identifier a rename offers",
                "ModifyGlobalCluster",
                NEW_GLOBAL_CLUSTER_IDENTIFIER,
                "1emu-gc",
                Some("Invalid global cluster identifier:  1emu-gc".to_string()),
            ),
            (
                "a trailing hyphen, which states the rule instead",
                "ModifyGlobalCluster",
                NEW_GLOBAL_CLUSTER_IDENTIFIER,
                "emu-gc-",
                Some(
                    "The parameter NewGlobalClusterIdentifier is not a valid identifier. \
                     Identifiers must begin with a letter; must contain only ASCII letters, \
                     digits, and hyphens; and must not end with a hyphen or contain two \
                     consecutive hyphens."
                        .to_string(),
                ),
            ),
            (
                "an identifier the rule admits",
                "CreateDBCluster",
                GLOBAL_CLUSTER_IDENTIFIER,
                "emu-gc-1",
                None,
            ),
            (
                "an identifier the rule admits, in mixed case",
                "CreateGlobalCluster",
                GLOBAL_CLUSTER_IDENTIFIER,
                "EMU-GC-Mixed",
                None,
            ),
            (
                "another member of an action this pass claims",
                "CreateDBCluster",
                "DBClusterIdentifier",
                "1emu-cluster",
                None,
            ),
            (
                "the member a call that RESOLVES a global database addresses it by",
                "DescribeGlobalClusters",
                GLOBAL_CLUSTER_IDENTIFIER,
                "1emu-gc",
                None,
            ),
            (
                "the member a rename addresses the global database it renames by",
                "ModifyGlobalCluster",
                GLOBAL_CLUSTER_IDENTIFIER,
                "1emu-gc",
                None,
            ),
            (
                "the same field on an action that declares no such member",
                "DescribeDBClusters",
                GLOBAL_CLUSTER_IDENTIFIER,
                "1emu-gc",
                None,
            ),
        ];
        for (case, action, field, value, expected) in rows {
            let refused = refused_identifier(&request(action, &[(field, value)]));
            assert_eq!(
                refused, expected,
                "case {case:?}: expected {expected:?}, got {refused:?}"
            );
        }
    }

    /// A request carrying none of the members is handed on, whichever action it names.
    #[test]
    fn a_request_naming_no_global_database_is_handed_on() {
        for action in ["CreateDBCluster", "ModifyGlobalCluster", "DescribeDBClusters"] {
            let refused = refused_identifier(&request(action, &[("Engine", "aurora-postgresql")]));
            assert!(
                refused.is_none(),
                "case {action:?}: expected the request to be handed on, got {refused:?}"
            );
        }
    }
}
