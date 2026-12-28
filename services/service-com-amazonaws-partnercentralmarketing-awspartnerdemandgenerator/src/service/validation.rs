// SPDX-License-Identifier: CC0-1.0

//! How this service states a request the framework refused before any handler ran.
//!
//! A modelled constraint is checked at the request boundary, so a value outside one never
//! reaches a handler: the framework's own walk collects the violations and asks this
//! service for the words (`Service::override_refusal`). The
//! envelope, the clause and every requirement sentence are the shared AWS rendering
//! (`service_common::validation_message`), so nothing about them is spelled twice; this
//! module decides only the six things that are this service's own:
//!
//! * the member is named as the REQUEST names it — the model's own member name
//!   ([`modelled_member_path`]), not the lowerCamel spelling the framework's walk builds
//!   its paths in. `ValidationExceptionField$Name` documents exactly that ("The member of
//!   the request that failed, as the request names it: FieldValues for a template field
//!   value, Layout, EmailTarget, Identifier, and so on",
//!   `smithy_query(query="shape",shape="ValidationExceptionField")`), and a message names
//!   the member the same way a field entry does;
//! * a clause states NO VALUE: the member and what it had to satisfy are the whole
//!   message, so a caller's own input is never echoed back into an error body. A member the
//!   request never carried is stated the same way — the `null` the framework writes in
//!   place of its value is a value half like any other, so it is dropped too
//!   ([`withholds_value`]);
//! * a `@pattern` requirement quotes the expression WITHOUT the `^`…`$` pair the model
//!   writes around it (`service_common::validation::unanchored`): what the service
//!   advertises is the expression, and the anchoring is how the model makes the match
//!   total;
//! * the clauses of ONE member are stated with that member's `@pattern` ahead of every
//!   bound on the same value ([`stated_order`]), rather than in the order the walk happens
//!   to run its checks in;
//! * a constraint declared on the ELEMENT shape of a collection member is a requirement OF
//!   THAT MEMBER, so it is stated at the member and not at the element the walk found it at
//!   ([`element_aggregate`]): one entry naming the collection, carrying the element shape's
//!   whole declared set and no `Code`, however many of its elements offended and however
//!   many of their constraints each broke. Those aggregates are stated behind the clauses of
//!   the members the request carries itself ([`stated_fields`]);
//! * an enumerated type's admissible values are LISTED in the order the layer in front of
//!   this service walks its own table of them ([`stated_value_set`]), rather than in the
//!   order the model declares the type's members.
//!
//! # The body such a refusal is carried in
//!
//! `ValidationException` carries three members, not one: `Message`, `Reason` (a
//! `ValidationExceptionReason`) and `FieldList` (a list of `ValidationExceptionField`,
//! documented as "Every field that failed, not just the first"), and the shape's docs say a
//! caller "branches on Reason, and where the rejection is attributable to particular fields
//! it reads FieldList rather than parsing Message"
//! (`smithy_query(query="shape",shape="ValidationException,ValidationExceptionField")`). So
//! a boundary refusal carries the same three members a refusal a handler raises carries
//! ([`crate::state::field_validation_failed`]).
//!
//! The framework's own pre-dispatch envelope can carry an error code and ONE message and
//! nothing else ([`smithy_server_runtime::Refused`]), so the seam that answers in the
//! modelled shape is an operation wrapper handed back from `Service::override_operation`:
//! [`ModelledValidation`] collects the violations with the framework's OWN deserializer and
//! constraint walk (`service_common::validation::refusing_violations`), so it cannot refuse
//! a different set of requests than the walk behind it, and serializes the model's
//! `ValidationException` through this service's own protocol. A request it does not refuse
//! is handed to the generated walk, which owns deserialize -> validate -> handle ->
//! serialize and every modelled error. `override_refusal` states the same message for
//! whatever still reaches it — a request whose routing key names no modelled operation —
//! so the wording is single-homed either way.

use std::collections::HashSet;
use std::marker::PhantomData;

use ::service_common::validation::{list_of_element, refusing_violations, unanchored};
use ::service_common::validation_message::{
    collection_clause, declares_map_member, element_constraint_set, element_set_requirement,
    envelope_over, hashed_enum_order, in_hashed_enum_order, in_pattern_first_order, requirement,
    stated_clauses,
};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, Refusal, Refused, Service, Violation, ViolationKind,
};

use crate::ops::types::{ValidationException, ValidationExceptionField};

/// The HTTP status the modelled `ValidationException` declares — `@httpError 400`, which
/// every one of this service's operations declares it with
/// (`smithy_query(query="operation",operation="GetCampaignAssetExportTask")`: `errorKind`
/// `client`). Restated here because this module serializes that error itself rather than
/// returning it through an operation's error channel.
const VALIDATION_EXCEPTION_STATUS: u16 = 400;

