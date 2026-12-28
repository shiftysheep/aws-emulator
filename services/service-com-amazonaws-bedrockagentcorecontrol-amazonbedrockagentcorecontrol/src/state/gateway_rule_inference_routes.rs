// SPDX-License-Identifier: CC0-1.0

//! Which gateway targets a rule's route may carry a MODEL or a FALLBACK for.
//!
//! `StaticRoute$model` is "The model ID to send to the target. Supported only for
//! inference targets.", `StaticRoute$fallback` is "The fallback configuration for this
//! route. Supported only for inference targets.", the same two members of a weighted
//! route's `TargetTrafficSplitEntry` say the same, and `FallbackTarget$targetName` is
//! "The name of the gateway target to fall back to. The target must be an inference
//! target."
//! (`smithy_query(query="shape",shape="StaticRoute,TargetTrafficSplitEntry,FallbackTarget")`).
//!
//! Both members name a model to send and a chain to fall back along, which only a target
//! that routes a request to a model provider can act on: a gateway serves the inference
//! surface out of its INFERENCE targets alone (`crate::service::mcp::inference`), so a
//! model or a fallback on a target of any other protocol would configure routing the
//! gateway could never perform. The rule is therefore a precondition on the WRITE, which
//! is where AWS applies it — the rule is refused with the operation's modelled
//! `ValidationException` and nothing is stored — rather than a surprise at call time.
//!
//! One reading for both operations that write a rule's actions (`CreateGatewayRule`,
//! `UpdateGatewayRule`), so neither can store a route the other refuses.
//!
//! GROUNDED in the gateway's own targets: a `targetName` the gateway holds no target for
//! says nothing about a protocol type, so nothing is refused for it here — naming a target
//! that does not exist is a different condition from naming one of the wrong kind.

use std::collections::BTreeMap;

use crate::ops::types::{
    Action, Fallback, HttpTargetConfiguration, InferenceTargetConfiguration,
    McpTargetConfiguration, RouteToTargetAction, TargetConfiguration, ValidationException,
    ValidationExceptionField,
};

use super::{GatewayTargetRecord, VALIDATION_REASON_FIELD_VALIDATION_FAILED};

/// The member path a route's target name arrives under, as a refusal of one names it.
pub const ROUTE_TARGET_NAME_MEMBER: &str = "actions.routeToTarget.staticRoute.targetName";

/// The protocol type of a target configured to speak the Model Context Protocol.
pub const TARGET_PROTOCOL_TYPE_MCP: &str = "MCP";

/// The protocol type of a target the gateway forwards HTTP requests to.
pub const TARGET_PROTOCOL_TYPE_HTTP: &str = "HTTP";

/// The protocol type of a target that routes a request to a model provider — the one kind
/// a route may carry a model or a fallback for.
pub const TARGET_PROTOCOL_TYPE_INFERENCE: &str = "INFERENCE";

/// The protocol type a target configuration IS: the member of `TargetConfiguration` the
/// caller configured, named the way `TargetProtocolType` names the two it declares
/// (`MCP | HTTP`, `smithy_query shape=TargetProtocolType`) and the union's own member
/// names the third.
///
/// Derived from the configuration rather than stored beside it, the way
/// [`super::target_type`] derives a target's `TargetType`, so the two cannot disagree.
pub fn target_protocol_type(configuration: &TargetConfiguration) -> &'static str {
    match configuration {
        TargetConfiguration::Mcp(McpTargetConfiguration::openApiSchema(_))
        | TargetConfiguration::Mcp(McpTargetConfiguration::smithyModel(_))
        | TargetConfiguration::Mcp(McpTargetConfiguration::Lambda(_))
        | TargetConfiguration::Mcp(McpTargetConfiguration::mcpServer(_))
        | TargetConfiguration::Mcp(McpTargetConfiguration::apiGateway(_))
        | TargetConfiguration::Mcp(McpTargetConfiguration::Connector(_)) => {
            TARGET_PROTOCOL_TYPE_MCP
        }
        TargetConfiguration::Http(HttpTargetConfiguration::agentcoreRuntime(_))
        | TargetConfiguration::Http(HttpTargetConfiguration::Passthrough(_))
        | TargetConfiguration::Http(HttpTargetConfiguration::Connector(_)) => {
            TARGET_PROTOCOL_TYPE_HTTP
        }
        TargetConfiguration::Inference(InferenceTargetConfiguration::Connector(_))
        | TargetConfiguration::Inference(InferenceTargetConfiguration::Provider(_)) => {
            TARGET_PROTOCOL_TYPE_INFERENCE
        }
    }
}

