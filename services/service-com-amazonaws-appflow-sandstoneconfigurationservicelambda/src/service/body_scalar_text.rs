// SPDX-License-Identifier: CC0-1.0

//! How this service READS a `string` member a request body carries as a JSON number or
//! boolean: as the TEXT that scalar was written with, rather than as a body it cannot read.
//!
//! # The rule
//!
//! AppFlow reads a request body with a JSON parser that COERCES a scalar to the type the
//! member declares, so a member the model declares a `string` — a flow name, a connector
//! label, a run id, every other one — carried as a JSON number or boolean states the text
//! that value was written with (`7` states `7`, `true` states `true`), and the request is
//! READ rather than refused for carrying the wrong JSON type. Nothing the value then has to
//! satisfy changes: the text goes on to the `@length` and `@pattern` requirements the model
//! declares and to the handler's own lookups, so a coerced value is accepted, refused or
//! looked up exactly as the same text sent as a string would have been.
//!
//! The reading belongs to the MEMBER'S TYPE, not to one operation: every `string` member of
//! every operation of this service is read this way, at every nesting level a body carries
//! one. A value that is no scalar at all — an array or an object where a string is modelled,
//! or `null` — states no text and is still refused, naming the class of value the body
//! carried.
//!
//! Only the BODY is read this way. A value bound to the request URI, its query string or a
//! header is TEXT already ([`bound_to_the_request`]), and the framework's binding
//! deserializer reads it from that text, which is the whole rule for it — so a member such as
//! `UntagResource`'s `resourceArn` label, and each key of its `tagKeys` query list, is left
//! entirely to that reader.
//!
//! # Why the reading lives at the protocol seam
//!
//! The body is deserialized before any handler runs, and the JSON codec resolves a string
//! from the one token it finds and refuses every other kind outright
//! (`vendor/smithy-schema-server/src/json.rs`), so a request the recorded service serves was
//! answered 400 with a codec diagnostic and no handler could have known. That codec is
//! vendored and read-only from a service crate, so the reading is applied once at the
//! protocol seam `crate::service` owns, which is the one place every modelled request of this
//! service is read through.
//!
//! The wrapper costs one stack frame per nesting level and nothing else: no buffer and no
//! copy of the body. A string leaf is read through the codec's own `read_document`, which
//! reads the ONE value that is there under the codec's own depth guard, so nesting stays
//! bounded by the codec itself.

use ::aws_smithy_schema::serde::{SerdeError, ShapeDeserializer};
use ::aws_smithy_schema::Schema;
use ::aws_smithy_types::{BigDecimal, BigInteger, Blob, DateTime, Document, Number};

/// The input deserializer a request is read through, reading a `string` member of the body
/// the way this service reads one (see the module header).
///
/// Called from the protocol seam, which hands the framework's own deserializer in. That
/// deserializer is the HTTP-binding reader for the whole request, so the wrapper starts
/// OUTSIDE the body: which of its members the body carries is decided per member, as
/// [`ScalarText::read_struct`] does.
pub(super) fn reading<'a>(
    inner: Box<dyn ShapeDeserializer + 'a>,
) -> Box<dyn ShapeDeserializer + 'a> {
    Box::new(ScalarText {
        inner,
        from_the_body: false,
    })
}

/// The inner deserializer one [`ScalarText`] forwards to, however it is held.
///
/// The protocol seam hands back an owned `Box<dyn ShapeDeserializer>` while the nested walks
/// hand each level a `&mut dyn ShapeDeserializer`, and both wear the same wrapper — so the
/// wrapper is generic over this and the forwarding body below is written once.
trait InnerDeserializer {
    fn get(&mut self) -> &mut dyn ShapeDeserializer;
    fn peek(&self) -> &dyn ShapeDeserializer;
}

impl InnerDeserializer for Box<dyn ShapeDeserializer + '_> {
    fn get(&mut self) -> &mut dyn ShapeDeserializer {
        &mut **self
    }

    fn peek(&self) -> &dyn ShapeDeserializer {
        &**self
    }
}

impl InnerDeserializer for &mut (dyn ShapeDeserializer + '_) {
    fn get(&mut self) -> &mut dyn ShapeDeserializer {
        &mut **self
    }

    fn peek(&self) -> &dyn ShapeDeserializer {
        &**self
    }
}

/// Whether a member's value comes from the request itself — a URI label, the query string, a
/// header or the raw payload — rather than from the JSON body.
///
/// Only a body states a value in one of JSON's types, so only a body member can state one in
/// another: a request-bound value is text either way, and the reader that holds it answers no
/// document at all (`vendor/smithy-schema-server/src/http_binding.rs`). Read off the member's
/// own binding traits, so the model decides; the members of a nested shape declare no binding
/// and are placed by the member they hang off instead (see [`ScalarText::read_list`]).
fn bound_to_the_request(member: &Schema) -> bool {
    member.http_label().is_some()
        || member.http_query().is_some()
        || member.http_query_params().is_some()
        || member.http_header().is_some()
        || member.http_prefix_headers().is_some()
        || member.http_payload().is_some()
        || member.http_response_code().is_some()
}

