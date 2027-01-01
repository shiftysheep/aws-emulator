// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a request body member whose value the modelled member it is
//! bound to cannot be READ from.
//!
//! # The rule
//!
//! Two refusals happen before an operation of this service runs, and they are not the same
//! error class:
//!
//! * a value whose JSON class the modelled type of its member cannot be read from — a string
//!   where the model declares an integer, a number where it declares a string, a string where
//!   it declares a list — never becomes a value at all. No member was read, so no modelled
//!   constraint was reached and no operation ran: the refusal belongs to the awsJson wire
//!   protocol rather than to any operation of this model. It is answered at HTTP 400 under
//!   [`SERIALIZATION_EXCEPTION`] — the protocol's own error code, which is why it is a shape
//!   id no operation of this model declares — and states the two facts a caller has to
//!   reconcile: the CLASS of value it sent and the modelled type that value could not become;
//! * a value that WAS read and then broke a rule the model declares (an absent `@required`
//!   member, a `@length`/`@range`/`@pattern`/enum violation) is a CONSTRAINT refusal, which
//!   this service states as the modelled `ValidationException` with its `reason` and
//!   `fieldList` ([`super::validation`]).
//!
//! The framework renders BOTH as `ValidationException`
//! (`vendor/smithy-server-runtime/src/pre_dispatch.rs`, where every codec failure takes that
//! code) and words the first one with the codec's own prose, which is neither a sentence this
//! API states nor carried in the member such a refusal states its reason in (the capitalized
//! `Message`, beside this model's own lower-case `message`). A client — or an SDK error
//! mapper — that tells an unreadable payload (not retryable; fix the serializer) from a
//! rejected value (fix the input) keys off exactly that code, and the `ValidationException` it
//! would get is itself invalid, because the modelled shape requires a `reason` a codec failure
//! has none of. The vendored tree is read-only from a service crate, so the separation is made
//! here, in front of the operation ([`super::gate`]).
//!
//! Nothing about the model is written down here: which members a body may carry comes off the
//! operation's own input schema (`Operation::INPUT_SCHEMA`, which [`super::gate::Gated`] holds
//! for each of this service's operations), and WHETHER a value can be read into the member it
//! is bound to is the workspace's one statement of that question
//! ([`::service_common::json_wire_values::reads_as`]), so this layer cannot disagree with the
//! request layers of the other services that answer it. Only the WORDS are this service's.
//!
//! # Wherever the value sits
//!
//! The rule is about a VALUE and the member it is bound to, not about where in the body that
//! member is declared, so it is answered for every value a body carries — the body's own top
//! level and every value nested inside a list, a map, a structure or a union. Two readings
//! reach them, because a member `Schema` in this framework carries its target's KIND but not
//! its target's schema, so the body's top level is the furthest a walk against the input schema
//! can go:
//!
//! * [`sentence`] walks the body's top level against the operation's input schema, naming the
//!   member the INPUT declares first among those a body bound an unreadable value to;
//! * [`nested_sentence`] runs the operation's OWN generated read over the request — the same
//!   protocol, the same input schema and the same `DeserializableStruct` the dispatch sequence
//!   behind this gate uses — through [`Probe`], a deserializer that forwards every read
//!   unchanged and records only the modelled type of the FIRST read that failed on the class of
//!   value it was handed. The codec descends for itself, so a value at any depth is reached,
//!   and the type recorded is the one that READ is for rather than the schema it was handed:
//!   the generated reader passes a collection's own member schema down to each element
//!   (`vendor/smithy-macros/src/codegen.rs`), so a schema can name the collection an unreadable
//!   value sits IN rather than the type that value could not become.
//!
//! Both state the same sentence for the same defect ([`::service_common::json_wire_values`]),
//! so a wrong-typed value at the top of a body and one inside a collection are refused alike.
//! A read that fails for a reason that is NOT the class of a value — an absent `@required`
//! member, a union set other than once, text that is no instant, a value outside a declared
//! value set — records nothing here and is left to the layers that own it
//! ([`super::validation`], [`super::union_arity`]).

