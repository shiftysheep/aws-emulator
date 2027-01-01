// SPDX-License-Identifier: CC0-1.0

//! How this service STATES the refusal of a request whose input breaks a rule the model
//! declares.
//!
//! [`crate::service`] owns the SEAMS — the layer that still holds the request
//! ([`super::refused_requests`]) and `Service::override_refusal` for a refusal that reaches
//! the centralized walk anyway — and this module owns the WORDING, so the two paths cannot
//! word one constraint differently. WHAT is enforced is always the model's: every violation
//! comes from the framework's own validating walk over the built input, which reads the
//! `@length`, `@range`, `@pattern` and `@enum` traits codegen captured off this service's
//! model. The envelope, the member paths and every requirement sentence are the fleet's one
//! home for them (`::service_common::validation_message`), so a clause this service states
//! cannot drift from another service's for the same constraint.
//!
//! Four things about such a report are this API's own, and each is one rule about every member
//! of every operation rather than a case about a named member:
//!
//! * a request that names a hosted-zone ASSOCIATION's two resources — the hosted zone it
//!   addresses ([`crate::state::HOSTED_ZONE_ID_MEMBER`]) and the Global Resolver it ties that
//!   zone to, named by an ARN — is one whose resources this service resolves ITSELF, so a value
//!   that can name neither is refused by its own FIELD VALIDATION: the modelled
//!   `ValidationException` whose `reason` is `FIELD_VALIDATION_FAILED` and whose `fieldList`
//!   names the resource-ARN member, carrying the one sentence this service states for a resource
//!   it cannot use ([`crate::state::unusable_resource_reference`]) — not the constraint report,
//!   which would echo the rejected value and the expression back to a caller
//!   ([`field_validation`]). Every other operation's members keep that report, the ARN members
//!   among them;
//! * a `@pattern` requirement quotes the expression WITHOUT the whole-value `^` / `$` pair the
//!   model writes around it (`::service_common::validation::unanchored`). Only the RENDERING
//!   drops the pair: the check ran the model's pattern as written;
//! * where one member broke its `@pattern` AND another of its requirements, the expression is
//!   stated FIRST and the other requirement behind it, with the members themselves left where
//!   the walk found them (`::service_common::validation_message::in_pattern_first_order`). The
//!   framework's walk reports a `@length` bound before the expression, which is the one order
//!   no recorded refusal of this service shows;
//! * a constraint broken by a collection's ELEMENTS is stated once at the COLLECTION MEMBER —
//!   no element position and no `member` step — with the element shape's WHOLE declared
//!   constraint set nested inside `Member must satisfy constraint: [ … ]` and the collection
//!   the request carried quoted as the value. The set is read off the MODEL
//!   ([`DECLARING_SHAPES`]), because the refusal carries only the constraints that FAILED, so
//!   one request breaking two of an element's constraints is ONE validation error about one
//!   member.
//!
//! Everything else keeps the framework's own clause, verbatim.

use std::collections::HashMap;

use ::aws_smithy_schema::Schema;
use ::service_common::validation_message::{
    aws_validation_refusal_over_elements_stating, element_constraint_set, element_set_requirement,
    in_pattern_first_order, requirement,
};
use ::smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

use super::VALIDATION_EXCEPTION;

