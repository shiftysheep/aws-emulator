// SPDX-License-Identifier: CC0-1.0

//! The refusal each GATEWAY operation publishes for a member it requires and the request
//! leaves out, and the one every `gateway` IDENTIFIER such a request carries is held to.
//!
//! The gateway surface does not word these from the member at fault. Each operation publishes
//! ONE refusal per required member — its own modelled error shape, the status that shape is
//! answered with, and a sentence that is entirely fixed text, naming no member path, no value
//! and no count. So they are decided here, where the routing key and the member are both in
//! hand, rather than by the framework's walk, which renders one clause from the member alone.
//!
//! The member is found the way the rest of [`super`] finds one: the request is read ONCE
//! through the same protocol and generated input schema the dispatch sequence will hand the
//! handler, and a member the shape requires and the body leaves out travels as that read's own
//! error naming it ([`crate::service::read_input_or_absent`], which answers that name and the
//! values the body carries from the one read). Where one request leaves out more than one, the
//! read names the first, which is the one the caller has to fill in first. A member the body
//! DOES carry is judged by its own member's rule — the FORM a `gateway` reference has to take
//! ([`crate::state::gateway_reference_violation`]) and the one a `cluster` reference of this
//! surface has to take ([`crate::state::gateway_cluster_reference_violation`]) — and then, for
//! references in those forms, the resolution the operation puts them through exactly as before.
//!
//! The refusals, and what each one is about:
//!
//! * **A request that carries no `gateway`.** Every operation that acts on ONE gateway
//!   identifies it by that member ("The name or Amazon Resource Name (ARN) of the gateway"),
//!   and a request that carries none hands it no identifier to act on: Amazon ECS states that
//!   as the identifier being invalid ([`GATEWAY_IDENTIFIER_INVALID_MESSAGE`]), the same
//!   sentence whichever of those operations required the member — which is why it is keyed on
//!   the member rather than on each of them.
//! * **A route read that carries no `gatewayRouteArn`**, which it addresses the route by,
//!   stated the same way about that ARN ([`GATEWAY_ROUTE_ARN_INVALID_MESSAGE`]).
//! * **An operation that associates a gateway WITH a cluster and carries no `cluster`.**
//!   Those operations act on the association of a gateway with a cluster, so a request naming
//!   only one of the pair names no association; Amazon ECS answers it with the one refusal it
//!   publishes for an association it will not act on, which deliberately conflates "you may
//!   not" with "there is none" ([`GATEWAY_ASSOCIATION_DENIED_MESSAGE`]) and so is an
//!   AUTHORIZATION refusal rather than a request-parameter one.
//! * **A `CreateGateway` that carries no `name`**, refused with the sentence that create
//!   publishes for the gateway's name ([`crate::state::GATEWAY_NAME_REQUIRED_MESSAGE`]) — the
//!   same one the handler answers a name that spells nothing with, so the two cannot drift
//!   apart.
//! * **A `CreateGateway` that carries no `infrastructureRoleArn`.** The role is what Amazon ECS
//!   manages the gateway's whole infrastructure as, and a create that hands over none is
//!   answered as a SERVER-side failure — `ServerException`, the retryable class
//!   ([`SERVICE_UNAVAILABLE_MESSAGE`]) — rather than as a bad parameter. RECORDED behaviour,
//!   and the half of it that matters to a caller is the class: an SDK retries it, where it
//!   would not retry a request-validation refusal. A role the request DOES carry and spells
//!   nothing in is the operation's own refusal, which it words itself
//!   ([`crate::state::INFRASTRUCTURE_ROLE_BLANK_MESSAGE`]).
//! * **A `CreateGateway` that carries no `configuration`.** The configuration determines the
//!   gateway type and so the infrastructure the role would be passed for; a create that names
//!   none is refused the pass of that role ([`CROSS_ACCOUNT_PASS_ROLE_MESSAGE`]), as an
//!   authorization refusal. RECORDED behaviour.
//! * **A `CreateGateway` or `UpdateGateway` whose `configuration` names no VARIANT.** The
//!   member is there and settles nothing: this model declares exactly one variant for it, so a
//!   configuration carrying none of it configures no gateway Amazon ECS serves and the variant
//!   is what the request has to name
//!   ([`crate::state::GATEWAY_CONFIGURATION_VARIANT_REQUIRED_MESSAGE`]). Such a body is no value
//!   of the input shape at all, so it is stated here rather than by a handler that never runs
//!   ([`variant_less_configuration_refusal`]).
//!
//! A member absent from the table below keeps exactly the refusal it had: there is no AWS
//! sentence to put in its place.
//!
//! Beside those, the rules about the two IDENTIFIER members every operation of this surface
//! that takes one shares ([`gateway_member_refusal`]): a `gateway` has to be one of the two
//! FORMS that member documents — a gateway name or a complete gateway ARN — and a `cluster`
//! one of the two its own member documents — a cluster name or a complete cluster ARN. A value
//! that is neither names no resource of that kind in any account, which Amazon ECS states as
//! that identifier being invalid ([`crate::state::gateway_reference_violation`] and
//! [`crate::state::gateway_cluster_reference_violation`]). They are stated here, before
//! dispatch, for the
//! reason the sentences above are: each is ONE rule about ONE member, worded the same way
//! whichever operation carried it, and the model declares no `@pattern` on either for the
//! framework's own walk to key it on. A value that IS one of the documented forms is resolved
//! by the operation exactly as before, so a gateway or a cluster that is merely not there is
//! still reported as absent rather than as a malformed identifier.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::smithy_server_runtime::ServerHttpProtocol;

