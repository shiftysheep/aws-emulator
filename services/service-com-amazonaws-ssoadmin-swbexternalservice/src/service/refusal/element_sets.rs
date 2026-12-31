// SPDX-License-Identifier: CC0-1.0

//! Where this service reports a constraint one ELEMENT of a collection broke, and what the
//! clause about it requires.
//!
//! RULE: a constraint broken by an element of a LIST is reported at the member the LIST sat
//! at — never at the offending element, and with no position in the path — and it requires
//! the element shape's WHOLE declared constraint set, nested inside
//! `Member must satisfy constraint: [ … ]` in the order a set is stated: the `@length`
//! maximum, then its minimum, then the `@pattern`. So a caller whose list carries one value
//! outside the expression is told every bound and expression an element has to satisfy,
//! rather than the one constraint the walk happened to evaluate first, and the clause names a
//! member the request really carried.
//!
//! It is a property of the MODEL and not of any operation: the set is read off the member's
//! own schema ([`element_constraint_set`], this tree's one reading of those sets, which
//! codegen attaches a collection member's element constraints to) over every operation input
//! of this service and the shapes those inputs nest ([`DECLARING_SHAPES`]), so every
//! constrained list of every operation is reported this way at any depth, and nothing here is
//! keyed to one request's shape. A list whose ELEMENTS declare no constraint of their own —
//! every list of STRUCTURES in this model, whose members keep their own paths and their own
//! clauses, and a list of unconstrained strings — is not grouped at all.
//!
//! Nothing about the WORDING lives here: the nesting sentence is the shared home's
//! ([`element_set_requirement`]), each requirement inside it is the framework's own
//! ([`requirement`]) over the one rendering this service chooses — an expression quoted as
//! this service publishes it ([`super::pattern_requirement`]) — and the clause around the set
//! is the one [`super::refused`] states for every refused member of this service.
//!
//! A LIST element and a MAP entry are spelled alike (the walk gives an element its 1-based
//! position and an entry the key the caller chose, then the same `member` step after either),
//! so which of the two a member is, is read off the MODEL ([`declares_map_member`]) rather
//! than off the text of a key: a map's entry keeps the clause it earns however that key is
//! written.

use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::constraints::ViolationKind;
use ::service_common::validation::list_of_element;
use ::service_common::validation_message::{
    declares_map_member, element_constraint_set, element_set_requirement, requirement,
};

