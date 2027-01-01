// SPDX-License-Identifier: CC0-1.0

//! This service's request-DESERIALIZATION layer: how a value in the request BODY that the
//! modelled member it is bound to cannot be READ from is refused.
//!
//! Two refusals happen before a handler runs, and they are not the same thing:
//!
//! * a value whose JSON class the modelled type of its member cannot hold — a number where
//!   the model declares a string, a quoted literal where it declares an integer — never
//!   becomes a value at all. Nothing was converted, so no member was read and no rule the
//!   model declares was reached: the refusal is the deserialization layer's own
//!   [`SERIALIZATION_EXCEPTION`], and it states the two facts the caller has to reconcile,
//!   the CLASS of JSON value it sent and the modelled type that value could not become,
//!   carried in the CAPITALIZED [`MESSAGE_MEMBER`] this condition is reported under;
//! * a value that WAS read and then broke a rule the model declares (an absent `@required`
//!   member, a `@length` / `@range` / `@pattern` / enum break) is a CONSTRAINT refusal, worded
//!   in [`super::validation`]'s envelope under the member the model spells `message`.
//!
//! The framework renders the first as the second — the codec's own prose ("expected string,
//! got number") in a constraint envelope — so a client cannot tell a request whose FORM it has
//! to fix from one whose VALUE it has to fix, and finds no sentence under the member this
//! refusal states one in. The vendored tree is read-only from a service crate, so the
//! separation is made here, at the one seam a service has before dispatch
//! ([`crate::service::EmulatedService::override_operation`]), exactly as the request layers of
//! the other services of this tree that answer it are
//! (`services/service-com-amazonaws-costexplorer-awsinsightsindexservice`,
//! `services/service-com-amazonaws-glue-awsglue`).
//!
//! THE RULE: for EVERY operation of this service, a body value the modelled member it is bound
//! to cannot be read from is refused as that coercion failure rather than as a constraint
//! violation. Nothing about one surface or one operation is written down: the members a body
//! may carry and the type each one is read into come off the operation's own input schema
//! ([`input_schema`]), WHETHER a class reads into a type and the SENTENCE itself are the
//! workspace's one statement of those questions (`service_common::json_wire_values`), so this
//! layer cannot disagree with those other request layers.
//!
//! Three deliberate limits, each of which leaves the codec's own answer standing:
//!
//! * only the body's own TOP level is read, as a member `Schema` in this framework carries its
//!   target's kind but not its target's schema, so a value nested inside a structure, a list or
//!   a map is left to the codec exactly as it is today;
//! * only a member whose modelled type this protocol carries in exactly ONE JSON form is
//!   answered here ([`named_type`]);
//! * a member the request carries in its URI, its query or a HEADER holds no value in the body,
//!   and an `@httpPayload` operation's body IS one member's value rather than the input object
//!   ([`reads_the_body_as_members`]).

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use ::aws_smithy_schema::{Schema, ShapeId, ShapeType};
use ::serde_json::Value;
use ::smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, OperationContext, Service,
};

/// The wire error code (`x-amzn-errortype`) a value nothing could be read from is refused
/// under, and the status it carries: the DESERIALIZATION layer's own `SerializationException`
/// (HTTP 400), which no model declares, rather than the modelled `ValidationException` a value
/// that WAS read and then broke a declared rule carries. RECORDED: this service answers that
/// code for such a request, which is also the code the rest of this workspace's request layers
/// answer the same sentence under — so a client tells a request whose FORM it has to fix from
/// one whose VALUE it has to fix by the error shape as well as by the member carrying the
/// sentence.
const SERIALIZATION_EXCEPTION: &str = "SerializationException";

/// See [`SERIALIZATION_EXCEPTION`]: the caller sent something this API cannot read, which is a
/// fault in the request.
const SERIALIZATION_EXCEPTION_STATUS: u16 = 400;

/// The member this refusal carries its sentence in.
///
/// Spelled with a capital `M`, unlike the lowercase `message` this service's own modelled
/// errors declare: a client reading a coercion refusal finds its reason under no other name.
const MESSAGE_MEMBER: &str = "Message";

