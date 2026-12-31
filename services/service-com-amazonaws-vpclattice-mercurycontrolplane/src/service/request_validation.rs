// SPDX-License-Identifier: CC0-1.0

//! Where this service states a REFUSED INPUT: in the modelled `ValidationException`, for
//! every operation and whichever layer found the fault.
//!
//! # The rule
//!
//! A value outside a constraint the model declares is refused with HTTP 400
//! `ValidationException`, whose model carries `message`, `reason` (REQUIRED) and
//! `fieldList` (`smithy_query(query="shape",shape="ValidationException")`). The three are
//! one statement about the same violations: `reason` says what class of refusal it is,
//! `message` is the counted envelope over one clause per violation, and `fieldList` carries
//! one entry per violation — its `name` the member path the clause names, its `message` that
//! same clause. So every refusal of an input member carries all three, built from
//! (member path, submitted value, violated constraint) and from nothing else.
//!
//! # Why a layer in front of the operation
//!
//! The framework refuses a modelled constraint BEFORE any handler runs, and words that
//! refusal through [`smithy_server_runtime::Service::override_refusal`], whose answer is a
//! code and a message — so the body it renders carries `message` alone. A client
//! deserializing the modelled shape then finds no value for a member the model marks
//! required, cannot branch on `reason`, and cannot learn from `fieldList` which member of a
//! large request was rejected; and two refusals of ONE operation answer in two differently
//! shaped bodies, because a refusal a HANDLER raises
//! ([`crate::state::validation_exception`]) carries all three.
//!
//! The refusal is therefore stated HERE, in front of the operation, where the violations are
//! still in hand. The input is read and validated exactly as the generated walk reads and
//! validates it — through the operation's own `INPUT_SCHEMA` and `Input`, and
//! `aws_smithy_schema_server::constraints::validate`, reached through the shared collecting
//! walk ([`service_common::validation`]) — and anything it faults is answered through the
//! same construction the handlers use. A request with nothing to fault is handed to the
//! generated walk unchanged, which reads the body once more; that second read is the price of
//! answering a refusal in the modelled shape, paid on a body the transport has already
//! bounded.
//!
//! EVERY modelled operation of this service goes through it (see [`checks`]), so the
//! restatement is single-homed here rather than repeated per operation and a refusal of any
//! operation carries the same members.
//!
//! WHY NOT the shared per-operation pass
//! (`service_common::submitted_collections::StatedClauseTable`, which wraps each operation to
//! quote the collection a clause is about): everything that pass restates travels back through
//! the framework's own refusal channel, whose answer is a code and a message
//! (`smithy_server_runtime::Refused`), and `AnsweredAs` rewrites a rendered response rather
//! than building one — so neither can put the `reason` and the `fieldList` this model requires
//! into the body. What this layer adds over that pass is exactly the RENDERER: a modelled
//! `ValidationException` serialized through the operation's own protocol. The collecting walk,
//! every bound on what one clause quotes, the restating of a submitted collection and of a
//! submitted map, the requirement sentences and both envelopes are the shared tree's, reached
//! and not re-implemented.
//!
//! # What this service states about a clause, and what it does not
//!
//! The clause itself, the member paths, the requirement sentences and the envelope are the
//! framework's and the shared tree's, so this service cannot drift from them. Four things
//! are its own, each read off a recorded refusal of this service:
//!
//! * the value half of a clause is the value the request carried, held to the first
//!   [`crate::state::MAX_QUOTED_VALUE`] characters with the rest marked
//!   ([`crate::state::QUOTED_VALUE_ELISION`]) — where the framework's walk writes a prefix
//!   followed by a marker naming the submitted BYTE COUNT, which this service's wire does not
//!   state;
//! * a clause about a COLLECTION member quotes the collection, rendered element for element,
//!   where the walk has only a size summary of it
//!   ([`service_common::validation_message::quoting_the_submitted_collection`]) — a structure
//!   inside it printed over every member its shape declares, the form the validation layer in
//!   front of this service prints one in;
//! * a clause about a `tags` map quotes its entries in the order a table keyed on each tag's
//!   own key is walked in, WHOLE, and names the member that layer APPLIES the tags from
//!   ([`crate::state::TAG_APPLICATION_MEMBER`]);
//! * a `@pattern` requirement quotes the expression the whole value has to match
//!   ([`service_common::validation::whole_value_expression`]).
//!
//! Authentication is unaffected: the router verifies a request against the schemes of the
//! operation the model's routing key names before it runs anything, and this wrapper declares
//! no schemes of its own, so it cannot weaken them.

