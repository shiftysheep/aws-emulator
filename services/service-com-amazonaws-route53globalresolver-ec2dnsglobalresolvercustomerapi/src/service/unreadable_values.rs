// SPDX-License-Identifier: CC0-1.0

//! This service's request-DESERIALIZATION layer: how a body value the modelled member it is
//! bound to cannot be READ from is refused.
//!
//! # The rule
//!
//! Two refusals happen before a handler runs, and they are NOT the same error class:
//!
//! * a value whose JSON class the modelled type of its member admits no reading of — a number
//!   where the model declares a string, a quoted literal where it declares an integer, a list
//!   where it declares a structure — never becomes a value at all. Nothing was converted and no
//!   rule the model declares was even reached, so the request is refused by the PROTOCOL's own
//!   deserialization error ([`SERIALIZATION_EXCEPTION`], HTTP
//!   [`SERIALIZATION_EXCEPTION_STATUS`]), whose sentence states the two facts the caller has to
//!   reconcile: the CLASS of JSON value it sent and the modelled type that value could not
//!   become. That sentence travels in the capitalised `Message` member a protocol-level refusal
//!   carries it in;
//! * a value that WAS read and then broke a rule the model declares (an absent `@required`
//!   member, a `@length`, `@pattern` or enum break) is a CONSTRAINT refusal, which this service
//!   words itself in [`super::stated_refusal`] and answers under the modelled
//!   `ValidationException`.
//!
//! # Why it is stated here
//!
//! The framework renders BOTH as a constraint refusal carrying the codec's own parser prose, so
//! a client branching on the error class to decide whether to fix its serializer or fix a value
//! takes the wrong branch, and finds no sentence under the member a protocol refusal states it
//! in. The codec is in the agent-immutable `vendor/` tree, so the separation is made at the one
//! seam this service has before the walk begins: the layer every operation is served behind
//! ([`super::refused_requests`]), which asks this question first because deserialization
//! precedes the validation of what was read.
//!
//! Nothing about the model is written down here: which members a body may carry, under which
//! wire name each one arrives and what each is modelled as are read off the operation's own
//! input schema, and WHETHER a value can be read into the member it is bound to, the NAME its
//! class is stated under and the SENTENCE itself are the workspace's one statement of those
//! questions (`service_common::json_wire_values`), so this layer cannot disagree with the
//! request layers of the other services that answer them. Only the error class and the member
//! its sentence travels in are this service's.
//!
//! One deliberate SCOPE boundary: only the body's own TOP level is read, as a member `Schema`
//! in this framework carries its target's KIND but not its target's schema, so a value nested
//! inside a list, a map or a structure is left exactly as the codec reads it today.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use ::aws_smithy_schema::{Schema, ShapeId, ShapeType};
use ::serde_json::Value;
use ::service_common::json_wire_values::{
    coercion_message, json_value_class, member_by_wire_name, reads_as,
};
use ::smithy_server_runtime::ErasedServiceDefinition;

/// The wire error code (`__type`, and the `x-amzn-errortype` header a `restJson1` client
/// resolves an error shape from) a request carrying a value nothing could be read from is
/// refused under.
///
/// The PROTOCOL's own error rather than one of this service's modelled shapes: the model
/// declares none for it, because the request never became an input and no operation ran to
/// answer with an error of its own. A client reads it to learn that what it has to fix is the
/// request's FORM rather than one of its values.
const SERIALIZATION_EXCEPTION: &str = "SerializationException";

/// The status such a refusal carries: the caller sent something that cannot be read, so it is a
/// client fault — the same 400 every refusal of this service's input carries.
const SERIALIZATION_EXCEPTION_STATUS: u16 = 400;

/// The sentence refusing `req`, when a value its body carries at the top level cannot be read
/// into the modelled type of the member of `input` it is bound to.
///
/// `None` is "nothing for THIS layer to refuse", which covers several outcomes deliberately:
/// every value of the body reads; the body is not a JSON object, so no member of it can be
/// named (the framework's own rendering of a body it cannot read at all stands); or the body
/// is absent, which an operation that requires one is refused for by the constraint layer.
pub(super) fn sentence(input: &Schema, req: &RtRequest) -> Option<String> {
    unreadable_member(input, req.body().bytes().unwrap_or_default())
}

/// The first member of `body` whose JSON class the modelled type of the member of `input` it is
/// bound to admits no reading of, as the sentence refusing it.
///
/// Reads the shape, not the request: a member's wire name and its modelled target type both come
/// off `input`. A key naming no member is ignored, exactly as the codec ignores it, and an
/// explicit `null` is ABSENCE — which an absent `@required` member is the constraint layer's
/// refusal for, not this one's. One unreadable member is named, the first the body states, since
/// the refusal is the protocol's single marshalling failure rather than a list of breaks.
fn unreadable_member(input: &Schema, body: &[u8]) -> Option<String> {
    let Ok(Value::Object(members)) = ::serde_json::from_slice::<Value>(body) else {
        return None;
    };
    members
        .iter()
        .filter_map(|(key, held)| Some((member_by_wire_name(input, key)?, held)))
        .find_map(|(member, held)| {
            (!reads_as(member.shape_type(), held))
                .then(|| coercion_message(json_value_class(held), member.shape_type()))
        })
}

