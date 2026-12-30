// SPDX-License-Identifier: CC0-1.0

//! The two IAM Identity Center identity-store rows — the group an `AWS::IdentityStore::Group`
//! declares and the membership an `AWS::IdentityStore::GroupMembership` declares — carried in a
//! file of their own so [`super`] stays inside the line bound this project holds a file to.

use super::*;

/// What `Ref` returns for one of the two identity-store resources, and what `Fn::GetAtt` reads
/// off it.
///
/// Either type's primary identifier is COMPOSITE — the identifier the store minted together with
/// the store it was minted in, since that identifier names no resource on its own — so "Ref
/// returns" that pair joined with [`COMPOSITE_IDENTITY_SEPARATOR`]
/// ([`identitystore_resources::identity`]), which is also the resource's physical id, while
/// `Fn::GetAtt` reads the BARE identifier under the one attribute the type publishes.
///
/// The identity store DRAWS that identifier: `CreateGroup` takes no identifier at all and
/// `CreateGroupMembership` only the group and the member it binds, and each answers the
/// `ResourceId` it assigned — an 8-4-4-4-12 hexadecimal value
/// (`^(arn:aws[a-z-]*:identitystore:::(user|group|membership)/)?([0-9a-f]{10}-|)[A-Fa-f0-9]{8}-…`).
/// So the value here is a STAND-IN of that form, which `super::provisioning` re-points at the
/// identifier the create really answered
/// ([`crate::state::provisioning::identitystore_resources`]). The store is the declaration's own
/// value, reported as the resource itself reports it.
pub(super) fn row(
    resource_type: &str,
    properties: &Value,
    name: &str,
    scope: &Scope<'_>,
    budget: &mut Budget,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let identifier = generated_uuid(resource_type, name);
    let attribute = if resource_type == IDENTITYSTORE_GROUP_MEMBERSHIP {
        identitystore_resources::MEMBERSHIP_ID_ATTRIBUTE
    } else {
        identitystore_resources::GROUP_ID_ATTRIBUTE
    };
    attributes.insert(attribute.to_string(), identifier.clone());
    let identity_store_id = properties
        .get("IdentityStoreId")
        .and_then(|value| text(value, scope, 0, budget))
        .unwrap_or_default();
    (
        identitystore_resources::identity(&identifier, &identity_store_id),
        attributes,
    )
}