/// The shapes of this model whose own members a clause of this class is looked up in: every
/// operation INPUT shape, and the shapes those inputs NEST that declare a collection member.
///
/// ALL of the inputs rather than the ones a recorded refusal happens to name: the rule holds
/// for every constrained collection of every operation
/// (`grep -h 'super::types::.*_INPUT_SCHEMA' src/ops/*.rs` names exactly these, one per
/// operation file). The nested shapes are needed beside them because codegen attaches a
/// collection member's element constraints to that member's OWN schema, which for a member of
/// a nested structure lives on THAT shape's schema rather than on the operation input's — so a
/// nested member is looked up by its own name here (`grep -n 'Vec<' src/ops/types/*.rs` over
/// the shapes an input reaches names them).
///
/// One missing from this list is not a wrong clause, only a clause stating the constraint that
/// failed rather than the element shape's whole set; a member two of them declare with
/// DIFFERENT element sets resolves to nothing, which leaves the framework's own clause, because
/// a refusal does not say which operation it came from.
const DECLARING_SHAPES: &[&Schema] = {
    use crate::ops::types;

    &[
        types::ADD_REGION_INPUT_SCHEMA,
        types::ATTACH_CUSTOMER_MANAGED_POLICY_REFERENCE_TO_PERMISSION_SET_INPUT_SCHEMA,
        types::ATTACH_MANAGED_POLICY_TO_PERMISSION_SET_INPUT_SCHEMA,
        types::CREATE_ACCOUNT_ASSIGNMENT_INPUT_SCHEMA,
        types::CREATE_APPLICATION_ASSIGNMENT_INPUT_SCHEMA,
        types::CREATE_APPLICATION_INPUT_SCHEMA,
        types::CREATE_INSTANCE_ACCESS_CONTROL_ATTRIBUTE_CONFIGURATION_INPUT_SCHEMA,
        types::CREATE_INSTANCE_INPUT_SCHEMA,
        types::CREATE_PERMISSION_SET_INPUT_SCHEMA,
        types::CREATE_TRUSTED_TOKEN_ISSUER_INPUT_SCHEMA,
        types::DELETE_ACCOUNT_ASSIGNMENT_INPUT_SCHEMA,
        types::DELETE_APPLICATION_ACCESS_SCOPE_INPUT_SCHEMA,
        types::DELETE_APPLICATION_ASSIGNMENT_INPUT_SCHEMA,
        types::DELETE_APPLICATION_AUTHENTICATION_METHOD_INPUT_SCHEMA,
        types::DELETE_APPLICATION_GRANT_INPUT_SCHEMA,
        types::DELETE_APPLICATION_INPUT_SCHEMA,
        types::DELETE_INLINE_POLICY_FROM_PERMISSION_SET_INPUT_SCHEMA,
        types::DELETE_INSTANCE_ACCESS_CONTROL_ATTRIBUTE_CONFIGURATION_INPUT_SCHEMA,
        types::DELETE_INSTANCE_INPUT_SCHEMA,
        types::DELETE_PERMISSION_SET_INPUT_SCHEMA,
        types::DELETE_PERMISSIONS_BOUNDARY_FROM_PERMISSION_SET_INPUT_SCHEMA,
        types::DELETE_TRUSTED_TOKEN_ISSUER_INPUT_SCHEMA,
        types::DESCRIBE_ACCOUNT_ASSIGNMENT_CREATION_STATUS_INPUT_SCHEMA,
        types::DESCRIBE_ACCOUNT_ASSIGNMENT_DELETION_STATUS_INPUT_SCHEMA,
        types::DESCRIBE_APPLICATION_ASSIGNMENT_INPUT_SCHEMA,
        types::DESCRIBE_APPLICATION_INPUT_SCHEMA,
        types::DESCRIBE_APPLICATION_PROVIDER_INPUT_SCHEMA,
        types::DESCRIBE_INSTANCE_ACCESS_CONTROL_ATTRIBUTE_CONFIGURATION_INPUT_SCHEMA,
        types::DESCRIBE_INSTANCE_INPUT_SCHEMA,
        types::DESCRIBE_PERMISSION_SET_INPUT_SCHEMA,
        types::DESCRIBE_PERMISSION_SET_PROVISIONING_STATUS_INPUT_SCHEMA,
        types::DESCRIBE_REGION_INPUT_SCHEMA,
        types::DESCRIBE_TRUSTED_TOKEN_ISSUER_INPUT_SCHEMA,
        types::DETACH_CUSTOMER_MANAGED_POLICY_REFERENCE_FROM_PERMISSION_SET_INPUT_SCHEMA,
        types::DETACH_MANAGED_POLICY_FROM_PERMISSION_SET_INPUT_SCHEMA,
        types::GET_APPLICATION_ACCESS_SCOPE_INPUT_SCHEMA,
        types::GET_APPLICATION_ASSIGNMENT_CONFIGURATION_INPUT_SCHEMA,
        types::GET_APPLICATION_AUTHENTICATION_METHOD_INPUT_SCHEMA,
        types::GET_APPLICATION_GRANT_INPUT_SCHEMA,
        types::GET_APPLICATION_SESSION_CONFIGURATION_INPUT_SCHEMA,
        types::GET_INLINE_POLICY_FOR_PERMISSION_SET_INPUT_SCHEMA,
        types::GET_PERMISSIONS_BOUNDARY_FOR_PERMISSION_SET_INPUT_SCHEMA,
        types::LIST_ACCOUNT_ASSIGNMENT_CREATION_STATUS_INPUT_SCHEMA,
        types::LIST_ACCOUNT_ASSIGNMENT_DELETION_STATUS_INPUT_SCHEMA,
        types::LIST_ACCOUNT_ASSIGNMENTS_FOR_PRINCIPAL_INPUT_SCHEMA,
        types::LIST_ACCOUNT_ASSIGNMENTS_INPUT_SCHEMA,
        types::LIST_ACCOUNTS_FOR_PROVISIONED_PERMISSION_SET_INPUT_SCHEMA,
        types::LIST_APPLICATION_ACCESS_SCOPES_INPUT_SCHEMA,
        types::LIST_APPLICATION_ASSIGNMENTS_FOR_PRINCIPAL_INPUT_SCHEMA,
        types::LIST_APPLICATION_ASSIGNMENTS_INPUT_SCHEMA,
        types::LIST_APPLICATION_AUTHENTICATION_METHODS_INPUT_SCHEMA,
        types::LIST_APPLICATION_GRANTS_INPUT_SCHEMA,
        types::LIST_APPLICATION_PROVIDERS_INPUT_SCHEMA,
        types::LIST_APPLICATIONS_INPUT_SCHEMA,
        types::LIST_CUSTOMER_MANAGED_POLICY_REFERENCES_IN_PERMISSION_SET_INPUT_SCHEMA,
        types::LIST_INSTANCES_INPUT_SCHEMA,
        types::LIST_MANAGED_POLICIES_IN_PERMISSION_SET_INPUT_SCHEMA,
        types::LIST_PERMISSION_SET_PROVISIONING_STATUS_INPUT_SCHEMA,
        types::LIST_PERMISSION_SETS_INPUT_SCHEMA,
        types::LIST_PERMISSION_SETS_PROVISIONED_TO_ACCOUNT_INPUT_SCHEMA,
        types::LIST_REGIONS_INPUT_SCHEMA,
        types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
        types::LIST_TRUSTED_TOKEN_ISSUERS_INPUT_SCHEMA,
        types::PROVISION_PERMISSION_SET_INPUT_SCHEMA,
        types::PUT_APPLICATION_ACCESS_SCOPE_INPUT_SCHEMA,
        types::PUT_APPLICATION_ASSIGNMENT_CONFIGURATION_INPUT_SCHEMA,
        types::PUT_APPLICATION_AUTHENTICATION_METHOD_INPUT_SCHEMA,
        types::PUT_APPLICATION_GRANT_INPUT_SCHEMA,
        types::PUT_APPLICATION_SESSION_CONFIGURATION_INPUT_SCHEMA,
        types::PUT_INLINE_POLICY_TO_PERMISSION_SET_INPUT_SCHEMA,
        types::PUT_PERMISSIONS_BOUNDARY_TO_PERMISSION_SET_INPUT_SCHEMA,
        types::REMOVE_REGION_INPUT_SCHEMA,
        types::TAG_RESOURCE_INPUT_SCHEMA,
        types::UNTAG_RESOURCE_INPUT_SCHEMA,
        types::UPDATE_APPLICATION_INPUT_SCHEMA,
        types::UPDATE_INSTANCE_ACCESS_CONTROL_ATTRIBUTE_CONFIGURATION_INPUT_SCHEMA,
        types::UPDATE_INSTANCE_INPUT_SCHEMA,
        types::UPDATE_PERMISSION_SET_INPUT_SCHEMA,
        types::UPDATE_TRUSTED_TOKEN_ISSUER_INPUT_SCHEMA,
        // The attribute value whose `Source` list an ABAC configuration carries, under the
        // configuration member of either attribute-configuration write.
        types::ACCESS_CONTROL_ATTRIBUTE_VALUE_SCHEMA,
        // An instance's network access controls: three lists of constrained scalars, under
        // the `NetworkConfiguration` member of an instance update.
        types::NETWORK_CONFIGURATION_INFO_SCHEMA,
        // The audiences a trusted token issuer is authorized for, under an application
        // grant's JWT-bearer configuration.
        types::AUTHORIZED_TOKEN_ISSUER_SCHEMA,
        // The redirect locations an authorization-code grant admits. Its element shape
        // declares no constraint of its own, so nothing is read for it; it is named here so
        // the list of collection-carrying nested shapes is the whole one.
        types::AUTHORIZATION_CODE_GRANT_SCHEMA,
        // The one MAP member this model declares, so an entry of it is never read as a list
        // position (see the module header). Its values are structures, so no element set is
        // declared for it either way.
        types::RESOURCE_SERVER_CONFIG_SCHEMA,
    ]
};

