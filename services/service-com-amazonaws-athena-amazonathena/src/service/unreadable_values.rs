// SPDX-License-Identifier: CC0-1.0

//! This service's request-DESERIALIZATION layer: how a value the modelled member it is bound
//! to cannot be READ from is refused.
//!
//! # The rule
//!
//! Two refusals precede every handler of this service, and they are not the same error class:
//!
//! * a value whose JSON class the modelled type of its member cannot be read from — a number
//!   where the model declares a string, a string where it declares an integer, a list where it
//!   declares a structure — never becomes a value at all. No member was read, so no bound on
//!   it was reached and no operation of this service ran: the refusal belongs to the WIRE
//!   PROTOCOL rather than to any operation, and it is answered as that layer's own class
//!   ([`SERIALIZATION_EXCEPTION`], a shape no operation of this model declares) stating the
//!   two facts the caller has to reconcile — the CLASS of value it sent and the modelled type
//!   that value could not become;
//! * a value that WAS read and then broke a rule the model declares (an absent `@required`
//!   member, a `@length`/`@range`/`@pattern`/enum violation) is a CONSTRAINT refusal, which
//!   this service answers as its own `InvalidRequestException`
//!   ([`super::input_validation`]).
//!
//! The framework renders BOTH as `ValidationException` with the codec's own prose
//! (`vendor/smithy-server-runtime/src/pre_dispatch.rs`, where every `ProtocolError::Serde`
//! takes that code), and the seam a service has for rewording a refusal is never reached for
//! this one: a type mismatch has no structured form, so `Service::override_refusal` is not
//! asked about it at all. A client — or an SDK error mapper — that tells an unreadable
//! request from a constraint violation then takes the wrong branch, because the two classes
//! are different exception types on the wire. The vendored tree is read-only from a service
//! crate, so the separation is made here, at the one seam a service has BEFORE dispatch
//! ([`crate::service::EmulatedService::override_operation`]).
//!
//! Nothing about the model is written down here: which members a body may carry comes off the
//! addressed operation's own input schema ([`input_schema`], over this service's own list of
//! them), and WHETHER a value can be read into the member it is bound to is the workspace's
//! one statement of that question (`service_common::json_wire_values::reads_as`), so this
//! layer cannot disagree with the request layers of the other services that answer it. Only
//! the body's own TOP level is read, as the codec reads it: a member `Schema` in this
//! framework carries its target's kind but not its target's own schema, so a value nested
//! inside a structure, a list or a map is left to the codec exactly as it is today.
//!
//! Both wire forms of this service reach it ([`super::rpc_wire_form`]): the operation is
//! resolved with the protocol the REQUEST is served in, and a member the modelled form binds
//! to a path segment or a query parameter is one an RPC client puts in the body, so a body
//! that names it is read against that member's own modelled type either way.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use ::aws_smithy_schema::{Schema, ShapeId, ShapeType};
use ::serde_json::Value;
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, OperationContext, Service,
};

/// The error class a request carrying a value that cannot be deserialized is refused with.
///
/// The PROTOCOL's own rather than one of this service's modelled shapes: the value never
/// became a value, so no operation ran to answer with an error of its own. The framework
/// already answers this class for a JSON body it cannot process at all
/// (`pre_dispatch.rs`'s terminal arm), which is the same refusal one unreadable member earns.
const SERIALIZATION_EXCEPTION: &str = "SerializationException";

/// The status such a refusal is answered at: the caller sent something this API cannot read,
/// which is a fault in the request.
const SERIALIZATION_EXCEPTION_STATUS: u16 = 400;

/// The member that refusal carries its sentence in — spelled with a capital `M`, the
/// spelling every error shape of this model declares its prose under
/// ([`super::input_validation`]).
const MESSAGE_MEMBER: &str = "Message";

