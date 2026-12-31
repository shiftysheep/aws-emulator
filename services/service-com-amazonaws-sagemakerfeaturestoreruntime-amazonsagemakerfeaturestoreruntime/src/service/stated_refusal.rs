// SPDX-License-Identifier: CC0-1.0

//! How this data plane states the refusal of a request that broke a modelled constraint:
//! the two halves the framework's own walk cannot state, and the one expression it declares
//! and does not apply.
//!
//! # The rules
//!
//! * A constraint broken by an ELEMENT of a modelled list is reported by the framework once
//!   per offending element, at `<list>.<position>.member`, naming only the constraint that
//!   element broke. AWS states ONE clause at the LIST member instead: it quotes the whole
//!   list the request carried and nests every requirement the ELEMENT shape declares inside
//!   `Member must satisfy constraint: [ … ]`, in the model's order. So one list whose
//!   elements are at fault is ONE validation error about one member, however many of its
//!   elements broke however many of its requirements, and a client reading the member path
//!   is pointed at a member of its own request.
//! * A clause quotes the value the request carried, in FULL: the framework's walk renders a
//!   value into a clause through a ceiling of its own (a bounded prefix plus
//!   `... [<n> bytes]`) and a collection as the count of its elements, neither of which any
//!   caller sent.
//! * `ValueAsString` is modelled `@pattern ".*"`, and the validator in front of Feature Store
//!   measures such an expression against the WHOLE value with a `.` matching no line
//!   terminator — so a value carrying a line break does not match it and is refused as
//!   invalid input. The framework's own walk SEARCHES the expression
//!   (`vendor/smithy-schema-server/src/constraints.rs`, read-only from here), and `.*` finds
//!   its empty match in every string, so such a value reaches a handler and the mutation it
//!   carries is applied.
//!
//! # Why a wrapper
//!
//! [`smithy_server_runtime::Service::override_refusal`] is handed the violations ALONE,
//! never the request they were found in: the collection a grouped clause quotes, the bytes
//! the walk elided and an expression applied to the request's own values are all out of
//! reach there. [`super::QuotingSubmittedCollections`] has the request, which is why this is
//! read from it.
//!
//! # What is this service's own
//!
//! Only WHICH class the validator applies to WHICH declared expression ([`applied_class`]),
//! WHICH requirement set a grouped clause nests ([`element_set`], read off this model's own
//! shapes) and how the expression inside one is rendered ([`nested_expression`]). Everything
//! else is the tree's: the collecting walk, the restoring rules and the grouping come from
//! `service_common`, each clause is the framework's own `Violation::message`, and the status
//! and the error body come from the framework's refusal channel.

use std::collections::HashMap;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::Schema;
use ::service_common::quoted_refusals::restored_values_and_collections;
use ::service_common::unapplied_patterns::{
    stated_together, violations_outside_the_applied_class, AdmittedValues, NestedBodyShapes,
};
use ::service_common::validation::{
    refusing_violations_with_printed_mapped_echoes_redacting_quoting_up_to, PrintedMembers,
    SubmittedEcho,
};
use ::service_common::validation_message::{
    aws_validation_refusal_over_elements_stating_quoting_withholding, element_constraint_set,
    element_set_requirement, requirement,
};
use ::smithy_server_runtime::{Operation, Refusal, Service, Violation, ViolationKind};

/// The modelled expression a member whose value is OPAQUE to this service carries:
/// `ValueAsString`, the shape of every record value, record identifier and event time this
/// data plane takes (`smithy_query(query="shape", shape="ValueAsString")` —
/// `@length 0..358400`, `@pattern ".*"`).
const OPEN_EXPRESSION: &str = ".*";

/// The characters a `.` does not match: the line terminators of the expression grammar the
/// validator in front of this service evaluates with — the line feed and carriage return,
/// the next-line character, and the line and paragraph separators.
const LINE_TERMINATORS: [char; 5] = ['\n', '\r', '\u{0085}', '\u{2028}', '\u{2029}'];

/// What the open expression ADMITS where it has to account for the WHOLE value: a value of
/// any length carrying no line terminator, since every character of it has to be matched by
/// a `.` and a `.` matches none of them.
fn carries_no_line_terminator(value: &str) -> bool {
    !value.contains(LINE_TERMINATORS)
}

/// The class this service's validator holds a member to, keyed by the expression the MODEL
/// declares for that member, and `None` for an expression it applies as published.
///
/// The ONE entry is the open expression above: every other expression this model declares
/// (`FeatureGroupNameOrArn`, `FeatureName`) states a grammar of its own, anchored at both
/// ends, which the framework's own walk already applies to the whole value.
fn applied_class(declared: &str) -> Option<AdmittedValues> {
    (declared == OPEN_EXPRESSION).then_some(carries_no_line_terminator as AdmittedValues)
}

