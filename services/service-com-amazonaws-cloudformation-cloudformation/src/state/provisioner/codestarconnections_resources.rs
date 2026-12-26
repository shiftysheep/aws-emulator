// SPDX-License-Identifier: CC0-1.0

//! The CONNECTION an `AWS::CodeStarConnections::Connection` declares: the link to a third-party
//! source provider the earlier endpoint of the connections API holds, created there through that
//! endpoint's own `CreateConnection`, read back through `GetConnection` and removed by
//! `DeleteConnection`.
//!
//! One file of [`super`]'s per-type arms, dispatched to by its `Provisioner`, with the type name
//! beside them so the registry of recognised types, the return-value catalogue, the
//! primary-identifier reading and the replacement rules cannot spell it differently.
//!
//! ## Why this type has arms of its own
//!
//! The connections API is published at TWO endpoints — this one and the renamed one
//! ([`super::codeconnections_resources`]) — each signing, routing and holding its resources
//! separately, and CloudFormation publishes a resource type per endpoint. A connection a stack
//! declares under this type is therefore the one THIS endpoint holds: it is what that endpoint's
//! `GetConnection` and `ListConnections` resolve, and what a pipeline's source stage signed for
//! this endpoint can use. So the type's arms differ from the renamed endpoint's in the endpoint
//! they call and in nothing else, which is why they are that module's body over this endpoint's
//! descriptor rather than a second copy of it.
//!
//! ## What the type publishes
//!
//! The ARN that endpoint MINTED for the connection — no naming rule could compute it, every later
//! call on a connection takes it, and it is both this resource's physical id and what its `Ref`
//! returns — beside the `ConnectionStatus` the connection is held in and the `OwnerAccountId` it
//! belongs to, each read off that endpoint's own report of the created connection rather than
//! computed here.
//!
//! ## What a declaration that endpoint refuses does
//!
//! Nothing here judges a declared value: every constraint is that endpoint's own — a connection
//! name is 1..32 characters, a provider type one of the values its enum admits and a `HostArn` a
//! host it holds — so a declaration outside one of them is refused BY it, and that refusal fails
//! the RESOURCE and rolls the stack back rather than publishing an ARN for a connection nothing
//! holds.

use super::*;

use super::codeconnections_resources::{self as connections, ConnectionsApi};

/// This endpoint's signing name, from its model (`sigv4Name: codestar-connections`, which is also
/// its `awsService.arnNamespace`), and the `X-Amz-Target` prefix its service shape's own name
/// gives (`CodeStar_connections_20191201`): it speaks `awsJson1_0`, so its calls ride the same
/// wire the renamed endpoint's do.
pub(in crate::state) const CODESTARCONNECTIONS_SIGNING_NAME: &str = "codestar-connections";
const CODESTARCONNECTIONS_TARGET_PREFIX: &str = "CodeStar_connections_20191201";

/// The endpoint descriptor the shared arms are run over.
const CODESTARCONNECTIONS_API: ConnectionsApi = ConnectionsApi {
    signing_name: CODESTARCONNECTIONS_SIGNING_NAME,
    target_prefix: CODESTARCONNECTIONS_TARGET_PREFIX,
};

/// The resource type this module provisions, as the CloudFormation resource and property types
/// reference spells it.
pub(in crate::state) const CODESTARCONNECTIONS_CONNECTION: &str =
    "AWS::CodeStarConnections::Connection";

/// The error code this endpoint answers for a value one of its enums does not admit — the code the
/// boundary refusal of such a request carries — which its resource provider maps to no class of
/// its own, so a refusal under it is reported as a service that failed
/// ([`super::Provisioner::handler_error_class`]).
pub(in crate::state) const CODESTARCONNECTIONS_VALIDATION_EXCEPTION: &str = "ValidationException";

/// Create the connection an `AWS::CodeStarConnections::Connection` declares, so a client that
/// deployed the stack finds it in that endpoint's own `GetConnection` and `ListConnections` — and
/// can hand the published ARN to a pipeline's source stage — rather than reading nothing back for
/// it.
///
/// The body is the one the renamed endpoint's connection arm runs
/// ([`connections::create_connection`]), over THIS endpoint: the type's properties, the attributes
/// it publishes and the call that makes the resource are the same on both, so stating them twice
/// could only let the two drift.
pub(super) async fn create_codestarconnections_connection(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    connections::create_connection(CODESTARCONNECTIONS_API, ctx, region, resource, propagated).await
}

/// Delete the connection a stack created, addressed by the ARN it was created under — this
/// resource's physical id. A connection that endpoint no longer holds is already in the state the
/// delete asks for, so a later `GetConnection` on the ARN answers that endpoint's own absence.
pub(super) async fn delete_codestarconnections_connection(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    connections::delete_connection(CODESTARCONNECTIONS_API, ctx, region, physical_resource_id).await
}

/// The connection's configuration as that endpoint reports it, for drift detection.
pub(super) async fn describe_codestarconnections_connection(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    connections::describe_connection(CODESTARCONNECTIONS_API, ctx, region, physical_resource_id)
        .await
}

/// Bring the connection's tags to the set this deployment gives it, through that endpoint's own
/// `TagResource`/`UntagResource` — the create's `Tags` list applies to the connection that call
/// makes and to no connection that already exists.
pub(super) async fn retag_codestarconnections_connection(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    connections::retag_connections_resource(
        CODESTARCONNECTIONS_API,
        ctx,
        region,
        resource,
        declared,
        propagated,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A type this file provisions is a type a template may DECLARE: a provisioned type the
    /// catalogue of recognised types does not carry would be refused at submit with
    /// "Unrecognized resource types", so no stack could ever reach the arm above.
    #[test]
    fn the_legacy_connection_type_is_recognized_and_provisioned() {
        assert!(
            crate::state::resource_types::is_recognized(CODESTARCONNECTIONS_CONNECTION),
            "case {CODESTARCONNECTIONS_CONNECTION:?}: expected the catalogue of recognised types \
             to carry it, it does not"
        );
        assert!(
            crate::state::provisioner::provisioner_for(CODESTARCONNECTIONS_CONNECTION).is_some(),
            "case {CODESTARCONNECTIONS_CONNECTION:?}: expected a provisioner, got none"
        );
    }

    /// The two endpoints of this API family are told apart by what they are signed for: a call
    /// made for one reaches the resources that one holds, so the two descriptors may not name one
    /// signing name.
    #[test]
    fn each_endpoint_of_the_family_is_signed_for_its_own_name() {
        assert_ne!(
            CODESTARCONNECTIONS_SIGNING_NAME,
            connections::CODECONNECTIONS_SIGNING_NAME,
            "expected the two endpoints of this family to be signed for different names, both \
             read {CODESTARCONNECTIONS_SIGNING_NAME:?}"
        );
        assert_eq!(
            CODESTARCONNECTIONS_API.signing_name, CODESTARCONNECTIONS_SIGNING_NAME,
            "expected the descriptor to name this endpoint, it names {:?}",
            CODESTARCONNECTIONS_API.signing_name
        );
    }
}
