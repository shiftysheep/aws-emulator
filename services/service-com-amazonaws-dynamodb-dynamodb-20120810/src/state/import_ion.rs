// SPDX-License-Identifier: CC0-1.0

//! Reading a STAGED SOURCE written in the Amazon Ion encoding: the second of the two formats
//! a bulk operation's input may be staged in.
//!
//! "DYNAMODB_JSON uses JSON Lines, with one JSON record per line. ION uses a sequence of Ion
//! structs" (`InputS3Configuration$InputFormat`), so an Ion source is ONE Ion stream per
//! object and each top-level value of it is one record — where the DynamoDB JSON form is one
//! record per line. The stream is read by Amazon's own implementation of the format
//! (`ion_rs`), in whichever encoding the bytes carry: the text encoding and the binary one are
//! the same data model, so an object staged in either is read the same way.
//!
//! WHAT ONE VALUE OF IT MEANS. The DynamoDB JSON form names each attribute's TYPE beside its
//! value (`{"S": "a"}`); the Ion form carries the value in the Ion type that holds it, which
//! is how this service WRITES Ion ([`super::export_ion`]) — a string, a decimal, a blob, a
//! bool, a list, a struct, Ion's own null — with the three set types marked by an annotation
//! on the list that carries their members. So this is that rendering read back: each Ion type
//! maps onto the attribute type it stands for, and a source written by an export of this
//! service reads back as the items it was written from.
//!
//! A value the reader cannot map onto an attribute at all is an error against the record it
//! came from and the rest of the object is still read, exactly as a line the DynamoDB JSON
//! reader cannot read is — and a staged WRITE record carrying a top-level field outside the
//! closed set such a record may carry ends the object, by the one rule both readers hold a
//! bulk put's records to ([`RecordReading::BulkPut`]).
//!
//! It lives beside [`super`] rather than inside it because it is one concern — the second
//! encoding a staged source comes in — and `super` re-exports it, so every caller still names
//! it `crate::state::…`.

use super::import_objects::{
    number_attribute_value, retained, unreadable_record_reason, ImportBudget, ObjectRead,
    RECORD_ITEM_MEMBER, RECORD_MEMBERS,
};
use super::*;

/// Read one `ION` source object: one record per top-level value of the Ion stream it holds.
///
/// Answers how many records it read out of the object and whether it read the object through
/// ([`ObjectRead`]), the two facts a report of one input object states
/// ([`super::ImportedSource`]).
///
/// Bytes that are no Ion stream at all carry no record this reader can count, so the object is
/// read as one error against the object itself — the same reading the DynamoDB JSON reader
/// gives bytes that do not carry the compression the request named.
pub(super) fn read_ion_object(
    body: &[u8],
    s3_key: &::std::sync::Arc<str>,
    reading: RecordReading,
    read: &mut ImportedData,
    budget: &mut ImportBudget,
) -> Result<ObjectRead, ImportTooLarge> {
    let Ok(mut reader) = ::ion_rs::Reader::new(::ion_rs::AnyEncoding, body) else {
        failed_record(
            &mut read.error_count,
            &mut read.errors,
            ImportRecordLocation::object(s3_key),
            unreadable_record_reason(INPUT_FORMAT_ION),
        );
        return Ok(ObjectRead {
            record_count: 0,
            stopped: true,
        });
    };
    // The record's own ordinal inside THIS object, counting from 1 — the same ordinal the
    // DynamoDB JSON reader gives a line ([`super::ImportRecordLocation`]).
    let mut record_index: i64 = 0;
    loop {
        let value = match reader.next() {
            Ok(Some(value)) => value,
            // The end of the stream: every record the object carried has been read.
            Ok(None) => {
                return Ok(ObjectRead {
                    record_count: record_index,
                    stopped: false,
                })
            }
            // A stream that stops being readable part of the way through: what was read
            // before it stays read, and the object is one the task did not get through.
            Err(_) => {
                failed_record(
                    &mut read.error_count,
                    &mut read.errors,
                    ImportRecordLocation::object(s3_key),
                    unreadable_record_reason(INPUT_FORMAT_ION),
                );
                return Ok(ObjectRead {
                    record_count: record_index,
                    stopped: true,
                });
            }
        };
        record_index = record_index.saturating_add(1);
        read.processed_item_count = read.processed_item_count.saturating_add(1);
        if read.processed_item_count > MAX_IMPORTED_ITEMS {
            return Err(ImportTooLarge);
        }
        let location = ImportRecordLocation::record(s3_key, record_index);
        let record = ion_record(value);
        // A staged WRITE RECORD carrying a top-level field outside the set such a record may
        // carry ends the read of this object, as it does in the other encoding: the error is
        // reported against the OBJECT, because no record came of the field the reader stopped
        // at, and nothing staged after it is read.
        if reading == RecordReading::BulkPut && matches!(record, IonRecord::UnrecognisedField) {
            failed_record(
                &mut read.error_count,
                &mut read.errors,
                ImportRecordLocation::object(s3_key),
                UNEXPECTED_RECORD_FIELD_MESSAGE.to_string(),
            );
            return Ok(ObjectRead {
                // The record the read stopped AT is not one the task covered.
                record_count: record_index.saturating_sub(1),
                stopped: true,
            });
        }
        match record {
            IonRecord::Write { item, condition } => {
                retained(item, condition, location, read, budget)?;
            }
            IonRecord::Unreadable | IonRecord::UnrecognisedField => failed_record(
                &mut read.error_count,
                &mut read.errors,
                location,
                unreadable_record_reason(INPUT_FORMAT_ION),
            ),
        }
    }
}