/// The collection member a clause about `path` is stated at and the requirement it nests, or
/// `None` for a violation this service leaves at its own path: one that names no list element,
/// one at an entry of a member this model declares a MAP, and one whose element shape declares
/// no constraint set to state.
pub(super) fn stated_at(path: &str) -> Option<(&str, String)> {
    let collection = list_of_element(path)?;
    let requirements: Vec<String> = element_constraints(collection)?
        .into_iter()
        .map(stated_requirement)
        .collect();
    Some((collection, element_set_requirement(&requirements)))
}

/// Every constraint the ELEMENT shape of the collection member `collection` declares, in the
/// order a clause states them.
///
/// A member of an operation INPUT is looked up by its whole path, a member of a nested
/// structure by its own name — the last segment of that path — because that is the shape its
/// element constraints live on.
fn element_constraints(collection: &str) -> Option<Vec<ViolationKind>> {
    if declares_a_map(collection) {
        return None;
    }
    element_constraint_set(DECLARING_SHAPES, collection).or_else(|| {
        let (_, nested) = collection.rsplit_once('.')?;
        element_constraint_set(DECLARING_SHAPES, nested)
    })
}

/// Whether this model declares `collection` a MAP member, by either of the two names the set
/// itself is looked up under.
fn declares_a_map(collection: &str) -> bool {
    declares_map_member(DECLARING_SHAPES, collection)
        || collection
            .rsplit_once('.')
            .is_some_and(|(_, nested)| declares_map_member(DECLARING_SHAPES, nested))
}

