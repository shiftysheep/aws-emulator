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
//! that is not `@sparse` carries for its elements.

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

/// The `@pattern` the model declares for a POLICY DOCUMENT (`policyDocumentType`,
/// `smithy_query(query="shape", shape="policyDocumentType")`), which every list of policy
/// documents this model declares carries on its elements (`SimulationPolicyListType`'s member
/// targets it).
const POLICY_DOCUMENT_PATTERN: &str = r"^[\u0009\u000A\u000D\u0020-\u00FF]+$";

/// The expression AWS publishes for the ELEMENT of a list of policy documents, which states
/// the printable range in two parts and leaves the C1 control block out of it. It is the
/// expression a recorded refusal of such a list quotes, where a policy document supplied as a
/// member of the input ITSELF publishes the class the model declares — two shapes of one
/// model, published differently — so the reading is local to the element set.
const PUBLISHED_POLICY_DOCUMENT_ELEMENT_PATTERN: &str =
    r"[\u0009\u000A\u000D\u0020-\u007E\u00A1-\u00FF]+";

/// Whether `declared` is the constraint set of a POLICY DOCUMENT element.
///
/// Decided by the element shape's own `@pattern`, so it answers for every list of policy
/// documents this model declares — the policies a simulation is given, the boundary policies
/// beside them, the organization policies nested under one — rather than for one member.
fn states_a_policy_document(declared: &[ViolationKind]) -> bool {
    declared.iter().any(|kind| {
        matches!(kind, ViolationKind::Pattern(pattern) if pattern == POLICY_DOCUMENT_PATTERN)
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
    let policy_documents = states_a_policy_document(&declared);
    let mut requirements: Vec<String> = declared.into_iter().map(stated_requirement).collect();
    // ...and the requirement the list itself carries for each of its elements: none of this
    // model's lists is declared `@sparse`, so an element may not be null. A recorded refusal
    // of a list of POLICY DOCUMENTS states its set without that requirement, so the set of
    // such a list is the element shape's declared constraints and nothing beside them.
    if !policy_documents {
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
fn stated_requirement(kind: ViolationKind) -> String {
    let stated = match kind {
        // The CHECK ran the model's pattern as written; only the rendering quotes the
        // expression this service publishes for the shape
        // ([`super::refusal_clauses::quoted_pattern`], which owns that one reading), except
        // for the element of a list of POLICY DOCUMENTS, whose expression AWS publishes with
        // the printable range split in two ([`PUBLISHED_POLICY_DOCUMENT_ELEMENT_PATTERN`]).
        ViolationKind::Pattern(pattern) if pattern == POLICY_DOCUMENT_PATTERN => {
            ViolationKind::Pattern(PUBLISHED_POLICY_DOCUMENT_ELEMENT_PATTERN.to_string())
        }
        ViolationKind::Pattern(pattern) => {
            ViolationKind::Pattern(super::refusal_clauses::quoted_pattern(&pattern))
        }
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
