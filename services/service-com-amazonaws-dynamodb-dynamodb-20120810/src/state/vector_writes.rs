// SPDX-License-Identifier: CC0-1.0

//! How a write to a table that carries a VECTOR INDEX is held to that index's shape, and
//! WHICH SENTENCE the refusal is stated with.
//!
//! One rule decides what such a write may store ([`Table::vector_write_refusal`]): the
//! attribute an index indexes carries a list of exactly as many 32-bit floats as that index
//! was built for. What differs between the write surfaces is only the VOICE the refusal is
//! stated in ([`VectorRefusalVoice`]) — the parameter sentence the item API states, the
//! doubled parameter sentence a PartiQL statement and a transaction's cancellation reason
//! state, and the schema-violation sentence a value the write COMPUTED from the stored item
//! earns — so the rule has one implementation and each surface renders it.
//!
//! [`super::Table::check_vector_attributes`] is the item API's rendering of it, which is
//! what the write paths that carry the whole item reach it through.

use super::*;

/// The type a vector index requires of the attribute it indexes, as DynamoDB names it in
/// the refusals below: "Each element is a 32-bit IEEE-754 floating point number, provided in
/// DynamoDB list format" (`SearchVectors$SearchVector`), so the attribute is a LIST of that
/// type and each of its elements is one.
pub const VECTOR_PARAMETER_TYPE: &str = "32-bit floating point number";

/// The sentence a write is refused with when the value it would leave under a vector-indexed
/// attribute is one the index cannot hold and the REQUEST never stated that value.
///
/// A parameter sentence reports the parameter the caller SUPPLIED beside the count or the
/// type it supplied, so it can only be stated about a value a request carried. A value the
/// write COMPUTED from the stored item — what a `list_append` leaves, what an assignment to
/// one element of a stored list leaves — was supplied by nobody: what it breaks is the
/// SCHEMA the index was built with, and that is the sentence DynamoDB states for it.
pub const VECTOR_SCHEMA_VIOLATION_MESSAGE: &str = "Schema violation";

/// The clause a refusal of a parameter value OPENS WITH where the refusal is stated as one
/// sentence about the request and a second about the parameter — the form a PartiQL
/// statement and a transaction's cancellation reason state
/// ([`VectorRefusalVoice::StatementParameter`]), beside [`INVALID_PARAMETER_CLAUSE`], which
/// is the clause the item API's own sentence opens with.
const INVALID_PARAMETERS_CLAUSE: &str = "One or more parameter values are not valid";

/// WHAT a write would have left under a vector-indexed attribute that the index it is
/// indexed by cannot hold.
///
/// The three facts a refusal reports, which is the only place a caller is told any of them:
/// the type the parameter has to be, the position and type of the element that is not one,
/// and the count the index was built for beside the count supplied.
#[derive(Debug, Clone)]
pub enum VectorBreach {
    /// The attribute's value is no list at all, so it has no dimensions to compare with the
    /// index's.
    NotAVector,
    /// One element of the list is no 32-bit float, at `position`, reported as the
    /// `AttributeValue` type it arrived as.
    Element {
        position: usize,
        actual: &'static str,
    },
    /// The list holds a number of elements other than the one the index was built for.
    Dimensions { expected: i64, actual: usize },
}

/// ONE vector-indexed attribute's value failing the index it is indexed by: what the value
/// broke, which attribute carried it, and which index requires otherwise.
#[derive(Debug, Clone)]
pub struct VectorRefusal {
    index: String,
    attribute: String,
    breach: VectorBreach,
}

impl VectorRefusal {
    /// The refusal `attribute` earns against `index`.
    pub(super) fn new(index: &str, attribute: &str, breach: VectorBreach) -> Self {
        Self {
            index: index.to_string(),
            attribute: attribute.to_string(),
            breach,
        }
    }

    /// What the refusal reports about the PARAMETER at fault, without the clause any
    /// surface opens with and without the index it names: the one part of the sentence that
    /// is the same in every voice.
    fn parameter(&self) -> String {
        let attribute = &self.attribute;
        match &self.breach {
            VectorBreach::NotAVector => {
                format!("Invalid type for parameter {attribute}, Expected: {VECTOR_PARAMETER_TYPE} list")
            }
            VectorBreach::Element { position, actual } => format!(
                "Invalid type for parameter {attribute}[{position}], Expected: \
                 {VECTOR_PARAMETER_TYPE}, Actual: {actual}"
            ),
            VectorBreach::Dimensions { expected, actual } => {
                format!("Invalid size for parameter {attribute}, Expected: {expected}, Actual: {actual}")
            }
        }
    }