/// Whether this layer refuses `req`: its body carries a value the modelled member it is bound
/// to cannot be read from.
pub(super) fn refuses(definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> bool {
    sentence(definition, req).is_some()
}

/// The sentence refusing `req`, when a value its body carries cannot be read into the modelled
/// type of the member it is bound to.
///
/// `None` is "nothing for THIS layer to refuse", which covers several outcomes deliberately:
/// every value of the body reads; the body is not a JSON object, so no member of it can be
/// named (the framework's own rendering of a body it cannot read at all stands); or the request
/// names no operation this service serves, which is the router's routing failure to answer.
fn sentence(definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> Option<String> {
    let key = definition.protocol().routing_key(req).ok()?;
    unreadable_member(input_schema(key)?, req.body().bytes().unwrap_or_default())
}

/// The first member of `body` whose JSON class the modelled type of the member of `input` it is
/// bound to cannot be read from, as the sentence refusing it.
///
/// A key naming no member is ignored, exactly as the codec ignores it, and a JSON `null` is
/// ABSENCE rather than a type error — which the constraint layer answers for. "First" is the
/// body's own order, which is the order the codec would have read the members in, so the member
/// named is the one the caller has to fix first.
fn unreadable_member(input: &Schema, body: &[u8]) -> Option<String> {
    if !reads_the_body_as_members(input) {
        return None;
    }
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
        .filter(|(member, _)| !is_bound_to_the_request(member))
        .find_map(|(member, held)| {
            let named = named_type(member.shape_type())?;
            (!::service_common::json_wire_values::reads_as(member.shape_type(), held)).then(|| {
                ::service_common::json_wire_values::unconverted_message(
                    ::service_common::json_wire_values::json_value_class(held),
                    named,
                )
            })
        })
}

/// Whether an operation's body is the input OBJECT, whose keys name members — the only shape of
/// body this layer reads.
///
/// An `@httpPayload` member's value IS the whole body, so a body of any class at all is that
/// member's value rather than an object of members: such an operation is left to the codec.
fn reads_the_body_as_members(input: &Schema) -> bool {
    input
        .members()
        .iter()
        .all(|member| member.http_payload().is_none())
}

/// Whether a member is read from the request itself rather than from the body, so the body
/// carries no value for it — a label in the URI, a query parameter or a header.
fn is_bound_to_the_request(member: &Schema) -> bool {
    member.http_label().is_some()
        || member.http_query().is_some()
        || member.http_query_params().is_some()
        || member.http_header().is_some()
        || member.http_prefix_headers().is_some()
}

/// The modelled type a refusal names for a member whose target is `target`, and `None` for a
/// target this layer states nothing about — which keeps the codec's own answer.
///
/// Named: the types this protocol carries in exactly ONE JSON form, so a value of any other
/// class was converted to nothing at all. The name is the type's own Smithy name, which is what
/// the sentence states. An enumerated type IS a string shape in these schemas — the constraint
/// walk, not the codec, holds a value to its set — so a number sent for one is a value that was
/// never read rather than a value outside the set.
///
/// Not named, deliberately:
///
/// * `Float` and `Double` — this protocol carries a floating-point member's non-finite values
///   (`NaN`, `Infinity`, `-Infinity`) as STRINGS, so a quoted literal bound to one is readable
///   and a layer that refused it would refuse a request the codec accepts;
/// * `Blob` and `Timestamp` — read from more than one form too (base64 text, and either an
///   epoch number or a `@timestampFormat` string), and what a refusal of one states is the FORM
///   rather than the type;
/// * `Document`, which every JSON value reads into, and the aggregates (`List`, `Map`,
///   `Structure`, `Union`), where no conversion of a scalar is attempted at all: those are
///   stated in other words than this sentence, and no recording of this service shows them.
fn named_type(target: ShapeType) -> Option<&'static str> {
    Some(match target {
        ShapeType::Boolean => "Boolean",
        ShapeType::Byte => "Byte",
        ShapeType::Short => "Short",
        ShapeType::Integer => "Integer",
        ShapeType::Long => "Long",
        ShapeType::String => "String",
        _ => return None,
    })
}

/// How this model names the INPUT shape of an operation: this API spells it either way, so
/// both are resolved ([`input_schema`]) — `GetPaymentInstrumentBalance` is served by
/// `GetPaymentInstrumentBalanceRequest` and `BatchCreateMemoryRecords` by
/// `BatchCreateMemoryRecordsInput`.
const INPUT_SHAPE_SUFFIXES: [&str; 2] = ["Request", "Input"];

/// The input schema of the operation `operation` names, or `None` when this service serves no
/// operation by that name.
///
/// Resolved off the schemas themselves ([`INPUT_SCHEMAS`]) rather than from a second table of
/// names written here, so every operation this service serves is reachable by the name its
/// routing key carries — the ones whose handlers are still scaffolded included — and the only
/// thing stated per operation is its schema.
///
/// `pub(super)` because the sibling request layer that decides a request ahead of the
/// constraint walk resolves an operation's input the same way
/// ([`super::addressed_payment_manager`]): one table of this service's inputs, not two.
pub(super) fn input_schema(operation: &str) -> Option<&'static Schema> {
    INPUT_SCHEMAS.iter().copied().find(|input| {
        let shape = input.shape_id().shape_name();
        INPUT_SHAPE_SUFFIXES
            .iter()
            .any(|suffix| shape.strip_suffix(suffix) == Some(operation))
    })
}

