// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-verifiedpermissions-verifiedpermissions` service: how it claims requests and how it words the
//! failures the framework hands back.
//!
//! EDIT THIS FILE. It is emitted once with working defaults and is never
//! regenerated, so a choice made here survives adding another service or
//! re-running the generator.
//!
//! `EmulatedService` is what the router mounts (`EmulatedService::new(engine)`).
//! It wraps the generated [`ServiceDefinition`], which carries the model-derived half
//! of this service — its identity, its wire protocol, and its operation routing
//! table — built from the Smithy model at compile time. You do not edit the
//! entry; you edit the behavioral seams below.
//!
//! Five opt-in seams are yours to change; every one defaults to the framework's
//! own behaviour, so an unedited service still routes and answers correctly:
//!
//! - `can_handle` — which requests this service claims. The default matches the
//!   request's resolved route key against this service's signing name. Edit it
//!   for anything the model does not express: a signing name shared by several
//!   services, or routing that keys on the access-key id.
//! - `override_operation` — serve a request the model's routing key cannot name
//!   correctly, or serve the modelled one behind a decision taken in front of it.
//!   This service serves every modelled operation behind the authorization
//!   decision AWS takes ahead of a handler ([`authorization`]), reached through
//!   the generated routing table so no operation is constructed twice.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. This service words a broken model constraint itself
//!   ([`validation_refusal`]) and keeps the framework's wording for every other
//!   class of refusal.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. The default returns `None`, so the entry
//!   renders the protocol-correct default (query -> 400 InvalidAction, awsJson ->
//!   404, …). Return `Some(resp)` to answer in your own envelope if desired.
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.

use smithy_server_runtime::{
    http, ErasedOperation, Operation, OperationRoutingTable, Refusal, Refused, Service,
};
use std::sync::Arc;

use aws_smithy_schema::{Schema, ShapeType};
use aws_smithy_schema_server::Violation;

use crate::ops::types;
use authorization::Addressing;

/// Whether IAM lets the calling principal perform the action a request asks for, which
/// every modelled operation of this service is served behind ([`authorization::Gated`],
/// wired in [`Service::override_operation`]).
pub mod authorization;

pub mod member_constraints;

/// The bound on how large an authorization request's body may be
/// ([`request_size::Bounded`], wired in [`gated_table`]).
pub mod request_size;

/// The error code this service answers a boundary constraint refusal with — the
/// `ValidationException` its model declares on every operation, which is also the
/// code the framework's own default picks on this protocol. It travels with the
/// message below, so a reworded refusal never loses its matching code.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// Every shape of this REQUEST surface that declares a member the model makes a
/// MAP — the shapes a violation path can carry a caller-chosen key out of.
///
/// A step from a collection into one of its elements reaches the dotted path as
/// `<position-or-key>.member` whichever kind of collection it was, so what that
/// step is spelled by is decided by the TYPE the model declares for the member
/// one step up, read off that member's own schema below. These are the schemas
/// the model generated, so no member's type is restated here: a shape is listed,
/// and [`declares_map_member`] keeps the members whose declared type is a map.
///
/// The path names every member it descended through, a union's arm included
/// (`context.contextMap.<key>.member.…`), so the member one step up is always a
/// member of one of these shapes. One list covers every operation because that
/// member is addressed by NAME and no member name this service declares a map is
/// a list anywhere in its model — `tags`, `encryptionContext`, `attributes`,
/// `contextMap` and `record` are maps wherever they appear, and `entityList`,
/// `parents`, `set`, `requests`, `clientIds` and `audiences` are lists wherever
/// they do (`smithy_query(query="shape", shape="TagMap")` and the shapes below).
const SHAPES_DECLARING_A_MAP: &[&Schema] = &[
    // `TagResource$tags` and `CreatePolicyStore$tags`: a resource's tag set,
    // keyed by tag key.
    types::TAG_RESOURCE_INPUT_SCHEMA,
    types::CREATE_POLICY_STORE_INPUT_SCHEMA,
    // `KmsEncryptionSettings$encryptionContext`: the encryption context a
    // policy store is created or updated with, keyed by context key.
    types::KMS_ENCRYPTION_SETTINGS_SCHEMA,
    // `EntityItem$attributes` and `EntityItem$tags`: one entity's attributes and
    // Cedar tags, keyed by attribute and tag name.
    types::ENTITY_ITEM_SCHEMA,
    // `ContextDefinition$contextMap`: an authorization request's context, keyed
    // by context key.
    types::CONTEXT_DEFINITION_SCHEMA,
    // `AttributeValue$record` and `CedarTagValue$record`: a Cedar record nested
    // inside an attribute or a tag value, keyed by field name.
    types::ATTRIBUTE_VALUE_SCHEMA,
    types::CEDAR_TAG_VALUE_SCHEMA,
];