/// Every shape of this model a clause's element constraint set may be declared by: the
/// operation INPUT shapes that declare a collection member, and the structures those inputs
/// NEST that declare one of their own.
///
/// Both groups are needed because codegen attaches a collection member's element constraints
/// to THAT member's own schema: for a top-level member that schema lives on the operation
/// input, and for a member of a nested structure on the structure's own, so a clause stated at
/// `ipAddresses.1.member.regions` finds its set here. One list rather than two, so a member
/// several shapes declare is resolved over all of them at once: they have to AGREE on the
/// element set or the lookup answers nothing ([`element_constraint_set`]), which leaves the
/// clause the framework's own rather than letting one group's reading win silently.
///
/// A shape missing from the list leaves the clause the framework's own, at the path its walk
/// built.
const DECLARING_SHAPES: &[&Schema] = {
    use crate::ops::types as t;
    &[
        // The inputs whose own members are collections.
        t::CREATE_GLOBAL_RESOLVER_INPUT_SCHEMA,
        t::UPDATE_GLOBAL_RESOLVER_INPUT_SCHEMA,
        t::CREATE_CORE_NETWORK_ENDPOINT_INPUT_SCHEMA,
        t::UPDATE_CORE_NETWORK_ENDPOINT_INPUT_SCHEMA,
        t::IMPORT_FIREWALL_DOMAINS_INPUT_SCHEMA,
        t::UPDATE_FIREWALL_DOMAINS_INPUT_SCHEMA,
        t::BATCH_CREATE_FIREWALL_RULE_INPUT_SCHEMA,
        t::BATCH_DELETE_FIREWALL_RULE_INPUT_SCHEMA,
        t::BATCH_UPDATE_FIREWALL_RULE_INPUT_SCHEMA,
        t::CREATE_FIREWALL_RULE_INPUT_SCHEMA,
        t::UPDATE_FIREWALL_RULE_INPUT_SCHEMA,
        t::CREATE_ACCESS_SOURCE_INPUT_SCHEMA,
        t::UPDATE_ACCESS_SOURCE_INPUT_SCHEMA,
        t::UNTAG_RESOURCE_INPUT_SCHEMA,
        // The structures those inputs nest that declare a collection member of their own: the
        // DNS IP entry of a core network endpoint, in the form a create and an update carry
        // it, each declaring the `regions` the address applies in.
        t::CORE_NETWORK_ENDPOINT_DNS_IP_INPUT_ITEM_SCHEMA,
        t::UPDATE_IP_ADDRESS_ENTRY_SCHEMA,
    ]
};

/// This service's wording for `violations`, or `None` when there is nothing to word.
///
/// `lists` is every collection the REQUEST carried, keyed by the member path the walk reports
/// that collection at and already rendered
/// (`::service_common::validation::refusing_violations_with_lists`). The request-less seam
/// passes an empty map, which leaves a clause stated at a collection member without its value
/// half rather than with a value the caller never sent.
pub(super) fn stated(
    violations: &[Violation],
    lists: &HashMap<String, String>,
) -> Option<Refused> {
    if violations.is_empty() {
        return None;
    }
    // One member that broke its expression AND another of its requirements states the
    // expression first; the members themselves keep the order the walk found them in.
    let ordered: Vec<Violation> = in_pattern_first_order(violations)
        .into_iter()
        .cloned()
        .collect();
    let stated = aws_validation_refusal_over_elements_stating(
        &Refusal::Invalid(ordered),
        ::service_common::validation::unanchored,
        |collection| lists.get(collection).cloned(),
        element_set,
    )?;
    Some(Refused {
        // The code travels with the message: it stays the modelled `ValidationException`
        // (HTTP 400), which is what the framework answers for a constraint refusal too.
        code: VALIDATION_EXCEPTION.to_string(),
        message: stated.message,
    })
}

/// This service's wording for a refusal that reached the seam holding the violations ALONE —
/// `Service::override_refusal` — or `None` for anything that is not a constraint refusal.
///
/// The same body, asked without the request: the clauses, the envelope, the member paths and
/// the `@pattern` rendering are the ones [`stated`] gives them, so a refusal reads the same
/// whichever seam answered it, and the one thing only the request can supply — the collection
/// a clause quotes — is left out rather than guessed.
pub(crate) fn stated_without_the_request(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        // An authentication refusal is not an input-constraint failure: it keeps the
        // framework's own 403 code and wording.
        return None;
    };
    stated(violations, &HashMap::new())
}