/// What one top-level value of an Ion source came to.
enum IonRecord {
    /// The write the record asks for: the item, and the condition that write is made under
    /// where the record states one.
    Write {
        /// The item the record carries.
        item: Item,
        /// The condition stated beside it, where the record stated one.
        condition: Option<RecordCondition>,
    },
    /// A value that is no record of either form this reader admits, or one carrying a value
    /// no attribute can hold.
    Unreadable,
    /// A staged WRITE record carrying a top-level field outside the set such a record may
    /// carry ([`RECORD_MEMBERS`]).
    UnrecognisedField,
}

/// One top-level Ion value as the record it states.
///
/// The two forms are the ones the DynamoDB JSON reader admits, in this encoding: the
/// ENVELOPED record, the item under the `Item` member beside the members the write states its
/// condition through; and the bare struct, which is the item itself and states no condition. A
/// struct carrying `Item` and a field outside that closed set is the record whose field ends
/// the object.
fn ion_record<D: ::ion_rs::Decoder>(value: ::ion_rs::LazyValue<'_, D>) -> IonRecord {
    let Some(members) = ion_struct_members(value, 0) else {
        return IonRecord::Unreadable;
    };
    let enveloped = members
        .iter()
        .any(|(name, _)| name == RECORD_ITEM_MEMBER);
    if !enveloped {
        // The bare struct: every field is one attribute of the item itself.
        return match ion_item(&members) {
            Some(item) => IonRecord::Write {
                item,
                condition: None,
            },
            None => IonRecord::Unreadable,
        };
    }
    if members
        .iter()
        .any(|(name, _)| !RECORD_MEMBERS.contains(&name.as_str()))
    {
        return IonRecord::UnrecognisedField;
    }
    let item = members
        .iter()
        .find(|(name, _)| name == RECORD_ITEM_MEMBER)
        .and_then(|(_, value)| match value {
            IonMember::Struct(fields) => ion_item(fields),
            IonMember::Value(_) => None,
        });
    let Some(item) = item else {
        return IonRecord::Unreadable;
    };
    if members.len() == 1 {
        return IonRecord::Write {
            item,
            condition: None,
        };
    }
    // A record that carries a condition member states a condition, so one this reader cannot
    // read is a record it cannot read: the write is NOT made under no condition at all.
    match ion_record_condition(&members) {
        Some(condition) => IonRecord::Write {
            item,
            condition: Some(condition),
        },
        None => IonRecord::Unreadable,
    }
}

/// One member of a top-level Ion record, read far enough to tell the two member shapes a
/// record carries apart: the STRUCTS a record's item and its substitution tables are, whose
/// fields this reader walks, and every other value, read as the attribute it stands for.
enum IonMember {
    /// A struct, with its own fields read the same way.
    Struct(Vec<(String, IonMember)>),
    /// Any other value, as the attribute value it stands for — `None` where it stands for
    /// none.
    Value(Option<AttributeValue>),
}

/// The fields of `value` when it is an Ion STRUCT, and `None` for every other Ion value:
/// "ION uses a sequence of Ion structs", so a top-level value that is not a struct is no
/// record.
fn ion_struct_members<D: ::ion_rs::Decoder>(
    value: ::ion_rs::LazyValue<'_, D>,
    depth: usize,
) -> Option<Vec<(String, IonMember)>> {
    match ion_member(value, depth)? {
        IonMember::Struct(members) => Some(members),
        IonMember::Value(_) => None,
    }
}