/// Every INPUT shape this service declares, as the generated schema statics.
///
/// What they are read for: a constraint this model declares on the ELEMENTS of a collection
/// member is stated at that MEMBER, carrying the element shape's WHOLE declared constraint
/// set ([`element_aggregate`]) — and that set is a property of the model rather than of the
/// request, because a violation carries only the constraints a value actually broke.
/// Codegen attaches a collection member's element constraints to that member's own schema,
/// so the sets are read off these shapes; the same shapes say which of those members is a
/// MAP, which a path cannot (the walk spells a map entry's key where a list element's
/// position goes).
///
/// ALL of them, not the ones one refusal happens to name: the rule holds for every
/// constrained collection of every operation, and the refusal does not say which operation
/// it came from. `grep -h 'const INPUT_SCHEMA' src/ops/*.rs` names exactly these statics.
const INPUT_SCHEMAS: &[&::aws_smithy_schema::Schema] = &[
    crate::ops::types::BATCH_CREATE_CAMPAIGN_ASSET_INPUT_SCHEMA,
    crate::ops::types::CREATE_CAMPAIGN_INPUT_SCHEMA,
    crate::ops::types::CREATE_SOCIAL_CONNECTION_AUTHORIZATION_URL_INPUT_SCHEMA,
    crate::ops::types::DEACTIVATE_CAMPAIGN_ASSET_INPUT_SCHEMA,
    crate::ops::types::DELETE_CAMPAIGN_ASSET_INPUT_SCHEMA,
    crate::ops::types::DELETE_CAMPAIGN_INPUT_SCHEMA,
    crate::ops::types::DELETE_SOCIAL_CONNECTION_INPUT_SCHEMA,
    crate::ops::types::GET_CAMPAIGN_ASSET_ACTIVATION_TASK_INPUT_SCHEMA,
    crate::ops::types::GET_CAMPAIGN_ASSET_EXPORT_TASK_INPUT_SCHEMA,
    crate::ops::types::GET_CAMPAIGN_ASSET_INPUT_SCHEMA,
    crate::ops::types::GET_CAMPAIGN_INPUT_SCHEMA,
    crate::ops::types::GET_CAMPAIGN_TEMPLATE_INPUT_SCHEMA,
    crate::ops::types::LIST_CAMPAIGNS_INPUT_SCHEMA,
    crate::ops::types::LIST_CAMPAIGN_ASSETS_INPUT_SCHEMA,
    crate::ops::types::LIST_SOCIAL_CONNECTIONS_INPUT_SCHEMA,
    crate::ops::types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::SEARCH_CAMPAIGN_TEMPLATES_INPUT_SCHEMA,
    crate::ops::types::START_CAMPAIGN_ASSET_ACTIVATION_TASK_INPUT_SCHEMA,
    crate::ops::types::START_CAMPAIGN_ASSET_EXPORT_TASK_INPUT_SCHEMA,
    crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UPDATE_CAMPAIGN_ASSET_INPUT_SCHEMA,
    crate::ops::types::UPDATE_CAMPAIGN_INPUT_SCHEMA,
];

/// The member path as the REQUEST names it, from the path a violation carries.
///
/// The framework's walk spells every member in lowerCamel (`campaignAssetExportTaskIdentifier`)
/// while this model declares every one of them in UpperCamel
/// (`CampaignAssetExportTaskIdentifier`), so each segment's first letter is raised and the
/// rest of it left exactly as the walk wrote it. A nested member and a list element keep
/// the traversal the walk reported — the enclosing members, the element's position and the
/// step into the collection, each spelled the same way
/// (`Entries.1.Member.SourceAssetTemplateIdentifier`).
///
/// Raising the first letter is this model's own spelling of a member and not a guess: the
/// model declares no member whose name begins with a lowercase letter and no `@jsonName`
/// that would re-spell one, so the lowerCamel path is the declared name with exactly that
/// one letter lowered. It declares no MAP shape either, so no segment of a path is a key
/// the caller chose, which is the one segment that must never be re-cased.
pub fn modelled_member_path(path: &str) -> String {
    path.split('.').map(raised).collect::<Vec<_>>().join(".")
}

/// One path segment with its first letter raised to the case this model spells a member
/// in. A segment that does not start with a lowercase letter — an element's position, a
/// member already spelled that way — is left exactly as the walk wrote it.
fn raised(segment: &str) -> String {
    let mut characters = segment.chars();
    match characters.next() {
        Some(first) if first.is_ascii_lowercase() => {
            first.to_ascii_uppercase().to_string() + characters.as_str()
        }
        _ => segment.to_string(),
    }
}