/// The requirement a clause stated at `collection` nests: the element shape's whole declared
/// constraint set, read off this model ([`DECLARING_SHAPES`]).
///
/// The member is looked up by its OWN name — the last step of the path the clause is stated at
/// — because a collection nested inside a list element is declared by the structure that
/// carries it rather than by the operation's input: the walk spells that path
/// `ipAddresses.<position>.member.regions`, and the member the set belongs to is `regions`.
///
/// `None` where this model declares no constraint on that member's elements, which leaves the
/// clause the framework's own.
fn element_set(collection: &str) -> Option<String> {
    let member = collection
        .rsplit_once('.')
        .map_or(collection, |(_, member)| member);
    let declared = element_constraint_set(DECLARING_SHAPES, member)?;
    let requirements: Vec<String> = declared.into_iter().map(requirement).collect();
    Some(element_set_requirement(&requirements))
}

/// The violations that are about a resource a HOSTED-ZONE ASSOCIATION request names and this
/// service cannot use the value of, as the member names a field-validation refusal states them
/// under.
///
/// The class is the operation's, not one member's: an input that names an association's two
/// resources — the hosted zone it addresses ([`crate::state::HOSTED_ZONE_ID_MEMBER`]) and the
/// Global Resolver it ties that zone to, named by an ARN ([`arn_member_of`]) — is one whose
/// resources this service resolves itself, so a value that can name neither is its own refusal
/// rather than the walk's constraint report. Every other operation's members, the ARN members
/// among them, keep that report.
///
/// Which members those are is read off the MODEL, because a violation carries the member path
/// and the requirement it broke and nothing about the member's declaration. Every constraint
/// such a member's VALUE can break is one value that cannot name the resource — too short, too
/// long, or outside the form — so each is stated the same way.
///
/// An ABSENT member is not one of them: there is no value that fails to name a resource, so a
/// `@required` member the request did not carry keeps the constraint report naming it, which is
/// what tells a caller to send the member at all.
fn unusable_resource_members(
    input_schema: &'static Schema,
    violations: &[Violation],
) -> Vec<String> {
    let Some(arn_member) = arn_member_of(input_schema) else {
        return Vec::new();
    };
    if !declares(input_schema, crate::state::HOSTED_ZONE_ID_MEMBER) {
        return Vec::new();
    }
    let mut named: Vec<String> = Vec::new();
    for violation in violations {
        if matches!(violation.kind, ViolationKind::MissingRequiredMember) {
            continue;
        }
        let names_a_resource = violation.path == arn_member
            || violation.path == crate::state::HOSTED_ZONE_ID_MEMBER;
        if names_a_resource && !named.contains(&violation.path) {
            named.push(violation.path.clone());
        }
    }
    named
}

/// Whether `input_schema` declares a member spelled `member`, as a clause spells one.
fn declares(input_schema: &'static Schema, member: &str) -> bool {
    Schema::members(input_schema).iter().any(|declared| {
        declared.member_name().is_some_and(|name| {
            ::aws_smithy_schema_server::constraints::path::member(name) == member
        })
    })
}

/// The member of `input_schema` that carries the RESOURCE ARN, as a clause spells it — the
/// member the field-validation sentence is about.
///
/// Read off the model, not off a list of names: it is the member whose declared `@pattern` is
/// the ARN form ([`crate::state::RESOURCE_ARN_PATTERN`]). `None` for an operation whose input
/// declares none.
fn arn_member_of(input_schema: &'static Schema) -> Option<String> {
    Schema::members(input_schema).iter().find_map(|member| {
        let spelled =
            ::aws_smithy_schema_server::constraints::path::member(member.member_name()?);
        (::service_common::validation_message::declared_pattern(input_schema, &spelled)
            == Some(crate::state::RESOURCE_ARN_PATTERN))
        .then_some(spelled)
    })
}

