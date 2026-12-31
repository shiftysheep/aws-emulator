// SPDX-License-Identifier: CC0-1.0

//! A constraint one of a LIST input's ELEMENTS broke, stated the way IAM states it: once at
//! the LIST member, over the element shape's whole declared constraint set.
//!
//! The framework's constraint walk reports such a violation at the ELEMENT it found it on —
//! `'<list>.<1-based position>.member'`, naming only the constraint that element broke —
//! because that is where the value is. IAM states it at the list MEMBER: the subject is the
//! value that member holds, which is the whole list, so the clause names the member alone and
//! states what EVERY element of it has to satisfy, nested inside
//! `Member must satisfy constraint: [ … ]`, with no position, no `member` step and no value.
//! Two consequences a caller sees: two offending elements of one list are ONE validation
//! error, and the set carries the constraints the value SATISFIED as well as the one it broke.
//!
//! That is one rule about every list of scalars this model declares rather than a rule about
//! one member, so it is applied over the violations the framework's own walk found
//! ([`super::refusal_clauses::stated_clause`]) and nothing here re-checks anything: a request
//! the walk accepts is never refused by this.
//!
//! The grouping, the nesting and the clause itself are the tree's shared ones
//! ([`::service_common::validation_message`]). What is IAM's own is read here: the set comes
//! off this model's own schemas ([`SHAPES_DECLARING_A_LIST_OF_SCALARS`]), a `@pattern` is
//! quoted as AWS publishes one for the member's shape
//! ([`super::refusal_clauses::quoted_pattern`]), an enumerated set is stated in the order IAM publishes
//! for that enum, and every element also has to be PRESENT, which is the requirement a list
//! that is not `@sparse` carries for its elements — except for the element shapes AWS is
//! recorded publishing a set of its own for ([`PUBLISHED_ELEMENT_SETS`]).

use aws_smithy_schema::Schema;
use aws_smithy_schema_server::{Violation, ViolationKind};

/// The shapes whose own members carry the element constraints a grouped clause nests.
///
/// A violation path names the constrained member in the segment before its position, and a
/// member schema carries its own traits rather than the members of the shape it targets — so
/// what is listed here is every shape of this model DECLARING a list-of-scalars member: each
/// operation input that declares one, and the structures an input nests that declare one of
/// their own (reached by their own member name, since the walk spells a nested member under
/// the shape that declares it).
///
/// SOURCE, for adding a shape: an operation input (or a structure one nests) whose model
/// declares a list member whose ELEMENT shape carries constraints —
/// `smithy_query(query="operation", operation="<the operation>")` reports the member's target
/// list, and `smithy_query(query="shape", shape="<that list>")` its member's constraints. An
/// operation this model grows such a member in needs its shape here, or its clause keeps the
/// framework's own per-element one. Where two shapes declare one member name with DIFFERENT
/// element constraints, the shared reading answers nothing for that name and the framework's
/// clause stands, because a refusal does not say which operation it came from.
const SHAPES_DECLARING_A_LIST_OF_SCALARS: &[&Schema] = &[
    // `TagKeys` (`tagKeyListType`, elements `tagKeyType`), on every untagging write.
    &crate::ops::types::UntagInstanceProfileInput::SCHEMA,
    &crate::ops::types::UntagMFADeviceInput::SCHEMA,
    &crate::ops::types::UntagOpenIDConnectProviderInput::SCHEMA,
    &crate::ops::types::UntagPolicyInput::SCHEMA,
    &crate::ops::types::UntagRoleInput::SCHEMA,
    &crate::ops::types::UntagSAMLProviderInput::SCHEMA,
    &crate::ops::types::UntagServerCertificateInput::SCHEMA,
    &crate::ops::types::UntagUserInput::SCHEMA,
    &crate::ops::types::UntagWorkloadIdentityProviderInput::SCHEMA,
    &crate::ops::types::UntagWorkloadIdentityTemplateInput::SCHEMA,
    // `ClientIDList` and `ThumbprintList` on the OIDC provider create, and `ThumbprintList`
    // again on the thumbprint update.
    &crate::ops::types::CreateOpenIDConnectProviderInput::SCHEMA,
    &crate::ops::types::UpdateOpenIDConnectProviderThumbprintInput::SCHEMA,
    // `PolicyInputList`, `PermissionsBoundaryPolicyInputList`, `ActionNames` and
    // `ResourceArns` on both simulations, and `PolicyInputList` again on the two
    // context-key reads.
    &crate::ops::types::SimulateCustomPolicyInput::SCHEMA,
    &crate::ops::types::SimulatePrincipalPolicyInput::SCHEMA,
    &crate::ops::types::GetContextKeysForCustomPolicyInput::SCHEMA,
    &crate::ops::types::GetContextKeysForPrincipalPolicyInput::SCHEMA,
    // `ServiceControlPolicyInputList`, nested in a simulation's ordered organization
    // policies, and `ContextKeyValues`, nested in either simulation's context entries.
    &crate::ops::types::OrderedOrganizationPolicyType::SCHEMA,
    &crate::ops::types::ContextEntry::SCHEMA,
    // `ServiceNamespaces` (`serviceNamespaceListType`, elements `serviceNamespaceType`).
    &crate::ops::types::ListPoliciesGrantingServiceAccessInput::SCHEMA,
    // `Filter` (`entityListType`, elements the `EntityType` enum).
    &crate::ops::types::GetAccountAuthorizationDetailsInput::SCHEMA,
    // `Values`, on each structure of this model that carries a list of replacement values.
    &crate::ops::types::ReplacementValueEntry::SCHEMA,
    &crate::ops::types::WorkloadIdentityReplacementValueEntry::SCHEMA,
    &crate::ops::types::PolicyParameter::SCHEMA,
];