use std::collections::HashMap;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, Operation, OperationContext,
    ServerHttpProtocol, Service, Violation, ViolationKind,
};

use crate::ops::types::SCHEMA_VALIDATION_EXCEPTION;

/// The HTTP status the model gives `ValidationException` (`@httpError(400)`) — the status
/// the framework's own refusal renderer answers with too, so restating the refusal changes
/// the body and nothing else.
const VALIDATION_STATUS: u16 = 400;

/// How ONE operation's input is read and faulted: the walk below, with that operation's
/// schema and input type baked in.
type InputCheck = fn(&dyn ServerHttpProtocol, &RtRequest) -> Vec<Violation>;

/// How an operation's refusal counts the clauses it states: the framework's own inflected
/// envelope ([`service_common::validation_message::envelope_over`]), or the parenthesised
/// plural some of this service's operations word it with
/// ([`service_common::validation_message::envelope_over_with_fixed_plural`]).
type Envelope = fn(&[String]) -> Option<String>;

/// Every violation that refuses `req` as `O`'s input, stated as THIS service states one.
///
/// Read the way the framework's own walk reads it — the protocol's deserializer over the
/// operation's input, then `constraints::validate` over the built value — through the shared
/// collecting walk, which owns every bound on what one clause may quote. EMPTY when the
/// request satisfies the model, and empty for a failure that is not about a member's value (a
/// body the codec cannot read at all), which the framework's own channel answers.
fn refused_input<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    // A STRUCTURE inside a quoted collection is printed over every member its shape
    // declares, with one the request left unset stated as `null`: the form the validation
    // layer in front of this service prints a modelled structure in, and the only form that
    // can name a structure reached as a member of another one at all.
    let (refusing, _) = ::service_common::validation::refusing_violations_with_mapped_echoes_printing::<O>(
        protocol,
        req,
        ::service_common::validation::PrintedStructures::MembersDeclared,
        ::service_common::validation::modelled_instant,
    );
    stated_violations(refusing, req)
}

/// The violations one collecting walk found, stated as this service states them.
///
/// Split out of [`refused_input`] because NOTHING here is about the operation's own type: the
/// walk above is compiled once per operation and this body once for the whole service, rather
/// than once per operation as well.
fn stated_violations(
    refusing: Vec<(Violation, ::service_common::validation::SubmittedEcho)>,
    req: &RtRequest,
) -> Vec<Violation> {
    let (violations, echoes): (Vec<Violation>, Vec<_>) = refusing.into_iter().unzip();
    // The MAPS first: the shared walk reads the built input, whose map has no order of its
    // own, so the entries are restated from the request before the echo-based restorations
    // below read the walk's own size summary.
    ::service_common::submitted_collections::quoting_submitted_maps(
        violations,
        req,
        ::service_common::submitted_collections::in_hashed_entry_order,
    )
    .into_iter()
    .zip(echoes)
    .map(|(violation, echo)| {
        let violation = ::service_common::validation_message::quoting_the_whole_submitted_value(
            violation, &echo,
        );
        stated(::service_common::validation_message::quoting_the_submitted_collection(
            violation, echo,
        ))
    })
    .collect()
}

