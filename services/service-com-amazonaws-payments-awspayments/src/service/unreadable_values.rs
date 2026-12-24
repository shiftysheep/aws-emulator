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
//! Only the body's own TOP level is read, as the codec reads it: a member `Schema` in this
//! framework carries its target's kind but not its target's schema, so a value nested inside a
//! structure, a list or a map is left to the codec exactly as it is today.

use ::aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use ::aws_smithy_schema::{Schema, ShapeId, ShapeType};
use ::serde_json::Value;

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
/// object, so no member of it can be named (the framework's own rendering of an unreadable
/// body stands); or the body is absent. A key naming no member is ignored exactly as the codec
/// ignores it, and a JSON `null` is ABSENCE rather than a class its member cannot hold, so the
/// constraint layer — not this one — decides whether the member had to be there.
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
