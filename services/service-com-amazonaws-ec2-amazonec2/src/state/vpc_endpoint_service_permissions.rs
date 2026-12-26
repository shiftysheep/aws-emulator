// SPDX-License-Identifier: CC0-1.0

//! Which consumers may connect to an endpoint service the account offers: the permissions
//! `ModifyVpcEndpointServicePermissions` grants and revokes, and
//! `DescribeVpcEndpointServicePermissions` reports.
//!
//! "You can add or remove permissions for service consumers (Amazon Web Services accounts,
//! users, and IAM roles) to connect to your endpoint service"
//! (`ModifyVpcEndpointServicePermissions`), so a permission is a record of its own — one per
//! principal and permission type, under the service it was granted on — rather than a member of
//! the service configuration: it carries an id of its own
//! (`AllowedPrincipal$ServicePermissionId`) that a reader reports and a grant mints.
//!
//! A permission is held as the modelled [`AllowedPrincipal`] shape itself, so the grant that
//! wrote one and every read that reports it answer with the same members and nothing a writer
//! set can be dropped on the way out. The reply a grant carries
//! (`ModifyVpcEndpointServicePermissionsResult$AddedPrincipals`) is the modelled
//! [`AddedPrincipal`] — the same members without the tag set — so it is PROJECTED from the
//! stored record ([`added_principal`]) rather than assembled beside it.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every other
//! primitive there.

use super::*;
// The modelled shapes a permission is held and reported as. Named here because this module
// reaches the service's shapes through `super::*`, which re-exports only the ones the store's
// own records are already built from.
use crate::ops::types::{AddedPrincipal, AllowedPrincipal};

/// The id prefix of one endpoint service permission ("the ID of the service permission",
/// `AllowedPrincipal$ServicePermissionId`) — the `vpce-` family's own extension for a
/// permission, as [`VPC_ENDPOINT_SERVICE_ID_PREFIX`] extends it for a service.
pub const VPC_ENDPOINT_SERVICE_PERMISSION_ID_PREFIX: &str = "vpce-perm";

/// "`vpc-endpoint` - Principals can create VPC endpoints that connect to the endpoint service"
/// (`ModifyVpcEndpointServicePermissionsRequest$PermissionType`), and the DEFAULT that member
/// publishes ("Default: `vpc-endpoint`").
pub const PERMISSION_TYPE_VPC_ENDPOINT: &str = "vpc-endpoint";

/// "`transit-gateway-attachment` - Principals can create transit gateway attachments that
/// connect to the endpoint service"
/// (`ModifyVpcEndpointServicePermissionsRequest$PermissionType`).
pub const PERMISSION_TYPE_TRANSIT_GATEWAY_ATTACHMENT: &str = "transit-gateway-attachment";

/// Every permission type a request may name, from the catalog the member is drawn from:
///
/// ```text
/// smithy_query(query="shape",shape="PermissionType",model_path="services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json")
/// ```
pub const PERMISSION_TYPES: [&str; 2] = [
    PERMISSION_TYPE_VPC_ENDPOINT,
    PERMISSION_TYPE_TRANSIT_GATEWAY_ATTACHMENT,
];

/// The value that names every principal rather than one: "to grant permissions to all
/// principals, specify an asterisk (*)"
/// (`ModifyVpcEndpointServicePermissionsRequest$AddAllowedPrincipals`).
pub const EVERY_PRINCIPAL: &str = "*";

/// The suffix of an Amazon Web Services SERVICE principal — the form a service, rather than an
/// account or an IAM identity, is named by.
const AWS_SERVICE_PRINCIPAL_SUFFIX: &str = ".amazonaws.com";

/// The service an AWS Organizations ARN names, in the service position of that ARN.
const ORGANIZATIONS_ARN_SERVICE: &str = "organizations";

/// The resource prefixes of the two AWS Organizations ARNs a permission may name — the
/// organization itself and one organizational unit of it.
const ORGANIZATIONS_RESOURCE_PREFIXES: [&str; 2] = ["organization/", "ou/"];