/// The two suffixes this model names an operation's INPUT shape with: the operation's own name
/// and one of these, which is what [`input_schema`] resolves a routing key through. Both are
/// in use — `ListNamedQueriesInput` beside `GetSessionEndpointRequest` — so both are tried.
const INPUT_SHAPE_SUFFIXES: &[&str] = &["Input", "Request"];

/// Whether this layer refuses `req`: its body carries a value the modelled member it is bound
/// to cannot be read from.
pub(crate) fn refuses(definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> bool {
    sentence(definition, req).is_some()
}

/// The sentence refusing `req`, when a value its body carries cannot be read into the modelled
/// type of the member it is bound to.
///
/// `None` is "nothing for THIS layer to refuse", which covers several outcomes deliberately:
/// the body reads cleanly; the body is not a JSON object, so no member of it can be named (the
/// framework's own rendering of an unreadable body stands); or the request names no operation
/// this service serves, which is the router's routing failure to answer.
fn sentence(definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> Option<String> {
    let key = definition
        .wire_protocol(req)
        .protocol()
        .routing_key(req)
        .ok()?;
    unreadable_member(input_schema(key)?, req.body().bytes().unwrap_or_default())
}

/// The first member of `body` whose JSON class the modelled type of the member of `input` it is
/// bound to cannot be read from, as the sentence refusing it.
///
/// A key naming no member is ignored, exactly as the codec ignores it, and a JSON `null` is
/// ABSENCE rather than a class its member cannot hold, so it is not this layer's to refuse.
fn unreadable_member(input: &Schema, body: &[u8]) -> Option<String> {
    let Ok(Value::Object(members)) = ::serde_json::from_slice::<Value>(body) else {
        return None;
    };
    members
        .iter()
        .filter_map(|(key, held)| {
            Some((
                ::service_common::json_wire_values::member_by_wire_name(input, key)?,
                held,
            ))
        })
        .find_map(|(member, held)| {
            (!::service_common::json_wire_values::reads_as(member.shape_type(), held)).then(|| {
                ::service_common::json_wire_values::coercion_message(
                    ::service_common::json_wire_values::json_value_class(held),
                    member.shape_type(),
                )
            })
        })
}

/// The input schema of the operation `operation` names, or `None` when this service serves no
/// operation by that name.
///
/// Read off this service's own list of input shapes
/// ([`super::input_validation::INPUT_SCHEMAS`]) by the shape NAME each schema carries — so
/// nothing here restates what the model says, and an operation added to the model reaches this
/// layer by a rebuild.
fn input_schema(operation: &str) -> Option<&'static Schema> {
    super::input_validation::INPUT_SCHEMAS
        .iter()
        .copied()
        .find(|input| {
            INPUT_SHAPE_SUFFIXES.iter().any(|suffix| {
                input.shape_id().shape_name() == format!("{operation}{suffix}")
            })
        })
}

/// The `Message` member of the serialization refusal's shape.
static SERIALIZATION_MESSAGE: Schema = Schema::new_member(
    ShapeId::from_static(
        "smithy.framework#SerializationException$Message",
        "smithy.framework",
        MESSAGE_MEMBER,
    ),
    ShapeType::String,
    MESSAGE_MEMBER,
    0,
)
.with_xml_name(MESSAGE_MEMBER)
.with_json_name(MESSAGE_MEMBER);

/// Schema for the serialization refusal's shape.
///
/// In the `smithy.framework` namespace for the same reason as the scaffold's synthetic shapes
/// ([`crate::scaffolded`]): this shape is in no service's model, so it must not collide with a
/// modelled one. The wire class is the one handed to the protocol's own error serializer, not
/// this id.
static SERIALIZATION_SCHEMA: Schema = Schema::new_struct(
    ShapeId::from_static(
        "smithy.framework#SerializationException",
        "smithy.framework",
        SERIALIZATION_EXCEPTION,
    ),
    ShapeType::Structure,
    &[&SERIALIZATION_MESSAGE],
);

/// The body of a serialization refusal: the one sentence it states.
#[derive(Debug, Clone)]
struct Unreadable {
    /// The sentence — `service_common::json_wire_values::coercion_message`.
    message: String,
}

impl SerializableStruct for Unreadable {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_string(&SERIALIZATION_MESSAGE, self.message.as_str())?;
        Ok(())
    }
}

