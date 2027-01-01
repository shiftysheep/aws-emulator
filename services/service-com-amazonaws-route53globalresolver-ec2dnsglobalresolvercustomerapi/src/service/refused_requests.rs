// SPDX-License-Identifier: CC0-1.0

//! Every modelled operation of this service, served so that a request REFUSED before its
//! handler runs is refused at the right stage and in the right words.
//!
//! # Why the request has to still be here
//!
//! Two of the readings this service's refusals need are not in the violations the framework
//! hands `Service::override_refusal`:
//!
//! * whether the body carried a value the modelled member it is bound to cannot be READ from at
//!   all, which is a different error class from a value that was read and then broke a rule
//!   ([`super::unreadable_values`]) — and a question about the body's own JSON, which no
//!   violation describes;
//! * the COLLECTION a clause stated at a collection member quotes, which is the value that
//!   member held and which only the request can answer
//!   (`::service_common::validation::refusing_violations_with_lists`).
//!
//! So both are taken here, where the request still is: this layer is served INSTEAD of the
//! operation the routing key names, decides the refusal, and hands a request it does not refuse
//! to that same operation, which owns the whole deserialize -> validate -> handle -> serialize
//! sequence, its telemetry and every modelled error.
//!
//! Nothing here re-implements a check and nothing here re-words a clause. The violations come
//! from the framework's OWN machinery — the protocol's deserializer for an absent `@required`
//! member, `constraints::validate` over the built input — reached through the fleet's one
//! collecting walk (`::service_common::validation`); the wording is
//! [`super::stated_refusal`]'s.
//!
//! The cost is DELIBERATE, and the one `::service_common::validation` records: a request is read
//! twice, once here and once by the sequence behind it, because the framework hands no
//! already-built input to an operation. Both reads are the framework's own, over bytes its body
//! limits already bound.
//!
//! # The order the stages are asked in
//!
//! Reading the request comes before weighing what was read, and a value this service cannot use
//! to name a resource at all comes before the constraint report of the walk that found it:
//!
//! 1. a body value nothing could be read from — the protocol's own `SerializationException`;
//! 2. a member naming a resource by ARN whose value is outside the form the model declares for
//!    one — this service's field-validation `ValidationException`;
//! 3. everything else the walk found — the constraint report, in this service's own wording.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::ProtocolError;
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, Operation, OperationContext, Refused,
    ServerHttpProtocol, Service, Violation,
};
use std::collections::HashMap;

/// How one operation's refusal is decided: the framework's own walk over THAT operation's input
/// schema, held as a function POINTER so the body below is one copy for the whole service
/// rather than one per operation (the test binary of this workspace links every service crate
/// unoptimised, where nothing is inlined away).
type Collect = fn(&dyn ServerHttpProtocol, &RtRequest) -> Option<Stated>;

/// What this layer answers one request with, before the protocol it is served in renders it.
enum Stated {
    /// A body value the modelled member it is bound to cannot be read from, as the sentence
    /// stating it ([`super::unreadable_values`]).
    Unreadable(String),
    /// A member naming a resource by ARN whose value cannot name one, as the modelled error
    /// carrying this service's own field-validation report.
    FieldValidation(crate::ops::types::ValidationException),
    /// Everything else the constraint walk found: the violations, and the code and message this
    /// service states them in.
    Clauses {
        /// The violations as the framework's own walk reported them, so the protocol renders
        /// the refusal it would have rendered — only the words are this service's.
        violations: Vec<Violation>,
        /// [`super::stated_refusal`]'s wording for them.
        refused: Refused,
    },
}

/// How this service refuses `req` under the operation `O`, or `None` when it breaks nothing
/// refused before a handler runs — in which case the operation itself is served.
///
/// The one generic body of this module, and deliberately one call: what is per OPERATION is the
/// read of its input and its input schema, and the deciding around them is the same for every
/// operation, so it lives in [`decided`] — one copy for the service rather than one per
/// operation (the test binary of this workspace links every service crate unoptimised, where
/// nothing is inlined away).
fn stated_from_request<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<Stated> {
    decided(
        O::INPUT_SCHEMA,
        ::service_common::validation::refusing_violations_with_lists::<O>(protocol, req),
        req,
    )
}