/// The modelled `ValidationException` this service refuses a hosted-zone association request
/// whose resource it cannot name from the value supplied with, or `None` when the request names
/// no such resource or is not one of those operations.
///
/// The sentence is fixed and names neither the value nor the expression
/// ([`crate::state::unusable_resource_reference`]); the `fieldList` names the request's own
/// RESOURCE ARN member ([`arn_member_of`]) — the member the sentence is about, whichever of the
/// two resources the request could not be served for.
pub(super) fn field_validation(
    input_schema: &'static Schema,
    violations: &[Violation],
) -> Option<crate::ops::types::ValidationException> {
    let named = unusable_resource_members(input_schema, violations);
    if named.is_empty() {
        return None;
    }
    let stated = arn_member_of(input_schema).map_or(named, |member| vec![member]);
    Some(crate::state::unusable_resource_reference(&stated))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation at `path` for `kind`, as the framework's walk reports it.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// RULE: where one member broke its `@pattern` and another of its requirements, the
    /// expression is stated first and the other requirement behind it; the members themselves
    /// keep the order the walk found them in.
    ///
    /// The rows span the member paths this generalises over — a plain member, a member inside a
    /// list element — and the requirement classes that pair with an expression.
    #[test]
    fn a_members_expression_is_stated_before_its_other_requirements() {
        // (case, the violations as the walk reports them, the clauses in the order stated)
        let rows: Vec<(&str, Vec<Violation>, Vec<&str>)> = vec![
            (
                "a length floor reported before the expression",
                vec![
                    violation("firewallRules.1.member.firewallRuleId", ViolationKind::MinLength(1), Some("")),
                    violation(
                        "firewallRules.1.member.firewallRuleId",
                        ViolationKind::Pattern("^[-.a-zA-Z0-9]+$".to_string()),
                        Some(""),
                    ),
                ],
                vec![
                    "Member must satisfy regular expression pattern: [-.a-zA-Z0-9]+",
                    "Member must have length greater than or equal to 1",
                ],
            ),
            (
                "a length ceiling reported before the expression",
                vec![
                    violation("name", ViolationKind::MaxLength(64), Some("x")),
                    violation(
                        "name",
                        ViolationKind::Pattern("^[a-z]+$".to_string()),
                        Some("x"),
                    ),
                ],
                vec![
                    "Member must satisfy regular expression pattern: [a-z]+",
                    "Member must have length less than or equal to 64",
                ],
            ),
            (
                "two members keep the order the walk found them in",
                vec![
                    violation("firstMember", ViolationKind::MinLength(1), Some("")),
                    violation(
                        "secondMember",
                        ViolationKind::Pattern("^[a-z]+$".to_string()),
                        Some("9"),
                    ),
                ],
                vec![
                    "Member must have length greater than or equal to 1",
                    "Member must satisfy regular expression pattern: [a-z]+",
                ],
            ),
        ];
        for (case, violations, expected) in rows {
            let stated = stated(&violations, &HashMap::new())
                .unwrap_or_else(|| panic!("case {case:?}: expected a refusal, got none"));
            let positions: Vec<usize> = expected
                .iter()
                .map(|clause| {
                    stated.message.find(clause).unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: expected the clause {clause:?}, got {:?}",
                            stated.message
                        )
                    })
                })
                .collect();
            assert!(
                positions.windows(2).all(|pair| pair[0] < pair[1]),
                "case {case:?}: expected the clauses in the stated order, got {:?}",
                stated.message
            );
            assert_eq!(
                stated.code, VALIDATION_EXCEPTION,
                "case {case:?}: expected the modelled error code, got {:?}",
                stated.code
            );
        }
    }

    /// RULE: a constraint broken by a collection's ELEMENTS is stated once at the collection
    /// member, with the collection the request carried quoted as the value and the element
    /// shape's whole declared set nested in one bracketed clause.
    ///
    /// The rows span a collection nested inside a list element and one declared on the
    /// operation's input directly, and both the one-offender and two-offender cases — which are
    /// ONE validation error about one member either way.
    #[test]
    fn an_elements_constraint_is_stated_at_the_collection_member() {
        let region_set = "Member must satisfy constraint: [Member must have length less than or \
                         equal to 32, Member must have length greater than or equal to 0]";
        // (case, the violations, the member path, the quoted collection, the clause count)
        let rows: Vec<(&str, Vec<Violation>, &str, &str, usize)> = vec![
            (
                "one over-length Region inside an address entry",
                vec![violation(
                    "ipAddresses.1.member.regions.1.member",
                    ViolationKind::MaxLength(32),
                    Some("us-east-2-but-far-too-long-to-be-one"),
                )],
                "ipAddresses.1.member.regions",
                "[us-east-2-but-far-too-long-to-be-one]",
                1,
            ),
            (
                "two over-length Regions in one list are one validation error",
                vec![
                    violation(
                        "ipAddresses.1.member.regions.1.member",
                        ViolationKind::MaxLength(32),
                        Some("us-east-2-but-far-too-long-to-be-one"),
                    ),
                    violation(
                        "ipAddresses.1.member.regions.2.member",
                        ViolationKind::MaxLength(32),
                        Some("eu-west-1-but-also-far-too-long-for-this"),
                    ),
                ],
                "ipAddresses.1.member.regions",
                "[us-east-2-but-far-too-long-to-be-one, eu-west-1-but-also-far-too-long-for-this]",
                1,
            ),
            (
                "an over-length Region of a resolver's own list",
                vec![violation(
                    "regions.1.member",
                    ViolationKind::MaxLength(32),
                    Some("us-east-2-but-far-too-long-to-be-one"),
                )],
                "regions",
                "[us-east-2-but-far-too-long-to-be-one]",
                1,
            ),
        ];
        for (case, violations, member, quoted, clauses) in rows {
            let lists = HashMap::from([(member.to_string(), quoted.to_string())]);
            let stated = stated(&violations, &lists)
                .unwrap_or_else(|| panic!("case {case:?}: expected a refusal, got none"));
            let expected = format!(
                "{clauses} validation error{} detected: Value '{quoted}' at '{member}' failed to \
                 satisfy constraint: {region_set}",
                if clauses == 1 { "" } else { "s" }
            );
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: a request that names a hosted-zone association's two resources — the hosted zone it
    /// addresses and the Global Resolver it names by ARN — and carries a value that can name
    /// neither is refused by this service's own field validation: the fixed sentence,
    /// `FIELD_VALIDATION_FAILED`, and a `fieldList` naming the resource-ARN member, whichever
    /// requirement of whichever of those two members the value broke.
    ///
    /// The rows span both operations of that family, the constraint classes such a value can
    /// break, and the members and operations that keep the constraint report: another member of
    /// the same operation, and the ARN member of an operation that names no association.
    #[test]
    fn an_unusable_resource_reference_is_refused_by_field_validation() {
        let arn_pattern = crate::state::RESOURCE_ARN_PATTERN.to_string();
        // (case, the input shape, the violations, the members a field list names)
        let rows: Vec<(&str, &'static Schema, Vec<Violation>, Vec<&str>)> = vec![
            (
                "a hosted-zone association's resourceArn outside the ARN form",
                crate::ops::types::ASSOCIATE_HOSTED_ZONE_INPUT_SCHEMA,
                vec![violation(
                    "resourceArn",
                    ViolationKind::Pattern(arn_pattern.clone()),
                    Some("arn:aws:route53globalresolver:us-east-2:000000000000:/global-resolver"),
                )],
                vec!["resourceArn"],
            ),
            (
                "an empty resourceArn, which breaks its length floor too",
                crate::ops::types::ASSOCIATE_HOSTED_ZONE_INPUT_SCHEMA,
                vec![
                    violation("resourceArn", ViolationKind::MinLength(1), Some("")),
                    violation(
                        "resourceArn",
                        ViolationKind::Pattern(arn_pattern.clone()),
                        Some(""),
                    ),
                ],
                vec!["resourceArn"],
            ),
            (
                "a core network endpoint's coreNetworkArn keeps the constraint report",
                crate::ops::types::CREATE_CORE_NETWORK_ENDPOINT_INPUT_SCHEMA,
                vec![violation(
                    "coreNetworkArn",
                    ViolationKind::Pattern(arn_pattern.clone()),
                    Some("core-network-0a1b2c3d"),
                )],
                vec![],
            ),
            (
                "an over-length hostedZoneId on the association create",
                crate::ops::types::ASSOCIATE_HOSTED_ZONE_INPUT_SCHEMA,
                vec![violation(
                    "hostedZoneId",
                    ViolationKind::MaxLength(32),
                    Some("Z0000000000000000000000000000000001"),
                )],
                vec!["resourceArn"],
            ),
            (
                "an empty hostedZoneId on the association delete",
                crate::ops::types::DISASSOCIATE_HOSTED_ZONE_INPUT_SCHEMA,
                vec![violation("hostedZoneId", ViolationKind::MinLength(1), Some(""))],
                vec!["resourceArn"],
            ),
            (
                "both resources of one association request",
                crate::ops::types::ASSOCIATE_HOSTED_ZONE_INPUT_SCHEMA,
                vec![
                    violation(
                        "hostedZoneId",
                        ViolationKind::MaxLength(32),
                        Some("Z0000000000000000000000000000000001"),
                    ),
                    violation(
                        "resourceArn",
                        ViolationKind::Pattern(arn_pattern.clone()),
                        Some("not-an-arn"),
                    ),
                ],
                vec!["resourceArn"],
            ),
            (
                "the tag family's resourceArn keeps the constraint report",
                crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
                vec![violation(
                    "resourceArn",
                    ViolationKind::Pattern(arn_pattern.clone()),
                    // An ARN by the shape of it — six fields, a partition, a vendor and a
                    // resource — so the authorization gate ahead of the walk admits it
                    // ([`super::resource_arn_authorization`]) and the form is what refuses it.
                    Some("arn:aws:route53globalresolver:us-east-2:000000000000:/global-resolver"),
                )],
                vec![],
            ),
            (
                "a member that names no resource keeps the constraint report",
                crate::ops::types::ASSOCIATE_HOSTED_ZONE_INPUT_SCHEMA,
                vec![violation(
                    "name",
                    ViolationKind::Pattern("^(?!^[0-9]+$)([a-zA-Z0-9-_/' ']+)$".to_string()),
                    Some("!!"),
                )],
                vec![],
            ),
            (
                "an ARN member the request did not carry keeps the constraint report",
                crate::ops::types::ASSOCIATE_HOSTED_ZONE_INPUT_SCHEMA,
                vec![violation(
                    "resourceArn",
                    ViolationKind::MissingRequiredMember,
                    None,
                )],
                vec![],
            ),
        ];
        for (case, input_schema, violations, expected) in rows {
            let refused = field_validation(input_schema, &violations);
            let named: Vec<String> = refused
                .as_ref()
                .and_then(|refused| refused.field_list.clone())
                .unwrap_or_default()
                .into_iter()
                .map(|field| field.name)
                .collect();
            assert_eq!(
                named,
                expected
                    .iter()
                    .map(|member| (*member).to_string())
                    .collect::<Vec<String>>(),
                "case {case:?}: expected the field list to name {expected:?}, got {named:?}"
            );
            if expected.is_empty() {
                continue;
            }
            let refused = refused.expect("a named member means a refusal");
            assert_eq!(
                refused.reason, "FIELD_VALIDATION_FAILED",
                "case {case:?}: expected the field-validation reason, got {:?}",
                refused.reason
            );
            for field in refused.field_list.clone().unwrap_or_default() {
                assert_eq!(
                    field.message, refused.message,
                    "case {case:?}: expected the entry to repeat the sentence, got {:?}",
                    field.message
                );
            }
            assert!(
                !refused.message.contains("arn:")
                    && !refused.message.contains(&arn_pattern)
                    && !refused.message.contains("validation error"),
                "case {case:?}: expected the fixed sentence alone, got {:?}",
                refused.message
            );
        }
    }
}
