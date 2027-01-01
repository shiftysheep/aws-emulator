// SPDX-License-Identifier: CC0-1.0

//! How an `awsQuery` front door READS the text of an enumerated member whose value it names
//! without regard to letter case.
//!
//! A member whose type is an enumerated one is carried on this wire as the TEXT of a form
//! field, and the request validator in front of the operation holds that text to the value set
//! the model declares, verbatim: text that names a value of the set in another case is refused
//! there as a value outside the set, so the handler never sees it and the service never gets to
//! hold the request to the rule that value is about. Where the service ACCEPTS such text — it
//! reads the member's domain as the set matched without regard to case — the fold has to happen
//! while the request is READ, ahead of that validator, which is this module.
//!
//! The fold is spelled as the member it is about plus the values that member's own type
//! declares, so a service names the members it reads this way and nothing else of the request
//! changes: text in no case of the set is handed on exactly as the request spelled it, and the
//! validator refuses it as before. The values come from the service's own generated model
//! constants, so this module can name no value the model does not declare.
//!
//! [`reading_enum_member_case`] is the reader itself, for a service that assembles its own
//! protocol out of the readings it takes ([`crate::query_boolean_values`] is the other one of
//! this wire). It wraps the reader the framework positioned at the request — through
//! [`crate::date_time_json::InnerDeserializer`], this crate's one seam for a wrapper that
//! replaces ONE read of a codec — so a member at ANY depth (inside a structure, inside an
//! element of a list of structures) is read by the rule: a member schema does not carry the
//! shape it targets, so only the walk itself knows which text is that member's.

use aws_smithy_schema::serde::{SerdeError, ShapeDeserializer};
use aws_smithy_schema::Schema;
use aws_smithy_types::{BigDecimal, BigInteger, Blob, DateTime, Document};

use crate::date_time_json::InnerDeserializer;

/// The members a front door reads without regard to letter case: each the MEMBER NAME the model
/// gives it, with the values its enumerated type declares.
///
/// A member name rather than a shape id, because the position a value is read at is a member of
/// the input being read and that is what the walk hands the reader; the values are the spellings
/// text is folded ONTO, so they are the model's own.
pub type EnumMemberCases = &'static [(&'static str, &'static [&'static str])];

/// The value of `members` that `text` names in some case, or `None` when the position is not one
/// of those members or the text names no value of its set.
///
/// The match is ASCII case only: an enumerated value of an AWS API is ASCII, so folding beyond it
/// would admit text no spelling of the set reaches.
fn folded(members: EnumMemberCases, schema: &Schema, text: &str) -> Option<&'static str> {
    let member = schema.member_name()?;
    let (_, values) = members.iter().find(|(named, _)| *named == member)?;
    values
        .iter()
        .find(|value| value.eq_ignore_ascii_case(text))
        .copied()
}

/// The reader this module wraps around the framework's: every read is the framework's, except
/// the text of one of the named members, and every child it hands a container's walk is wrapped
/// the same way.
///
/// Generic over HOW the inner reader is held ([`InnerDeserializer`]), for the reason that seam
/// exists: the protocol hands back an owned box while each nested walk hands over a borrow, and
/// both wear this one wrapper.
struct EnumMemberCaseReader<D>(D, EnumMemberCases);