/// The refusal `req` gets, from the violations and collections the walk over `input_schema`
/// found — the body behind [`stated_from_request`], compiled once.
///
/// The stages are asked in the order this module's own docs state: what could not be READ, then
/// the resources this service resolves itself, then the walk's own report.
fn decided(
    input_schema: &'static Schema,
    collected: (Vec<Violation>, HashMap<String, String>),
    req: &RtRequest,
) -> Option<Stated> {
    if let Some(message) = super::unreadable_values::sentence(input_schema, req) {
        return Some(Stated::Unreadable(message));
    }
    let (violations, lists) = collected;
    if let Some(refused) = super::stated_refusal::field_validation(input_schema, &violations) {
        return Some(Stated::FieldValidation(refused));
    }
    let refused = super::stated_refusal::stated(&violations, &lists)?;
    Some(Stated::Clauses {
        violations,
        refused,
    })
}

/// The decision for each operation this layer serves, resolved by the operation's own wire name
/// ([`Operation::NAME`], so no name is spelled twice).
macro_rules! refused_per_operation {
    ( $( $module:ident :: $operation:ident ),* $(,)? ) => {
        /// The decision for the operation `key` names, or `None` for a name this service serves
        /// no operation of — which is the router's routing failure to answer, not this layer's.
        fn collector(key: &str) -> Option<Collect> {
            $(
                if key == <crate::ops::$module::$operation<()> as Operation>::NAME {
                    return Some(stated_from_request::<crate::ops::$module::$operation<()>>);
                }
            )*
            None
        }
    };
}

// EVERY modelled operation of this service, because the rules [`super::stated_refusal`] states
// are about every member of every operation: a body value that cannot be read, an ARN that
// cannot name a resource, an element's constraint stated at the member it belongs to. An
// operation left out would answer one of them differently.
//
// The two listings this service binds itself are the exception and are NOT here: they are
// served off their own query-string bindings ([`super::query_bound_listing`]), which
// `Service::override_operation` hands back ahead of this layer, so a request for one never
// reaches it. Their inputs declare no constraint for this layer to report anyway.
//
// The operation TYPE is named with a placeholder engine, because nothing here constructs one:
// only the operation's name and its input schema are read, and both are associated constants of
// the type.
refused_per_operation!(
    associate_hosted_zone::AssociateHostedZone,
    batch_create_firewall_rule::BatchCreateFirewallRule,
    batch_delete_firewall_rule::BatchDeleteFirewallRule,
    batch_update_firewall_rule::BatchUpdateFirewallRule,
    create_access_source::CreateAccessSource,
    create_access_token::CreateAccessToken,
    create_core_network_endpoint::CreateCoreNetworkEndpoint,
    create_dns_view::CreateDNSView,
    create_firewall_domain_list::CreateFirewallDomainList,
    create_firewall_rule::CreateFirewallRule,
    create_global_resolver::CreateGlobalResolver,
    delete_access_source::DeleteAccessSource,
    delete_access_token::DeleteAccessToken,
    delete_core_network_endpoint::DeleteCoreNetworkEndpoint,
    delete_dns_view::DeleteDNSView,
    delete_firewall_domain_list::DeleteFirewallDomainList,
    delete_firewall_rule::DeleteFirewallRule,
    delete_global_resolver::DeleteGlobalResolver,
    disable_dns_view::DisableDNSView,
    disassociate_hosted_zone::DisassociateHostedZone,
    enable_dns_view::EnableDNSView,
    get_access_source::GetAccessSource,
    get_access_token::GetAccessToken,
    get_core_network_endpoint::GetCoreNetworkEndpoint,
    get_dns_view::GetDNSView,
    get_firewall_domain_list::GetFirewallDomainList,
    get_firewall_rule::GetFirewallRule,
    get_global_resolver::GetGlobalResolver,
    get_hosted_zone_association::GetHostedZoneAssociation,
    get_managed_firewall_domain_list::GetManagedFirewallDomainList,
    import_firewall_domains::ImportFirewallDomains,
    list_access_tokens::ListAccessTokens,
    list_dns_views::ListDNSViews,
    list_firewall_domain_lists::ListFirewallDomainLists,
    list_firewall_domains::ListFirewallDomains,
    list_firewall_rules::ListFirewallRules,
    list_global_resolvers::ListGlobalResolvers,
    list_hosted_zone_associations::ListHostedZoneAssociations,
    list_managed_firewall_domain_lists::ListManagedFirewallDomainLists,
    list_shared_dns_views::ListSharedDNSViews,
    list_tags_for_resource::ListTagsForResource,
    tag_resource::TagResource,
    untag_resource::UntagResource,
    update_access_source::UpdateAccessSource,
    update_access_token::UpdateAccessToken,
    update_core_network_endpoint::UpdateCoreNetworkEndpoint,
    update_dns_view::UpdateDNSView,
    update_firewall_domains::UpdateFirewallDomains,
    update_firewall_rule::UpdateFirewallRule,
    update_global_resolver::UpdateGlobalResolver,
    update_hosted_zone_association::UpdateHostedZoneAssociation,
);