use ::std::cell::RefCell;

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_schema::serde::{
    SerdeError, SerializableStruct, ShapeDeserializer, ShapeSerializer,
};
use ::aws_smithy_schema::{Schema, ShapeId, ShapeType};
use ::aws_smithy_types::{BigDecimal, BigInteger, Blob, DateTime, Document};
use ::serde_json::Value;
use ::smithy_server_runtime::{DeserializableStruct, Operation, ServerHttpProtocol};

/// The error code a request carrying a value that cannot be deserialized is refused with:
/// the fully qualified shape the front end that fronts this API names its own
/// deserialization failure by.
///
/// The PROTOCOL's error rather than one of this service's modelled shapes — the value never
/// became a value, so no operation ran to answer with an error of its own.
pub(super) const SERIALIZATION_EXCEPTION: &str = "com.amazon.coral.service#SerializationException";

/// The status such a refusal is answered at: the caller sent something this API cannot read,
/// which is a fault in the request.
pub(super) const SERIALIZATION_STATUS: u16 = 400;

/// The member that refusal carries its sentence in.
///
/// Spelled with a capital `M`, which is NOT how this model spells the prose member of its own
/// error shapes (`ValidationException$message`): the refusal is the front end's rather than
/// this model's, so it is stated in the front end's own member.
pub(super) const MESSAGE_MEMBER: &str = "Message";

/// The sentence refusing a body whose member `input` declares cannot be read from the value
/// the body bound to it, or `None` when there is nothing for THIS layer to refuse.
///
/// `None` covers several outcomes deliberately: the body reads cleanly; the body is not a JSON
/// object, so no member of it can be named — a body of another class is bound to the input
/// SHAPE rather than to one of its members, which the read below answers for
/// ([`nested_sentence`]); or the body is absent. A key naming no member is ignored exactly as
/// the codec ignores it, and a JSON `null` is ABSENCE rather than a class its member cannot
/// hold, so the constraint layer — not this one — decides whether the member had to be there.
///
/// Members are walked in the order the INPUT declares them, so a body carrying two unreadable
/// values is refused for the same one however the caller ordered its keys.
pub(super) fn sentence(input: &Schema, body: &[u8]) -> Option<String> {
    let Ok(Value::Object(members)) = ::serde_json::from_slice::<Value>(body) else {
        return None;
    };
    input.members().iter().copied().find_map(|member| {
        let held = members.get(wire_name(member)?)?;
        (!::service_common::json_wire_values::reads_as(member.shape_type(), held)).then(|| {
            ::service_common::json_wire_values::coercion_message(
                ::service_common::json_wire_values::json_value_class(held),
                member.shape_type(),
            )
        })
    })
}

/// The JSON key a member is carried under: its `@jsonName` when the model gives one, else its
/// Smithy member name — the same lookup the JSON codec performs.
fn wire_name(member: &Schema) -> Option<&str> {
    member
        .json_name()
        .map(|name| name.value())
        .or_else(|| member.member_name())
}

/// The sentence refusing `req` for ANY value its body carries that the modelled member it is
/// bound to cannot be read from, or `None` when there is nothing for this layer to refuse.
///
/// The one entry point the gate asks ([`super::gate::Gated::refusal`]): the body's own top
/// level first ([`sentence`], which names the member the INPUT declares first), and then every
/// value nested inside it ([`nested_sentence`]). The two state the same sentence for the same
/// defect, so which of them reached a value changes nothing a caller sees.
pub(super) fn refusing_sentence(
    read: InputRead,
    input: &'static Schema,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<String> {
    sentence(input, req.body().bytes().unwrap_or_default())
        .or_else(|| nested_sentence(read, input, protocol, req))
}