    /// The sentence the ITEM API states this refusal with: the clause a refusal of a
    /// parameter value opens with, the parameter at fault, and the index that requires
    /// otherwise.
    fn item_message(&self) -> String {
        format!(
            "{INVALID_PARAMETER_CLAUSE}. {}{}IndexName: {}",
            self.parameter(),
            // The element's own clause closes with a stop and the other two run into the
            // index name, which is how DynamoDB words each of them.
            match &self.breach {
                VectorBreach::Element { .. } => ". ",
                VectorBreach::NotAVector | VectorBreach::Dimensions { .. } => " ",
            },
            self.index
        )
    }

    /// The sentence a PartiQL STATEMENT, and a transaction's cancellation reason, state it
    /// with: the request's own clause, then the parameter clause the item API opens with,
    /// then the parameter at fault and the index that requires otherwise.
    fn statement_message(&self) -> String {
        format!(
            "{INVALID_PARAMETERS_CLAUSE}. {INVALID_PARAMETER_CLAUSE} . {}. IndexName: {}",
            self.parameter(),
            self.index
        )
    }
}

/// WHICH sentence a vector-write refusal is stated with, which follows the surface the write
/// arrived on and where the refused value came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VectorRefusalVoice {
    /// The item API's parameter sentence, for a write that CARRIED the value refused.
    ItemParameter,
    /// The parameter sentence a PartiQL statement states, and the one a transaction's
    /// cancellation reason carries for the action that failed.
    StatementParameter,
    /// [`VECTOR_SCHEMA_VIOLATION_MESSAGE`], for a value the write COMPUTED from the stored
    /// item rather than one the request supplied.
    SchemaViolation,
}

/// WHY a write to a table with a vector index was refused: the vector itself, or one of the
/// attributes the index's SEARCH SCHEMA names.
///
/// The two are reported differently because they are different rules: the vector is the
/// parameter the index was built for, and a search-schema attribute is an index KEY, whose
/// refusals are the ones every index key states ([`empty_index_key_attribute`],
/// [`index_key_type_mismatch`]) and are worded the same whichever surface the write arrived
/// on.
#[derive(Debug, Clone)]
pub enum VectorWriteRefusal {
    /// The value under the indexed attribute is not the vector the index holds.
    Vector(VectorRefusal),
    /// An attribute the index's search schema names carries a value no index key may hold.
    SearchSchema(RequestError),
}

impl VectorWriteRefusal {
    /// The vector attribute this refusal is about, where it is about one.
    pub fn vector_attribute(&self) -> Option<&str> {
        match self {
            Self::Vector(refusal) => Some(refusal.attribute.as_str()),
            Self::SearchSchema(_) => None,
        }
    }

    /// This refusal in `voice`.
    pub fn stated(self, voice: VectorRefusalVoice) -> RequestError {
        match self {
            Self::Vector(refusal) => RequestError::Validation(match voice {
                VectorRefusalVoice::ItemParameter => refusal.item_message(),
                VectorRefusalVoice::StatementParameter => refusal.statement_message(),
                VectorRefusalVoice::SchemaViolation => VECTOR_SCHEMA_VIOLATION_MESSAGE.to_string(),
            }),
            Self::SearchSchema(error) => error,
        }
    }

    /// The voice the item an UPDATE leaves states this refusal in: `supplied` — the
    /// parameter sentence of the surface the update arrived on — where that update SPELLED
    /// the whole value refused ([`ParsedUpdate::spells_whole_attribute`]), and the
    /// schema-violation sentence where the update computed it from what the item held.
    pub fn voice_of_update(
        &self,
        update: &ParsedUpdate,
        supplied: VectorRefusalVoice,
    ) -> VectorRefusalVoice {
        match self.vector_attribute() {
            Some(attribute) if !update.spells_whole_attribute(attribute) => {
                VectorRefusalVoice::SchemaViolation
            }
            _ => supplied,
        }
    }
}