/// Whether the member a dotted path segment names is one the model declares a
/// MAP, so a step into one of its entries is addressed by the key the caller
/// sent rather than by a position.
///
/// The segment is compared against the member name spelled the way the framework
/// spells it in the path it walks constraints with
/// ([`aws_smithy_schema_server::constraints::path::member`]), so the two cannot
/// drift into different casings of one member.
fn declares_map_member(segment: &str) -> bool {
    SHAPES_DECLARING_A_MAP.iter().any(|shape| {
        shape.members().iter().any(|member| {
            matches!(member.shape_type(), ShapeType::Map)
                && member.member_name().is_some_and(|name| {
                    aws_smithy_schema_server::constraints::path::member(name) == segment
                })
        })
    })
}

/// One member of the request as a JSON pointer rooted at the request body, built
/// from the dotted path the framework walks its constraints with.
///
/// The spelling itself — a pointer segment per dotted segment, a collection step
/// spelled by the element alone, a list element renumbered to the 0-based index
/// RFC 6901 gives an array element, a map entry's key kept as sent with `~` and
/// `/` escaped — is the one every service of this tree shares
/// ([`service_common::json_pointer`]). The one fact the dotted path does not
/// carry is whether a collection step entered a list or a map, so this service
/// answers that from its own model ([`declares_map_member`]) and the shared rule
/// turns it into the spelling.
fn json_pointer(dotted: &str) -> String {
    service_common::json_pointer::json_pointer_keyed(dotted, declares_map_member)
}

/// The clause one violation states: the member it is about, addressed as a JSON
/// pointer, and the requirement that member failed — and NOTHING of the value
/// that was submitted.
///
/// The requirement half is the framework's, taken off the clause it renders for
/// this violation rather than rewritten here, so a constraint class it learns to
/// report cannot drift from this wording. Only the `Value '<submitted>' ` /
/// `Value null ` subject is replaced, because this service states no value at
/// all: a member outside its constraint can carry caller data, and the member the
/// clause names is what a caller has to fix.
fn clause(violation: &Violation) -> String {
    let addressed = Violation {
        path: json_pointer(&violation.path),
        kind: violation.kind.clone(),
        value: violation.value.clone(),
        sensitive: violation.sensitive,
    };
    let stated = addressed.message();
    let subject = match &addressed.value {
        Some(submitted) => format!("Value '{submitted}' "),
        None => "Value null ".to_string(),
    };
    match stated.strip_prefix(&subject) {
        Some(requirement_half) => format!("Value {requirement_half}"),
        // The framework worded the clause some other way; it is still a true
        // statement of the refusal, so it is passed through rather than dropped.
        None => stated,
    }
}