/// `violation` as this service states one: the requirement's `@pattern` quoted as the
/// expression the whole value must match, a `tags` map's cardinality reported at the member
/// the tagging layer applies it from, and every other value held to what a clause of this
/// service quotes.
///
/// Only the RENDERING is restated: the check the walk ran used the model's pattern as
/// written, and the member whose value was refused is the one the request wrote.
fn stated(violation: Violation) -> Violation {
    let cardinality = matches!(
        violation.kind,
        ViolationKind::MinLength(_) | ViolationKind::MaxLength(_)
    );
    // The tag-application clause is the one this service states WHOLE: the layer that
    // applies the tags quotes the map it refused, entry for entry (SOURCE: recorded AWS
    // behaviour), where the request validator's own clauses are cut at
    // `crate::state::MAX_QUOTED_VALUE`.
    if cardinality && violation.path == crate::state::TAG_MEMBER {
        return Violation {
            path: crate::state::TAG_APPLICATION_MEMBER.to_string(),
            ..violation
        };
    }
    if let ViolationKind::Pattern(pattern) = &violation.kind {
        return crate::state::quoting_held_value(Violation {
            kind: ViolationKind::Pattern(::service_common::validation::whole_value_expression(
                pattern,
            )),
            ..violation
        });
    }
    crate::state::quoting_held_value(violation)
}

/// One operation of this service, as this module needs it.
struct Checked {
    /// How a request is read and faulted as that operation's input.
    refuse: InputCheck,
    /// How that operation's refusal counts its clauses.
    envelope: Envelope,
    /// The resource kind whose `name` the operation MINTS, for the one constraint no walk
    /// ahead of a handler can check: a `name` member's `@pattern` is written with negative
    /// look-ahead, which the boundary's regex engine cannot compile, so it treats such a
    /// pattern as matching and the name reaches the handler unchecked
    /// ([`crate::state::check_resource_name`]). `None` for an operation that mints no named
    /// resource.
    named: Option<crate::state::ResourceKind>,
}

/// One table entry: the routing key the model names `O` by, and what this module needs of
/// `O`. Both halves are read off the operation rather than spelled out, so an entry cannot
/// name a key the routing table does not use.
fn check<O: Operation>(envelope: Envelope) -> (&'static str, Checked) {
    (
        O::NAME,
        Checked {
            refuse: refused_input::<O> as InputCheck,
            envelope,
            named: None,
        },
    )
}

/// [`check`] for an operation that MINTS a named resource of `kind`, whose `name` is held to
/// that kind's modelled `@pattern` here rather than only inside the handler — so one request
/// breaking a modelled constraint AND that pattern is refused ONCE, over every member at
/// fault, instead of being refused over the modelled half alone and never reaching the check
/// of the other.
fn check_named<O: Operation>(
    envelope: Envelope,
    kind: crate::state::ResourceKind,
) -> (&'static str, Checked) {
    let (name, checked) = check::<O>(envelope);
    (
        name,
        Checked {
            named: Some(kind),
            ..checked
        },
    )
}

/// The member a create sends the name of the resource it mints at: `name` for every named
/// resource of this model (`smithy_query(query="operation",operation="CreateService")` and
/// its siblings).
const NAME_MEMBER: &str = "name";

/// The name `req` sends at [`NAME_MEMBER`], read out of the request's own body — the body as
/// it was SENT, with the content codings it travelled under undone
/// (`service_common::transport_decoded_body`), which is the body the codec reads too.
///
/// `None` when the request carries no body, none this reads as a JSON object, or no string at
/// that member: there is then no submitted name to hold to a pattern, and an absent `name` is
/// already the boundary's own refusal.
fn submitted_name(req: &RtRequest) -> Option<String> {
    let body = ::service_common::transport_decoded_body::decoded(req)?;
    ::serde_json::from_slice::<::serde_json::Value>(&body)
        .ok()?
        .get(NAME_MEMBER)?
        .as_str()
        .map(str::to_string)
}