/// The READ of one operation's input, as this layer hands it over: a function pointer per input
/// TYPE, so the walk behind it is compiled once rather than once per operation — the same
/// shape `::service_common::validation` hands its own walks, and for the same reason.
pub(super) type InputRead = fn(&mut dyn ShapeDeserializer) -> Result<(), SerdeError>;

/// The read of `Op`'s own input: the ONLY thing about an operation's input type this layer
/// compiles per operation.
///
/// Inlined for the reason `::service_common::validation::read_of` is: a body that only names an
/// input type's read is a stack frame per operation of this service and no work at all.
#[inline(always)]
pub(super) fn read_of<Op: Operation>() -> InputRead {
    read_input::<<Op as Operation>::Input>
}

/// Read a request's body as the input type `T`, dropping what it built: this walk refuses a
/// request or says nothing about it, and the value it reads is the dispatch sequence's to
/// build.
fn read_input<T: DeserializableStruct>(
    deserializer: &mut dyn ShapeDeserializer,
) -> Result<(), SerdeError> {
    <T as DeserializableStruct>::deserialize(deserializer).map(|_built| ())
}

/// The sentence refusing a value NESTED inside `req`'s body — inside a list, a map, a structure
/// or a union — that the modelled type of the member it is bound to cannot be read from.
///
/// `None` is "nothing for THIS layer to refuse", which covers several outcomes deliberately:
/// the body reads cleanly; the request could not be handed to a reader at all, so there is no
/// value to describe and the framework's own rendering stands; or the read failed for a reason
/// that is not the class of a value, which the layers behind this one own.
///
/// The read is the operation's own generated one over the protocol's own reader, so this layer
/// cannot disagree with the dispatch sequence behind it about WHICH read a body fails; the only
/// thing [`Probe`] adds is the modelled type that read was for, which the error does not carry.
fn nested_sentence(
    read: InputRead,
    input: &'static Schema,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<String> {
    let mut reader = protocol.deserialize_input(req, input).ok()?;
    let found: RefCell<Option<String>> = RefCell::new(None);
    let outcome = {
        let mut probe = Probe {
            inner: &mut *reader,
            found: &found,
        };
        read(&mut probe)
    };
    if outcome.is_ok() {
        return None;
    }
    found.into_inner()
}

/// The protocol's own deserializer, watched.
///
/// Every method forwards to the real deserializer and hands back its answer unchanged — this is
/// not a codec and it reimplements no part of one. The ONE thing it adds is that a read which
/// failed on the CLASS of value it was handed is recorded against the modelled type that read is
/// for, which the error alone does not carry.
struct Probe<'d, 'f> {
    inner: &'d mut (dyn ShapeDeserializer + 'd),
    /// The sentence the first such read stated. The FIRST wins: it is the value the caller has
    /// to correct first, and every read after it is reading a body the parser has already left.
    found: &'f RefCell<Option<String>>,
}

/// Record `error` as a value the modelled type `target` cannot be read from, when that is what
/// it is, and hand it back untouched.
///
/// A free function rather than a method, so a failing read can hand it the recorder while the
/// deserializer underneath is still borrowed.
fn note(found: &RefCell<Option<String>>, target: ShapeType, error: SerdeError) -> SerdeError {
    let Some(class) = value_class(&error) else {
        return error;
    };
    let mut held = found.borrow_mut();
    if held.is_none() {
        *held = Some(::service_common::json_wire_values::coercion_message(
            class, target,
        ));
    }
    error
}

