// SPDX-License-Identifier: CC0-1.0

//! What `Ref` returns for one of the Amazon AppStream 2.0 APPLICATION-and-IDENTITY estate
//! types that publishes a read-only value, and what `Fn::GetAtt` reads off it — one concern of
//! [`super`], carried here so that family's rows live together and the table beside them stays
//! inside the line bound this project holds a file to.
//!
//! An APP BLOCK and an APPLICATION are each identified by the ARN that service builds around
//! the name their declaration states: "Ref returns the ARN", which is also the one read-only
//! value either type publishes beside the instant it was created. The ARN is a function of the
//! name, the account and the Region, so it is computed here rather than waited for
//! ([`crate::state::provisioner::appstream_estate`] reads it back off the create's own answer).
//!
//! An ENTITLEMENT publishes no ARN at all — it is the `(StackName, Name)` pair that service
//! keys one by, which [`crate::state::template::composite_identity_properties`] makes its
//! physical id — and the two instants of its clock are that service's own report of it, which
//! only it can state. So is an app block's and an application's `CreatedTime`: each of those is
//! the stand-in a published return value only the owning service can produce carries
//! ([`service_assigned_document`]), re-pointed at what that service answered once the resource
//! exists.
//!
//! A USER publishes no ARN of its own making either: its physical id is the
//! `(UserName, AuthenticationType)` identity of the pool member, and the ARN its `Arn`
//! attribute carries is the one Amazon AppStream 2.0 built for that identity — a value only
//! that service can produce, so it stands in here the same way and the provisioner re-points it
//! at the ARN that service's own read of the user answered
//! ([`crate::state::provisioner::appstream_estate`]).
//!
//! The family's other three types publish no read-only value, so they have no row here: their
//! `Ref` is the composite identity their declaration states and `Fn::GetAtt` against one yields
//! no value.

use super::*;

use crate::state::provisioner::appstream_estate::{
    APPLICATION_ARN_PATH, APPSTREAM_APPLICATION, APPSTREAM_APP_BLOCK, APPSTREAM_ARN_NAMESPACE,
    APPSTREAM_ENTITLEMENT, APPSTREAM_USER, APP_BLOCK_ARN_PATH, ARN_ATTRIBUTE,
    CREATED_TIME_ATTRIBUTE, LAST_MODIFIED_TIME_ATTRIBUTE,
};

/// What `Ref` returns for a resource of one of these four types, and what `Fn::GetAtt` reads
/// off it.
///
/// `name` is the physical name the naming rules computed for the resource, and `attributes` is
/// the map the caller is building for it, so a row here adds to the one map every row of the
/// table adds to.
pub(super) fn appstream_estate_return_values(
    resource_type: &str,
    name: &str,
    region: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    // The ENTITLEMENT: no ARN, and the two instants its clock carries are that service's own.
    // Its physical id is the pair it is keyed by, which the composite-identity rule gives it,
    // so the name the naming rules computed is what stands in for it until then.
    if resource_type == APPSTREAM_ENTITLEMENT {
        for attribute in [CREATED_TIME_ATTRIBUTE, LAST_MODIFIED_TIME_ATTRIBUTE] {
            attributes.insert(
                attribute.to_string(),
                service_assigned_document(name, attribute),
            );
        }
        return (name.to_string(), attributes);
    }
    // The USER: the ARN of a pool identity is Amazon AppStream 2.0's own, so it stands in
    // until that service has reported the user it created. The physical id is the identity the
    // declaration states, which the composite-identity rule gives it.
    if resource_type == APPSTREAM_USER {
        attributes.insert(
            ARN_ATTRIBUTE.to_string(),
            service_assigned_document(name, ARN_ATTRIBUTE),
        );
        return (name.to_string(), attributes);
    }
    // The APP BLOCK and the APPLICATION: the ARN that service builds around the declared name
    // is the identity its `Ref` returns and the value of its one ARN attribute, and the instant
    // it was created is that service's own.
    let path = if resource_type == APPSTREAM_APP_BLOCK {
        APP_BLOCK_ARN_PATH
    } else {
        APPLICATION_ARN_PATH
    };
    debug_assert!(
        resource_type == APPSTREAM_APP_BLOCK || resource_type == APPSTREAM_APPLICATION,
        "only the three types this row serves reach it"
    );
    let arn = ::emulator_server::emulator_arn(
        APPSTREAM_ARN_NAMESPACE,
        region,
        &format!("{path}/{name}"),
    );
    attributes.insert(ARN_ATTRIBUTE.to_string(), arn.clone());
    attributes.insert(
        CREATED_TIME_ATTRIBUTE.to_string(),
        service_assigned_document(name, CREATED_TIME_ATTRIBUTE),
    );
    (arn, attributes)
}