/// The envelope all but one of this service's operations count their clauses in: the
/// framework's own, with the count word INFLECTED (`1 validation error detected`,
/// `2 validation errors detected`).
fn inflected_envelope(clauses: &[String]) -> Option<String> {
    ::service_common::validation_message::envelope_over(clauses)
}

/// The envelope the resource-endpoint-association listing counts its clauses in: the
/// PARENTHESISED plural (`1 validation error(s) detected`), the `(s)` fixed text whatever the
/// count is.
///
/// SOURCE: recorded AWS behaviour for `ListResourceEndpointAssociations`, whose refusal of a
/// `vpcEndpointId` outside its modelled pattern opens that way where every other recorded
/// refusal of this service opens with the inflected word. The two envelopes are the tree's
/// ([`service_common::validation_message`]); which of them an operation writes is the fact
/// recorded here.
fn fixed_plural_envelope(clauses: &[String]) -> Option<String> {
    ::service_common::validation_message::envelope_over_with_fixed_plural(clauses)
}

/// Every modelled operation of this service, by the routing key the model names it by.
///
/// All of them are here because all of them share the seam this module exists for: an
/// operation left out would answer its boundary refusals without the `reason` the model
/// requires and without the `fieldList` a client reads the offending member out of.
fn checks<Eng: Send + Sync + 'static>() -> HashMap<&'static str, Checked> {
    HashMap::from([
        check::<crate::ops::batch_update_rule::BatchUpdateRule<Eng>>(inflected_envelope),
        check::<crate::ops::create_access_log_subscription::CreateAccessLogSubscription<Eng>>(
            inflected_envelope,
        ),
        check_named::<crate::ops::create_listener::CreateListener<Eng>>(
            inflected_envelope,
            crate::state::ResourceKind::Listener,
        ),
        check_named::<crate::ops::create_resource_configuration::CreateResourceConfiguration<Eng>>(
            inflected_envelope,
            crate::state::ResourceKind::ResourceConfiguration,
        ),
        check_named::<crate::ops::create_resource_gateway::CreateResourceGateway<Eng>>(
            inflected_envelope,
            crate::state::ResourceKind::ResourceGateway,
        ),
        check_named::<crate::ops::create_rule::CreateRule<Eng>>(
            inflected_envelope,
            crate::state::ResourceKind::Rule,
        ),
        check_named::<crate::ops::create_service::CreateService<Eng>>(
            inflected_envelope,
            crate::state::ResourceKind::Service,
        ),
        check_named::<crate::ops::create_service_network::CreateServiceNetwork<Eng>>(
            inflected_envelope,
            crate::state::ResourceKind::ServiceNetwork,
        ),
        check::<crate::ops::create_service_network_resource_association::CreateServiceNetworkResourceAssociation<Eng>>(inflected_envelope),
        check::<crate::ops::create_service_network_service_association::CreateServiceNetworkServiceAssociation<Eng>>(inflected_envelope),
        check::<crate::ops::create_service_network_vpc_association::CreateServiceNetworkVpcAssociation<Eng>>(inflected_envelope),
        check_named::<crate::ops::create_target_group::CreateTargetGroup<Eng>>(
            inflected_envelope,
            crate::state::ResourceKind::TargetGroup,
        ),
        check::<crate::ops::delete_access_log_subscription::DeleteAccessLogSubscription<Eng>>(
            inflected_envelope,
        ),
        check::<crate::ops::delete_auth_policy::DeleteAuthPolicy<Eng>>(inflected_envelope),
        check::<crate::ops::delete_domain_verification::DeleteDomainVerification<Eng>>(
            inflected_envelope,
        ),
        check::<crate::ops::delete_listener::DeleteListener<Eng>>(inflected_envelope),
        check::<crate::ops::delete_resource_configuration::DeleteResourceConfiguration<Eng>>(
            inflected_envelope,
        ),
        check::<crate::ops::delete_resource_endpoint_association::DeleteResourceEndpointAssociation<Eng>>(inflected_envelope),
        check::<crate::ops::delete_resource_gateway::DeleteResourceGateway<Eng>>(
            inflected_envelope,
        ),
        check::<crate::ops::delete_resource_policy::DeleteResourcePolicy<Eng>>(inflected_envelope),
        check::<crate::ops::delete_rule::DeleteRule<Eng>>(inflected_envelope),
        check::<crate::ops::delete_service::DeleteService<Eng>>(inflected_envelope),
        check::<crate::ops::delete_service_network::DeleteServiceNetwork<Eng>>(inflected_envelope),
        check::<crate::ops::delete_service_network_resource_association::DeleteServiceNetworkResourceAssociation<Eng>>(inflected_envelope),
        check::<crate::ops::delete_service_network_service_association::DeleteServiceNetworkServiceAssociation<Eng>>(inflected_envelope),
        check::<crate::ops::delete_service_network_vpc_association::DeleteServiceNetworkVpcAssociation<Eng>>(inflected_envelope),
        check::<crate::ops::delete_target_group::DeleteTargetGroup<Eng>>(inflected_envelope),
        check::<crate::ops::deregister_targets::DeregisterTargets<Eng>>(inflected_envelope),
        check::<crate::ops::get_access_log_subscription::GetAccessLogSubscription<Eng>>(
            inflected_envelope,
        ),
        check::<crate::ops::get_auth_policy::GetAuthPolicy<Eng>>(inflected_envelope),
        check::<crate::ops::get_domain_verification::GetDomainVerification<Eng>>(
            inflected_envelope,
        ),
        check::<crate::ops::get_listener::GetListener<Eng>>(inflected_envelope),
        check::<crate::ops::get_resource_configuration::GetResourceConfiguration<Eng>>(
            inflected_envelope,
        ),
        check::<crate::ops::get_resource_gateway::GetResourceGateway<Eng>>(inflected_envelope),
        check::<crate::ops::get_resource_policy::GetResourcePolicy<Eng>>(inflected_envelope),
        check::<crate::ops::get_rule::GetRule<Eng>>(inflected_envelope),
        check::<crate::ops::get_service::GetService<Eng>>(inflected_envelope),
        check::<crate::ops::get_service_network::GetServiceNetwork<Eng>>(inflected_envelope),
        check::<crate::ops::get_service_network_resource_association::GetServiceNetworkResourceAssociation<Eng>>(inflected_envelope),
        check::<crate::ops::get_service_network_service_association::GetServiceNetworkServiceAssociation<Eng>>(inflected_envelope),
        check::<crate::ops::get_service_network_vpc_association::GetServiceNetworkVpcAssociation<Eng>>(inflected_envelope),
        check::<crate::ops::get_target_group::GetTargetGroup<Eng>>(inflected_envelope),
        check::<crate::ops::list_access_log_subscriptions::ListAccessLogSubscriptions<Eng>>(
            inflected_envelope,
        ),
        check::<crate::ops::list_domain_verifications::ListDomainVerifications<Eng>>(
            inflected_envelope,
        ),
        check::<crate::ops::list_listeners::ListListeners<Eng>>(inflected_envelope),
        check::<crate::ops::list_resource_configurations::ListResourceConfigurations<Eng>>(
            inflected_envelope,
        ),
        check::<crate::ops::list_resource_endpoint_associations::ListResourceEndpointAssociations<Eng>>(fixed_plural_envelope),
        check::<crate::ops::list_resource_gateways::ListResourceGateways<Eng>>(inflected_envelope),
        check::<crate::ops::list_rules::ListRules<Eng>>(inflected_envelope),
        check::<crate::ops::list_service_network_resource_associations::ListServiceNetworkResourceAssociations<Eng>>(inflected_envelope),
        check::<crate::ops::list_service_network_service_associations::ListServiceNetworkServiceAssociations<Eng>>(inflected_envelope),
        check::<crate::ops::list_service_network_vpc_associations::ListServiceNetworkVpcAssociations<Eng>>(inflected_envelope),
        check::<crate::ops::list_service_network_vpc_endpoint_associations::ListServiceNetworkVpcEndpointAssociations<Eng>>(inflected_envelope),
        check::<crate::ops::list_service_networks::ListServiceNetworks<Eng>>(inflected_envelope),
        check::<crate::ops::list_services::ListServices<Eng>>(inflected_envelope),
        check::<crate::ops::list_tags_for_resource::ListTagsForResource<Eng>>(inflected_envelope),
        check::<crate::ops::list_target_groups::ListTargetGroups<Eng>>(inflected_envelope),
        check::<crate::ops::list_targets::ListTargets<Eng>>(inflected_envelope),
        check::<crate::ops::put_auth_policy::PutAuthPolicy<Eng>>(inflected_envelope),
        check::<crate::ops::put_resource_policy::PutResourcePolicy<Eng>>(inflected_envelope),
        check::<crate::ops::register_targets::RegisterTargets<Eng>>(inflected_envelope),
        check::<crate::ops::start_domain_verification::StartDomainVerification<Eng>>(
            inflected_envelope,
        ),
        check::<crate::ops::tag_resource::TagResource<Eng>>(inflected_envelope),
        check::<crate::ops::untag_resource::UntagResource<Eng>>(inflected_envelope),
        check::<crate::ops::update_access_log_subscription::UpdateAccessLogSubscription<Eng>>(
            inflected_envelope,
        ),
        check::<crate::ops::update_listener::UpdateListener<Eng>>(inflected_envelope),
        check::<crate::ops::update_resource_configuration::UpdateResourceConfiguration<Eng>>(
            inflected_envelope,
        ),
        check::<crate::ops::update_resource_gateway::UpdateResourceGateway<Eng>>(
            inflected_envelope,
        ),
        check::<crate::ops::update_rule::UpdateRule<Eng>>(inflected_envelope),
        check::<crate::ops::update_service::UpdateService<Eng>>(inflected_envelope),
        check::<crate::ops::update_service_network::UpdateServiceNetwork<Eng>>(inflected_envelope),
        check::<crate::ops::update_service_network_vpc_association::UpdateServiceNetworkVpcAssociation<Eng>>(inflected_envelope),
        check::<crate::ops::update_target_group::UpdateTargetGroup<Eng>>(inflected_envelope),
    ])
}