/// One constraint of an element shape as this service states that requirement: the
/// framework's own sentence, with a `@pattern` quoted as this service publishes the
/// expression — so a requirement nested in a collection's clause and the same requirement on
/// a member of its own read alike.
fn stated_requirement(kind: ViolationKind) -> String {
    match kind {
        ViolationKind::Pattern(pattern) => super::pattern_requirement(&pattern),
        other => requirement(other),
    }
}

#[cfg(test)]
mod tests {
    use ::aws_smithy_schema_server::constraints::path;
    use ::serde_json::Value;
    use ::std::collections::{BTreeMap, BTreeSet};

    use super::*;

    /// This service's own Smithy model, as the shape map a member's target is read from.
    /// Read at test time rather than embedded: no non-test build needs the JSON.
    fn model() -> Value {
        let path = ::std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("smithy-model/com-amazonaws-ssoadmin-swbexternalservice.json");
        let text = ::std::fs::read_to_string(&path).expect("this service's own Smithy model");
        ::serde_json::from_str(&text).expect("a Smithy JSON AST model")
    }

    /// Whether a shape declares a constraint of its own — the traits an element set is read
    /// off ([`element_constraints_declared`]'s sources, as the model AST spells them).
    fn declares_a_constraint(shape: &Value) -> bool {
        ["smithy.api#length", "smithy.api#range", "smithy.api#pattern", "smithy.api#enum"]
            .iter()
            .any(|trait_id| !shape["traits"][trait_id].is_null())
            || shape["type"] == "enum"
    }

    /// Every shape a request can reach: the operation inputs and, transitively, the shapes
    /// their members target — the shapes a violation path can name a member of.
    fn request_shapes(shapes: &serde_json::Map<String, Value>) -> BTreeSet<String> {
        let mut pending: Vec<String> = shapes
            .values()
            .filter(|shape| shape["type"] == "operation")
            .filter_map(|operation| operation["input"]["target"].as_str())
            .map(str::to_owned)
            .collect();
        let mut reached: BTreeSet<String> = BTreeSet::new();
        while let Some(id) = pending.pop() {
            if !reached.insert(id.clone()) {
                continue;
            }
            let Some(shape) = shapes.get(&id) else {
                continue;
            };
            let targets = shape["members"]
                .as_object()
                .into_iter()
                .flat_map(|members| members.values())
                .chain([&shape["member"], &shape["value"]])
                .filter_map(|member| member["target"].as_str());
            pending.extend(targets.map(str::to_owned));
        }
        reached
    }

    /// GUARD on [`DECLARING_SHAPES`]: every list member a shape a REQUEST can reach declares,
    /// whose ELEMENT shape carries a constraint of its own, resolves a set — unless two of
    /// those shapes declare that member name with DIFFERENT element shapes, where the set is
    /// not a property of the member path at all and the clause keeps the requirement the walk
    /// reported for the request that was actually made.
    ///
    /// The members come from the MODEL rather than from a second hand-written list, so a shape
    /// left out of [`DECLARING_SHAPES`] fails here instead of silently falling back to the one
    /// constraint a request happened to break.
    #[test]
    fn every_constrained_list_member_of_a_request_resolves_its_element_set() {
        let model = model();
        let shapes = model["shapes"].as_object().expect("the model's shapes");

        // The member name a clause is looked up by -> the element shapes the shapes declaring
        // that name carry.
        let mut constrained: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for id in request_shapes(shapes) {
            let Some(members) = shapes.get(&id).and_then(|shape| shape["members"].as_object())
            else {
                continue;
            };
            for (name, member) in members {
                let Some(list) = shapes.get(member["target"].as_str().unwrap_or_default()) else {
                    continue;
                };
                if list["type"] != "list" {
                    continue;
                }
                let element = list["member"]["target"].as_str().unwrap_or_default();
                if shapes.get(element).is_some_and(declares_a_constraint) {
                    constrained
                        .entry(path::member(name))
                        .or_default()
                        .insert(element.to_owned());
                }
            }
        }

        assert!(
            constrained.len() >= 6,
            "expected the model's lists of constrained elements, got {constrained:?}"
        );
        for (member, elements) in constrained {
            let stated = element_constraints(&member);
            if elements.len() == 1 {
                assert!(
                    stated.is_some(),
                    "case {member:?}: expected its element constraint set to resolve — add the \
                     shape declaring it to DECLARING_SHAPES"
                );
                continue;
            }
            assert!(
                stated.is_none(),
                "case {member:?}: shapes declare it with the element shapes {elements:?}, so no \
                 one set is true of every request carrying it, got {stated:?}"
            );
        }
    }
}