use crate::ops::types::*;
use crate::service::{read_input_or_absent, InputRead};

use super::WordedRefusal;

/// The member every operation that acts on ONE gateway identifies it by.
const GATEWAY_MEMBER: &str = "gateway";

/// The member a gateway ROUTE read addresses the route by.
const GATEWAY_ROUTE_ARN_MEMBER: &str = "gatewayRouteArn";

/// The member a create hands the role Amazon ECS manages the gateway's infrastructure as over
/// through.
const INFRASTRUCTURE_ROLE_ARN_MEMBER: &str = "infrastructureRoleArn";

/// The member a create names the type-specific configuration — and so the gateway type — in.
const CONFIGURATION_MEMBER: &str = "configuration";

/// `InvalidParameterException$message` for a request that carries no `gateway`: fixed
/// text about the identifier, carrying nothing of the request. RECORDED behaviour, with no
/// trailing period — this surface punctuates these two sentences without one. The same
/// sentence a `gateway` the request DOES carry earns when it is in neither form the member
/// takes, so it is stated once beside the gateway state
/// ([`crate::state::GATEWAY_IDENTIFIER_INVALID_MESSAGE`]).
const GATEWAY_IDENTIFIER_INVALID_MESSAGE: &str = crate::state::GATEWAY_IDENTIFIER_INVALID_MESSAGE;

/// `InvalidParameterException$message` for a route read that carries no `gatewayRouteArn`,
/// worded about that ARN as the sentence above is worded about the gateway's identifier.
/// RECORDED behaviour, and the same sentence the route read answers a value that is in no form
/// a route ARN takes with, so it is stated once beside the gateway-route state
/// ([`crate::state::GATEWAY_ROUTE_ARN_INVALID_MESSAGE`]).
const GATEWAY_ROUTE_ARN_INVALID_MESSAGE: &str = crate::state::GATEWAY_ROUTE_ARN_INVALID_MESSAGE;