/// Every operation's modelled input shape, as the generated types declare them.
///
/// Listed so [`input_schema`] can resolve one by the name a routing key carries; the resolution
/// reads the shape names off the schemas themselves, so nothing here restates what the model
/// says. Every operation this service serves is a row, because the codec reads every one of
/// their bodies the same way — the three hand-authored event-stream operations included, whose
/// request shapes are declared beside their event shapes rather than generated.
const INPUT_SCHEMAS: &[&Schema] = &[
    crate::ops::types::AUTHORIZE_PAYMENT_INTENT_INPUT_SCHEMA,
    crate::ops::types::BATCH_CREATE_MEMORY_RECORDS_INPUT_SCHEMA,
    crate::ops::types::BATCH_DELETE_MEMORY_RECORDS_INPUT_SCHEMA,
    crate::ops::types::BATCH_UPDATE_MEMORY_RECORDS_INPUT_SCHEMA,
    crate::ops::types::CANCEL_PAYMENT_INTENT_INPUT_SCHEMA,
    crate::ops::types::CAPTURE_PAYMENT_INTENT_INPUT_SCHEMA,
    crate::ops::types::COMPLETE_RESOURCE_TOKEN_AUTH_INPUT_SCHEMA,
    crate::ops::types::CREATE_AB_TEST_INPUT_SCHEMA,
    crate::ops::types::CREATE_BUYER_APPROVAL_URL_INPUT_SCHEMA,
    crate::ops::types::CREATE_EVENT_INPUT_SCHEMA,
    crate::ops::types::CREATE_PAYMENT_INSTRUMENT_INPUT_SCHEMA,
    crate::ops::types::CREATE_PAYMENT_INTENT_INPUT_SCHEMA,
    crate::ops::types::CREATE_PAYMENT_SESSION_INPUT_SCHEMA,
    crate::ops::types::DELETE_AB_TEST_INPUT_SCHEMA,
    crate::ops::types::DELETE_BATCH_EVALUATION_INPUT_SCHEMA,
    crate::ops::types::DELETE_CAPACITY_PROVIDER_SESSION_INPUT_SCHEMA,
    crate::ops::types::DELETE_DATASET_GENERATION_INPUT_SCHEMA,
    crate::ops::types::DELETE_EVENT_INPUT_SCHEMA,
    crate::ops::types::DELETE_MEMORY_RECORD_INPUT_SCHEMA,
    crate::ops::types::DELETE_PAYMENT_INSTRUMENT_INPUT_SCHEMA,
    crate::ops::types::DELETE_PAYMENT_SESSION_INPUT_SCHEMA,
    crate::ops::types::DELETE_RECOMMENDATION_INPUT_SCHEMA,
    crate::ops::types::EVALUATE_INPUT_SCHEMA,
    crate::ops::types::GET_AB_TEST_INPUT_SCHEMA,
    crate::ops::types::GET_AGENT_CARD_INPUT_SCHEMA,
    crate::ops::types::GET_AGENT_INSIGHT_INPUT_SCHEMA,
    crate::ops::types::GET_BATCH_EVALUATION_INPUT_SCHEMA,
    crate::ops::types::GET_BROWSER_SESSION_INPUT_SCHEMA,
    crate::ops::types::GET_CODE_INTERPRETER_SESSION_INPUT_SCHEMA,
    crate::ops::types::GET_DATASET_GENERATION_INPUT_SCHEMA,
    crate::ops::types::GET_EVENT_INPUT_SCHEMA,
    crate::ops::types::GET_MEMORY_RECORD_INPUT_SCHEMA,
    crate::ops::types::GET_PAYMENT_INSTRUMENT_INPUT_SCHEMA,
    crate::ops::types::GET_PAYMENT_INSTRUMENT_BALANCE_INPUT_SCHEMA,
    crate::ops::types::GET_PAYMENT_INTENT_INPUT_SCHEMA,
    crate::ops::types::GET_PAYMENT_SESSION_INPUT_SCHEMA,
    crate::ops::types::GET_RECOMMENDATION_INPUT_SCHEMA,
    crate::ops::types::GET_RESOURCE_API_KEY_INPUT_SCHEMA,
    crate::ops::types::GET_RESOURCE_OAUTH2_TOKEN_INPUT_SCHEMA,
    crate::ops::types::GET_RESOURCE_PAYMENT_TOKEN_INPUT_SCHEMA,
    crate::ops::types::GET_WORKLOAD_ACCESS_TOKEN_INPUT_SCHEMA,
    crate::ops::types::GET_WORKLOAD_ACCESS_TOKEN_FOR_JWT_INPUT_SCHEMA,
    crate::ops::types::GET_WORKLOAD_ACCESS_TOKEN_FOR_USER_ID_INPUT_SCHEMA,
    crate::ops::types::INGEST_DATA_INPUT_SCHEMA,
    crate::ops::types::INITIATE_PAYMENT_INTENT_INPUT_SCHEMA,
    crate::ops::types::INVOKE_AGENT_RUNTIME_INPUT_SCHEMA,
    &crate::ops::types::InvokeAgentRuntimeCommandInput::SCHEMA,
    crate::ops::types::INVOKE_BROWSER_INPUT_SCHEMA,
    &crate::ops::types::InvokeCodeInterpreterInput::SCHEMA,
    &crate::ops::types::InvokeHarnessInput::SCHEMA,
    crate::ops::types::INVOKE_WEB_SEARCH_INPUT_SCHEMA,
    crate::ops::types::LIST_AB_TESTS_INPUT_SCHEMA,
    crate::ops::types::LIST_ACTORS_INPUT_SCHEMA,
    crate::ops::types::LIST_AGENT_INSIGHTS_INPUT_SCHEMA,
    crate::ops::types::LIST_BATCH_EVALUATIONS_INPUT_SCHEMA,
    crate::ops::types::LIST_BROWSER_SESSIONS_INPUT_SCHEMA,
    crate::ops::types::LIST_CODE_INTERPRETER_SESSIONS_INPUT_SCHEMA,
    crate::ops::types::LIST_DATASET_GENERATIONS_INPUT_SCHEMA,
    crate::ops::types::LIST_EVENTS_INPUT_SCHEMA,
    crate::ops::types::LIST_MEMORY_EXTRACTION_JOBS_INPUT_SCHEMA,
    crate::ops::types::LIST_MEMORY_RECORDS_INPUT_SCHEMA,
    crate::ops::types::LIST_PAYMENT_INSTRUMENTS_INPUT_SCHEMA,
    crate::ops::types::LIST_PAYMENT_SESSIONS_INPUT_SCHEMA,
    crate::ops::types::LIST_RECOMMENDATIONS_INPUT_SCHEMA,
    crate::ops::types::LIST_SESSIONS_INPUT_SCHEMA,
    crate::ops::types::PROCESS_PAYMENT_INPUT_SCHEMA,
    crate::ops::types::RETRIEVE_MEMORY_RECORDS_INPUT_SCHEMA,
    crate::ops::types::SAVE_BROWSER_SESSION_PROFILE_INPUT_SCHEMA,
    crate::ops::types::SEARCH_REGISTRY_RECORDS_INPUT_SCHEMA,
    crate::ops::types::START_BATCH_EVALUATION_INPUT_SCHEMA,
    crate::ops::types::START_BROWSER_SESSION_INPUT_SCHEMA,
    crate::ops::types::START_CODE_INTERPRETER_SESSION_INPUT_SCHEMA,
    crate::ops::types::START_DATASET_GENERATION_INPUT_SCHEMA,
    crate::ops::types::START_MEMORY_EXTRACTION_JOB_INPUT_SCHEMA,
    crate::ops::types::START_RECOMMENDATION_INPUT_SCHEMA,
    crate::ops::types::STOP_BATCH_EVALUATION_INPUT_SCHEMA,
    crate::ops::types::STOP_BROWSER_SESSION_INPUT_SCHEMA,
    crate::ops::types::STOP_CODE_INTERPRETER_SESSION_INPUT_SCHEMA,
    crate::ops::types::STOP_RUNTIME_SESSION_INPUT_SCHEMA,
    crate::ops::types::UPDATE_AB_TEST_INPUT_SCHEMA,
    crate::ops::types::UPDATE_AGENT_INSIGHT_INPUT_SCHEMA,
    crate::ops::types::UPDATE_BROWSER_STREAM_INPUT_SCHEMA,
];