/// Serves a modelled operation through the framework exactly as the routing table would,
/// after stating a refusal of its input in the modelled `ValidationException`.
///
/// It holds no operation of its own: the one it delegates to is the one the service's routing
/// table names for the request, resolved from the `svc` the framework passes into
/// [`ErasedOperation::run`]. So the framework owns the whole request walk and every answer a
/// request that IS valid gets; this wrapper owns only the shape of a refusal of the request.
pub struct RequestValidation {
    checks: HashMap<&'static str, Checked>,
}

impl RequestValidation {
    /// The one value a service holds, built once in its constructor: the table is per-engine
    /// (an operation is generic over the engine it was constructed from), so it is built
    /// where the engine type is known rather than per request.
    pub fn new<Eng: Send + Sync + 'static>() -> Self {
        Self {
            checks: checks::<Eng>(),
        }
    }

    /// Whether one of this service's modelled operations serves `req` — the condition under
    /// which the service claims it for this wrapper, so a request that addresses no operation
    /// of this service keeps the framework's own routing refusal.
    pub fn serves(&self, definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> bool {
        self.serving_key(definition, req).is_some()
    }

    /// The routing key of the operation that serves `req`: the one the model's own routing
    /// table names for it, and which this module holds a check for.
    fn serving_key<'r>(
        &self,
        definition: &dyn ErasedServiceDefinition,
        req: &'r RtRequest,
    ) -> Option<&'r str> {
        let key = definition.protocol().routing_key(req).ok()?;
        (self.checks.contains_key(key) && definition.routing_table().get(key).is_some())
            .then_some(key)
    }
}