/// One Ion value as the member it stands for: a STRUCT with its own fields read the same way,
/// and every other value as the attribute it stands for ([`ion_attribute_value`]).
///
/// `None` where the value could not be READ at all — a stream that stops inside it, or a value
/// nested deeper than a stored attribute may be ([`MAX_ATTRIBUTE_DEPTH`]). A value that was
/// read and stands for no attribute is `IonMember::Value(None)`, which is what makes the record
/// carrying it an error rather than the object unreadable.
fn ion_member<D: ::ion_rs::Decoder>(
    value: ::ion_rs::LazyValue<'_, D>,
    depth: usize,
) -> Option<IonMember> {
    if depth > MAX_ATTRIBUTE_DEPTH {
        return None;
    }
    let annotation = set_annotation(&value);
    Some(match value.read().ok()? {
        ::ion_rs::ValueRef::Struct(fields) => {
            let mut members: Vec<(String, IonMember)> = Vec::new();
            for field in &fields {
                let field = field.ok()?;
                let name = field.name().ok()?.text()?.to_string();
                members.push((name, ion_member(field.value(), depth + 1)?));
            }
            IonMember::Struct(members)
        }
        ::ion_rs::ValueRef::List(sequence) => {
            IonMember::Value(ion_sequence(sequence, annotation, depth))
        }
        ::ion_rs::ValueRef::SExp(sequence) => {
            IonMember::Value(ion_sequence(sequence, annotation, depth))
        }
        scalar => IonMember::Value(ion_attribute_value(scalar)),
    })
}

/// The attribute value a SEQUENCE of Ion values stands for: an `L` of what its members stand
/// for, or the SET its annotation marks it as — Ion has no set type, so a set is written as
/// the list of its members annotated with the type it stands for ([`SET_ANNOTATIONS`]).
///
/// `None` where any member stands for no attribute, which is what makes the record carrying it
/// an error. The two sequence kinds Ion has read the same way: both are an ordered sequence of
/// values, which is what an `L` is.
fn ion_sequence<'a, D, I>(members: I, annotation: Option<&str>, depth: usize) -> Option<AttributeValue>
where
    D: ::ion_rs::Decoder + 'a,
    I: IntoIterator<Item = ::ion_rs::IonResult<::ion_rs::LazyValue<'a, D>>>,
{
    let mut values: Vec<AttributeValue> = Vec::new();
    for member in members {
        values.push(
            member
                .ok()
                .and_then(|member| ion_member(member, depth + 1))
                .as_ref()
                .and_then(ion_member_value)?,
        );
    }
    match annotation {
        Some(marked) => ion_set(marked, values),
        None => Some(AttributeValue::L(values)),
    }
}

/// The attribute map `members` stand for: each field an attribute under its own name.
///
/// `None` where any field carries something no attribute can hold, which is what makes the
/// record carrying it an error — the same reading the DynamoDB JSON form gives such a record.
fn ion_item(members: &[(String, IonMember)]) -> Option<Item> {
    let mut item = Item::default();
    for (name, member) in members {
        item.insert(name.clone(), ion_member_value(member)?);
    }
    Some(item)
}

/// One member as the attribute value it stands for: a struct is the MAP of its fields, and
/// every other value is what it was read as.
fn ion_member_value(member: &IonMember) -> Option<AttributeValue> {
    match member {
        IonMember::Struct(fields) => Some(AttributeValue::M(ion_item(fields)?)),
        IonMember::Value(value) => value.clone(),
    }
}

/// The condition a record states through its condition members, or `None` where it states
/// them in a form this reader cannot read — the same rule the DynamoDB JSON reader holds
/// those members to.
fn ion_record_condition(members: &[(String, IonMember)]) -> Option<RecordCondition> {
    let stated = |name: &str| members.iter().find(|(member, _)| member == name);
    let expression = match stated("ConditionExpression")?.1 {
        IonMember::Value(Some(AttributeValue::S(ref text))) => text.clone(),
        _ => return None,
    };
    let names = match stated("ExpressionAttributeNames") {
        None => None,
        Some((_, IonMember::Struct(fields))) => Some(
            fields
                .iter()
                .map(|(alias, member)| match ion_member_value(member) {
                    Some(AttributeValue::S(name)) => Some((alias.clone(), name)),
                    _ => None,
                })
                .collect::<Option<HashMap<String, String>>>()?,
        ),
        Some(_) => return None,
    };
    let values = match stated("ExpressionAttributeValues") {
        None => None,
        Some((_, IonMember::Struct(fields))) => Some(
            fields
                .iter()
                .map(|(placeholder, member)| {
                    Some((placeholder.clone(), ion_member_value(member)?))
                })
                .collect::<Option<HashMap<String, AttributeValue>>>()?,
        ),
        Some(_) => return None,
    };
    Some(RecordCondition {
        expression,
        names,
        values,
    })
}