/// How this service states the framework's refusal of a request that broke a
/// constraint its model declares: one clause per violation, in the envelope
/// `N validation error(s) detected. <clause>; <clause>`.
///
/// The count is followed by a PERIOD, where the framework's own default follows
/// it with a colon, and each clause addresses its member as a JSON pointer rather
/// than as a dotted path, because that pointer is the machine-readable half of
/// the message — the same spelling this service's own input checks report in
/// `ValidationException$fieldList` ([`crate::ops::paths`]). `None` when there is
/// nothing to state, which keeps the framework's wording.
fn validation_refusal(violations: &[Violation]) -> Option<Refused> {
    let clauses: Vec<String> = violations.iter().map(clause).collect();
    let message = member_constraints::validation_envelope(&clauses)?;
    Some(Refused {
        code: VALIDATION_EXCEPTION.to_string(),
        message,
    })
}

/// The `com-amazonaws-verifiedpermissions-verifiedpermissions` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// One wrapper per modelled operation, keyed by the routing key the model names that
    /// operation by: the authorization decision AWS takes in front of a handler
    /// ([`gated_table`]).
    gated: OperationRoutingTable,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            gated: gated_table::<::engine::InMemoryEngine>(&engine),
            entry: crate::ServiceDefinition::new(engine),
        }
    }
}