/// The text a JSON value states: the string it is, or the text the number or boolean it
/// carries was written with. A value that is no scalar states no text at all.
fn text_of(document: &Document) -> Option<String> {
    match document {
        Document::String(text) => Some(text.clone()),
        Document::Bool(held) => Some(held.to_string()),
        Document::Number(number) => Some(match number {
            Number::PosInt(held) => held.to_string(),
            Number::NegInt(held) => held.to_string(),
            Number::Float(held) => held.to_string(),
        }),
        Document::Null | Document::Array(_) | Document::Object(_) => None,
    }
}

/// The refusal a value that states no text earns, worded the way the codec words the same
/// mismatch (`expected string, got <class>`), so a body this reading does not accept is
/// refused in the words it was refused in before.
fn not_text(document: &Document) -> SerdeError {
    let class = match document {
        Document::Null => "null",
        Document::Bool(_) => "boolean",
        Document::Number(_) => "number",
        Document::String(_) => "string",
        Document::Array(_) => "array",
        Document::Object(_) => "object",
    };
    SerdeError::custom(format!("expected string, got {class}"))
}

/// The deserializer an input is read with: every call is the codec's own, except a `string`
/// member of the body, which is read from whichever scalar the body carries there.
///
/// A nested structure, list or map re-enters the wrapper, because the codec walks each level
/// with its own deserializer — so a string nested in a flow's task list is read the same way
/// as one at the top of the body.
struct ScalarText<D> {
    inner: D,
    /// Whether the value this level reads comes from the JSON BODY. Decided once per member,
    /// where the member's own binding traits are in hand, and carried down every container
    /// below it: the elements of a body list are the body's, and the elements of a query
    /// list are the request's.
    from_the_body: bool,
}