/// The `@pattern` the model declares for a POLICY DOCUMENT (`policyDocumentType`), which every
/// list of policy documents this model declares carries on its elements
/// (`SimulationPolicyListType`'s member targets it). Read from the layer that owns the one
/// spelling of that text ([`super::refusal_clauses::DECLARED_PRINTABLE_TEXT_CLASS`]), which
/// several shapes of this model declare.
const POLICY_DOCUMENT_PATTERN: &str = super::refusal_clauses::DECLARED_PRINTABLE_TEXT_CLASS;

/// The expression AWS publishes for a POLICY DOCUMENT, which states the printable range in two
/// parts and leaves the C1 control block out of it
/// ([`super::refusal_clauses::PUBLISHED_POLICY_DOCUMENT_CLASS`], where the service's per-member
/// readings of a published expression live). It is quoted both inside the set stated at a list
/// of documents and in the clause for a document supplied as a member of the input itself, so
/// it is spelled once for both.
const PUBLISHED_POLICY_DOCUMENT_ELEMENT_PATTERN: &str =
    super::refusal_clauses::PUBLISHED_POLICY_DOCUMENT_CLASS;

/// The `@pattern` the model declares for the VALUE of a delegation permission's policy
/// parameter (`policyParameterValueType`, `smithy_query(query="shape",
/// shape="policyParameterValueType")`), carried on the elements of the one list of them this
/// model declares (`policyParameterValuesListType`).
const POLICY_PARAMETER_VALUE_PATTERN: &str = r"^[ -~]+$";

/// What AWS publishes about the ELEMENTS of one of this model's lists where it differs from the
/// shared reading of the element shape's declared set.
struct PublishedElementSet {
    /// The expression the ELEMENT shape declares, which is what the entry is keyed by: it
    /// identifies the element SHAPE, so one entry answers for every list of that shape this
    /// model declares and at every position one is reached.
    declared: &'static str,
    /// The expression AWS quotes inside the set, or `None` to quote the one
    /// [`super::refusal_clauses::quoted_pattern`] states for every other shape.
    published: Option<&'static str>,
    /// Whether the set also carries the requirement that an element be PRESENT.
    states_the_presence_requirement: bool,
}