/// The CLASS of JSON value a codec refusal is about, or `None` when the refusal is not about a
/// value's class at all.
///
/// The codec states a value of the wrong class as "expected <what it wanted>, got <the JSON type
/// it found>" and a number outside a modelled integral width as "number … does not fit in
/// <width>" (`vendor/smithy-schema-server/src/json.rs`, whose `TokenKind` display is the
/// vocabulary of the tail). Those are the two refusals a value's own class earns; every other
/// codec failure — an absent member, a union set other than once, text that is no instant, a
/// truncated body — says nothing about a JSON class and is left to the layers that own it.
///
/// JSON `null` is deliberately NOT a class: a null is absence rather than a class a member
/// cannot hold, so an absent member is the constraint layer's refusal.
///
/// The wordings this reads are PINNED by
/// [`tests::a_nested_value_is_refused_as_the_top_level_one_is`], which drives the vendored codec
/// itself: that tree is read-only from here, so a change to them fails loudly there instead of
/// quietly sending every unreadable value back to the framework's own envelope.
fn value_class(error: &SerdeError) -> Option<&'static str> {
    use ::service_common::json_wire_values as classes;
    let stated = error.to_string();
    if stated.contains("does not fit in") {
        return Some(classes::NUMBER_VALUE);
    }
    let found = stated.strip_prefix("expected ")?.split(", got ").nth(1)?;
    match found {
        "string" => Some(classes::STRING_VALUE),
        "number" => Some(classes::NUMBER_VALUE),
        "boolean" => Some(classes::BOOLEAN_VALUE),
        "array start" => Some(classes::ARRAY_VALUE),
        "object start" => Some(classes::OBJECT_VALUE),
        // "null", and the framing tokens ("object key", "array end", …), which say where the
        // parser stands rather than what class of value a caller sent.
        _ => None,
    }
}

/// Forward one scalar read to the real deserializer, recording a value of a class that read's
/// modelled type cannot be read from.
///
/// `found` is copied out of `self` BEFORE the read starts, so the recorder is still reachable
/// while the deserializer underneath is mutably borrowed.
macro_rules! watched_reads {
    ($($method:ident -> $value:ty as $target:expr),+ $(,)?) => {
        $(
            fn $method(&mut self, schema: &Schema) -> Result<$value, SerdeError> {
                let found = self.found;
                self.inner
                    .$method(schema)
                    .map_err(|error| note(found, $target, error))
            }
        )+
    };
}