/// The resource prefix of an IAM USER's ARN (`arn:aws:iam::<account>:user/<name>`).
const IAM_USER_RESOURCE_PREFIX: &str = "user/";

/// "All" — the principal type of the value that names every principal
/// ([`EVERY_PRINCIPAL`]), from the catalog `AllowedPrincipal$PrincipalType` is drawn from
/// (`smithy_query(query="shape",shape="PrincipalType")`).
pub const PRINCIPAL_TYPE_ALL: &str = "All";

/// "Service" — the principal type of an Amazon Web Services service principal, from that same
/// catalog.
pub const PRINCIPAL_TYPE_SERVICE: &str = "Service";

/// "OrganizationUnit" — the principal type of an AWS Organizations ARN, from that same catalog.
pub const PRINCIPAL_TYPE_ORGANIZATION_UNIT: &str = "OrganizationUnit";

/// "Account" — the principal type of an account's root user
/// (`arn:aws:iam::<account>:root`), from that same catalog.
pub const PRINCIPAL_TYPE_ACCOUNT: &str = "Account";

/// "User" — the principal type of an IAM user's ARN, from that same catalog.
pub const PRINCIPAL_TYPE_USER: &str = "User";

/// "Role" — the principal type of an IAM role's ARN, from that same catalog.
pub const PRINCIPAL_TYPE_ROLE: &str = "Role";

/// Every principal type a reported permission may carry, from that same catalog — the values
/// `DescribeVpcEndpointServicePermissions` documents its `principal-type` filter over ("the
/// principal type (All | Service | OrganizationUnit | Account | User | Role)").
pub const PRINCIPAL_TYPES: [&str; 6] = [
    PRINCIPAL_TYPE_ALL,
    PRINCIPAL_TYPE_SERVICE,
    PRINCIPAL_TYPE_ORGANIZATION_UNIT,
    PRINCIPAL_TYPE_ACCOUNT,
    PRINCIPAL_TYPE_USER,
    PRINCIPAL_TYPE_ROLE,
];

/// The [`PERMISSION_TYPES`] member `requested` names, or `None` when it names none — so a
/// handler holds the request's value to the catalog and then carries the catalog's own
/// `&'static str` rather than the caller's copy of it.
pub fn permission_type(requested: &str) -> Option<&'static str> {
    PERMISSION_TYPES
        .into_iter()
        .find(|known| *known == requested)
}