/// The `Message` member of this layer's own error shape.
///
/// Spelled `Message`: a protocol-level refusal carries its sentence under that capitalised key,
/// unlike this service's modelled errors and the framework's own pre-handler refusal renderer,
/// whose member is the lowercase `message`. A client reading a deserialization refusal finds the
/// sentence under no other name.
static SERIALIZATION_MESSAGE: Schema = Schema::new_member(
    ShapeId::from_static(
        "smithy.framework#SerializationException$Message",
        "smithy.framework",
        "Message",
    ),
    ShapeType::String,
    "Message",
    0,
)
.with_json_name("Message");

/// The schema of this layer's own error shape.
///
/// In the `smithy.framework` namespace for the same reason as the scaffold's synthetic shapes
/// ([`crate::scaffolded`]): this shape is in no service's model, so it must not collide with a
/// modelled one. The wire `__type` is the code handed to the protocol's own error serializer,
/// not this id.
static SERIALIZATION_SCHEMA: Schema = Schema::new_struct(
    ShapeId::from_static(
        "smithy.framework#SerializationException",
        "smithy.framework",
        "SerializationException",
    ),
    ShapeType::Structure,
    &[&SERIALIZATION_MESSAGE],
);

/// The body of a deserialization refusal: the one sentence it states.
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

/// The response refusing `req` with `message`, in the envelope the protocol THIS request is
/// served in writes a protocol-level error in.
pub(super) fn refusal(
    definition: &dyn ErasedServiceDefinition,
    req: &RtRequest,
    message: String,
) -> RtResponse {
    definition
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
        // The protocol writes one string member into its own envelope, so this cannot fail; a
        // codec that somehow could not is answered in the envelope the framework renders a
        // malformed request in, at the same status.
        .unwrap_or_else(|_| {
            definition.framework_error_response(
                ::aws_smithy_schema_server::ProtocolError::Malformed(message),
                req,
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the member a refusal is about is the FIRST one of the body whose JSON class the
    /// modelled member it is bound to cannot be read from; a value that reads, a key the input
    /// declares no member for, a `null` and a body that is no JSON object each state nothing.
    ///
    /// The rows differ along the CLASS of value sent and the modelled TYPE of the member it is
    /// bound to, over several inputs of this service — including members no recorded request
    /// reaches.
    #[test]
    fn the_refusal_names_the_class_and_the_modelled_target() {
        // (case, the input schema, the body, the sentence the refusal states)
        let rows: &[(&str, &Schema, &str, Option<&str>)] = &[
            (
                "a number bound to a string member",
                crate::ops::types::ASSOCIATE_HOSTED_ZONE_INPUT_SCHEMA,
                r#"{"resourceArn":7,"name":"an-association"}"#,
                Some("NUMBER_VALUE can not be converted to a String"),
            ),
            (
                "a flag bound to a string member",
                crate::ops::types::ASSOCIATE_HOSTED_ZONE_INPUT_SCHEMA,
                r#"{"name":true}"#,
                Some("BOOLEAN_VALUE can not be converted to a String"),
            ),
            (
                "an object bound to a string member",
                crate::ops::types::ASSOCIATE_HOSTED_ZONE_INPUT_SCHEMA,
                r#"{"resourceArn":{"arn":"a"}}"#,
                Some("OBJECT_VALUE can not be converted to a String"),
            ),
            (
                "a list bound to a string member",
                crate::ops::types::CREATE_CORE_NETWORK_ENDPOINT_INPUT_SCHEMA,
                r#"{"coreNetworkArn":["a"]}"#,
                Some("ARRAY_VALUE can not be converted to a String"),
            ),
            (
                "a string bound to a list member",
                crate::ops::types::CREATE_CORE_NETWORK_ENDPOINT_INPUT_SCHEMA,
                r#"{"ipAddresses":"one-address"}"#,
                Some("STRING_VALUE can not be converted to a List"),
            ),
            (
                "a list bound to a map member",
                crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
                r#"{"tags":[]}"#,
                Some("ARRAY_VALUE can not be converted to a Map"),
            ),
            (
                "text bound to a string member reads",
                crate::ops::types::ASSOCIATE_HOSTED_ZONE_INPUT_SCHEMA,
                r#"{"resourceArn":"arn:aws:route53globalresolver:us-east-2:000000000000:global-resolver/gr-1","name":"an-association"}"#,
                None,
            ),
            (
                "a value outside its modelled form is the constraint layer's to answer",
                crate::ops::types::ASSOCIATE_HOSTED_ZONE_INPUT_SCHEMA,
                r#"{"resourceArn":"not-an-arn","name":"an-association"}"#,
                None,
            ),
            (
                "an explicit null is absence, not a value of the wrong class",
                crate::ops::types::ASSOCIATE_HOSTED_ZONE_INPUT_SCHEMA,
                r#"{"resourceArn":null}"#,
                None,
            ),
            (
                "a key the input declares no member for",
                crate::ops::types::ASSOCIATE_HOSTED_ZONE_INPUT_SCHEMA,
                r#"{"notAModelledMember":7}"#,
                None,
            ),
            (
                "a body that is no JSON object names no member",
                crate::ops::types::ASSOCIATE_HOSTED_ZONE_INPUT_SCHEMA,
                "[7]",
                None,
            ),
            (
                "an absent body",
                crate::ops::types::ASSOCIATE_HOSTED_ZONE_INPUT_SCHEMA,
                "",
                None,
            ),
        ];
        for (case, input, body, expected) in rows {
            let stated = unreadable_member(input, body.as_bytes());
            assert_eq!(
                stated.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