/// One SCALAR Ion value as the attribute value its type stands for — the inverse of the
/// rendering an export writes ([`super::export_ion`]):
///
/// * a string or a symbol is the `S` it carries;
/// * an int, a float or a decimal is the `N` it carries, held to the domain a stored number
///   is held to ([`number_attribute_value`]) — Ion's decimal is exact, which is what a
///   DynamoDB number is;
/// * a blob or a clob is the `B` of its bytes, where the DynamoDB JSON form has to base64
///   them into a string;
/// * a bool is a `BOOL` and Ion's own null is the `NULL` attribute, "an attribute with an
///   unknown or undefined state";
/// * a timestamp is the `S` of the instant it states, DynamoDB having no timestamp type of
///   its own.
///
/// The CONTAINERS are read by [`ion_member`], which walks their members: a struct is the `M`
/// of its fields and a list is an `L`, or the SET its annotation marks it as.
///
/// `None` for a value no attribute can hold — a number outside the stored domain, a symbol
/// with no text — which makes the record carrying it an error.
fn ion_attribute_value(value: ::ion_rs::ValueRef<'_, impl ::ion_rs::Decoder>) -> Option<AttributeValue> {
    match value {
        ::ion_rs::ValueRef::Null(_) => Some(AttributeValue::Null(true)),
        ::ion_rs::ValueRef::Bool(flag) => Some(AttributeValue::Bool(flag)),
        ::ion_rs::ValueRef::Int(number) => number_attribute_value(&number.to_string()),
        ::ion_rs::ValueRef::Float(number) => number_attribute_value(&format!("{number}")),
        ::ion_rs::ValueRef::Decimal(number) => number_attribute_value(&decimal_text(&number)),
        ::ion_rs::ValueRef::String(text) => Some(AttributeValue::S(text.text().to_string())),
        ::ion_rs::ValueRef::Symbol(symbol) => Some(AttributeValue::S(symbol.text()?.to_string())),
        ::ion_rs::ValueRef::Blob(bytes) => Some(AttributeValue::B(bytes.to_vec())),
        ::ion_rs::ValueRef::Clob(bytes) => Some(AttributeValue::B(bytes.to_vec())),
        ::ion_rs::ValueRef::Timestamp(instant) => Some(AttributeValue::S(instant.to_string())),
        // Read by [`ion_member`], which is the only caller of this.
        ::ion_rs::ValueRef::List(_) | ::ion_rs::ValueRef::SExp(_) | ::ion_rs::ValueRef::Struct(_) => {
            None
        }
    }
}

/// One Ion DECIMAL as the text a number attribute carries.
///
/// Ion marks a decimal's exponent with `d` where a number attribute spells it with `e`
/// ([`super::export_ion`] writes the same translation the other way round), so the exponent
/// marker is restored before the text is held to the stored domain.
fn decimal_text(number: &::ion_rs::Decimal) -> String {
    number.to_string().replace(['d', 'D'], "e")
}

/// The DynamoDB type each SET annotation stands for, paired with the annotation Ion carries
/// it under — the annotations this service's own Ion rendering writes
/// ([`super::export_ion`]), read back.
const SET_ANNOTATIONS: [(&str, &str); 3] = [
    ("$dynamodb_SS", "SS"),
    ("$dynamodb_NS", "NS"),
    ("$dynamodb_BS", "BS"),
];

/// The set type `value`'s annotations mark it as, where they mark it as one.
fn set_annotation<D: ::ion_rs::Decoder>(value: &::ion_rs::LazyValue<'_, D>) -> Option<&'static str> {
    for annotation in value.annotations() {
        let Ok(annotation) = annotation else { continue };
        let Some(text) = annotation.text() else {
            continue;
        };
        if let Some((_, kind)) = SET_ANNOTATIONS
            .iter()
            .find(|(marker, _)| *marker == text)
        {
            return Some(kind);
        }
    }
    None
}

/// The set `members` stand for, under the type its annotation marked it as.
///
/// Every member of a set is of the set's own type, so a list annotated as a set of numbers
/// whose members are not all numbers is no attribute value at all — the rule the DynamoDB JSON
/// reader holds the same three types to.
fn ion_set(kind: &str, members: Vec<AttributeValue>) -> Option<AttributeValue> {
    match kind {
        "SS" => members
            .into_iter()
            .map(|member| match member {
                AttributeValue::S(text) => Some(text),
                _ => None,
            })
            .collect::<Option<Vec<String>>>()
            .map(AttributeValue::Ss),
        "NS" => members
            .into_iter()
            .map(|member| match member {
                AttributeValue::N(number) => Some(number),
                _ => None,
            })
            .collect::<Option<Vec<String>>>()
            .map(AttributeValue::Ns),
        _ => members
            .into_iter()
            .map(|member| match member {
                AttributeValue::B(bytes) => Some(bytes),
                _ => None,
            })
            .collect::<Option<Vec<Vec<u8>>>>()
            .map(AttributeValue::Bs),
    }
}