/// `AccessDeniedException$message` for an association of a gateway with a cluster that Amazon
/// ECS will not act on: ONE sentence covering both a caller that may not and a gateway that is
/// not there, so a refused call tells an unauthorized caller nothing about what the account
/// holds. RECORDED behaviour, and the same sentence the gateway operations refuse a `gateway`
/// reference they resolve nothing for with, so it is stated once beside the gateway state
/// ([`crate::state::GATEWAY_REFERENCE_DENIED_MESSAGE`]).
const GATEWAY_ASSOCIATION_DENIED_MESSAGE: &str = crate::state::GATEWAY_REFERENCE_DENIED_MESSAGE;

/// `ServerException$message` for a create that hands Amazon ECS no infrastructure role: the
/// fixed sentence of the retryable class. RECORDED behaviour.
const SERVICE_UNAVAILABLE_MESSAGE: &str = "Service Unavailable. Please try again later.";

/// `AccessDeniedException$message` for a create whose infrastructure role Amazon ECS is not
/// given a configuration to manage with: the pass of that role is refused. RECORDED behaviour,
/// with no trailing period.
const CROSS_ACCOUNT_PASS_ROLE_MESSAGE: &str = "Cross-account pass role is not allowed";

/// The status the gateway surface answers an `AccessDeniedException` of its own with.
///
/// RECORDED behaviour: these refusals are answered in the 400 class, and not at the 403 the
/// model pins on the shape (`smithy_query(query="operation",operation="CreateGateway")`),
/// which is the status this service's IAM gate answers an action no policy allows with. Stated
/// once beside the gateway refusals a HANDLER answers at that same status
/// ([`crate::state::GATEWAY_ACCESS_DENIED_STATUS`]), so the two cannot drift apart.
const GATEWAY_ACCESS_DENIED_STATUS: u16 = crate::state::GATEWAY_ACCESS_DENIED_STATUS;