/// The element sets of this model AWS is recorded publishing differently from the shared
/// reading, each keyed by the expression its element shape declares.
///
/// SOURCE, for adding an entry: AWS's own refusal of a list whose element broke one of that
/// shape's constraints, read for the two things it can differ in — the expression quoted inside
/// the set, and whether the set ends with the requirement that an element be present. An
/// element shape nobody has such a recording for is absent and is stated the shared way: the
/// expression [`super::refusal_clauses::quoted_pattern`] states for it, and the presence
/// requirement every list of this model carries, since none of them is declared `@sparse`
/// (`tests/all/collection_element_constraint_sets.rs` reads those back).
const PUBLISHED_ELEMENT_SETS: &[PublishedElementSet] = &[
    // A POLICY DOCUMENT, on every list of them this model declares — the policies a simulation
    // is given, the boundary policies beside them, the organization policies nested under one.
    // A recorded refusal of such a list states the printable range in two parts and ends with
    // the element shape's own constraints, with no presence requirement after them.
    PublishedElementSet {
        declared: POLICY_DOCUMENT_PATTERN,
        published: Some(PUBLISHED_POLICY_DOCUMENT_ELEMENT_PATTERN),
        states_the_presence_requirement: false,
    },
    // The VALUE of a delegation permission's policy parameter: a recorded refusal states the
    // expression the shared reading already quotes for it and, again, nothing after the element
    // shape's own constraints.
    PublishedElementSet {
        declared: POLICY_PARAMETER_VALUE_PATTERN,
        published: None,
        states_the_presence_requirement: false,
    },
];

/// What AWS publishes about the element set `declared`, or `None` for an element shape this
/// service states the shared way.
///
/// Decided by the element shape's own `@pattern`, so it answers for every list of that shape
/// this model declares rather than for one member.
fn published_element_set(declared: &[ViolationKind]) -> Option<&'static PublishedElementSet> {
    declared.iter().find_map(|kind| match kind {
        ViolationKind::Pattern(pattern) => PUBLISHED_ELEMENT_SETS
            .iter()
            .find(|published| published.declared == pattern),
        _ => None,
    })
}

/// The clause IAM states for `violation` when it is about a SCALAR ELEMENT of one of this
/// model's lists, and `None` for every other violation — a member of the input itself, a
/// member reached inside a structure element, a map entry, or a list this model declares no
/// element constraints for.
pub(super) fn stated_clause(violation: &Violation) -> Option<String> {
    let collection = ::service_common::validation::list_of_element(&violation.path)?;
    // The constrained member is the last segment of the collection path, declared by the
    // shape that nests it.
    let member = collection.split('.').next_back()?;
    let declared =
        ::service_common::validation_message::element_constraint_set(
            SHAPES_DECLARING_A_LIST_OF_SCALARS,
            member,
        )?;
    let published = published_element_set(&declared);
    let mut requirements: Vec<String> = declared
        .into_iter()
        .map(|kind| stated_requirement(kind, published))
        .collect();
    // ...and the requirement the list itself carries for each of its elements: none of this
    // model's lists is declared `@sparse`, so an element may not be null. An element shape
    // whose recorded set ENDS with the shape's own constraints states none
    // ([`PUBLISHED_ELEMENT_SETS`]).
    if published.is_none_or(|published| published.states_the_presence_requirement) {
        requirements.push(::service_common::validation_message::requirement(
            ViolationKind::MissingRequiredMember,
        ));
    }
    Some(::service_common::validation_message::collection_clause(
        collection,
        None,
        &::service_common::validation_message::element_set_requirement(&requirements),
    ))
}

/// One requirement of the nested set, as IAM states it: the framework's own sentence for the
/// constraint, with the two halves IAM spells differently applied — a `@pattern` quoted
/// without the pair of anchors the model writes around a whole-value expression, and an
/// enumerated set in the order IAM publishes for that enum.
///
/// `published` is what AWS publishes about this element set, where it differs from those two
/// shared readings ([`PUBLISHED_ELEMENT_SETS`]).
fn stated_requirement(kind: ViolationKind, published: Option<&PublishedElementSet>) -> String {
    let stated = match kind {
        // The CHECK ran the model's pattern as written; only the rendering quotes the
        // expression this service publishes for the shape
        // ([`super::refusal_clauses::quoted_pattern`], which owns that one reading), except
        // for an element shape AWS publishes an expression of its own for inside the set.
        ViolationKind::Pattern(pattern) => ViolationKind::Pattern(
            published
                .and_then(|published| published.published)
                .map_or_else(
                    || super::refusal_clauses::quoted_pattern(&pattern),
                    str::to_owned,
                ),
        ),
        ViolationKind::EnumValue(allowed) => ViolationKind::EnumValue(
            match super::refusal_clauses::published_enum_order(&allowed) {
                Some(published) => published.iter().map(|value| (*value).to_owned()).collect(),
                None => allowed,
            },
        ),
        other => other,
    };
    ::service_common::validation_message::requirement(stated)
}
