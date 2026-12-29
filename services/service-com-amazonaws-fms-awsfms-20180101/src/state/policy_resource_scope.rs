// SPDX-License-Identifier: CC0-1.0

//! Which RESOURCE TYPES a stored policy document puts in the policy's scope.
//!
//! A policy document states that scope in two members — `Policy$ResourceType` and
//! `Policy$ResourceTypeList` — and one value of the first member is not a
//! resource type at all but a POINTER at the second
//! ([`RESOURCE_TYPE_LIST_SENTINEL`]). Reading the two members is therefore a rule
//! rather than a field access, and it lives here, in one place, because every
//! surface that asks "which resource types does this policy name?" has to answer
//! it identically: the writer that validates a document against the types its
//! policy type permits (`PutPolicy`) and the reader that decides which of the
//! attacks Shield Advanced logged were against the resources a policy protects
//! (`GetProtectionStatus`, through [`super::shield_attacks`]) are two readings of
//! the SAME fact, so a value one of them treats as a declared resource type and
//! the other does not would have one operation protecting resources the other
//! would have refused to scope the policy to.

use super::*;

/// The `Policy$ResourceType` value that names NO resource type: it says the
/// policy's resource types are the entries of `Policy$ResourceTypeList`.
///
/// `Policy$ResourceType`'s own documentation: "To apply this policy to multiple
/// resource types, specify a resource type of `ResourceTypeList` and then specify
/// the resource types in a `ResourceTypeList`." So it is a pointer at the other
/// member, and never one of the types the policy covers.
pub const RESOURCE_TYPE_LIST_SENTINEL: &str = "ResourceTypeList";

/// Every resource type a policy document puts in the policy's scope: the
/// `Policy$ResourceType` member unless it is the
/// [`RESOURCE_TYPE_LIST_SENTINEL`], which names a resource type for nobody, plus
/// every entry of `Policy$ResourceTypeList` — "an array of `ResourceType`
/// objects. Use this only to specify multiple resource types. To specify a single
/// resource type, use `ResourceType`".
///
/// The ONE reading this service makes of a policy document's declared resource
/// types, so the document the writer validates against the types its policy type
/// permits and the document the attack reader classifies ARNs against name the
/// very same set.
pub fn policy_resource_types(policy: &Policy) -> Vec<String> {
    let mut resource_types = Vec::new();
    if policy.resource_type != RESOURCE_TYPE_LIST_SENTINEL {
        resource_types.push(policy.resource_type.clone());
    }
    resource_types.extend(policy.resource_type_list.iter().flatten().cloned());
    resource_types
}