/// `violation` restated the way this service states it: about the member as the REQUEST
/// names it ([`modelled_member_path`]), and with an enumerated type's value set listed in
/// the order this service lists one ([`stated_value_set`]).
///
/// Nothing else is changed: the clause, its requirement and the envelope around it stay the
/// shared rendering's, so a member named this way cannot drift into a second wording of the
/// same constraint. Applied ONCE per violation, since the listing order is a permutation
/// rather than a normal form.
fn as_named(violation: &Violation) -> Violation {
    Violation {
        path: modelled_member_path(&violation.path),
        ..in_hashed_enum_order(violation)
    }
}

/// An enumerated type's admissible values in the order this service LISTS them, which is
/// not the order the model declares its members in.
///
/// The values are held by the layer in front of these services in a table keyed on each
/// value's own text, and listed by walking that table rather than the type's declaration:
/// ascending bucket, the bucket being the low bits of the value's string hash, and a bucket
/// holding two values read from the head each was pushed onto
/// ([`service_common::validation_message::hashed_enum_order`], the one derivation of it).
/// The order is computed from the declared values themselves, so it belongs to the
/// enumerated TYPE: one type is listed alike wherever it is carried, at whatever depth and
/// on whatever operation, and a type the model gains needs no row anywhere.
fn stated_value_set(declared: &[String]) -> Vec<String> {
    hashed_enum_order(declared)
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// Whether the clause for `violation` states no value at all — which it never does.
///
/// A clause of this service is the member and the requirement and nothing else: no value
/// half, whichever half the framework wrote for it. That covers both the value a PRESENT
/// member echoes and the `null` the framework writes for a member the request never
/// carried, which reads as a value of the member all the same, so a member that was absent
/// is stated the way every other member is (`Value at '<Member>' failed to satisfy
/// constraint: Member must not be null`).
///
/// Answered for every violation alike rather than per constraint class, so no class can
/// come to state a value half of its own.
fn withholds_value(_violation: &Violation) -> bool {
    true
}

/// What this service answers a boundary constraint refusal with: the modelled
/// `ValidationException` code, and the AWS envelope over one clause per member it states
/// ([`stated_fields`]).
///
/// `None` for anything that is not a constraint refusal — an unauthenticated caller keeps
/// the framework's own 403 — and for a refusal carrying no violation at all.
pub fn constraint_refusal(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    constraint_message(violations).map(|message| Refused {
        code: ValidationException::shape_name().to_string(),
        message,
    })
}

/// The violations of one refusal in the order this service states them: the members in the
/// order the validating walk found them, and within ONE member the `@pattern` it must match
/// ahead of every bound on that same value
/// ([`service_common::validation_message::in_pattern_first_order`]).
///
/// The expression is the SHAPE of the value and a `@length` bound is a measure of it, so a
/// value failing both is stated as outside the expression first and as outside the bound
/// behind it — for either bound, since a value past its ceiling and a value under its floor
/// are both measured against an expression that already does not admit them. The walk
/// itself reports a member's bounds before its expression, which is the order of the checks
/// rather than the order of the statement.
///
/// Only the ORDER changes: the clause, the member path and the requirement stay the shared
/// rendering's, and both halves of the answer — the `Message` envelope and the `FieldList`
/// entries — are built from THIS one list, so the index a code sits at and the clause at
/// that position in the sentence cannot disagree.
fn stated_order(violations: &[Violation]) -> Vec<&Violation> {
    in_pattern_first_order(violations)
}

/// The `Message` a refusal of `violations` carries: the AWS envelope
/// (`<N> validation error(s) detected: `) over the clause of each member it states, in the
/// order it states them ([`stated_fields`]).
///
/// `None` for a refusal carrying no violation at all.
fn constraint_message(violations: &[Violation]) -> Option<String> {
    envelope_over(&stated_clauses_of(&stated_fields(violations)))
}

/// The clause of each member a refusal states, in the order it states them — what the
/// `Message` envelope is rendered over.
fn stated_clauses_of(fields: &[StatedField]) -> Vec<String> {
    fields.iter().map(|field| field.clause.clone()).collect()
}

/// One member of the request a refusal reports, as BOTH halves of the answer report it: the
/// `FieldList` entry and the clause the `Message` envelope states for it.
///
/// Carried together, and built once, so an entry and the clause at that position in the
/// sentence can never report different things.
#[derive(Debug)]
struct StatedField {
    /// The member as the REQUEST names it ([`modelled_member_path`]).
    name: String,
    /// What that member had to satisfy.
    requirement: String,
    /// The `ValidationExceptionFieldCode` naming the constraint class, where the model
    /// declares one for it ([`field_code`]).
    code: Option<String>,
    /// The clause the `Message` envelope states this member with.
    clause: String,
}

/// Every member a refusal of `violations` states, in the order it states them.
///
/// A constraint declared on the ELEMENT shape of a collection member is a requirement of
/// that MEMBER, so a value one of its elements broke is stated at the member
/// ([`element_aggregate`]) and not at the element: ONE entry naming the collection, however
/// many of its elements the walk reported and however many of their constraints each broke.
/// Every other violation keeps the member the walk reported it at, down to the member of a
/// structure element.
///
/// The members the request itself carries are stated FIRST, in the order the walk found them
/// ([`stated_order`]), and the collection aggregates behind them: a collection's clause is
/// not about one position of the walk's traversal, so it is appended once the per-member
/// clauses are stated rather than taking the place of the first element that offended.
fn stated_fields(violations: &[Violation]) -> Vec<StatedField> {
    let mut members: Vec<Violation> = Vec::new();
    let mut collections: Vec<StatedField> = Vec::new();
    let mut aggregated: HashSet<String> = HashSet::new();
    for violation in stated_order(violations) {
        match element_aggregate(violation) {
            Some(aggregate) => {
                // One entry per collection member, so two offending elements — and one
                // element outside two of its constraints — are one validation error.
                if aggregated.insert(aggregate.name.clone()) {
                    collections.push(aggregate);
                }
            }
            None => members.push(as_named(violation)),
        }
    }
    // The clause of each of those members is the shared rendering's, taken for the whole
    // list at once so a clause here cannot drift from the one an ungrouped refusal states.
    let clauses = stated_clauses(
        &Refusal::Invalid(members.clone()),
        unanchored,
        withholds_value,
    );
    let mut fields: Vec<StatedField> = members
        .iter()
        .zip(clauses)
        .map(|(violation, clause)| StatedField {
            name: violation.path.clone(),
            requirement: stated_requirement(violation),
            code: field_code(&violation.kind).map(str::to_string),
            clause,
        })
        .collect();
    fields.append(&mut collections);
    fields
}

/// The entry a constraint broken by one ELEMENT of a collection member earns, stated at
/// that MEMBER — and `None` for every violation that is not a scalar element's.
///
/// What the entry states is the element shape's WHOLE declared constraint set, nested inside
/// `Member must satisfy constraint: [ … ]`
/// ([`service_common::validation_message::element_set_requirement`]), and not the one
/// constraint the value happened to break: the requirement is what every element of that
/// member has to satisfy, which is a fact of the model
/// ([`service_common::validation_message::element_constraint_set`], read off
/// [`INPUT_SCHEMAS`]) rather than of the one value that missed it. Every element also has to
/// be THERE — the model declares none of these lists `@sparse` — so the set closes with that
/// requirement, stated the same way a member the request never carried states it.
///
/// No `Code`: each code the model declares names ONE constraint class (an expression, a
/// length, a set of accepted values), and the aggregate is about the member's whole set
/// rather than about the class one element broke, so an entry carrying one would report a
/// class the refusal does not single out.
fn element_aggregate(violation: &Violation) -> Option<StatedField> {
    let collection = scalar_element_collection(&violation.path)?;
    let declared = element_constraint_set(INPUT_SCHEMAS, collection)?;
    let requirements: Vec<String> = declared
        .into_iter()
        .map(stated_kind_requirement)
        .chain(std::iter::once(requirement(
            ViolationKind::MissingRequiredMember,
        )))
        .collect();
    let name = modelled_member_path(collection);
    let requirement = element_set_requirement(&requirements);
    // No value: the clause is about the member's elements rather than about the one the
    // caller sent, which is the same half a collection's own `@length` clause drops.
    let clause = collection_clause(&name, None, &requirement);
    Some(StatedField {
        name,
        requirement,
        code: None,
        clause,
    })
}

/// The collection member a violation's path names a scalar ELEMENT of, and `None` for a path
/// that names none.
///
/// The spelling alone cannot decide it: the walk gives a list element its 1-based position
/// and a MAP entry the key the caller chose, then the same step into the collection after
/// either, so a key written in digits is spelled exactly like a position. Which of the two a
/// member is, is a property of the model, and that is what is read
/// ([`service_common::validation_message::declares_map_member`] over [`INPUT_SCHEMAS`]) —
/// otherwise the clause a caller gets would be decided by the text of their own key.
fn scalar_element_collection(path: &str) -> Option<&str> {
    let collection = list_of_element(path)?;
    (!declares_map_member(INPUT_SCHEMAS, collection)).then_some(collection)
}

/// The modelled `ValidationException` for the constraints the framework found a request
/// violated: the envelope as `Message`, the class of failure as `Reason`, and one
/// `FieldList` entry per member it states.
///
/// Every failing member contributes an entry, because `FieldList` carries "every field that
/// failed, not just the first": the member as the request names it, the requirement it
/// broke, and the `ValidationExceptionFieldCode` naming that constraint class
/// ([`field_code`]). The entries and the clauses of `Message` are both taken from ONE
/// ordered list ([`stated_fields`]), so the code at an index and the clause at that position
/// in the sentence always report the same member. `Reason` is [`crate::state::VALIDATION_REASON_FIELD_VALIDATION_FAILED`]
/// — every violation the boundary walk reports is attributable to a member of the request,
/// which is what that reason states.
///
/// `None` when there is nothing to state, so the generated walk answers instead.
pub fn boundary_exception(violations: &[Violation]) -> Option<ValidationException> {
    let stated = stated_fields(violations);
    let message = envelope_over(&stated_clauses_of(&stated))?;
    Some(ValidationException {
        message,
        reason: Some(crate::state::VALIDATION_REASON_FIELD_VALIDATION_FAILED.to_string()),
        field_list: Some(stated.iter().map(field).collect()),
    })
}

/// One failing member of the request, as `ValidationExceptionField` reports it.
fn field(stated: &StatedField) -> ValidationExceptionField {
    ValidationExceptionField {
        name: stated.name.clone(),
        // No `FieldId`: that member names a template FIELD inside `FieldValues`
        // (`ValidationExceptionField$FieldId` targets `TemplateFieldId`), and a modelled
        // constraint is broken by a member of the request itself.
        field_id: None,
        message: stated.requirement.clone(),
        code: stated.code.clone(),
    }
}

/// The requirement half of a violation's clause — the `Member must …` sentence — with a
/// `@pattern` quoted the way this service quotes one ([`unanchored`]).
///
/// The sentence is the shared rendering's ([`requirement`]), so the words a `FieldList`
/// entry states and the words the `Message` states for one constraint are the same words.
/// `violation` is one already restated as this service states it ([`as_named`]), so an
/// enumerated type's value set is listed in the order it carries.
fn stated_requirement(violation: &Violation) -> String {
    requirement(match &violation.kind {
        ViolationKind::Pattern(pattern) => ViolationKind::Pattern(unanchored(pattern)),
        kind => kind.clone(),
    })
}

/// [`stated_requirement`] for a constraint CLASS read off the MODEL — the form the set of
/// requirements a collection member's elements have to satisfy is built from, which comes
/// off the model rather than off a violation and so is listed here rather than by
/// [`as_named`].
fn stated_kind_requirement(kind: ViolationKind) -> String {
    requirement(match kind {
        ViolationKind::Pattern(pattern) => ViolationKind::Pattern(unanchored(&pattern)),
        ViolationKind::EnumValue(declared) => {
            ViolationKind::EnumValue(stated_value_set(&declared))
        }
        kind => kind,
    })
}

/// The `ValidationExceptionFieldCode` that names the constraint class `kind` broke, and
/// `None` for a class the model names no code for.
///
/// A code is set only where the model DECLARES one for that class, because `Code` is "why
/// this field failed, as a value a client branches on", and each declared code's own doc
/// names the constraint it reports
/// (`smithy_query(query="shape",shape="ValidationExceptionFieldCode")`, the set restated as
/// [`crate::ops::types::VALIDATION_EXCEPTION_FIELD_CODE_VALUES`]): a value the declared
/// expression does not admit "does not match the field's `Pattern`", a value under or over
/// a declared `@length` is "shorter than the field's `MinLength`" or "longer than the
/// field's `MaxLength`", and a value the member does not accept at all — outside an
/// enumerated set, a repeated element — "is not one this member accepts".
///
/// Two classes are named by NO declared code, so the entry carries `Name` and `Message`
/// alone rather than a code that reports a different class:
///
/// * a numeric `@range` bound. Every code the model declares names a length, an
///   expression, a set of accepted values, or a file or content condition; none of them
///   reports a value's MAGNITUDE, so a page size under its floor or over its ceiling is
///   stated by its clause only;
/// * a member the request never carried, which `Reason` and the clause naming it already
///   report.
fn field_code(kind: &ViolationKind) -> Option<&'static str> {
    Some(match kind {
        ViolationKind::Pattern(_) => "PATTERN_MISMATCH",
        ViolationKind::MinLength(_) => "VALUE_TOO_SHORT",
        ViolationKind::MaxLength(_) => "VALUE_TOO_LONG",
        ViolationKind::EnumValue(_) | ViolationKind::UniqueItems => "INVALID_VALUE",
        _ => return None,
    })
}