/// The refusal the gateway operation `operation` publishes for a member it requires and `req`
/// leaves out, or for a `gateway` or `cluster` identifier `req` carries that is in neither form
/// that member takes — and `None` when the request carries every required member and
/// well-formed identifiers (and for every operation outside this surface).
///
/// A member the request leaves out is decided FIRST: a request that hands the operation no
/// identifier at all is answered for the member it left out, whichever member that is, before
/// the identifiers it did carry are judged. The gateway's own identifier is judged before the
/// cluster's, since it is the gateway the operations of this surface act on.
pub(super) fn gateway_member_refusal(
    operation: &str,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<WordedRefusal> {
    match gateway_request_read(operation, protocol, req) {
        GatewayRead::AbsentMember(member) => published_refusal(operation, &member),
        GatewayRead::References { gateway, cluster } => {
            crate::state::gateway_reference_violation(gateway.as_deref())
                .or_else(|| crate::state::gateway_cluster_reference_violation(cluster.as_deref()))
                .map(WordedRefusal::invalid_parameter)
        }
        GatewayRead::Unreadable => variant_less_configuration_refusal(operation, req),
        GatewayRead::Elsewhere => None,
    }
}

/// The refusal a gateway CREATE or UPDATE earns when the `configuration` it carries names no
/// variant of the configuration union at all, and `None` for every other request this layer
/// could not read.
///
/// The configuration is what settles the gateway's TYPE, and this model declares exactly one
/// variant for it ([`crate::state::GATEWAY_CONFIGURATION_VARIANT`]) — so a `configuration`
/// carrying none of it configures no gateway Amazon ECS serves, which Amazon ECS states as that
/// member being required ([`crate::state::GATEWAY_CONFIGURATION_VARIANT_REQUIRED_MESSAGE`]),
/// the parameter refusal it is. It is stated HERE because such a body cannot be read into the
/// operation's input at all: a union with no member set is no value of that shape, so the
/// request never reaches the handler and the framework would answer it as a shape-validation
/// failure — a class no operation of this service declares and Amazon ECS never emits for a
/// parameter.
///
/// What is asked of the body is structural: the member the request carries its configuration in,
/// and whether the object under it names the variant. A `configuration` that DOES name the
/// variant and is unreadable for some other reason is left exactly as it was, to the framework's
/// own refusal.
fn variant_less_configuration_refusal(operation: &str, req: &RtRequest) -> Option<WordedRefusal> {
    if !matches!(operation, "CreateGateway" | "UpdateGateway") {
        return None;
    }
    let body = req.body().bytes()?;
    let ::serde_json::Value::Object(members) =
        ::serde_json::from_slice::<::serde_json::Value>(body).ok()?
    else {
        return None;
    };
    let ::serde_json::Value::Object(configuration) = members.get(CONFIGURATION_MEMBER)? else {
        return None;
    };
    configuration
        .keys()
        .all(|named| named != crate::state::GATEWAY_CONFIGURATION_VARIANT)
        .then(|| {
            WordedRefusal::invalid_parameter(
                crate::state::GATEWAY_CONFIGURATION_VARIANT_REQUIRED_MESSAGE,
            )
        })
}

/// What this surface reads out of ONE request.
enum GatewayRead {
    /// A member the operation requires and the body leaves out.
    AbsentMember(String),
    /// The `gateway` and `cluster` references the body carries, each `None` for an operation
    /// of this surface that takes no such reference or a listing whose filter the request
    /// leaves out.
    References {
        gateway: Option<String>,
        cluster: Option<String>,
    },
    /// A body no read of this operation's input can take, for a reason other than a required
    /// member it leaves out — which, for the two operations that carry a type-specific
    /// CONFIGURATION, is what a `configuration` naming no variant of its union is
    /// ([`variant_less_configuration_refusal`]), and otherwise the framework's own refusal.
    Unreadable,
    /// Nothing this layer answers: an operation off this surface.
    Elsewhere,
}

/// Read `req` ONCE as the input of `operation`, answering the required member it leaves out and
/// the `gateway` and `cluster` references it carries together
/// ([`crate::service::read_input_or_absent`]) — one
/// read of the body, and one instantiation of that input shape's deserializing walk, for both
/// of the questions this layer asks.
///
/// The operations listed are every one of this surface: the six that act on ONE gateway and
/// require the reference, the two LISTINGS that take it as a filter a request may leave out
/// (`smithy_query(query="operation",operation="UpdateGateway,DescribeGateway,DeleteGateway,\
/// DescribeGatewayResources,AssociateGatewayWithCluster,DisassociateGatewayFromCluster,\
/// ListGatewayRoutes,ListGatewayClusterAssociations")`), and the two that carry no `gateway`
/// reference at all but publish a refusal for a member of their own — the CREATE, which takes
/// the gateway's `name` and is held to the name rule instead
/// ([`crate::state::requested_gateway_name_violation`]), and the route READ, which addresses
/// the route by its ARN.
fn gateway_request_read(
    operation: &str,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> GatewayRead {
    /// One operation's read: the input shape, its generated schema — the same pair the dispatch
    /// sequence will hand the handler — and the `gateway` and `cluster` references the input
    /// carries, in that order.
    macro_rules! read_of {
        ($input:ty, $schema:expr, |$bound:tt| $references:expr) => {
            match read_input_or_absent::<$input>(protocol, $schema, req) {
                InputRead::Input($bound) => {
                    let (gateway, cluster) = $references;
                    GatewayRead::References { gateway, cluster }
                }
                InputRead::AbsentMember(member) => GatewayRead::AbsentMember(member),
                InputRead::Unreadable => GatewayRead::Unreadable,
            }
        };
    }
    match operation {
        // The create carries no identifier of an existing gateway: the members it requires are
        // the gateway's name, the role Amazon ECS manages it as, and the configuration that
        // settles its type.
        "CreateGateway" => read_of!(CreateGatewayInput, CREATE_GATEWAY_INPUT_SCHEMA, |_input| (
            None, None
        )),
        "UpdateGateway" => read_of!(UpdateGatewayInput, UPDATE_GATEWAY_INPUT_SCHEMA, |input| (
            Some(input.gateway),
            None
        )),
        "DescribeGateway" => read_of!(
            DescribeGatewayInput,
            DESCRIBE_GATEWAY_INPUT_SCHEMA,
            |input| (Some(input.gateway), None)
        ),
        "DescribeGatewayResources" => read_of!(
            DescribeGatewayResourcesInput,
            DESCRIBE_GATEWAY_RESOURCES_INPUT_SCHEMA,
            |input| (Some(input.gateway), None)
        ),
        "DeleteGateway" => read_of!(
            DeleteGatewayInput,
            DELETE_GATEWAY_INPUT_SCHEMA,
            |input| (Some(input.gateway), None)
        ),
        "AssociateGatewayWithCluster" => read_of!(
            AssociateGatewayWithClusterInput,
            ASSOCIATE_GATEWAY_WITH_CLUSTER_INPUT_SCHEMA,
            |input| (Some(input.gateway), Some(input.cluster))
        ),
        "DisassociateGatewayFromCluster" => read_of!(
            DisassociateGatewayFromClusterInput,
            DISASSOCIATE_GATEWAY_FROM_CLUSTER_INPUT_SCHEMA,
            |input| (Some(input.gateway), Some(input.cluster))
        ),
        "DescribeGatewayRoute" => read_of!(
            DescribeGatewayRouteInput,
            DESCRIBE_GATEWAY_ROUTE_INPUT_SCHEMA,
            |_input| (None, None)
        ),
        "ListGatewayRoutes" => read_of!(
            ListGatewayRoutesInput,
            LIST_GATEWAY_ROUTES_INPUT_SCHEMA,
            |input| (input.gateway, None)
        ),
        "ListGatewayClusterAssociations" => read_of!(
            ListGatewayClusterAssociationsInput,
            LIST_GATEWAY_CLUSTER_ASSOCIATIONS_INPUT_SCHEMA,
            |input| (input.gateway, input.cluster)
        ),
        // Every other operation of this service requires no gateway of its own and publishes no
        // refusal of this surface's.
        _ => GatewayRead::Elsewhere,
    }
}

/// The refusal `operation` publishes for the member it left out, or `None` when it publishes
/// none — which leaves the request to the framework's walk and to the operation exactly as
/// before.
///
/// Reached only for the operations [`gateway_request_read`] reads, so the rules keyed on the
/// MEMBER alone — the gateway's identifier and the cluster of an association — cannot reach an
/// operation off this surface.
fn published_refusal(operation: &str, member: &str) -> Option<WordedRefusal> {
    match (operation, member) {
        ("CreateGateway", crate::state::GATEWAY_NAME_MEMBER) => Some(
            WordedRefusal::invalid_parameter(crate::state::GATEWAY_NAME_REQUIRED_MESSAGE),
        ),
        ("CreateGateway", INFRASTRUCTURE_ROLE_ARN_MEMBER) => {
            Some(WordedRefusal::server(SERVICE_UNAVAILABLE_MESSAGE))
        }
        ("CreateGateway", CONFIGURATION_MEMBER) => Some(WordedRefusal::access_denied(
            GATEWAY_ACCESS_DENIED_STATUS,
            CROSS_ACCOUNT_PASS_ROLE_MESSAGE,
        )),
        (_, GATEWAY_MEMBER) => Some(WordedRefusal::invalid_parameter(
            GATEWAY_IDENTIFIER_INVALID_MESSAGE,
        )),
        (_, GATEWAY_ROUTE_ARN_MEMBER) => Some(WordedRefusal::invalid_parameter(
            GATEWAY_ROUTE_ARN_INVALID_MESSAGE,
        )),
        (_, crate::state::CLUSTER_MEMBER) => Some(WordedRefusal::access_denied(
            GATEWAY_ACCESS_DENIED_STATUS,
            GATEWAY_ASSOCIATION_DENIED_MESSAGE,
        )),
        _ => None,
    }
}