/// The operation this service serves for a request carrying a value it cannot read into the
/// modelled member that value is bound to.
///
/// An [`ErasedOperation`] rather than a response built in `Service::override_operation`,
/// because that seam hands the router a BORROWED operation. It holds no state: the refusal is
/// re-derived from the same request the router passes back into [`ErasedOperation::run`], so
/// one value serves every such request.
pub(crate) struct UnreadableValues;

impl ErasedOperation for UnreadableValues {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        let definition = svc.definition();
        // The same decision `Service::override_operation` made, re-derived from the same
        // request: this operation is reached only when it answered `Some`, so the refusal is
        // found again. Were it somehow not, the request is served exactly as the generated
        // routing table would serve it rather than refused in words nothing decided.
        let Some(message) = sentence(definition, req) else {
            return match definition
                .wire_protocol(req)
                .protocol()
                .routing_key(req)
                .ok()
                .and_then(|key| definition.routing_table().get(key))
            {
                Some(op) => op.run(svc, req, ctx),
                None => Box::pin(::std::future::ready(definition.routing_error_response(req))),
            };
        };
        let refused = definition
            .wire_protocol(req)
            .protocol()
            .serialize_error(
                &Unreadable {
                    message: message.clone(),
                },
                &SERIALIZATION_SCHEMA,
                SERIALIZATION_EXCEPTION,
                SERIALIZATION_EXCEPTION_STATUS,
            )
            // The protocol writes one string member into its own envelope, so this cannot
            // fail; a codec that somehow could not is answered in the envelope the framework
            // renders a malformed request in, at the same status.
            .unwrap_or_else(|_| {
                definition.framework_error_response(
                    ::aws_smithy_schema_server::ProtocolError::Malformed(message),
                    req,
                )
            });
        Box::pin(::std::future::ready(refused))
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names", so a request this
        // layer refuses is still authenticated exactly as the operation it addressed is: an
        // unreadable value is no reason to answer an unsigned caller.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a routing key resolves to the input shape the model gives that operation, under
    /// either of the two suffixes this model names one with, and a name no operation of this
    /// service carries resolves to nothing.
    #[test]
    fn every_routing_key_resolves_to_its_modelled_input() {
        for operation in [
            "ListNamedQueries",
            "StartQueryExecution",
            "CreateSystemTableConfiguration",
            "GetSessionEndpoint",
            "StartSession",
        ] {
            let resolved = input_schema(operation).map(|input| input.shape_id().shape_name());
            assert!(
                resolved.is_some_and(|shape| INPUT_SHAPE_SUFFIXES
                    .iter()
                    .any(|suffix| shape == format!("{operation}{suffix}"))),
                "case {operation:?}: expected the modelled input shape, got {resolved:?}"
            );
        }
        for unknown in ["ListNamedQueriesInput", "NoSuchOperation", ""] {
            assert!(
                input_schema(unknown).is_none(),
                "case {unknown:?}: expected no input shape, got one"
            );
        }
    }

    /// Every input this layer reads a request against is reachable by the operation name its
    /// routing key carries: a model whose input shape is named otherwise would silently take
    /// this layer out of the path for that operation.
    #[test]
    fn every_input_is_reachable_by_its_operation_name() {
        for input in super::super::input_validation::INPUT_SCHEMAS {
            let shape = input.shape_id().shape_name();
            let operation = INPUT_SHAPE_SUFFIXES
                .iter()
                .find_map(|suffix| shape.strip_suffix(*suffix))
                .unwrap_or_else(|| panic!("case {shape}: expected an input shape name"));
            assert_eq!(
                input_schema(operation).map(|resolved| resolved.shape_id().shape_name()),
                Some(shape),
                "case {shape}: expected to resolve from {operation:?}"
            );
        }
    }