/// Every modelled operation of this service behind [`authorization::Gated`], each with the
/// member its own input binds the resource it addresses to ([`Addressing`], read off
/// `smithy_query(query="shape", shape="<Operation>Input")`).
///
/// Whether the caller may perform the action is a property of the REQUEST rather than of
/// what a handler goes on to do, so the decision is taken here for all of them at once: no
/// handler can forget it and none of them takes it twice. Every operation is listed, because
/// AWS takes the decision for every one of them. Each wrapper serves the operation the
/// generated table already holds, so no operation is constructed a second time.
fn gated_table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    macro_rules! gated {
        ($($module:ident :: $operation:ident => $addressing:expr),+ $(,)?) => {
            $(
                table.add_operation(
                    <crate::ops::$module::$operation<Eng> as Operation>::NAME,
                    Box::new(authorization::Gated::new(
                        Arc::clone(engine),
                        <crate::ops::$module::$operation<Eng> as Operation>::NAME,
                        $addressing,
                    )) as Box<dyn ErasedOperation>,
                );
            )+
        };
    }
    // The AUTHORIZATION calls, which carry their whole input in the request body
    // and are bounded by the published quota on that body's size
    // ([`request_size`]) in front of the same decision every other operation is
    // served behind.
    macro_rules! gated_and_bounded {
        ($($module:ident :: $operation:ident => $addressing:expr),+ $(,)?) => {
            $(
                table.add_operation(
                    <crate::ops::$module::$operation<Eng> as Operation>::NAME,
                    Box::new(request_size::Bounded::new(authorization::Gated::new(
                        Arc::clone(engine),
                        <crate::ops::$module::$operation<Eng> as Operation>::NAME,
                        $addressing,
                    ))) as Box<dyn ErasedOperation>,
                );
            )+
        };
    }
    gated_and_bounded!(
        batch_is_authorized::BatchIsAuthorized => Addressing::StoreReference,
        batch_is_authorized_with_token::BatchIsAuthorizedWithToken => Addressing::StoreReference,
        is_authorized::IsAuthorized => Addressing::StoreReference,
        is_authorized_with_token::IsAuthorizedWithToken => Addressing::StoreReference,
    );
    gated!(
        // `requests[].policyStoreId`: the stores are named per item rather than once for
        // the call, so its input binds no single store ARN.
        batch_get_policy::BatchGetPolicy => Addressing::NoResource,
        create_identity_source::CreateIdentitySource => Addressing::StoreReference,
        create_policy::CreatePolicy => Addressing::StoreReference,
        // The store is what this call CREATES, so it names none.
        create_policy_store::CreatePolicyStore => Addressing::NoResource,
        create_policy_store_alias::CreatePolicyStoreAlias => Addressing::StoreIdAndAlias,
        create_policy_template::CreatePolicyTemplate => Addressing::StoreReference,
        delete_identity_source::DeleteIdentitySource => Addressing::StoreReference,
        delete_policy::DeletePolicy => Addressing::StoreReference,
        delete_policy_store::DeletePolicyStore => Addressing::StoreReference,
        delete_policy_store_alias::DeletePolicyStoreAlias => Addressing::AliasName,
        delete_policy_template::DeletePolicyTemplate => Addressing::StoreReference,
        get_identity_source::GetIdentitySource => Addressing::StoreReference,
        get_policy::GetPolicy => Addressing::StoreReference,
        get_policy_store::GetPolicyStore => Addressing::StoreReference,
        get_policy_store_alias::GetPolicyStoreAlias => Addressing::AliasName,
        get_policy_template::GetPolicyTemplate => Addressing::StoreReference,
        get_schema::GetSchema => Addressing::StoreReference,
        list_identity_sources::ListIdentitySources => Addressing::StoreReference,
        list_policies::ListPolicies => Addressing::StoreReference,
        // The two listings are over the whole account, so neither names a resource.
        list_policy_store_aliases::ListPolicyStoreAliases => Addressing::NoResource,
        list_policy_stores::ListPolicyStores => Addressing::NoResource,
        list_policy_templates::ListPolicyTemplates => Addressing::StoreReference,
        list_tags_for_resource::ListTagsForResource => Addressing::ResourceArn,
        put_schema::PutSchema => Addressing::StoreReference,
        tag_resource::TagResource => Addressing::ResourceArn,
        untag_resource::UntagResource => Addressing::ResourceArn,
        update_identity_source::UpdateIdentitySource => Addressing::StoreReference,
        update_policy::UpdatePolicy => Addressing::StoreReference,
        update_policy_store::UpdatePolicyStore => Addressing::StoreReference,
        update_policy_template::UpdatePolicyTemplate => Addressing::StoreReference,
    );
    table
}

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // Claim a request whose resolved route key is this service's signing
        // name. Edit this for anything the model does not express — a signing
        // name shared by several services, or access-key-id-based routing.
        match smithy_server_runtime::resolve_route_key(parts) {
            Some(key) => key == self.entry.identity().signing_name(),
            None => false,
        }
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // NOT a re-route: the key is the one the generated table's own protocol resolves,
        // and the operation it names is the one served — behind [`authorization::Gated`],
        // so whether IAM lets the caller perform the action is decided before the operation
        // reads or writes anything, and a refused request reaches no handler at all. Every
        // operation this service publishes is in that table; a key the model does not name
        // resolves to `None` here, so the router's routing-error path is untouched.
        self.entry
            .protocol()
            .routing_key(req)
            .ok()
            .and_then(|key| self.gated.get(key))
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // The centralized walk calls this on a framework-level refusal (an absent
        // required member, or a value outside a declared bound) to let this
        // service reword it. This service states that class of refusal in its own
        // envelope — see [`validation_refusal`], which carries the matching
        // `ValidationException` code — and keeps the framework's code and wording
        // for every other class, which an unauthenticated caller's 403 is.
        match refusal {
            Refusal::Invalid(violations) => validation_refusal(violations),
            _ => None,
        }
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it. Returning `None` renders the protocol-correct
        // default for this service's envelope (query -> 400 InvalidAction text/xml,
        // awsJson -> 404, rpcv2Cbor -> 404, rest -> 501). Return `Some(resp)` to
        // word that routing failure in your own envelope instead.
        let _ = req;
        None
    }

    fn override_framework_error(
        &self,
        error: &aws_smithy_schema_server::ProtocolError,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this on a transport-level failure it detects up front —
        // before (or instead of) naming an operation — such as a malformed
        // `aws-chunked` body. Returning `None` keeps the entry's protocol-correct
        // rendering. Return `Some(resp)` to reword that failure in your own
        // envelope. The error is borrowed, so the default renderer can still
        // consume it on `None`.
        let _ = error;
        None
    }
}