/// Serves `O` through the modelled `ValidationException` when the request breaks a modelled
/// constraint, and hands every other request to the generated walk.
///
/// Generic over the OPERATION, not over this service: the input shape to read and the
/// schema to validate against are the operation's own, read off its `impl Operation`
/// (`O::INPUT_SCHEMA`, `O::NAME`) rather than spelled out here, so this front validates
/// exactly what the generated walk would and cannot drift from the model. One instance per
/// operation lives in `EmulatedService::validation_front`.
pub(crate) struct ModelledValidation<O>(pub(crate) PhantomData<O>);

impl<O: Operation> ErasedOperation for ModelledValidation<O> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r aws_smithy_runtime_api::http::Request,
        ctx: &'r smithy_server_runtime::OperationContext<'r>,
    ) -> BoxFuture<'r, aws_smithy_runtime_api::http::Response> {
        Box::pin(async move {
            let protocol = svc.definition().wire_protocol(req).protocol();
            // Both refusal classes — a `@required` member absent, found while READING the
            // request, and a value outside a declared constraint, found while walking the
            // one that was read — come from the shared collector, so this front cannot
            // find a different set from the walk behind it. It is empty for a failure that
            // is not a refusal (a body the codec cannot read at all), which that walk
            // answers itself.
            let violations = refusing_violations::<O>(protocol, req);
            if let Some(exception) = boundary_exception(&violations) {
                return protocol
                    .serialize_error(
                        &exception,
                        &crate::ops::types::SCHEMA_VALIDATION_EXCEPTION,
                        ValidationException::shape_name(),
                        VALIDATION_EXCEPTION_STATUS,
                    )
                    .unwrap_or_else(|error| svc.definition().framework_error_response(error, req));
            }
            // Nothing this front states: run the generated deserialize -> validate ->
            // handle -> serialize walk, which also renders a refusal this front declined
            // through `override_refusal`. Reached through the routing table rather than
            // through `override_operation`, which would route straight back here. The walk
            // reads and validates the body again — the price of answering a refusal in the
            // modelled shape, paid once per request on a body the transport has already
            // bounded.
            match svc.definition().routing_table().get(O::NAME) {
                Some(operation) => operation.run(svc, req, ctx).await,
                None => svc.definition().routing_error_response(req),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the member a refusal names is the member as the request names it, at whatever
    /// depth the walk reported it.
    #[test]
    fn a_member_is_named_as_the_request_names_it() {
        // (case, the path the framework's walk reports, the member as the request names it)
        let rows: [(&str, &str, &str); 6] = [
            (
                "a top-level member",
                "campaignAssetExportTaskIdentifier",
                "CampaignAssetExportTaskIdentifier",
            ),
            ("a one-word member", "catalog", "Catalog"),
            ("a paged read's page size", "maxResults", "MaxResults"),
            (
                "a member of a list element",
                "entries.1.member.sourceAssetTemplateIdentifier",
                "Entries.1.Member.SourceAssetTemplateIdentifier",
            ),
            (
                "a member of a nested structure",
                "layout.selected",
                "Layout.Selected",
            ),
            (
                "a member already spelled as the model declares it",
                "Catalog",
                "Catalog",
            ),
        ];
        for (case, reported, expected) in rows {
            let actual = modelled_member_path(reported);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a constraint-failure message states the member and the requirement and
    /// nothing of the value the caller sent, with a `@pattern` quoted unanchored.
    #[test]
    fn a_clause_states_the_requirement_and_no_submitted_value() {
        // (case, the violation, the message the refusal carries)
        let rows: [(&str, Violation, &str); 4] = [
            (
                "a pattern the model anchors",
                Violation {
                    path: "campaignAssetExportTaskIdentifier".to_string(),
                    kind: ViolationKind::Pattern("^etsk-[A-Za-z0-9]{13}$".to_string()),
                    value: Some("etsk-k01e987b7a35!".to_string()),
                    sensitive: false,
                },
                "1 validation error detected: Value at 'CampaignAssetExportTaskIdentifier' failed \
                 to satisfy constraint: Member must satisfy regular expression pattern: \
                 etsk-[A-Za-z0-9]{13}",
            ),
            (
                "a value outside an enumerated set",
                Violation {
                    path: "catalog".to_string(),
                    kind: ViolationKind::EnumValue(vec![
                        "AWS".to_string(),
                        "Sandbox".to_string(),
                    ]),
                    value: Some("sandbox".to_string()),
                    sensitive: false,
                },
                // The set as this service LISTS it, which is not the order the model
                // declares the type's members in (see `stated_value_set`).
                "1 validation error detected: Value at 'Catalog' failed to satisfy constraint: \
                 Member must satisfy enum value set: [Sandbox, AWS]",
            ),
            (
                "a page size above the declared ceiling",
                Violation {
                    path: "maxResults".to_string(),
                    kind: ViolationKind::MaxValue("100".to_string()),
                    value: Some("101".to_string()),
                    sensitive: false,
                },
                "1 validation error detected: Value at 'MaxResults' failed to satisfy constraint: \
                 Member must have value less than or equal to 100",
            ),
            (
                "a member the request never carried",
                Violation {
                    path: "catalog".to_string(),
                    kind: ViolationKind::MissingRequiredMember,
                    value: None,
                    sensitive: false,
                },
                // No value half, the same as every other clause: the `null` the framework
                // writes for a member that was not there is dropped with it.
                "1 validation error detected: Value at 'Catalog' failed to satisfy \
                 constraint: Member must not be null",
            ),
        ];
        for (case, violation, expected) in rows {
            let refused = constraint_refusal(&Refusal::Invalid(vec![violation]))
                .unwrap_or_else(|| panic!("case {case:?}: expected a stated refusal"));
            assert_eq!(
                (refused.code.as_str(), refused.message.as_str()),
                ("ValidationException", expected),
                "case {case:?}: expected {expected:?}, got {:?}",
                refused.message
            );
        }
    }

    /// RULE: a field entry carries a `ValidationExceptionFieldCode` only for a constraint
    /// class the model declares a code for. A numeric `@range` bound and a member the
    /// request never carried are named by none of the declared codes, so those entries
    /// carry `Name` and `Message` alone.
    #[test]
    fn a_field_entry_carries_a_code_only_where_the_model_declares_one() {
        // (case, the member the walk reports, its constraint class, the code the entry
        // carries). Every code asserted here is checked against the model-derived
        // VALIDATION_EXCEPTION_FIELD_CODE_VALUES below.
        let rows: [(&str, &str, ViolationKind, Option<&str>); 8] = [
            (
                "a value outside the declared expression",
                "identifier",
                ViolationKind::Pattern("tmpl-[0-9a-z]{13}".to_string()),
                Some("PATTERN_MISMATCH"),
            ),
            (
                "a value under the declared length floor",
                "nextToken",
                ViolationKind::MinLength(1),
                Some("VALUE_TOO_SHORT"),
            ),
            (
                "a value over the declared length ceiling",
                "identifier",
                ViolationKind::MaxLength(18),
                Some("VALUE_TOO_LONG"),
            ),
            (
                "a value outside an enumerated set",
                "catalog",
                ViolationKind::EnumValue(vec!["AWS".to_string(), "Sandbox".to_string()]),
                Some("INVALID_VALUE"),
            ),
            (
                "a collection carrying a repeated element",
                "states",
                ViolationKind::UniqueItems,
                Some("INVALID_VALUE"),
            ),
            (
                "a value under the declared range floor",
                "maxResults",
                ViolationKind::MinValue("1".to_string()),
                None,
            ),
            (
                "a value over the declared range ceiling",
                "maxResults",
                ViolationKind::MaxValue("100".to_string()),
                None,
            ),
            (
                "a member the request never carried",
                "catalog",
                ViolationKind::MissingRequiredMember,
                None,
            ),
        ];
        for (case, reported, kind, expected) in rows {
            let stated = stated_fields(&[Violation {
                path: reported.to_string(),
                kind,
                value: None,
                sensitive: false,
            }]);
            let entry = field(
                stated
                    .first()
                    .unwrap_or_else(|| panic!("case {case:?}: expected a stated entry")),
            );
            let actual = entry.code.as_deref();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            if let Some(code) = actual {
                assert!(
                    crate::ops::types::VALIDATION_EXCEPTION_FIELD_CODE_VALUES.contains(&code),
                    "case {case:?}: {code:?} is not a value the modelled \
                     ValidationExceptionFieldCode declares"
                );
            }
        }
    }

    /// RULE: within one member the `@pattern` clause is stated before every bound on the
    /// same value, with the members left in the order the walk found them.
    #[test]
    fn a_members_pattern_is_stated_before_its_other_requirements() {
        let about = |path: &str, kind: ViolationKind| Violation {
            path: path.to_string(),
            kind,
            value: Some("whatever the caller sent".to_string()),
            sensitive: false,
        };
        /// One case: its name, the violations as the walk reports them, and the clause
        /// order they are stated in, each clause as (member, constraint class).
        type Case = (&'static str, Vec<Violation>, Vec<(&'static str, &'static str)>);

        let rows: [Case; 5] = [
            (
                "a length floor broken with the pattern",
                vec![
                    about("searchText", ViolationKind::MinLength(1)),
                    about("searchText", ViolationKind::Pattern("^[^x]+$".to_string())),
                ],
                vec![("SearchText", "pattern"), ("SearchText", "minLength")],
            ),
            (
                "a length ceiling broken with the pattern",
                vec![
                    about("identifier", ViolationKind::MaxLength(18)),
                    about(
                        "identifier",
                        ViolationKind::Pattern("^tmpl-[0-9a-z]{13}$".to_string()),
                    ),
                ],
                vec![("Identifier", "pattern"), ("Identifier", "maxLength")],
            ),
            (
                "both bounds broken with the pattern",
                vec![
                    about("identifier", ViolationKind::MinLength(18)),
                    about("identifier", ViolationKind::MaxLength(18)),
                    about("identifier", ViolationKind::Pattern("^t$".to_string())),
                ],
                vec![
                    ("Identifier", "pattern"),
                    ("Identifier", "minLength"),
                    ("Identifier", "maxLength"),
                ],
            ),
            (
                "two members, one of them broken twice",
                vec![
                    about("maxResults", ViolationKind::MaxValue("100".to_string())),
                    about("nextToken", ViolationKind::MinLength(1)),
                    about("nextToken", ViolationKind::Pattern("^.+$".to_string())),
                ],
                vec![
                    ("MaxResults", "maxValue"),
                    ("NextToken", "pattern"),
                    ("NextToken", "minLength"),
                ],
            ),
            (
                "one member broken once, which nothing moves",
                vec![about(
                    "catalog",
                    ViolationKind::EnumValue(vec!["AWS".to_string()]),
                )],
                vec![("Catalog", "enumValue")],
            ),
        ];
        for (case, violations, expected) in rows {
            let stated: Vec<(String, &str)> = stated_order(&violations)
                .into_iter()
                .map(|violation| {
                    (
                        modelled_member_path(&violation.path),
                        match violation.kind {
                            ViolationKind::Pattern(_) => "pattern",
                            ViolationKind::MinLength(_) => "minLength",
                            ViolationKind::MaxLength(_) => "maxLength",
                            ViolationKind::MaxValue(_) => "maxValue",
                            ViolationKind::EnumValue(_) => "enumValue",
                            _ => "other",
                        },
                    )
                })
                .collect();
            let actual: Vec<(&str, &str)> = stated
                .iter()
                .map(|(member, class)| (member.as_str(), *class))
                .collect();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            // And the FieldList entries of the same refusal sit in that same order, so a
            // code's index and the clause at that position in the sentence agree.
            let exception = boundary_exception(&violations)
                .unwrap_or_else(|| panic!("case {case:?}: expected a stated exception"));
            let entries: Vec<(&str, &str)> = exception
                .field_list
                .as_deref()
                .unwrap_or_default()
                .iter()
                .map(|entry| (entry.name.as_str(), entry.message.as_str()))
                .collect();
            for (position, (member, message)) in entries.iter().enumerate() {
                let clause = format!("Value at '{member}' failed to satisfy constraint: {message}");
                let before = exception.message.find(&clause).unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected the clause {clause:?} in {:?}",
                        exception.message
                    )
                });
                let later: Vec<usize> = entries[position + 1..]
                    .iter()
                    .filter_map(|(member, message)| {
                        exception.message.find(&format!(
                            "Value at '{member}' failed to satisfy constraint: {message}"
                        ))
                    })
                    .collect();
                assert!(
                    later.iter().all(|at| *at > before),
                    "case {case:?}: the entry at {position} is stated out of order in {:?}",
                    exception.message
                );
            }
        }
    }

    /// RULE: a refusal that is not about the request's own shape keeps the framework's
    /// wording, so an unauthenticated caller is not restated as a validation failure.
    #[test]
    fn a_refusal_that_is_not_a_constraint_failure_is_left_alone() {
        assert!(
            constraint_refusal(&Refusal::Unauthenticated).is_none(),
            "case \"an unauthenticated caller\": expected the framework's own wording, got a \
             stated refusal"
        );
        assert!(
            constraint_refusal(&Refusal::Invalid(Vec::new())).is_none(),
            "case \"no violation at all\": expected the framework's own wording, got a stated \
             refusal"
        );
    }
}