/// The modelled refusal of a route that carries a model or a fallback for a target that
/// is not an inference one.
///
/// The sentence states the rule and then the target it was broken for: the name the
/// request routed to and the protocol type that target carries in the gateway's own
/// state. Everything around those two values is fixed text.
fn model_and_fallback_are_inference_only(
    target_name: &str,
    protocol_type: &str,
) -> ValidationException {
    let message = format!(
        "routeToTarget model and fallback are only supported for inference targets, but \
         target '{target_name}' has protocol type '{protocol_type}'"
    );
    ValidationException {
        reason: VALIDATION_REASON_FIELD_VALIDATION_FAILED.to_string(),
        field_list: Some(vec![ValidationExceptionField {
            name: ROUTE_TARGET_NAME_MEMBER.to_string(),
            message: message.clone(),
        }]),
        message,
    }
}

/// The refusal `target_name` earns as the target of a route carrying a model or a
/// fallback: `None` when the gateway's target of that name is an inference target, and
/// also when it holds no target of that name at all (see the module docs).
///
/// A target whose deletion has already been accepted is on its way out and routes
/// nothing, so it is not read for this: the rule is about the targets the gateway still
/// serves.
fn refusal_for_routed_target(
    target_name: &str,
    targets: &BTreeMap<String, GatewayTargetRecord>,
) -> Option<ValidationException> {
    let resolved = targets
        .values()
        .filter(|target| !target.is_deleting())
        .find(|target| target.name == target_name)?;
    let protocol_type = target_protocol_type(&resolved.target_configuration);
    (protocol_type != TARGET_PROTOCOL_TYPE_INFERENCE)
        .then(|| model_and_fallback_are_inference_only(target_name, protocol_type))
}

/// The refusal the target of one route, and the targets of the fallback chain it carries,
/// earn — read only when the route carries a model or a fallback at all, because a plain
/// route to a target of any protocol is exactly what a gateway routes.
fn refusal_for_route(
    target_name: &str,
    model: Option<&String>,
    fallback: Option<&Fallback>,
    targets: &BTreeMap<String, GatewayTargetRecord>,
) -> Option<ValidationException> {
    if model.is_none() && fallback.is_none() {
        return None;
    }
    if let Some(refusal) = refusal_for_routed_target(target_name, targets) {
        return Some(refusal);
    }
    // Every target of the chain the route falls back along has to be an inference target
    // too: the gateway sends the same request to it, so the same rule holds of each.
    fallback?
        .target_fallback
        .iter()
        .find_map(|next| refusal_for_routed_target(&next.target_name, targets))
}

/// The modelled refusal a rule's `actions` earn on the gateway holding `targets`, or
/// `None` when every route carrying a model or a fallback names inference targets only.
pub fn refusal_for_non_inference_routes(
    actions: &[Action],
    targets: &BTreeMap<String, GatewayTargetRecord>,
) -> Option<ValidationException> {
    for action in actions {
        let Action::routeToTarget(route) = action else {
            continue;
        };
        let refusal = match route {
            RouteToTargetAction::staticRoute(static_route) => refusal_for_route(
                &static_route.target_name,
                static_route.model.as_ref(),
                static_route.fallback.as_ref(),
                targets,
            ),
            RouteToTargetAction::weightedRoute(weighted) => {
                weighted.traffic_split.iter().find_map(|entry| {
                    refusal_for_route(
                        &entry.target_name,
                        entry.model.as_ref(),
                        entry.fallback.as_ref(),
                        targets,
                    )
                })
            }
        };
        if refusal.is_some() {
            return refusal;
        }
    }
    None
}