/// The structures this model carries BELOW an operation input's own members, each named by
/// the member path it sits at.
///
/// A member schema carries its member's name and type rather than its target shape's
/// members, so the values inside a posted record — `FeatureValue$ValueAsString` and the
/// elements of its `ValueAsStringList`, every one of them a `ValueAsString` — are reached
/// only once the shape holding them is named. The member paths are the ones a violation is
/// reported at, with the collection steps between them read over by the shared walk, so one
/// entry covers every element of the list at that member.
const NESTED_BODY_SHAPES: NestedBodyShapes = &[
    // `PutRecordRequest$Record` and `BatchWriteRecordEntry$Record`.
    ("record", &crate::ops::types::FeatureValue::SCHEMA),
    ("entries.record", &crate::ops::types::FeatureValue::SCHEMA),
    // `UpdateRecordRequest$Features`, which targets the same `Record` shape.
    ("features", &crate::ops::types::FeatureValue::SCHEMA),
    // `BatchGetRecordRequest$Identifiers`, whose `RecordIdentifiersValueAsString` holds
    // `ValueAsString` elements.
    ("identifiers", &crate::ops::types::BatchGetRecordIdentifier::SCHEMA),
];

/// The shapes a grouped clause reads an element constraint set off: every shape of this
/// model that DECLARES a collection member whose elements carry constraints — the operation
/// inputs and the structures their bodies nest.
///
/// The set itself is never written here: it is read off these schemas
/// ([`element_constraint_set`]), so the bounds, the value set and the expression a clause
/// nests are the model's and a model refresh needs no edit.
const ELEMENT_SET_SHAPES: &[&Schema] = &[
    &crate::ops::types::FeatureValue::SCHEMA,
    &crate::ops::types::BatchGetRecordIdentifier::SCHEMA,
    &crate::ops::types::BatchWriteRecordEntry::SCHEMA,
    crate::ops::types::GET_RECORD_INPUT_SCHEMA,
    crate::ops::types::PUT_RECORD_INPUT_SCHEMA,
    crate::ops::types::UPDATE_RECORD_INPUT_SCHEMA,
    crate::ops::types::DELETE_RECORD_INPUT_SCHEMA,
];

/// The members a STRUCTURE quoted inside a clause is printed with: none stated, so every one
/// of them is printed over the members its own shape declares.
const PRINTED_MEMBERS: PrintedMembers = &[];

/// The longest value this model declares: `ValueAsString`'s `@length` maximum
/// (`smithy_query(query="shape", shape="ValueAsString")`), which is also the maximum of
/// every record identifier, event time and feature value this data plane takes.
const LONGEST_DECLARED_VALUE: usize = 358_400;

/// How many member POSITIONS of one request may hold a rendering of one such value: the
/// value itself, the list it is an element of, the structure that list is a member of, and
/// the batch member that structure is an element of — the deepest nesting this model
/// declares (`BatchGetRecordRequest$Identifiers`) — plus one, so the brackets, separators and
/// member names each of those renderings adds around the value are covered too.
const POSITIONS_HOLDING_ONE_VALUE: usize = 5;

/// The largest value one clause of this service's refusals quotes.
///
/// A clause quotes the value that broke a constraint as the request carried it, and a clause
/// stated at a LIST member quotes the whole list — so the ceiling has to admit a value one
/// character past [`LONGEST_DECLARED_VALUE`] and every rendering the walk holds on the way to
/// it ([`POSITIONS_HOLDING_ONE_VALUE`]). It is read off the model and never from the request,
/// and past it the framework's own count summary stands, which is the fail-safe direction.
const MAX_QUOTED: usize = POSITIONS_HOLDING_ONE_VALUE * LONGEST_DECLARED_VALUE;

/// How this service refuses `req` before `Op`'s handler runs, or `None` for a request no
/// constraint of this model refuses — which leaves it to the operation.
///
/// Only the two collecting walks are about `Op` at all: the deciding below takes the
/// operation's input SCHEMA as a value, so it is ONE compiled body for every operation this
/// layer wraps rather than one per operation.
pub(super) fn refusal<Op: Operation>(svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
    let protocol = svc.definition().protocol();
    // ONE read of the request for the violations, the value each clause may quote and the
    // collections a grouped clause states — all three from the walk that owns every bound on
    // them.
    let (walked, collections) =
        refusing_violations_with_printed_mapped_echoes_redacting_quoting_up_to::<Op>(
            protocol,
            req,
            super::MAX_ECHO_POSITIONS,
            PRINTED_MEMBERS,
            MAX_QUOTED,
        );
    let outside = violations_outside_the_applied_class::<Op>(
        protocol,
        req,
        applied_class,
        NESTED_BODY_SHAPES,
    );
    // A clause stated at a COLLECTION quotes the collection that member held, which the walk
    // above renders as it collects — but a request the model's own constraints do not refuse
    // at all leaves that walk nothing to render, so a value only the applied class refuses
    // would be stated at its list with no value half. That one case reads the request's
    // rendered positions on their own, under the same bounds the walk states.
    let collections = if collections.is_empty() && !outside.is_empty() {
        ::service_common::validation::submitted_request_rendered_lists::<Op>(protocol, req)
    } else {
        collections
    };
    stated_refusal(
        <Op as Operation>::INPUT_SCHEMA,
        walked,
        outside,
        &collections,
        svc,
        req,
    )
}