impl<D: InnerDeserializer> ShapeDeserializer for ScalarText<D> {
    /// Each member is handed on with the reading its own binding decides: a member the body
    /// carries is read as the module header states, and one bound to the request is left to
    /// the binding reader, along with everything nested under it.
    fn read_struct(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(&Schema, &mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        self.inner.get().read_struct(schema, &mut |member, inner| {
            consumer(
                member,
                &mut ScalarText {
                    inner,
                    from_the_body: !bound_to_the_request(member),
                },
            )
        })
    }

    fn read_list(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(&mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        let from_the_body = self.from_the_body;
        self.inner.get().read_list(schema, &mut |inner| {
            consumer(&mut ScalarText {
                inner,
                from_the_body,
            })
        })
    }

    fn read_map(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(String, &mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        let from_the_body = self.from_the_body;
        self.inner.get().read_map(schema, &mut |key, inner| {
            consumer(
                key,
                &mut ScalarText {
                    inner,
                    from_the_body,
                },
            )
        })
    }

    fn read_boolean(&mut self, schema: &Schema) -> Result<bool, SerdeError> {
        self.inner.get().read_boolean(schema)
    }

    fn read_byte(&mut self, schema: &Schema) -> Result<i8, SerdeError> {
        self.inner.get().read_byte(schema)
    }

    fn read_short(&mut self, schema: &Schema) -> Result<i16, SerdeError> {
        self.inner.get().read_short(schema)
    }

    fn read_integer(&mut self, schema: &Schema) -> Result<i32, SerdeError> {
        self.inner.get().read_integer(schema)
    }

    fn read_long(&mut self, schema: &Schema) -> Result<i64, SerdeError> {
        self.inner.get().read_long(schema)
    }

    fn read_float(&mut self, schema: &Schema) -> Result<f32, SerdeError> {
        self.inner.get().read_float(schema)
    }

    fn read_double(&mut self, schema: &Schema) -> Result<f64, SerdeError> {
        self.inner.get().read_double(schema)
    }

    fn read_big_integer(&mut self, schema: &Schema) -> Result<BigInteger, SerdeError> {
        self.inner.get().read_big_integer(schema)
    }

    fn read_big_decimal(&mut self, schema: &Schema) -> Result<BigDecimal, SerdeError> {
        self.inner.get().read_big_decimal(schema)
    }

    /// The one place the reading is applied: the text of whichever scalar the body carries.
    ///
    /// The value is read AS A DOCUMENT through the codec itself, which is what keeps the
    /// body's own reading in step whichever branch is taken — the value is consumed either
    /// way.
    fn read_string(&mut self, schema: &Schema) -> Result<String, SerdeError> {
        if !self.from_the_body {
            return self.inner.get().read_string(schema);
        }
        let document = self.inner.get().read_document(schema)?;
        text_of(&document).ok_or_else(|| not_text(&document))
    }

    fn read_blob(&mut self, schema: &Schema) -> Result<Blob, SerdeError> {
        // A blob travels as base64 TEXT, so a number in its place states no blob: the
        // codec's own reading is the whole rule.
        self.inner.get().read_blob(schema)
    }

    fn read_timestamp(&mut self, schema: &Schema) -> Result<DateTime, SerdeError> {
        // The codec already reads an instant from a number OR a string, per the member's own
        // `@timestampFormat`.
        self.inner.get().read_timestamp(schema)
    }

    fn read_document(&mut self, schema: &Schema) -> Result<Document, SerdeError> {
        self.inner.get().read_document(schema)
    }

    fn is_null(&self) -> bool {
        self.inner.peek().is_null()
    }

    fn read_null(&mut self) -> Result<(), SerdeError> {
        self.inner.get().read_null()
    }

    fn container_size(&self) -> Option<usize> {
        self.inner.peek().container_size()
    }
}

#[cfg(test)]
mod tests {
    use super::{bound_to_the_request, text_of};
    use ::aws_smithy_schema::Schema;
    use ::aws_smithy_types::{Document, Number};

    /// RULE: a `string` member reads the text of whichever scalar the body carries there, and
    /// a value that is no scalar at all states no text.
    ///
    /// The rows span every class of JSON value — each kind of number, both booleans, a
    /// string, and the three that are no scalar.
    #[test]
    fn a_string_is_read_from_the_text_of_any_scalar() {
        // (case, the value the body carried, the text it states)
        let rows: Vec<(&str, Document, Option<&str>)> = vec![
            ("a whole number", Document::Number(Number::PosInt(7)), Some("7")),
            (
                "a large whole number",
                Document::Number(Number::PosInt(18_446_744_073_709_551_615)),
                Some("18446744073709551615"),
            ),
            (
                "a negative whole number",
                Document::Number(Number::NegInt(-7)),
                Some("-7"),
            ),
            ("a fraction", Document::Number(Number::Float(1.5)), Some("1.5")),
            ("a zero", Document::Number(Number::PosInt(0)), Some("0")),
            ("the boolean true", Document::Bool(true), Some("true")),
            ("the boolean false", Document::Bool(false), Some("false")),
            (
                "a string",
                Document::String("orders-flow".to_string()),
                Some("orders-flow"),
            ),
            ("the empty string", Document::String(String::new()), Some("")),
            ("null", Document::Null, None),
            ("an array", Document::Array(Vec::new()), None),
            (
                "an object",
                Document::Object(std::collections::HashMap::new()),
                None,
            ),
        ];

        for (case, document, expected) in &rows {
            let actual = text_of(document);
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// The member schema `name` of `schema`, read off the generated input shape so a case
    /// names the member the way the codec does.
    fn member_of(schema: &'static Schema, name: &str) -> &'static Schema {
        schema
            .members()
            .iter()
            .copied()
            .find(|member| member.member_name() == Some(name))
            .unwrap_or_else(|| panic!("the shape declares a {name} member"))
    }

    /// RULE: the reading applies to a member the BODY carries, and to no value bound to the
    /// request itself.
    ///
    /// Asked of the REAL member schemas of this model's operations, so the predicate is
    /// pinned against the model rather than against a schema written here: sources
    /// `smithy_query(query="operation", operation="CancelFlowExecutions")` (both members
    /// travel in the body),
    /// `smithy_query(query="operation", operation="UntagResource")` (`resourceArn` is an
    /// `@httpLabel`, `tagKeys` an `@httpQuery`) and
    /// `smithy_query(query="operation", operation="DescribeConnector")`.
    #[test]
    fn only_a_member_the_body_carries_is_read_from_a_scalar() {
        // (the operation's input schema, the member, whether it is bound to the request)
        let rows: [(&'static Schema, &str, bool); 7] = [
            (
                crate::ops::types::CANCEL_FLOW_EXECUTIONS_INPUT_SCHEMA,
                "flowName",
                false,
            ),
            (
                crate::ops::types::CANCEL_FLOW_EXECUTIONS_INPUT_SCHEMA,
                "executionIds",
                false,
            ),
            (
                crate::ops::types::DESCRIBE_CONNECTOR_INPUT_SCHEMA,
                "connectorLabel",
                false,
            ),
            (
                crate::ops::types::DESCRIBE_CONNECTOR_INPUT_SCHEMA,
                "connectorType",
                false,
            ),
            (
                crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
                "resourceArn",
                true,
            ),
            (
                crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
                "tagKeys",
                true,
            ),
            (crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA, "tags", false),
        ];

        for (schema, name, expected) in rows {
            let actual = bound_to_the_request(member_of(schema, name));
            assert_eq!(
                actual, expected,
                "case {name:?}: expected bound_to_the_request == {expected}, got {actual}"
            );
        }
    }
}