/// The [`PRINCIPAL_TYPES`] member `principal` IS — "the type of principal"
/// (`AllowedPrincipal$PrincipalType`) — or `None` for a value that names no principal at all.
///
/// The one reading of a consumer principal in this crate, so the grant that stores a permission,
/// the refusal of a value that names nobody and the type a read reports cannot disagree:
///
/// * [`EVERY_PRINCIPAL`] is [`PRINCIPAL_TYPE_ALL`] — "to grant permissions to all principals,
///   specify an asterisk (*)".
/// * A service principal ([`AWS_SERVICE_PRINCIPAL_SUFFIX`]) is [`PRINCIPAL_TYPE_SERVICE`].
/// * `arn:<partition>:iam::<account>:root` is [`PRINCIPAL_TYPE_ACCOUNT`] — the spelling the
///   permission type that may be granted only to accounts names
///   (`arn:aws:iam::account-id:root`).
/// * `…:user/<name>` and `…:role/<name>` are [`PRINCIPAL_TYPE_USER`] and
///   [`PRINCIPAL_TYPE_ROLE`]. "Principal ARNs with path components aren't supported"
///   (`ModifyVpcEndpointServicePermissions`), so a name carrying a path names no principal this
///   operation takes.
/// * An AWS Organizations ARN ([`ORGANIZATIONS_RESOURCE_PREFIXES`]) is
///   [`PRINCIPAL_TYPE_ORGANIZATION_UNIT`], the one organization-shaped member of the catalog.
pub fn endpoint_service_principal_type(principal: &str) -> Option<&'static str> {
    if principal == EVERY_PRINCIPAL {
        return Some(PRINCIPAL_TYPE_ALL);
    }
    if is_service_principal(principal) {
        return Some(PRINCIPAL_TYPE_SERVICE);
    }
    let fields: Vec<&str> = principal.split(':').collect();
    let [arn, partition, service, region, account, resource] = fields.as_slice() else {
        return None;
    };
    let partition_is_well_formed = !partition.is_empty()
        && partition
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
    // Both ARN families here are GLOBAL, so the Region segment is empty, and both name the
    // account the principal belongs to — any account, the consumers of a service being other
    // accounts than the one offering it.
    let account_is_well_formed =
        !account.is_empty() && account.bytes().all(|byte| byte.is_ascii_digit());
    if *arn != "arn" || !partition_is_well_formed || !region.is_empty() || !account_is_well_formed
    {
        return None;
    }
    match *service {
        "iam" => {
            if *resource == IAM_ROOT_RESOURCE {
                return Some(PRINCIPAL_TYPE_ACCOUNT);
            }
            for (prefix, principal_type) in [
                (IAM_USER_RESOURCE_PREFIX, PRINCIPAL_TYPE_USER),
                (IAM_ROLE_RESOURCE_PREFIX, PRINCIPAL_TYPE_ROLE),
            ] {
                if let Some(name) = resource.strip_prefix(prefix) {
                    return iam_entity_name_is_well_formed(name).then_some(principal_type);
                }
            }
            None
        }
        ORGANIZATIONS_ARN_SERVICE => ORGANIZATIONS_RESOURCE_PREFIXES
            .into_iter()
            .filter_map(|prefix| resource.strip_prefix(prefix))
            .any(organization_resource_is_well_formed)
            .then_some(PRINCIPAL_TYPE_ORGANIZATION_UNIT),
        _ => None,
    }
}

/// Is `principal` an Amazon Web Services SERVICE principal — `<service>.amazonaws.com`?
fn is_service_principal(principal: &str) -> bool {
    principal
        .strip_suffix(AWS_SERVICE_PRINCIPAL_SUFFIX)
        .is_some_and(|label| {
            !label.is_empty()
                && !label.starts_with('.')
                && !label.ends_with('.')
                && label.bytes().all(|byte| {
                    byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'.'
                })
        })
}

/// Is `name` the name part of an IAM user or role ARN this operation takes — a name with NO
/// path component, bounded and spelled in the characters IAM admits in one?
///
/// "Principal ARNs with path components aren't supported"
/// (`ModifyVpcEndpointServicePermissions`), so a `/` anywhere in the part after `user/` or
/// `role/` means the ARN carries a path and names no principal this operation can grant to. The
/// length bound is the IAM quota on a user or role name, read through the same constant the
/// rest of this crate holds an IAM principal ARN to ([`IAM_PRINCIPAL_PATH_AND_NAME_MAX`]), so a
/// request cannot name an unbounded principal.
fn iam_entity_name_is_well_formed(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= IAM_PRINCIPAL_PATH_AND_NAME_MAX
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"+=,.@_-".contains(&byte))
}

/// Is `resource` the part after `organization/` or `ou/` of an AWS Organizations ARN — the
/// organization's own id, or an organizational unit's id under it?
///
/// An Organizations id is lowercase alphanumeric with `-`, and the unit form carries the
/// organization's id ahead of the unit's, so `/` separates the two rather than naming a path.
fn organization_resource_is_well_formed(resource: &str) -> bool {
    !resource.is_empty()
        && resource.len() <= IAM_PRINCIPAL_PATH_AND_NAME_MAX
        && !resource.starts_with('/')
        && !resource.ends_with('/')
        && resource
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-/".contains(&byte))
}