/// The `Message` member of this refusal's shape.
///
/// The codec takes the wire key from the member's JSON name, so this refusal carries its
/// sentence under the capitalized key this condition is reported under.
static COERCION_MESSAGE: Schema = Schema::new_member(
    ShapeId::from_static(
        "smithy.framework#SerializationException$Message",
        "smithy.framework",
        MESSAGE_MEMBER,
    ),
    ShapeType::String,
    MESSAGE_MEMBER,
    0,
)
.with_json_name(MESSAGE_MEMBER);

/// Schema for this refusal's shape.
///
/// In the `smithy.framework` namespace for the same reason as the scaffold's synthetic shapes
/// ([`crate::scaffolded`]): this shape is in no service's model, so it must not collide with a
/// modelled one. The wire error code is the one handed to the protocol's own error serializer,
/// not this id.
static COERCION_SCHEMA: Schema = Schema::new_struct(
    ShapeId::from_static(
        "smithy.framework#SerializationException",
        "smithy.framework",
        SERIALIZATION_EXCEPTION,
    ),
    ShapeType::Structure,
    &[&COERCION_MESSAGE],
);

/// The body of this refusal: the one sentence it states.
#[derive(Debug, Clone)]
struct Unreadable {
    /// The sentence — `service_common::json_wire_values::unconverted_message`.
    message: String,
}