/// [`refusal`] once the request has been READ: the violations the two walks found and the
/// collections the first recorded, stated against the operation's input schema as a VALUE —
/// the one body of that statement, with nothing in it about the operation's own type.
fn stated_refusal(
    schema: &'static Schema,
    walked: Vec<(Violation, SubmittedEcho)>,
    outside: Vec<(Violation, SubmittedEcho)>,
    collections: &HashMap<String, String>,
    svc: &dyn Service,
    req: &RtRequest,
) -> Option<RtResponse> {
    if walked.is_empty() && outside.is_empty() {
        return None;
    }
    // A clause quotes the bytes the caller sent: the value half the framework's walk elided,
    // and the collection it stored its own count summary of, are both restored through the
    // tree's one statement of those two rules.
    let restored = restored_values_and_collections(walked);
    // The violations of an expression the boundary declares and does not apply are stated
    // WITH the ones it did find, so a request breaking both is one counted refusal with a
    // clause for each, and the members are stated in the order the input shape declares them.
    let applied: Vec<Violation> = outside
        .into_iter()
        .map(|(violation, _echo)| violation)
        .collect();
    let violations = stated_together(schema, restored, applied);
    let refused = aws_validation_refusal_over_elements_stating_quoting_withholding(
        &Refusal::Invalid(violations.clone()),
        super::as_this_service_quotes_it,
        |member| collections.get(member).cloned(),
        // Nothing is withheld: this model marks no member `@sensitive`, so every clause
        // states the value it is about.
        |_| false,
        element_set,
    );
    Some(svc.definition().refusal_response(
        ::aws_smithy_schema_server::ProtocolError::Invalid(violations),
        refused,
        req,
    ))
}

/// The requirement a clause stated at the collection member `collection` nests: every
/// requirement the ELEMENT shape of that member declares, inside
/// `Member must satisfy constraint: [ … ]` — or `None` for a member no shape of this model
/// declares an element constraint set for, which keeps the framework's own clause.
///
/// `collection` is the member path the clause is stated at, so a collection nested inside a
/// batch entry or a posted feature value is looked up by its own member NAME — the last
/// segment — in the shapes that declare it ([`ELEMENT_SET_SHAPES`]).
fn element_set(collection: &str) -> Option<String> {
    let member = collection.split('.').next_back()?;
    let declared = element_constraint_set(ELEMENT_SET_SHAPES, member)?;
    let requirements: Vec<String> = declared.into_iter().map(stated_requirement).collect();
    Some(element_set_requirement(&requirements))
}

/// One requirement of an element shape as this service states it: the framework's own
/// sentence for the constraint, with a `@pattern` rendered as [`nested_expression`] renders
/// one.
fn stated_requirement(kind: ViolationKind) -> String {
    match kind {
        ViolationKind::Pattern(pattern) => {
            requirement(ViolationKind::Pattern(nested_expression(&pattern)))
        }
        other => requirement(other),
    }
}

/// A `@pattern` as a NESTED requirement quotes it: the expression the model declares, with a
/// whole-expression end anchor dropped.
///
/// The other of the two renderings this service's refusals carry. A clause stated at a member
/// the walk reported quotes the expression with the whole anchor PAIR dropped (see the module
/// docs of [`super`]); the requirement set nested at a collection member quotes the
/// expression as the model writes it, opening `^` included, with only the trailing `$`
/// dropped — so a client re-applying the nested expression gets one anchored where the model
/// anchors it. The MATCH is untouched either way: the framework still checks the fully
/// anchored pattern the model declares.
fn nested_expression(pattern: &str) -> String {
    super::without_end_anchor(pattern).unwrap_or(pattern).to_owned()
}

#[cfg(test)]
mod tests {
    use super::{applied_class, carries_no_line_terminator, element_set, nested_expression};