/// The refusal of a permission type the endpoint service a request names cannot grant: HTTP 400
/// [`INVALID_PARAMETER`], naming the type and the services it is supported for.
///
/// "`transit-gateway-attachment` … This permission type is supported only for Gateway Load
/// Balancer endpoint services" (`ModifyVpcEndpointServicePermissionsRequest$PermissionType`) —
/// the same class as [`private_dns_name_not_configured`]: the member's value cannot be honoured
/// given the state of the resource it names, rather than being wrong in itself.
pub fn permission_type_unsupported_service<E>(permission_type: &str) -> Scaffolded<E> {
    Scaffolded::service_error(
        INVALID_PARAMETER,
        400,
        format!(
            "PermissionType {permission_type} is only supported for Gateway Load Balancer \
             endpoint services"
        ),
    )
}

/// The refusal of a permission type GRANTED to a principal that is not an account: HTTP 400
/// [`INVALID_PARAMETER`], naming the type.
///
/// "You can grant it only to Amazon Web Services accounts (arn:aws:iam::account-id:root). You
/// can't grant it to users, IAM roles, organizations, organizational units, or all principals
/// (*)" (`ModifyVpcEndpointServicePermissionsRequest$PermissionType`) — the same class as
/// [`permission_type_unsupported_service`], this being the other half of what that one member
/// documents about the type.
pub fn permission_type_requires_account<E>(permission_type: &str) -> Scaffolded<E> {
    Scaffolded::service_error(
        INVALID_PARAMETER,
        400,
        format!(
            "PermissionType {permission_type} can only be granted to Amazon Web Services accounts"
        ),
    )
}

/// What storing ONE endpoint service permission retains beyond the store's per-record overhead:
/// the principal the caller named and the permission type it was granted under.
///
/// The one definition of that charge, so the grant that takes it, the revoke that gives it back
/// and the delete of the whole service agree to the byte.
pub fn vpc_endpoint_service_permission_payload_bytes(
    principal: &str,
    permission_type: &str,
) -> usize {
    STORED_RECORD_OVERHEAD_BYTES
        .saturating_add(principal.len())
        .saturating_add(permission_type.len())
}

/// The reply member a grant reports a stored permission as: "information about the added
/// principals" (`ModifyVpcEndpointServicePermissionsResult$AddedPrincipals`).
///
/// Projected from the stored [`AllowedPrincipal`] rather than assembled beside it, so the
/// permission a grant reports and the permission a later read reports cannot drift apart. The
/// tag set is the one member [`AddedPrincipal`] does not carry.
pub fn added_principal(stored: &AllowedPrincipal) -> AddedPrincipal {
    AddedPrincipal {
        principal_type: stored.principal_type.clone(),
        principal: stored.principal.clone(),
        service_permission_id: stored.service_permission_id.clone(),
        service_id: stored.service_id.clone(),
        permission_type: stored.permission_type.clone(),
    }
}

impl ComAmazonawsEc2Amazonec2State {
    /// The permission the endpoint service `service_id` holds for `principal` under
    /// `permission_type`, or `None` where it holds none.
    pub fn vpc_endpoint_service_permission(
        &self,
        service_id: &str,
        principal: &str,
        permission_type: &str,
    ) -> Option<&AllowedPrincipal> {
        self.vpc_endpoint_service_permissions
            .get(service_id)
            .and_then(|held| {
                held.get(&(principal.to_string(), permission_type.to_string()))
            })
    }