/// `ValidationException`'s modelled status (`@httpError(400)` on
/// `com.amazonaws.route53globalresolver#ValidationException`).
const VALIDATION_EXCEPTION_STATUS: u16 = 400;

/// The layer every modelled operation of this service is served behind.
///
/// An [`ErasedOperation`] rather than a response built in `Service::override_operation`, because
/// that seam hands the router a BORROWED operation. It holds no state: the refusal is derived
/// from the same request the router passes back into [`ErasedOperation::run`], so one value
/// serves every request of this service.
pub(super) struct RefusedRequests;

/// The one value of [`RefusedRequests`] this service hands back.
pub(super) static REFUSED_REQUESTS: RefusedRequests = RefusedRequests;

impl ErasedOperation for RefusedRequests {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // The refusal is decided SYNCHRONOUSLY, before any future exists, and a request it does
        // not refuse is served by handing back the operation's OWN future unchanged. Two things
        // follow: `&dyn ErasedServiceDefinition` is not `Sync`, and here it is read, used and
        // dropped before anything is returned, so no future ever holds it; and no `async` block
        // of this layer's own is compiled for a request it only forwards.
        let definition = svc.definition();
        if let Some(response) = refusal(definition, req) {
            return Box::pin(std::future::ready(response));
        }
        // Not refused: the operation the generated routing table names for this request, which
        // is the operation `Service::override_operation` resolved this layer for.
        match definition
            .wire_protocol(req)
            .protocol()
            .routing_key(req)
            .ok()
            .and_then(|key| definition.routing_table().get(key))
        {
            Some(operation) => operation.run(svc, req, ctx),
            None => Box::pin(std::future::ready(
                definition.routing_error_response(req),
            )),
        }
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names", so a request this
        // layer refuses is still authenticated exactly as the operation it addressed is: a
        // request this service would refuse is no reason to answer an unsigned caller.
        None
    }
}

/// This layer's answer to `req`, or `None` when it breaks nothing refused before a handler runs.
///
/// The protocol is read, used and dropped inside this one function, so nothing borrowed from the
/// service definition is held across the caller's await.
fn refusal(definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> Option<RtResponse> {
    let wire = definition.wire_protocol(req);
    let protocol = wire.protocol();
    let key = protocol.routing_key(req).ok()?;
    match collector(key)?(protocol, req)? {
        Stated::Unreadable(message) => {
            Some(super::unreadable_values::refusal(definition, req, message))
        }
        Stated::FieldValidation(refused) => Some(
            protocol
                .serialize_error(
                    &refused,
                    &crate::ops::types::SCHEMA_VALIDATION_EXCEPTION,
                    super::VALIDATION_EXCEPTION,
                    VALIDATION_EXCEPTION_STATUS,
                )
                .unwrap_or_else(|error| definition.framework_error_response(error, req)),
        ),
        Stated::Clauses {
            violations,
            refused,
        } => Some(definition.refusal_response(
            ProtocolError::Invalid(violations),
            Some(refused),
            req,
        )),
    }
}

/// Whether this layer serves the operation `key` names — read by
/// [`crate::service::EmulatedService::override_operation`], which may hand back only an
/// operation this service can serve.
pub(super) fn serves(key: &str) -> bool {
    collector(key).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: every modelled operation of this service is served behind this layer, bar the two
    /// listings served off their own query-string bindings; a name no operation of this service
    /// carries is served by none.
    ///
    /// The rows span this service's operation families — a create, a read, a listing, a batch, a
    /// tagging call and the hosted-zone association the recorded refusal was taken on.
    #[test]
    fn every_modelled_operation_is_served_behind_this_layer() {
        for key in [
            "AssociateHostedZone",
            "BatchDeleteFirewallRule",
            "CreateCoreNetworkEndpoint",
            "CreateGlobalResolver",
            "GetGlobalResolver",
            "ListGlobalResolvers",
            "TagResource",
            "UpdateCoreNetworkEndpoint",
        ] {
            assert!(
                serves(key),
                "case {key:?}: expected the operation to be served behind this layer"
            );
        }
        for key in [
            // The two listings this service binds itself, served ahead of this layer.
            "ListCoreNetworkEndpoints",
            "ListAccessSources",
            "NotAnOperation",
            "",
        ] {
            assert!(
                !serves(key),
                "case {key:?}: expected the operation not to be served behind this layer"
            );
        }
    }
}