impl Table {
    /// What `item` carries under a vector-indexed attribute of this table that the index
    /// over it cannot hold, or `None` when every such attribute it carries is the vector
    /// its index was built for.
    ///
    /// The shape every vector index was built for: "The number of dimensions in each
    /// vector" (`VectorIndex$Dimensions`), and "If multiple vector indexes reference the
    /// same attribute, they must all use the same number of dimensions"
    /// (`CreateVectorIndexAction$VectorAttribute`) — so an attribute an index indexes
    /// carries a list of exactly that many numbers.
    ///
    /// An item carrying something else under that name could not be indexed at all, so the
    /// write is refused rather than stored outside the index it was written for. An item
    /// that carries NO value for the attribute is simply not covered by the index
    /// ([`VectorIndex::covers`]) and is written as it stands.
    ///
    /// Every write path that stores an item reaches this, so one rule decides what a table
    /// with a vector index accepts whichever operation the write arrived on; what each of
    /// them differs in is the sentence it states the refusal with
    /// ([`VectorRefusalVoice`]).
    pub fn vector_write_refusal(&self, item: &Item) -> Option<VectorWriteRefusal> {
        for index in &self.vector_indexes {
            let name = index.vector_attribute.attribute_name.as_str();
            let Some(value) = item.get(name) else {
                continue;
            };
            let refuse = |breach| {
                Some(VectorWriteRefusal::Vector(VectorRefusal::new(
                    &index.name,
                    name,
                    breach,
                )))
            };
            // The TYPE of the attribute and of each of its elements before the COUNT of
            // them: a value that is no list of 32-bit floats has no dimensions to compare
            // with the index's, so the caller is told what the parameter has to be before
            // being told how many of them to send.
            let AttributeValue::L(elements) = value else {
                return refuse(VectorBreach::NotAVector);
            };
            for (position, element) in elements.iter().enumerate() {
                if vector_component(element).is_none() {
                    // WHICH element is at fault is reported here and nowhere else, so the
                    // position is part of the parameter named, beside the `AttributeValue`
                    // type the element arrived as.
                    return refuse(VectorBreach::Element {
                        position,
                        actual: attribute_value_type(element),
                    });
                }
            }
            if i64::try_from(elements.len()).unwrap_or(i64::MAX) != index.dimensions {
                return refuse(VectorBreach::Dimensions {
                    expected: index.dimensions,
                    actual: elements.len(),
                });
            }
            // The search schema partitions and filters by the VALUE of each attribute it
            // names, so its type is the one the table declared for that attribute:
            // "Partition key and inline filter attributes defined in the search schema must
            // have data types matching the index schema definition" (the `PutItem$Item`
            // doc's own list of what a vector index requires of a write).
            for element in &index.search_schema {
                let attribute = element.attribute_name.as_str();
                // The `HASH` element is what "partitions the vector index"
                // (`SearchSchemaElementType`), so it is a key attribute of the index: an
                // item that carries this index's vector and a value no key may hold under
                // that name — "Attribute values of type String and Binary must have a
                // length greater than zero if the attribute is used as a key attribute for
                // a table or index" (the `PutItem$Item` doc) — could not be indexed, so
                // the write is refused rather than stored outside the index it was written
                // for. An item that carries NO value for the attribute states no partition
                // of the index and is simply not covered by it
                // ([`VectorIndex::covers`]), which is the same rule a secondary index's
                // key follows, so it is written as it stands.
                let Some(supplied) = item.get(attribute) else {
                    continue;
                };
                if element.search_schema_element_type == SEARCH_SCHEMA_PARTITION_KEY {
                    if let Some(kind) = empty_key_value_kind(supplied) {
                        return Some(VectorWriteRefusal::SearchSchema(
                            empty_index_key_attribute(attribute, kind, &index.name),
                        ));
                    }
                }
                if let Some(declared) = self.declared_type(attribute) {
                    let actual = attribute_value_type(supplied);
                    if declared != actual {
                        return Some(VectorWriteRefusal::SearchSchema(index_key_type_mismatch(
                            attribute, declared, actual, &index.name,
                        )));
                    }
                }
            }
        }
        None
    }
}