impl ErasedOperation for RequestValidation {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let definition = svc.definition();
            // The codec the request is SERVED in, resolved the way the framework's own
            // dispatch resolves it: this service's own `override_protocol` where it states
            // one, else the model-derived protocol. A layer that read the request with a
            // different codec from the operation behind it would find a different violation
            // set.
            let protocol = svc
                .override_protocol()
                .unwrap_or_else(|| definition.protocol());
            let Some(key) = self.serving_key(definition, req) else {
                // Unreachable through `Service::override_operation`, which claims a request
                // only when an operation of the table serves it; answered as the framework
                // answers an unroutable request rather than guessed at.
                return definition.routing_error_response(req);
            };
            let refused = self.checks.get(key).and_then(|checked| {
                // The modelled constraints first, in the order the framework's own walk
                // reports them, then the one constraint no walk ahead of a handler can check
                // — a `name`'s look-ahead `@pattern` — so one request is refused ONCE over
                // every member at fault and the clause order follows the pass that found
                // each.
                let mut violations = (checked.refuse)(protocol, req);
                if let Some(kind) = checked.named {
                    if let Some(name) = submitted_name(req) {
                        if let Err(violation) =
                            crate::state::check_resource_name(kind, NAME_MEMBER, &name)
                        {
                            violations.push(violation);
                        }
                    }
                }
                let exception = crate::state::validation_exception_in(&violations, checked.envelope)?;
                Some(exception)
            });
            if let Some(exception) = refused {
                return protocol
                    .serialize_error(
                        &exception,
                        &SCHEMA_VALIDATION_EXCEPTION,
                        super::VALIDATION_EXCEPTION,
                        VALIDATION_STATUS,
                    )
                    .unwrap_or_else(|e| definition.framework_error_response(e, req));
            }
            // Nothing to restate: run the generated deserialize -> validate -> handle ->
            // serialize walk. Reached through the routing table rather than through
            // `override_operation`, which would route straight back here.
            match definition.routing_table().get(key) {
                Some(op) => op.run(svc, req, ctx).await,
                None => definition.routing_error_response(req),
            }
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names" — the operation
        // this wrapper delegates to, so its model-declared schemes decide and this wrapper
        // cannot weaken them.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every key the table holds is one this service's generated routing table serves.
    ///
    /// What pins the table to the service: a checked operation the routing table cannot serve
    /// would be one this wrapper validates a request for and then has nothing to delegate to.
    #[test]
    fn every_checked_operation_is_one_the_routing_table_serves() {
        // The engine is a type parameter and nothing in the table reads it (each operation
        // holds its own), so the unit type stands in for one here.
        let entry = crate::ServiceDefinition::<()>::new(::std::sync::Arc::new(()));
        for key in checks::<()>().keys() {
            assert!(
                entry.routing_table().get(key).is_some(),
                "case {key:?}: the routing table must serve every checked operation"
            );
        }
    }

    /// This module checks as many operations as the service's own crate holds files for.
    ///
    /// The other direction, and the one that makes the restatement complete: an operation
    /// missing from the table would answer its own boundary refusals in the framework's
    /// generic body, without the `reason` the model requires. The count is read off the
    /// operation modules this crate holds — one file per operation, which is this crate's
    /// layout — so an operation added to the service fails this until it is checked too.
    #[test]
    fn as_many_operations_are_checked_as_this_crate_serves() {
        let handlers = ::std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src/ops"))
            .expect("the crate holds one handler file per operation")
            .filter_map(Result::ok)
            .filter(|entry| {
                entry.path().extension().is_some_and(|kind| kind == "rs")
                    && entry.file_name() != "mod.rs"
            })
            .count();
        assert_eq!(
            checks::<()>().len(),
            handlers,
            "case every operation: this crate serves {handlers} operations, so that many \
             state their refusals in the modelled ValidationException"
        );
    }
}
