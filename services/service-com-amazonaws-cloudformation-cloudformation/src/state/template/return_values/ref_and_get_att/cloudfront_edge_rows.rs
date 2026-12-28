// SPDX-License-Identifier: CC0-1.0

//! What `Ref` returns for the three Amazon CloudFront EDGE-ENTITY types a template declares —
//! the connection function, the connection group and the VPC origin — and what `Fn::GetAtt`
//! reads off each. One concern of [`super`], carried here so that family's rows live together
//! and the table beside them stays inside the line bound this project holds a file to.
//!
//! CloudFront MINTS the identity of each: a template declares what the entity does, never an
//! identifier, so the id here is a STAND-IN of the namespace-labelled form that service draws
//! ([`cloudfront_namespaced_id`], [`cloudfront_vpc_origin_id`]) with the ARN built around it,
//! which the deployment re-points at what the create really answered. The status, the default
//! flag and the instants of each are that service's own report of the entity, which only it can
//! state, so each of those is the stand-in a published return value only the owning service can
//! produce carries ([`service_assigned_document`]).

use super::*;

/// What `Ref` returns for a resource of one of these three types, and what `Fn::GetAtt` reads
/// off it.
///
/// `name` is the physical name the naming rules computed for the resource, and `attributes` is
/// the map the caller is building for it, so a row here adds to the one map every row of the
/// table adds to.
pub(super) fn cloudfront_edge_return_values(
    resource_type: &str,
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    // "Ref returns the connection function's ID"; Fn::GetAtt: ConnectionFunctionArn, Id,
    // Stage, Status, CreatedTime, LastModifiedTime. CloudFront mints the `cf_`-prefixed id
    // and builds the ARN around it. The id is what the function's own describe, update,
    // publish and delete each take, and what a distribution's
    // `ConnectionFunctionAssociation` names it by, so it is the identity; the ARN is what a
    // tag call on the function takes. Its status, its stage and the two
    // instants are that service's own report of the function, which only it can state.
    if resource_type == CLOUDFRONT_CONNECTION_FUNCTION {
        let id = cloudfront_namespaced_id(
            CLOUDFRONT_CONNECTION_FUNCTION_ID_SALT,
            CLOUDFRONT_CONNECTION_FUNCTION_ID_LABEL,
            name,
        );
        attributes.insert(
            "ConnectionFunctionArn".to_string(),
            cloudfront_arn(&format!("connection-function/{id}")),
        );
        attributes.insert("Id".to_string(), id.clone());
        for attribute in ["CreatedTime", "LastModifiedTime", "Stage", "Status"] {
            attributes.insert(
                attribute.to_string(),
                service_assigned_document(name, attribute),
            );
        }
        return (id, attributes);
    }
    // "Ref returns the ID of the connection group"; Fn::GetAtt: Arn, Id, RoutingEndpoint.
    // The id is the one CloudFront mints, the ARN is built around it, and the routing
    // endpoint is the DNS name that service assigns the group
    // ([`cloudfront_routing_endpoint`]). Its status, whether it is the account's default
    // group and the two instants are that service's own report of the group, which only it
    // can state.
    if resource_type == CLOUDFRONT_CONNECTION_GROUP {
        let id = cloudfront_namespaced_id(
            CLOUDFRONT_CONNECTION_GROUP_ID_SALT,
            CLOUDFRONT_CONNECTION_GROUP_ID_LABEL,
            name,
        );
        attributes.insert(
            "Arn".to_string(),
            cloudfront_arn(&format!("connection-group/{id}")),
        );
        attributes.insert("Id".to_string(), id.clone());
        attributes.insert(
            "RoutingEndpoint".to_string(),
            cloudfront_routing_endpoint(name),
        );
        for attribute in ["CreatedTime", "IsDefault", "LastModifiedTime", "Status"] {
            attributes.insert(
                attribute.to_string(),
                service_assigned_document(name, attribute),
            );
        }
        return (id, attributes);
    }
    // "Ref returns the VPC origin ID"; Fn::GetAtt: Arn, CreatedTime, Id, LastModifiedTime,
    // Status. CloudFront mints the id in its own namespace-labelled entity form
    // ([`cloudfront_vpc_origin_id`]) and builds the ARN around it; a template declares the
    // endpoint the origin fronts, never an identifier. The status and the two instants are
    // that service's own report of the origin, which only it can state.
    let id = cloudfront_vpc_origin_id(name);
    attributes.insert(
        "Arn".to_string(),
        cloudfront_arn(&format!("{CLOUDFRONT_VPC_ORIGIN_ARN_TYPE}/{id}")),
    );
    attributes.insert("Id".to_string(), id.clone());
    for attribute in ["CreatedTime", "LastModifiedTime", "Status"] {
        attributes.insert(
            attribute.to_string(),
            service_assigned_document(name, attribute),
        );
    }
    (id, attributes)
}