impl<D: InnerDeserializer> ShapeDeserializer for EnumMemberCaseReader<D> {
    fn read_struct(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(&Schema, &mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        let members = self.1;
        self.0.get().read_struct(schema, &mut |member, child| {
            consumer(member, &mut EnumMemberCaseReader(child, members))
        })
    }

    fn read_list(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(&mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        let members = self.1;
        self.0.get().read_list(schema, &mut |element| {
            consumer(&mut EnumMemberCaseReader(element, members))
        })
    }

    fn read_map(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(String, &mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        let members = self.1;
        self.0.get().read_map(schema, &mut |key, value| {
            consumer(key, &mut EnumMemberCaseReader(value, members))
        })
    }

    /// The one read this reader decides itself: the text of one of the named members, handed on
    /// as the value of its set that text names in some case.
    ///
    /// Text that names no value of the set is handed on exactly as the request spelled it, so the
    /// validator behind this reader refuses it as the value outside the set it is — and the
    /// service's own wording of that refusal still quotes what the caller sent.
    fn read_string(&mut self, schema: &Schema) -> Result<String, SerdeError> {
        let text = self.0.get().read_string(schema)?;
        match folded(self.1, schema, &text) {
            Some(value) => Ok(value.to_string()),
            None => Ok(text),
        }
    }

    fn read_boolean(&mut self, schema: &Schema) -> Result<bool, SerdeError> {
        self.0.get().read_boolean(schema)
    }

    fn read_byte(&mut self, schema: &Schema) -> Result<i8, SerdeError> {
        self.0.get().read_byte(schema)
    }

    fn read_short(&mut self, schema: &Schema) -> Result<i16, SerdeError> {
        self.0.get().read_short(schema)
    }

    fn read_integer(&mut self, schema: &Schema) -> Result<i32, SerdeError> {
        self.0.get().read_integer(schema)
    }

    fn read_long(&mut self, schema: &Schema) -> Result<i64, SerdeError> {
        self.0.get().read_long(schema)
    }

    fn read_float(&mut self, schema: &Schema) -> Result<f32, SerdeError> {
        self.0.get().read_float(schema)
    }

    fn read_double(&mut self, schema: &Schema) -> Result<f64, SerdeError> {
        self.0.get().read_double(schema)
    }

    fn read_big_integer(&mut self, schema: &Schema) -> Result<BigInteger, SerdeError> {
        self.0.get().read_big_integer(schema)
    }

    fn read_big_decimal(&mut self, schema: &Schema) -> Result<BigDecimal, SerdeError> {
        self.0.get().read_big_decimal(schema)
    }

    fn read_blob(&mut self, schema: &Schema) -> Result<Blob, SerdeError> {
        self.0.get().read_blob(schema)
    }

    fn read_timestamp(&mut self, schema: &Schema) -> Result<DateTime, SerdeError> {
        self.0.get().read_timestamp(schema)
    }

    fn read_document(&mut self, schema: &Schema) -> Result<Document, SerdeError> {
        self.0.get().read_document(schema)
    }

    fn read_null(&mut self) -> Result<(), SerdeError> {
        self.0.get().read_null()
    }

    fn is_null(&self) -> bool {
        self.0.peek().is_null()
    }

    fn container_size(&self) -> Option<usize> {
        self.0.peek().container_size()
    }
}

/// `inner`, reading the text of each member of `members` as the value of its own set that text
/// names in some case.
///
/// Everything else is `inner`'s own reading, byte for byte; what changes is the spelling one of
/// those members is handed on in.
pub fn reading_enum_member_case<'a>(
    inner: Box<dyn ShapeDeserializer + 'a>,
    members: EnumMemberCases,
) -> Box<dyn ShapeDeserializer + 'a> {
    Box::new(EnumMemberCaseReader(inner, members))
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_smithy_schema::{ShapeId, ShapeType};
    use aws_smithy_schema_server::QueryShapeDeserializer;

    /// The member this test reads without regard to case, as a generated input carries one.
    static METHOD: Schema = Schema::new_member(
        ShapeId::from_static("smithy.example#Input$Method", "smithy.example", "Method"),
        ShapeType::String,
        "Method",
        0,
    );

    /// A member of the same input that is NOT read that way.
    static NAME: Schema = Schema::new_member(
        ShapeId::from_static("smithy.example#Input$Name", "smithy.example", "Name"),
        ShapeType::String,
        "Name",
        1,
    );

    /// The request shape those members belong to.
    static INPUT: Schema = Schema::new_struct(
        ShapeId::from_static("smithy.example#Input", "smithy.example", "Input"),
        ShapeType::Structure,
        &[&METHOD, &NAME],
    );

    /// The values the member's enumerated type declares.
    const METHODS: EnumMemberCases = &[("Method", &["immediate", "pending-reboot"])];

    /// Every member of `body`, read through the wrapped reader, as `(member, text)`.
    fn read(body: &[u8]) -> Vec<(String, String)> {
        let mut reader = reading_enum_member_case(
            Box::new(QueryShapeDeserializer::new(body, false)),
            METHODS,
        );
        let mut members = Vec::new();
        reader
            .read_struct(&INPUT, &mut |member, child| {
                let text = child.read_string(member)?;
                members.push((
                    member.member_name().unwrap_or_default().to_string(),
                    text,
                ));
                Ok(())
            })
            .expect("the walk itself cannot fail");
        members
    }

    /// One row of the table below: the case, the form body, and the text each member is read as.
    type Row = (&'static str, &'static str, &'static [(&'static str, &'static str)]);

    /// The text of the named member is handed on as the value of its set it names in some case;
    /// text naming no value of the set, and every other member, travel unchanged.
    #[test]
    fn the_named_members_text_is_folded_onto_the_value_it_names() {
        let rows: [Row; 7] = [
            ("the value as the model spells it", "Method=immediate", &[("Method", "immediate")]),
            ("the value in title case", "Method=Immediate", &[("Method", "immediate")]),
            ("the value in upper case", "Method=IMMEDIATE", &[("Method", "immediate")]),
            (
                "a hyphenated value in mixed case",
                "Method=Pending-Reboot",
                &[("Method", "pending-reboot")],
            ),
            ("text naming no value of the set", "Method=deferred", &[("Method", "deferred")]),
            (
                "text naming no value of the set, in another case",
                "Method=Deferred",
                &[("Method", "Deferred")],
            ),
            (
                "another member carrying one of those words",
                "Method=immediate&Name=IMMEDIATE",
                &[("Method", "immediate"), ("Name", "IMMEDIATE")],
            ),
        ];
        for (case, body, expected) in rows {
            let read = read(body.as_bytes());
            let expected: Vec<(String, String)> = expected
                .iter()
                .map(|(member, text)| ((*member).to_string(), (*text).to_string()))
                .collect();
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }
}