impl SerializableStruct for Unreadable {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_string(&COERCION_MESSAGE, self.message.as_str())?;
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
pub(super) struct UnreadableValues;

/// The one value of [`UnreadableValues`] this service hands back.
pub(super) static UNREADABLE_VALUES: UnreadableValues = UnreadableValues;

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
                .protocol()
                .routing_key(req)
                .ok()
                .and_then(|key| definition.routing_table().get(key))
            {
                Some(op) => op.run(svc, req, ctx),
                None => Box::pin(std::future::ready(definition.routing_error_response(req))),
            };
        };
        let refused = definition
            .wire_protocol(req)
            .protocol()
            .serialize_error(
                &Unreadable {
                    message: message.clone(),
                },
                &COERCION_SCHEMA,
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
        Box::pin(std::future::ready(refused))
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

    /// Every input this layer reads a request against is reachable by the operation name its
    /// routing key carries: a model whose input shape is named otherwise would silently take
    /// this layer out of the path for that operation.
    #[test]
    fn every_input_is_reachable_by_its_operation_name() {
        for input in INPUT_SCHEMAS {
            let shape = input.shape_id().shape_name();
            let operation = INPUT_SHAPE_SUFFIXES
                .iter()
                .find_map(|suffix| shape.strip_suffix(suffix))
                .unwrap_or_else(|| panic!("case {shape}: expected an input shape name"));
            assert_eq!(
                input_schema(operation).map(|resolved| resolved.shape_id().shape_name()),
                Some(shape),
                "case {shape}: expected to resolve from {operation:?}"
            );
        }
        for unknown in ["GetPaymentInstrumentBalanceRequest", "NoSuchOperation", ""] {
            assert!(
                input_schema(unknown).is_none(),
                "case {unknown:?}: expected no input shape, got one"
            );
        }
    }

    /// RULE: a body value is refused exactly where its JSON class cannot be read into the
    /// modelled type of the member it is bound to, with the sentence naming that class and that
    /// type; a value its member CAN hold — `null` included, which is absence — and a target
    /// this layer states nothing about are left to the layers behind it.
    ///
    /// The rows differ along what the rule generalises over: the class of value sent, the
    /// modelled type of the member it is bound to, the operation (and so the surface) the input
    /// belongs to, and whether the member is carried in the body at all.
    #[test]
    fn a_value_is_refused_only_where_its_class_cannot_be_read() {
        // (case, the input schema, the body, the sentence refusing it)
        type Row<'a> = (&'a str, &'a Schema, &'a str, Option<&'a str>);
        let rows: &[Row] = &[
            (
                "a number where the balance read declares a string",
                crate::ops::types::GET_PAYMENT_INSTRUMENT_BALANCE_INPUT_SCHEMA,
                r#"{"paymentManagerArn":7}"#,
                Some("NUMBER_VALUE cannot be converted to String"),
            ),
            (
                "a number where it declares an enumerated type, which is a string shape",
                crate::ops::types::GET_PAYMENT_INSTRUMENT_BALANCE_INPUT_SCHEMA,
                r#"{"chain":7}"#,
                Some("NUMBER_VALUE cannot be converted to String"),
            ),
            (
                "a flag where a string member is declared",
                crate::ops::types::GET_PAYMENT_INSTRUMENT_BALANCE_INPUT_SCHEMA,
                r#"{"paymentConnectorId":true}"#,
                Some("BOOLEAN_VALUE cannot be converted to String"),
            ),
            (
                "an object where a string member is declared",
                crate::ops::types::GET_PAYMENT_INSTRUMENT_BALANCE_INPUT_SCHEMA,
                r#"{"paymentInstrumentId":{"id":"one"}}"#,
                Some("OBJECT_VALUE cannot be converted to String"),
            ),
            (
                "text where a string member is declared reads",
                crate::ops::types::GET_PAYMENT_INSTRUMENT_BALANCE_INPUT_SCHEMA,
                r#"{"paymentManagerArn":"arn:aws:bedrock-agentcore:us-west-2:000000000000:payment-manager/one-0123456789"}"#,
                None,
            ),
            (
                "a null, which is absence rather than a type error",
                crate::ops::types::GET_PAYMENT_INSTRUMENT_BALANCE_INPUT_SCHEMA,
                r#"{"paymentManagerArn":null}"#,
                None,
            ),
            (
                "a quoted literal where another surface declares an integer",
                crate::ops::types::START_BROWSER_SESSION_INPUT_SCHEMA,
                r#"{"sessionTimeoutSeconds":"3600"}"#,
                Some("STRING_VALUE cannot be converted to Integer"),
            ),
            (
                "a fraction where that integer member is declared",
                crate::ops::types::START_BROWSER_SESSION_INPUT_SCHEMA,
                r#"{"sessionTimeoutSeconds":3600.5}"#,
                Some("NUMBER_VALUE cannot be converted to Integer"),
            ),
            (
                "a whole number that integer member holds",
                crate::ops::types::START_BROWSER_SESSION_INPUT_SCHEMA,
                r#"{"sessionTimeoutSeconds":3600}"#,
                None,
            ),
            (
                "a scalar where a list member is declared keeps the codec's answer",
                crate::ops::types::BATCH_CREATE_MEMORY_RECORDS_INPUT_SCHEMA,
                r#"{"records":"one"}"#,
                None,
            ),
            (
                "a key the input declares no member for",
                crate::ops::types::START_BROWSER_SESSION_INPUT_SCHEMA,
                r#"{"notAMemberOfThisInput":7}"#,
                None,
            ),
            (
                "a member the request carries in its URI, not in its body",
                crate::ops::types::GET_DATASET_GENERATION_INPUT_SCHEMA,
                r#"{"datasetId":7}"#,
                None,
            ),
            (
                "a body that is not a JSON object",
                crate::ops::types::GET_PAYMENT_INSTRUMENT_BALANCE_INPUT_SCHEMA,
                "[]",
                None,
            ),
            (
                "an absent body",
                crate::ops::types::GET_PAYMENT_INSTRUMENT_BALANCE_INPUT_SCHEMA,
                "",
                None,
            ),
        ];
        for (case, input, body, expected) in rows {
            let refused = unreadable_member(input, body.as_bytes());
            assert_eq!(
                refused.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {refused:?}"
            );
        }
    }
}