    /// Grant `principal` permission to connect to the endpoint service `service_id` under
    /// `permission_type`, and answer the permission it now holds.
    ///
    /// IDEMPOTENT: a principal that already holds this permission keeps the one it was granted,
    /// id and all — "the ID of the service permission"
    /// (`AllowedPrincipal$ServicePermissionId`) names the grant, so a repeat of the request that
    /// made it cannot mint a second id for the same grant or charge the store twice for it.
    pub fn grant_vpc_endpoint_service_permission(
        &mut self,
        service_id: &str,
        principal: &str,
        permission_type: &str,
    ) -> AllowedPrincipal {
        let key = (principal.to_string(), permission_type.to_string());
        if let Some(held) = self
            .vpc_endpoint_service_permissions
            .get(service_id)
            .and_then(|held| held.get(&key))
        {
            return held.clone();
        }
        let service_permission_id = self.next_id(VPC_ENDPOINT_SERVICE_PERMISSION_ID_PREFIX);
        let granted = AllowedPrincipal {
            // The one reading of a consumer principal, so the type stored here is the type the
            // refusal of an unreadable principal was decided on.
            principal_type: endpoint_service_principal_type(principal).map(str::to_string),
            principal: Some(principal.to_string()),
            service_permission_id: Some(service_permission_id),
            // "The tags" (`AllowedPrincipal$Tags`): a permission is minted carrying none, this
            // operation naming no tags to put on one.
            tags: Some(Vec::new()),
            service_id: Some(service_id.to_string()),
            permission_type: Some(permission_type.to_string()),
        };
        self.add_stored_bytes(vpc_endpoint_service_permission_payload_bytes(
            principal,
            permission_type,
        ));
        self.vpc_endpoint_service_permissions
            .entry(service_id.to_string())
            .or_default()
            .insert(key, granted.clone());
        granted
    }

    /// Revoke the permission the endpoint service `service_id` holds for `principal` under
    /// `permission_type`, and answer whether it held one.
    ///
    /// "Permissions are revoked for principals in this list"
    /// (`ModifyVpcEndpointServicePermissionsRequest$RemoveAllowedPrincipals`) — the permission
    /// and nothing else: an endpoint a consumer already created under it is a connection to the
    /// service in its own right, so it is left exactly as it stands.
    pub fn revoke_vpc_endpoint_service_permission(
        &mut self,
        service_id: &str,
        principal: &str,
        permission_type: &str,
    ) -> bool {
        let key = (principal.to_string(), permission_type.to_string());
        let Some(held) = self.vpc_endpoint_service_permissions.get_mut(service_id) else {
            return false;
        };
        if held.remove(&key).is_none() {
            return false;
        }
        if held.is_empty() {
            self.vpc_endpoint_service_permissions.remove(service_id);
        }
        self.release_stored_bytes(vpc_endpoint_service_permission_payload_bytes(
            principal,
            permission_type,
        ));
        true
    }

    /// Every permission the endpoint service `service_id` holds, in the order they were
    /// granted in.
    ///
    /// The order is the order of the ids a grant mints
    /// ([`VPC_ENDPOINT_SERVICE_PERMISSION_ID_PREFIX`]), which climb with every mint and are
    /// written to a fixed width, so sorting on the id is sorting on the grant order — the total
    /// order a page cursor names a position in.
    pub fn vpc_endpoint_service_permissions_of(&self, service_id: &str) -> Vec<&AllowedPrincipal> {
        let mut held: Vec<&AllowedPrincipal> = self
            .vpc_endpoint_service_permissions
            .get(service_id)
            .into_iter()
            .flat_map(::std::collections::BTreeMap::values)
            .collect();
        held.sort_by(|left, right| {
            left.service_permission_id
                .cmp(&right.service_permission_id)
        });
        held
    }

    /// Forget every permission granted on the endpoint service `service_id`, giving the store's
    /// budget back exactly what they were charged.
    ///
    /// A permission is a permission to connect to ONE service, so one naming a service this
    /// store no longer holds would be a grant on nothing: the permissions go with the service a
    /// delete takes.
    pub fn forget_vpc_endpoint_service_permissions(&mut self, service_id: &str) {
        let Some(held) = self.vpc_endpoint_service_permissions.remove(service_id) else {
            return;
        };
        let bytes: usize = held
            .keys()
            .map(|(principal, permission_type)| {
                vpc_endpoint_service_permission_payload_bytes(principal, permission_type)
            })
            .sum();
        self.release_stored_bytes(bytes);
    }
}