impl ShapeDeserializer for Probe<'_, '_> {
    /// A structure and a UNION are both read here, and both are refused as a structure: the
    /// two are read from the one JSON form, which is the form this tree names for either of
    /// them (`::service_common::json_wire_values::json_form_read_from` maps both to the same
    /// one), so what a value of another class could not be read as is that form's type.
    fn read_struct(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(&Schema, &mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        let found = self.found;
        let mut watched = |member: &Schema, inner: &mut dyn ShapeDeserializer| {
            let mut probe = Probe { inner, found };
            consumer(member, &mut probe)
        };
        self.inner
            .read_struct(schema, &mut watched)
            .map_err(|error| note(found, ShapeType::Structure, error))
    }

    fn read_list(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(&mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        let found = self.found;
        let mut watched = |inner: &mut dyn ShapeDeserializer| {
            let mut probe = Probe { inner, found };
            consumer(&mut probe)
        };
        self.inner
            .read_list(schema, &mut watched)
            .map_err(|error| note(found, ShapeType::List, error))
    }

    fn read_map(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(String, &mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        let found = self.found;
        let mut watched = |key: String, inner: &mut dyn ShapeDeserializer| {
            let mut probe = Probe { inner, found };
            consumer(key, &mut probe)
        };
        self.inner
            .read_map(schema, &mut watched)
            .map_err(|error| note(found, ShapeType::Map, error))
    }

    // Every value read, forwarded and watched. The list is the trait's own scalar surface, and
    // each read states the modelled type IT reads — which is the type an unreadable value could
    // not become wherever that value sits, including inside a collection whose own schema the
    // generated reader hands the read.
    watched_reads! {
        read_boolean -> bool as ShapeType::Boolean,
        read_byte -> i8 as ShapeType::Byte,
        read_short -> i16 as ShapeType::Short,
        read_integer -> i32 as ShapeType::Integer,
        read_long -> i64 as ShapeType::Long,
        read_float -> f32 as ShapeType::Float,
        read_double -> f64 as ShapeType::Double,
        read_big_integer -> BigInteger as ShapeType::BigInteger,
        read_big_decimal -> BigDecimal as ShapeType::BigDecimal,
        read_string -> String as ShapeType::String,
        read_blob -> Blob as ShapeType::Blob,
        read_timestamp -> DateTime as ShapeType::Timestamp,
        read_document -> Document as ShapeType::Document,
    }

    fn read_null(&mut self) -> Result<(), SerdeError> {
        self.inner.read_null()
    }

    fn is_null(&self) -> bool {
        self.inner.is_null()
    }

    fn container_size(&self) -> Option<usize> {
        self.inner.container_size()
    }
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
/// modelled one. The wire `__type` is [`SERIALIZATION_EXCEPTION`], the code handed to the
/// protocol's own error serializer, not this id.
pub(super) static SERIALIZATION_SCHEMA: Schema = Schema::new_struct(
    ShapeId::from_static(
        "smithy.framework#SerializationException",
        "smithy.framework",
        "SerializationException",
    ),
    ShapeType::Structure,
    &[&SERIALIZATION_MESSAGE],
);

/// The body of a serialization refusal: the one sentence it states.
#[derive(Debug, Clone)]
pub(super) struct Unreadable {
    /// The sentence — [`::service_common::json_wire_values::coercion_message`].
    message: String,
}

impl Unreadable {
    /// The refusal stating `message`.
    pub(super) fn stating(message: &str) -> Self {
        Self {
            message: message.to_string(),
        }
    }
}

impl SerializableStruct for Unreadable {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_string(&SERIALIZATION_MESSAGE, self.message.as_str())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a value is refused exactly when its JSON class is one the modelled type of the
    /// member it is bound to cannot be read from, and the sentence names that class and that
    /// type — never the value the caller sent.
    ///
    /// The rows span every member kind this model's inputs declare — an integer
    /// (`maxResults`), a string (`nextToken`, `identifier`), a list (`types`, `keys`) and a
    /// timestamp (`issuedAfter`) — against the JSON classes that do and do not read into each,
    /// plus the bodies that name no member this layer can refuse. The member names and their
    /// modelled types are the ones
    /// `smithy_query(query="operation",operation="ListPaymentInstruments,GetAccountBalance,\
    /// ListFinancialRecords,GetFinancialRecord,BatchGetFinancialRecord")` reports.
    #[test]
    fn a_value_is_refused_only_when_its_member_cannot_be_read_from_it() {
        // (case, the operation's input schema, the body, the sentence refusing it)
        let rows: &[(&str, &Schema, &[u8], Option<&str>)] = &[
            (
                "a string bound to an integer member",
                crate::ops::types::LIST_PAYMENT_INSTRUMENTS_INPUT_SCHEMA,
                br#"{"maxResults":"10"}"#,
                Some("STRING_VALUE can not be converted to an Integer"),
            ),
            (
                "a flag bound to an integer member",
                crate::ops::types::LIST_PAYMENT_INSTRUMENTS_INPUT_SCHEMA,
                br#"{"maxResults":true}"#,
                Some("BOOLEAN_VALUE can not be converted to an Integer"),
            ),
            (
                "a list bound to an integer member",
                crate::ops::types::GET_ACCOUNT_BALANCE_INPUT_SCHEMA,
                br#"{"balanceType":"INVOICES_DUE","maxResults":[10]}"#,
                Some("ARRAY_VALUE can not be converted to an Integer"),
            ),
            (
                "an object bound to an integer member",
                crate::ops::types::GET_ACCOUNT_BALANCE_INPUT_SCHEMA,
                br#"{"maxResults":{"value":10}}"#,
                Some("OBJECT_VALUE can not be converted to an Integer"),
            ),
            (
                "a fraction bound to an integer member",
                crate::ops::types::LIST_PAYMENT_INSTRUMENTS_INPUT_SCHEMA,
                br#"{"maxResults":10.5}"#,
                Some("NUMBER_VALUE can not be converted to an Integer"),
            ),
            (
                "a number bound to a string member",
                crate::ops::types::LIST_PAYMENT_INSTRUMENTS_INPUT_SCHEMA,
                br#"{"nextToken":17}"#,
                Some("NUMBER_VALUE can not be converted to a String"),
            ),
            (
                "an object bound to a string member",
                crate::ops::types::GET_FINANCIAL_RECORD_INPUT_SCHEMA,
                br#"{"identifier":{"id":"US-2026-1234-5678"}}"#,
                Some("OBJECT_VALUE can not be converted to a String"),
            ),
            (
                "a string bound to a list member",
                crate::ops::types::LIST_FINANCIAL_RECORDS_INPUT_SCHEMA,
                br#"{"types":"INVOICE"}"#,
                Some("STRING_VALUE can not be converted to a List"),
            ),
            (
                "an object bound to a list member",
                crate::ops::types::BATCH_GET_FINANCIAL_RECORD_INPUT_SCHEMA,
                br#"{"keys":{"identifier":"US-2026-1234-5678"}}"#,
                Some("OBJECT_VALUE can not be converted to a List"),
            ),
            (
                "a list bound to a timestamp member",
                crate::ops::types::LIST_FINANCIAL_RECORDS_INPUT_SCHEMA,
                br#"{"types":["INVOICE"],"issuedAfter":[1]}"#,
                Some("ARRAY_VALUE can not be converted to a Timestamp"),
            ),
            (
                "the member the INPUT declares first, whatever order the body spelled them",
                crate::ops::types::LIST_PAYMENT_INSTRUMENTS_INPUT_SCHEMA,
                br#"{"maxResults":"10","nextToken":17}"#,
                Some(first_unreadable_of_list_payment_instruments()),
            ),
            (
                "a well-typed integer beside a well-typed string",
                crate::ops::types::LIST_PAYMENT_INSTRUMENTS_INPUT_SCHEMA,
                br#"{"maxResults":10,"nextToken":"6162"}"#,
                None,
            ),
            (
                "an epoch bound to a timestamp member",
                crate::ops::types::LIST_FINANCIAL_RECORDS_INPUT_SCHEMA,
                br#"{"types":["INVOICE"],"issuedAfter":1764288000}"#,
                None,
            ),
            (
                "a value outside the modelled range, which IS read and then refused",
                crate::ops::types::LIST_PAYMENT_INSTRUMENTS_INPUT_SCHEMA,
                br#"{"maxResults":9999}"#,
                None,
            ),
            (
                "a null, which is absence rather than a class its member cannot hold",
                crate::ops::types::LIST_PAYMENT_INSTRUMENTS_INPUT_SCHEMA,
                br#"{"maxResults":null}"#,
                None,
            ),
            (
                "a key the input declares no member for",
                crate::ops::types::LIST_PAYMENT_INSTRUMENTS_INPUT_SCHEMA,
                br#"{"unmodelled":[]}"#,
                None,
            ),
            (
                "a body that is not a JSON object",
                crate::ops::types::LIST_PAYMENT_INSTRUMENTS_INPUT_SCHEMA,
                b"[]",
                None,
            ),
            (
                "an absent body",
                crate::ops::types::LIST_PAYMENT_INSTRUMENTS_INPUT_SCHEMA,
                b"",
                None,
            ),
        ];
        for (case, input, body, expected) in rows {
            let stated = sentence(input, body);
            assert_eq!(
                stated.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
            assert!(
                stated.as_deref().is_none_or(|said| !said.contains("10")),
                "case {case:?}: the refusal must quote no submitted value, got {stated:?}"
            );
        }
    }

    /// Which of `ListPaymentInstruments`'s two members the walk reaches first: the order is the
    /// INPUT's, so the expectation above is read off the schema rather than written down.
    fn first_unreadable_of_list_payment_instruments() -> &'static str {
        let first = crate::ops::types::LIST_PAYMENT_INSTRUMENTS_INPUT_SCHEMA
            .members()
            .iter()
            .copied()
            .find_map(wire_name)
            .expect("the input declares at least one member");
        if first == "maxResults" {
            "STRING_VALUE can not be converted to an Integer"
        } else {
            "NUMBER_VALUE can not be converted to a String"
        }
    }

    /// Read `body` as the input type `T` through the same watching probe this layer drives,
    /// and report what it recorded — the awsJson codec alone (`JsonCodec::new`, the codec
    /// `awsJson1_0` is read with), so a case is about the codec's own refusal and nothing else.
    fn recorded<T: DeserializableStruct>(body: &str) -> Option<String> {
        use ::aws_smithy_schema::codec::Codec;
        let codec = ::aws_smithy_schema_server::json::JsonCodec::new();
        let mut reader = codec.create_deserializer(body.as_bytes());
        let found: RefCell<Option<String>> = RefCell::new(None);
        let outcome = {
            let mut probe = Probe {
                inner: &mut reader,
                found: &found,
            };
            <T as DeserializableStruct>::deserialize(&mut probe).map(|_built| ())
        };
        if outcome.is_ok() {
            return None;
        }
        found.into_inner()
    }

    /// RULE: a value the modelled type of the member it is bound to cannot be read from is
    /// refused with the CLASS of value that arrived and that modelled type, wherever in the
    /// body that value sits — nested inside a collection or a union exactly as at the body's
    /// own top level — and a read that fails for any OTHER reason states nothing here.
    ///
    /// The rows span the depths and container kinds this model's inputs reach (an element of a
    /// list of unions, a member of such a union, an element of a list of enumerated strings),
    /// the JSON classes a caller can bind to each, the POSITION of the offending element, and
    /// the read failures that are not about a class at all. The member names and their modelled
    /// types are the ones `smithy_query(query="operation",operation="BatchGetFinancialRecord,\
    /// ListFinancialRecords")` and `smithy_query(query="shape",shape="FinancialRecordKey")`
    /// report: `keys` is a list of the `FinancialRecordKey` union, whose `identifier` and
    /// `invoiceIdentifier` arms are strings, and `types` and `settlementStatuses` are lists of
    /// enumerated strings.
    ///
    /// This is also what PINS the codec wordings [`value_class`] reads: the class is learnt from
    /// the vendored codec's own refusal, the vendored tree is read-only from here, and a change
    /// to those wordings would otherwise quietly send every unreadable value back to the
    /// framework's own envelope.
    #[test]
    fn a_nested_value_is_refused_as_the_top_level_one_is() {
        use crate::ops::types::{BatchGetFinancialRecordInput, ListFinancialRecordsInput};

        // A readable key, so a row about one element says nothing about the others.
        const READABLE: &str = r#"{"identifier":"US-2026-1234-5678"}"#;
        // (case, the body, the sentence refusing it)
        let batch_rows: &[(&str, String, Option<&str>)] = &[
            (
                "a number bound to a union's string arm, inside the list",
                r#"{"keys":[{"identifier":17}]}"#.to_string(),
                Some("NUMBER_VALUE can not be converted to a String"),
            ),
            (
                "a flag bound to the union's other arm",
                r#"{"keys":[{"invoiceIdentifier":true}]}"#.to_string(),
                Some("BOOLEAN_VALUE can not be converted to a String"),
            ),
            (
                "a list bound to a union's string arm",
                r#"{"keys":[{"identifier":["US-2026-1234-5678"]}]}"#.to_string(),
                Some("ARRAY_VALUE can not be converted to a String"),
            ),
            (
                "an object bound to a union's string arm",
                r#"{"keys":[{"identifier":{"id":"US-2026-1234-5678"}}]}"#.to_string(),
                Some("OBJECT_VALUE can not be converted to a String"),
            ),
            (
                "a string bound to the union itself",
                r#"{"keys":["US-2026-1234-5678"]}"#.to_string(),
                Some("STRING_VALUE can not be converted to a Structure"),
            ),
            (
                "a list bound to the union itself",
                r#"{"keys":[["US-2026-1234-5678"]]}"#.to_string(),
                Some("ARRAY_VALUE can not be converted to a Structure"),
            ),
            (
                "an unreadable value in the second element",
                format!(r#"{{"keys":[{READABLE},{{"identifier":17}}]}}"#),
                Some("NUMBER_VALUE can not be converted to a String"),
            ),
            (
                "an unreadable value in the last of several elements",
                format!(r#"{{"keys":[{READABLE},{READABLE},{{"invoiceIdentifier":[]}}]}}"#),
                Some("ARRAY_VALUE can not be converted to a String"),
            ),
            (
                "every element readable",
                format!(r#"{{"keys":[{READABLE},{READABLE}]}}"#),
                None,
            ),
            (
                "a union no member of which is set, which is an arity and not a class",
                r#"{"keys":[{}]}"#.to_string(),
                None,
            ),
            (
                "a key the union declares no member for, ignored as the codec ignores it",
                format!(r#"{{"keys":[{{"recordIdentifier":"US-2026-1234-5678"}},{READABLE}]}}"#),
                None,
            ),
            (
                "a null element, which is absence rather than a class",
                r#"{"keys":[null]}"#.to_string(),
                None,
            ),
            (
                "a value inside the list that breaks a declared bound, which IS read",
                r#"{"keys":[{"identifier":"SHORT"}]}"#.to_string(),
                None,
            ),
        ];
        for (case, body, expected) in batch_rows {
            let stated = recorded::<BatchGetFinancialRecordInput>(body);
            assert_eq!(
                stated.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
            assert!(
                stated
                    .as_deref()
                    .is_none_or(|said| !said.contains("US-2026") && !said.contains("17")),
                "case {case:?}: the refusal must quote no submitted value, got {stated:?}"
            );
        }

        // (case, the body, the sentence refusing it) — the other operation whose input nests
        // values, a list of enumerated strings rather than a list of unions.
        let listing_rows: &[(&str, &str, Option<&str>)] = &[
            (
                "a number bound to an enumerated element",
                r#"{"types":[17]}"#,
                Some("NUMBER_VALUE can not be converted to a String"),
            ),
            (
                "a list bound to an enumerated element",
                r#"{"types":[["INVOICE"]]}"#,
                Some("ARRAY_VALUE can not be converted to a String"),
            ),
            (
                "a flag bound to an element of the optional filter",
                r#"{"types":["INVOICE"],"settlementStatuses":[false]}"#,
                Some("BOOLEAN_VALUE can not be converted to a String"),
            ),
            (
                "an unreadable element beside readable ones",
                r#"{"types":["INVOICE","CREDIT_MEMO",{"type":"INVOICE"}]}"#,
                Some("OBJECT_VALUE can not be converted to a String"),
            ),
            ("every element readable", r#"{"types":["INVOICE"]}"#, None),
            (
                "an element outside the declared value set, which IS read",
                r#"{"types":["RECEIPT"]}"#,
                None,
            ),
        ];
        for (case, body, expected) in listing_rows {
            let stated = recorded::<ListFinancialRecordsInput>(body);
            assert_eq!(
                stated.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// The refusal's shape carries its sentence in the capitalized member, which is not the
    /// member this model's own error shapes carry their prose in.
    #[test]
    fn the_refusal_states_its_sentence_in_the_front_ends_own_member() {
        let members = SERIALIZATION_SCHEMA.members();
        assert_eq!(
            members.len(),
            1,
            "case \"the refusal's shape\": expected one member, got {}",
            members.len()
        );
        let named = members.first().and_then(|member| wire_name(member));
        assert_eq!(
            named,
            Some(MESSAGE_MEMBER),
            "case \"the refusal's shape\": expected the capitalized member, got {named:?}"
        );
        assert_eq!(
            MESSAGE_MEMBER, "Message",
            "case \"the refusal's shape\": the front end states its reason under `Message`"
        );
    }
}