    /// RULE: the open expression admits a value of any length that carries no line
    /// terminator, and nothing else. The rows span the terminators the grammar names and the
    /// values around them.
    #[test]
    fn the_open_expression_admits_no_line_terminator() {
        // (case, value, whether the class admits it)
        let rows = [
            ("an empty value", "", true),
            ("plain text", "disk full on node seven", true),
            ("punctuation and spaces", "  C1 / 2024-01-01T00:00:00Z  ", true),
            ("a tab", "two\tcolumns", true),
            ("an embedded line feed", "disk full\non node seven", false),
            ("a trailing line feed", "2024-01-01T00:00:00Z\n", false),
            ("a leading line feed", "\nC1", false),
            ("a carriage return", "C1\r", false),
            ("the next-line character", "C1\u{0085}", false),
            ("the line separator", "C1\u{2028}", false),
            ("the paragraph separator", "C1\u{2029}", false),
        ];
        for (case, value, admitted) in rows {
            let actual = carries_no_line_terminator(value);
            assert_eq!(
                actual, admitted,
                "case {case:?}: expected the class to answer {admitted}, got {actual} for \
                 {value:?}"
            );
        }
    }

    /// RULE: the class is applied to the OPEN expression alone; every other expression this
    /// model declares is the boundary's own to apply.
    #[test]
    fn only_the_open_expression_carries_an_applied_class() {
        let open = applied_class(".*");
        assert!(
            open.is_some_and(|admits| !admits("a\nb") && admits("ab")),
            "case \"the open expression\": expected the line-terminator class"
        );
        for declared in [
            "^[a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,63}$",
            r"^(arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:[0-9]{12}:feature-group/)?([a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,63})$",
            "",
        ] {
            assert!(
                applied_class(declared).is_none(),
                "case {declared:?}: expected no applied class"
            );
        }
    }

    /// RULE: a `@pattern` nested in an element requirement set keeps the opening `^` the
    /// model writes and loses a trailing `$`; an escaped dollar is a literal and stays.
    #[test]
    fn a_nested_expression_loses_only_its_end_anchor() {
        // (case, as the model writes it, as a nested requirement quotes it)
        let rows = [
            (
                "a feature name",
                "^[a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,63}$",
                "^[a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,63}",
            ),
            ("the open expression", ".*", ".*"),
            ("anchored at the start only", "^arn:", "^arn:"),
            ("an escaped trailing dollar", r"^cost\$", r"^cost\$"),
            ("the empty expression", "", ""),
        ];
        for (case, modelled, expected) in rows {
            let actual = nested_expression(modelled);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the requirement set a grouped clause nests is read off the model, for every
    /// collection-of-scalars member this service's inputs declare — whatever path it is
    /// reached by — and no other member earns one.
    ///
    /// The expected sets are the element shapes' own declarations
    /// (`smithy_query(query="shape", shape="RecordIdentifiers,FeatureNames,ValueAsStringList,
    /// TargetStores")`): `ValueAsString` (`@length 0..358400`, `@pattern ".*"`),
    /// `FeatureName` (`@length 1..64`, its anchored expression) and the `TargetStore` enum.
    #[test]
    fn a_collection_member_nests_the_element_shapes_declared_set() {
        const VALUE_AS_STRING: &str = "Member must satisfy constraint: [Member must have length \
            less than or equal to 358400, Member must have length greater than or equal to 0, \
            Member must satisfy regular expression pattern: .*]";
        const FEATURE_NAME: &str = "Member must satisfy constraint: [Member must have length less \
            than or equal to 64, Member must have length greater than or equal to 1, Member must \
            satisfy regular expression pattern: ^[a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,63}]";
        const TARGET_STORE: &str = "Member must satisfy constraint: [Member must satisfy enum \
            value set: [OnlineStore, OfflineStore]]";
        // (case, the member path a clause is stated at, the set it nests)
        let rows = [
            ("a requested feature name", "featureNames", Some(FEATURE_NAME)),
            (
                "a feature name requested per batch identifier",
                "identifiers.2.member.featureNames",
                Some(FEATURE_NAME),
            ),
            (
                "a batched record identifier",
                "identifiers.1.member.recordIdentifiersValueAsString",
                Some(VALUE_AS_STRING),
            ),
            (
                "a collection feature value",
                "features.1.member.valueAsStringList",
                Some(VALUE_AS_STRING),
            ),
            (
                "a collection feature value inside a batch entry",
                "entries.3.member.record.2.member.valueAsStringList",
                Some(VALUE_AS_STRING),
            ),
            ("a target store", "targetStores", Some(TARGET_STORE)),
            (
                "a target store inside a batch entry",
                "entries.1.member.targetStores",
                Some(TARGET_STORE),
            ),
            // A list whose elements are STRUCTURES declares no element constraints, and a
            // scalar member is not a collection at all: both keep the framework's clause.
            ("a posted record", "record", None),
            ("a feature group name", "featureGroupName", None),
            ("a member no shape declares", "nothingDeclaresThis", None),
        ];
        for (case, path, expected) in rows {
            let actual = element_set(path);
            assert_eq!(
                actual.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