    /// RULE: the member a refusal is about is the FIRST one of the body the modelled input
    /// cannot read, and a key the input declares no member for is ignored exactly as the codec
    /// ignores it.
    ///
    /// The rows span the classes a body can carry against a string member, an enumerated one
    /// and an integer one, and the bodies that name no member at all.
    #[test]
    fn the_refusal_is_about_a_member_the_input_declares() {
        // (case, the input schema, the body, the sentence the refusal states)
        let rows: &[(&str, &Schema, &[u8], Option<&str>)] = &[
            (
                "a number bound to a string member",
                crate::ops::types::CREATE_SYSTEM_TABLE_CONFIGURATION_INPUT_SCHEMA,
                br#"{"KmsKeyArn":7}"#,
                Some("NUMBER_VALUE can not be converted to a String"),
            ),
            (
                "a flag bound to a string member",
                crate::ops::types::CREATE_SYSTEM_TABLE_CONFIGURATION_INPUT_SCHEMA,
                br#"{"ClientRequestToken":true}"#,
                Some("BOOLEAN_VALUE can not be converted to a String"),
            ),
            (
                "an object bound to an enumerated member, which is a string on the wire",
                crate::ops::types::CREATE_SYSTEM_TABLE_CONFIGURATION_INPUT_SCHEMA,
                br#"{"TableName":{"Name":"QUERY_HISTORY"}}"#,
                Some("OBJECT_VALUE can not be converted to a String"),
            ),
            (
                "a well-typed body",
                crate::ops::types::CREATE_SYSTEM_TABLE_CONFIGURATION_INPUT_SCHEMA,
                br#"{"TableName":"QUERY_HISTORY","KmsKeyArn":"arn:aws:kms:::key/k"}"#,
                None,
            ),
            (
                "a string bound to an integer member",
                crate::ops::types::LIST_NAMED_QUERIES_INPUT_SCHEMA,
                br#"{"MaxResults":"10"}"#,
                Some("STRING_VALUE can not be converted to an Integer"),
            ),
            (
                "a list bound to an integer member",
                crate::ops::types::LIST_NAMED_QUERIES_INPUT_SCHEMA,
                br#"{"MaxResults":[10]}"#,
                Some("ARRAY_VALUE can not be converted to an Integer"),
            ),
            (
                "a well-typed integer beside a well-typed string",
                crate::ops::types::LIST_NAMED_QUERIES_INPUT_SCHEMA,
                br#"{"MaxResults":10,"WorkGroup":"primary"}"#,
                None,
            ),
            (
                "a string bound to a structure member",
                crate::ops::types::START_QUERY_EXECUTION_INPUT_SCHEMA,
                br#"{"QueryString":"SELECT 1","EngineConfiguration":"none"}"#,
                Some("STRING_VALUE can not be converted to a Structure"),
            ),
            (
                "a null, which is absence rather than a class its member cannot hold",
                crate::ops::types::CREATE_SYSTEM_TABLE_CONFIGURATION_INPUT_SCHEMA,
                br#"{"KmsKeyArn":null}"#,
                None,
            ),
            (
                "a key the input declares no member for",
                crate::ops::types::CREATE_SYSTEM_TABLE_CONFIGURATION_INPUT_SCHEMA,
                br#"{"Unmodelled":[]}"#,
                None,
            ),
            (
                "a body that is not a JSON object",
                crate::ops::types::CREATE_SYSTEM_TABLE_CONFIGURATION_INPUT_SCHEMA,
                b"[]",
                None,
            ),
            (
                "an absent body",
                crate::ops::types::CREATE_SYSTEM_TABLE_CONFIGURATION_INPUT_SCHEMA,
                b"",
                None,
            ),
        ];
        for (case, input, body, expected) in rows {
            let stated = unreadable_member(input, body);
            assert_eq!(
                stated.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
