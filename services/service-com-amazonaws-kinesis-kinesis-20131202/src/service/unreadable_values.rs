// SPDX-License-Identifier: CC0-1.0

//! The refusal that comes BEFORE every constraint: a value in the request body that the
//! modelled member it is bound to cannot be read from at all.
//!
//! Such a value never becomes a value, so no bound on it is ever reached: it is a
//! SERIALIZATION fault, not a constraint violation, and the two are different error classes
//! to a caller. A client branching on the error code decides from it whether to fix its
//! serializer or fix a value, so this service answers the first class as the protocol's own
//! [`SERIALIZATION_EXCEPTION`] (HTTP 400) — carrying, where the fault has a sentence, that
//! sentence under the capitalized [`MESSAGE_MEMBER`], the member a protocol-level error of
//! this service states its prose in, which is not the lowercase `message` its MODELLED
//! exceptions declare — while a value that was read and then broke a declared rule stays this
//! service's `ValidationException` ([`super::validation`]).
//!
//! The framework renders BOTH as a constraint refusal (`vendor/smithy-server-runtime/src/
//! pre_dispatch.rs`, where every `ProtocolError::Serde` takes that code and the envelope's
//! member name is the lowercase one), and the vendored tree is read-only from a service
//! crate, so the separation is made here, at the one seam a service has before dispatch
//! ([`super::StatedPerOperation`]) — as the request layers of
//! `services/service-com-amazonaws-xray-awsxray` and
//! `services/service-com-amazonaws-emr-elasticmapreduce` do for their own services.
//!
//! # The two faults, and what each states
//!
//! * a value whose CLASS the member cannot be read from (a number at a string member, text at
//!   an integer member). The sentence states the two facts a caller has to reconcile: WHAT
//!   arrived at the member and what that could not be read into, each as the ENCODING's own
//!   front door words them ([`unreadable_sentence`]) — a JSON body's refusal names the CLASS of
//!   value and the member's modelled type, a CBOR body's the literal the body spells for it,
//!   single-quoted ([`WireValue::stated`]) — or, at an INSTANT member, the runtime CLASS of the
//!   scalar that arrived ([`runtime_class`]) — and the RUNTIME type that member is read into
//!   ([`runtime_target`]). An echo is held to the ceiling one clause of this tree
//!   may quote (`service_common::validation::quoted_echo`), so no caller can size a refusal by
//!   the value it sends. The sentence FRAME and the naming of a target the schema's own name
//!   covers are the tree's shared ones ([`service_common::json_wire_values`], which also says
//!   which class reads into which modelled type), so nothing of the wording is spelled twice;
//! * a value of the right class whose CONTENT is not the encoding the member's wire form is
//!   taken out of — the base64 text a JSON body carries a blob as, and the one such form this
//!   protocol has ([`undecodable_blob`]). There is no class to name on either side of a
//!   sentence about it, so it is reported by its error CODE alone, with no message member in
//!   the body at all ([`Unreadable::Unstated`]).
//!
//! Nothing about the model is written down here: the member a body key names and its
//! modelled target type come off the operation's own input schema, which is the schema the
//! codec reads the body with.
//!
//! # The two representations
//!
//! The body arrives in whichever encoding of `awsJson1_1` the caller asked for
//! ([`super::cbor`]), and what an encoding changes is the wire form of the two members no scalar
//! class carries on both wires — a BLOB, which JSON carries as base64 TEXT and CBOR as a byte
//! string, and an INSTANT, which JSON carries as a bare epoch value and CBOR as a TAGGED item —
//! and the WORDING of the sentence, each door stating what arrived and what it could not become
//! in its own terms ([`unreadable_sentence`]). So the classes are read per encoding
//! ([`submitted_values`]) and those two differences are stated once ([`reads_into`]); everything
//! else — which class reads into which modelled type, the error class, the envelope — is shared.
//!
//! A TAG, which only CBOR has, is read as what it is: a marker on the value under it rather than a
//! value of its own ([`WireValue::read_tagged`]). So the instant-tagged item is the one form an
//! INSTANT member is read from, no tagged item is read into any other member, and a sentence about
//! one states the scalar the tag wraps — by the same two rules every untagged scalar is stated by.
//!
//! # What is left to the codec, deliberately
//!
//! * bytes that are not a body of that encoding at all — there is no value whose class could
//!   be named, so the codec's own refusal stands;
//! * a value nested inside a list, a map or a structure: a member `Schema` in this framework
//!   carries its target's KIND but not its target's own schema, so an element shape is not
//!   reachable from a top-level member. Such a value is refused by the codec;
//! * a form this layer can state no value for — the byte string only CBOR has, and an item it
//!   cannot narrow ([`WireValue::stated`]): the sentence's halves are the rule, so a half this
//!   layer cannot state is never invented.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use aws_smithy_schema::{Schema, ShapeId, ShapeType};
use serde_json::{Number, Value};
use service_common::json_wire_values::{member_by_wire_name, reads_as};
use smithy_server_runtime::{Operation, ServerHttpProtocol};

/// The error code a value the body could not be read from is refused with.
///
/// It is the PROTOCOL's error, not one of this service's modelled shapes: the request never
/// became an input, so no operation ran to answer with an error of its own. It is also the
/// code the framework itself names for a body it cannot process at all
/// (`pre_dispatch.rs`'s catch-all arm), which is the same refusal one unreadable value
/// earns. What it must NOT be is the constraint-refusal code, which is the answer to a value
/// that WAS read.
pub const SERIALIZATION_EXCEPTION: &str = "SerializationException";

/// The body member a protocol-level error of this service carries its sentence in: the
/// capitalized `Message`, which is where a client of this service reads the prose of this
/// error class. A MODELLED exception of this service keeps the lowercase `message` its model
/// declares and is rendered by the framework, untouched by this layer.
pub const MESSAGE_MEMBER: &str = "Message";

/// The HTTP status a body the service could not read is refused with: the caller sent
/// something no operation could be given, so it is a client error.
const SERIALIZATION_EXCEPTION_STATUS: u16 = 400;

/// Which encoding of this service's `awsJson1_1` protocol a body is in — the one thing an
/// encoding changes about reading a value out of it ([`reads_into`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wire {
    /// `application/x-amz-json-1.1`: a blob is base64 text.
    Json,
    /// [`super::cbor::CONTENT_TYPE`]: a blob is a byte string.
    Cbor,
}

impl Wire {
    /// The encoding `req` asked for.
    #[must_use]
    pub fn of(req: &RtRequest) -> Self {
        if super::cbor::is_requested(req) {
            Self::Cbor
        } else {
            Self::Json
        }
    }
}

/// The answer to `req` when a value its body carries cannot be read into the modelled type
/// of the member it is bound to, for the operation `O` it was routed to: `400`
/// [`SERIALIZATION_EXCEPTION`] stating the CLASS of that value and that type, encoded by
/// `protocol` — the protocol of the encoding the request arrived in, so the refusal is
/// readable by the client that sent it. A value refused by its ENCODING rather than by its
/// class is answered by that code alone ([`Unreadable`]).
///
/// `None` is "nothing for THIS layer to refuse", which covers every other outcome
/// deliberately: the body reads cleanly, carries no value this layer can name, or fails for
/// a reason that is not a coercion — all of which the framework and this service's own
/// constraint wording answer, unchanged.
#[must_use]
pub fn refusal_for<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    wire: Wire,
    req: &RtRequest,
) -> Option<RtResponse> {
    let refused = unreadable_value(O::INPUT_SCHEMA, wire, req.body().bytes()?)?;
    serialization_exception(protocol, refused.stated())
}

/// How this layer refuses one value: with the sentence naming what could not be read into
/// what, or with the error code ALONE.
///
/// The second is the answer to a value whose ENCODING the member's wire form could not be
/// taken out of — the one such form this protocol has is the base64 text a JSON body carries a
/// blob as ([`undecodable_blob`]). Nothing about it is a class the sentence could name: the
/// class is the one the member expects, and it is the CONTENT that the encoding could not be
/// read out of, so the refusal states the class of fault and no prose at all.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Unreadable {
    /// The sentence this refusal states.
    Stated(String),
    /// A refusal reported by its code alone, carrying no message member.
    Unstated,
}

impl Unreadable {
    /// The sentence the refusal carries, `None` for one reported by its code alone.
    fn stated(&self) -> Option<&str> {
        match self {
            Self::Stated(message) => Some(message.as_str()),
            Self::Unstated => None,
        }
    }
}

/// The FIRST value in `body` the member it is bound to cannot be read from, as the refusal of
/// it; `None` when every value the body carries for a member of `input_schema` reads into it.
fn unreadable_value(input_schema: &Schema, wire: Wire, body: &[u8]) -> Option<Unreadable> {
    submitted_values(wire, body)?
        .iter()
        // A key naming no member is ignored, exactly as the codec ignores it.
        .filter_map(|(key, value)| Some((member_by_wire_name(input_schema, key)?, value)))
        .find_map(|(member, value)| unreadable(value, member.shape_type(), wire))
}

/// The most top-level members this layer reads out of one body.
///
/// It bounds the entries this layer collects per request by a constant rather than by the
/// request, so no caller can make the walk hold an entry per key of an arbitrarily large body.
/// It is far past the number of members any input shape of this service's model declares (the
/// largest declare fewer than a dozen,
/// `smithy_query(query="operation",operation="CreateChannel")`), so every body a client of a
/// modelled operation sends is walked whole; past it the codec's own refusal stands.
///
/// The CBOR reader honours it as it streams, so it never holds more than that many entries.
/// The JSON reader is handed a value tree the JSON parser already built from the whole body —
/// the same parse the codec itself performs on the same bytes, whose size the framework's own
/// body limit bounds — and the cap applies to what this layer then keeps.
const MAX_WALKED_MEMBERS: usize = 256;

/// The value the body carries for each of its top-level keys, in the body's own order and at
/// most [`MAX_WALKED_MEMBERS`] of them, or `None` when the bytes are not a body of this
/// encoding at all.
fn submitted_values(wire: Wire, body: &[u8]) -> Option<Vec<(String, WireValue)>> {
    match wire {
        Wire::Json => json_values(body),
        Wire::Cbor => cbor_values(body),
    }
}

/// The top-level members of a JSON body, by the classes JSON distinguishes.
fn json_values(body: &[u8]) -> Option<Vec<(String, WireValue)>> {
    let Value::Object(members) = serde_json::from_slice::<Value>(body).ok()? else {
        return None;
    };
    Some(
        members
            .into_iter()
            .take(MAX_WALKED_MEMBERS)
            .map(|(key, held)| (key, WireValue::of_json(held)))
            .collect(),
    )
}

/// The top-level members of a CBOR body, by the classes CBOR distinguishes — which include
/// the byte string a blob is carried as, the one class JSON has no form for.
///
/// The reader is the CBOR implementation the framework's own codec is built on
/// (`aws-smithy-cbor`), so this cannot disagree with that codec about where one item ends
/// and the next begins. A body it cannot read is `None`: the codec's own refusal stands.
fn cbor_values(body: &[u8]) -> Option<Vec<(String, WireValue)>> {
    let mut decoder = ::aws_smithy_cbor::Decoder::new(body);
    // A CBOR map is written either with its length (`{...}` of n entries) or as an
    // indefinite-length map terminated by a break; both are valid, and an encoder picks.
    let declared = decoder.map().ok()?;
    let mut members = Vec::new();
    while members.len() < MAX_WALKED_MEMBERS {
        match declared {
            Some(entries) if members.len() as u64 == entries => break,
            Some(_) => {}
            None => {
                if matches!(decoder.datatype().ok()?, ::aws_smithy_cbor::data::Type::Break) {
                    break;
                }
            }
        }
        let key = decoder.string().ok()?;
        members.push((key, WireValue::read_cbor(&mut decoder, body)?));
    }
    Some(members)
}

/// One value a request body carries, as the CLASSES a representation of this protocol
/// distinguishes on the wire.
#[derive(Debug, Clone, PartialEq)]
enum WireValue {
    /// A text string.
    Text(String),
    /// A number, as the text the body spells it with.
    Number(Number),
    /// A boolean.
    Flag(bool),
    /// A byte string — the form CBOR carries a blob in, and one JSON has no form for.
    Bytes,
    /// An array.
    List,
    /// A map or object.
    Map,
    /// An explicit null, which is ABSENCE rather than a type error: an absent member the
    /// model requires is the constraint layer's refusal.
    Absent,
    /// A TAGGED item: a value carrying one of CBOR's semantic tags (RFC 8949 section 3.4).
    /// `instant` is whether this encoding's reader reads it as the epoch-tagged item an INSTANT
    /// is carried in; `wrapped` is the class of the item the tag marks, which is the value the
    /// caller sent, or `None` where this layer classified it no further.
    Tagged {
        instant: bool,
        wrapped: Option<Box<WireValue>>,
    },
    /// A form this layer does not classify, which it therefore refuses nothing for.
    Unclassified,
}

impl WireValue {
    /// One JSON value by its class. JSON has no byte string: a blob is base64 text there.
    fn of_json(value: Value) -> Self {
        match value {
            Value::Null => Self::Absent,
            Value::Bool(flag) => Self::Flag(flag),
            Value::Number(number) => Self::Number(number),
            Value::String(text) => Self::Text(text),
            Value::Array(_) => Self::List,
            Value::Object(_) => Self::Map,
        }
    }

    /// The next CBOR item's class, consuming the item; `None` when it cannot be read at all.
    ///
    /// `body` is the bytes the decoder reads, so a TAGGED item can be classified by the item it
    /// wraps ([`Self::read_tagged`]) without disturbing the walk over the rest of the body.
    fn read_cbor(decoder: &mut ::aws_smithy_cbor::Decoder<'_>, body: &[u8]) -> Option<Self> {
        Self::read_item(decoder, body, 0)
    }

    /// The next CBOR item's class, `depth` nested tags in.
    fn read_item(
        decoder: &mut ::aws_smithy_cbor::Decoder<'_>,
        body: &[u8],
        depth: usize,
    ) -> Option<Self> {
        use ::aws_smithy_cbor::data::Type;
        let value = match decoder.datatype().ok()? {
            Type::String | Type::StringIndef => Self::Text(decoder.string().ok()?),
            Type::Bool => Self::Flag(decoder.boolean().ok()?),
            Type::U8 | Type::U16 | Type::U32 | Type::U64 | Type::I8 | Type::I16 | Type::I32
            | Type::I64 | Type::Int => match decoder.long() {
                Ok(whole) => Self::Number(Number::from(whole)),
                // A whole number past the widest signed form this reader has. The read itself
                // consumed the item, so the walk over the rest of the body continues and
                // nothing is refused for it (pinned by the row for it in the tests below,
                // which reads a member AFTER such a value).
                Err(_) => Self::Unclassified,
            },
            Type::F16 | Type::F32 | Type::F64 => Number::from_f64(decoder.double().ok()?)
                .map_or(Self::Unclassified, Self::Number),
            Type::Null => {
                decoder.null().ok()?;
                Self::Absent
            }
            Type::Bytes | Type::BytesIndef => {
                decoder.skip().ok()?;
                Self::Bytes
            }
            Type::Array | Type::ArrayIndef => {
                decoder.skip().ok()?;
                Self::List
            }
            Type::Map | Type::MapIndef => {
                decoder.skip().ok()?;
                Self::Map
            }
            // A tagged item — the form CBOR carries an INSTANT in, and the form a semantic tag
            // puts on any other value — is classified by the item it wraps and by whether this
            // encoding's own reader reads it as an instant ([`Self::read_tagged`]).
            Type::Tag => Self::read_tagged(decoder, body, depth)?,
            // Anything else: the item is consumed so the walk over the rest of the body
            // continues, and nothing is refused for it.
            _ => {
                decoder.skip().ok()?;
                Self::Unclassified
            }
        };
        Some(value)
    }

    /// The class of the TAGGED item the decoder is positioned at, consuming it.
    ///
    /// Two facts are read, both from the same reader the framework's own codec uses, so this
    /// cannot disagree with that codec about what a tagged item is: whether the item is the
    /// epoch-tagged one this encoding carries an INSTANT in (RFC 8949 section 3.4.2), which is
    /// what that reader answers for it; and the class of the item the tag WRAPS, read from a
    /// second reader over the same bytes so the walk's own position is untouched. The wrapped
    /// class is what a sentence about such a value states, because the value a caller sent is
    /// the scalar under the tag.
    fn read_tagged(
        decoder: &mut ::aws_smithy_cbor::Decoder<'_>,
        body: &[u8],
        depth: usize,
    ) -> Option<Self> {
        let head = decoder.position();
        let wrapped = (depth < MAX_TAG_DEPTH)
            .then(|| wrapped_item(body, head))
            .flatten()
            .and_then(|wrapped| {
                let mut reader = ::aws_smithy_cbor::Decoder::new(wrapped);
                Self::read_item(&mut reader, wrapped, depth + 1)
            });
        // The reader answers whether this is an instant by reading it as one. A read it rejects
        // may have passed part of the item, so the position is put back to the item's own head
        // and the whole item stepped over from there; a read it accepts has consumed it already.
        let instant = decoder.timestamp().is_ok();
        if !instant {
            decoder.set_position(head);
            decoder.skip().ok()?;
        }
        Some(Self::Tagged {
            instant,
            wrapped: wrapped.map(Box::new),
        })
    }

    /// The same value as the JSON class it corresponds to, so the question "does this class
    /// read into that modelled type" is answered by the tree's shared rule. The two classes
    /// JSON has no form for ([`Self::Bytes`], [`Self::Unclassified`]) are answered before
    /// this is reached ([`reads_into`]).
    fn as_json(&self) -> Value {
        match self {
            Self::Text(text) => Value::String(text.clone()),
            Self::Number(number) => Value::Number(number.clone()),
            Self::Flag(flag) => Value::Bool(*flag),
            // The rule reads the CLASS of the value, never its contents, so an empty
            // collection stands for every collection.
            Self::List => Value::Array(Vec::new()),
            Self::Map => Value::Object(serde_json::Map::new()),
            Self::Absent | Self::Bytes | Self::Unclassified | Self::Tagged { .. } => Value::Null,
        }
    }

    /// The half of the sentence that states WHAT arrived at the member; `None` for a form this
    /// layer can state nothing for — the byte string only CBOR carries, and a form it does not
    /// classify — for which it states no sentence at all.
    ///
    /// A SCALAR is stated as the literal the body spells for it, single-quoted: the text
    /// itself, the number as the body writes it, the flag's own word. That is the half a
    /// caller needs, because it names WHICH of the values it sent was rejected, and it is the
    /// half this front door is recorded stating. The echo goes through the one ceiling this
    /// tree quotes a request value up to ([`quoted_literal`]), so a long value cannot make the
    /// refusal as large as itself.
    ///
    /// An aggregate spells no single literal — and copying a whole list or object back would
    /// size the refusal by the request — so it is stated by its CLASS, the tree's shared
    /// vocabulary for the form that arrived
    /// (`service_common::json_wire_values::json_value_class`).
    fn stated(&self) -> Option<String> {
        match self {
            Self::Text(text) => Some(quoted_literal(text)),
            Self::Number(number) => Some(quoted_literal(&number.to_string())),
            Self::Flag(flag) => Some(quoted_literal(&flag.to_string())),
            Self::List | Self::Map => Some(
                ::service_common::json_wire_values::json_value_class(&self.as_json()).to_string(),
            ),
            // A tagged item states the value the tag WRAPS: that scalar is what the caller
            // sent, and the tag is the marker on it rather than a value of its own.
            Self::Tagged { wrapped, .. } => wrapped.as_ref().and_then(|held| held.stated()),
            Self::Bytes | Self::Absent | Self::Unclassified => None,
        }
    }
}

/// How many nested tags this layer reads through before it classifies no further: a tagged item
/// may wrap another tagged item, and how deeply a body nests them is the caller's choice, so a
/// fixed few are read and a deeper one is left unclassified — which refuses nothing for it.
const MAX_TAG_DEPTH: usize = 4;

/// The bytes of the item the tag at `head` in `body` wraps: the body from just past the tag's
/// own head, whose length is the one CBOR gives that head (RFC 8949 section 3, major type 6).
/// `None` when `head` is not a tag head or the body ends inside it.
///
/// Only that OFFSET is computed here. Every item, the tag's own argument included, is decoded by
/// the reader the framework's codec is built on, which exposes no accessor for where a tag's
/// content begins — so the one fact this layer needs that the reader does not answer is the
/// length of the head, which CBOR fixes at one, two, three, five or nine bytes. It is read with
/// bounds-checked accessors alone, so no body can make it reach past itself.
fn wrapped_item(body: &[u8], head: usize) -> Option<&[u8]> {
    let argument = match body.get(head)? {
        // The tag number is in the head byte itself.
        0xc0..=0xd7 => 0,
        // It follows the head byte, in that many bytes.
        0xd8 => 1,
        0xd9 => 2,
        0xda => 4,
        0xdb => 8,
        _ => return None,
    };
    body.get(head.checked_add(1 + argument)?..)
}

/// One literal as the sentence quotes it: the text the body spells for the member, in single
/// quotes and held to the ceiling one clause of this tree may carry
/// (`service_common::validation::quoted_echo`) — the same ceiling every other refusal of this
/// tree quotes a submitted value under, so no caller can size a message by the value it sends.
fn quoted_literal(literal: &str) -> String {
    format!("'{}'", ::service_common::validation::quoted_echo(literal))
}

/// How this front door NAMES what a member could not be read into when the body arrived as
/// CBOR: the RUNTIME type it reads that modelled type into, with the article that goes in front
/// of it. `None` for a family whose runtime type the protocol's schema already names, which the
/// tree's shared wording states (`service_common::json_wire_values::coercion_message`).
///
/// RECORDED, per family: the CBOR door states a blob member as the byte buffer its bytes are
/// read into and a string member as the character sequence its text is read into, neither of
/// which is the name the schema gives that family — so those two are written here, with their
/// article, and every other family keeps the schema's own name rather than being given one no
/// recording shows. An enumerated type is a string member here (codegen types it as one), so it
/// is stated the way a string member is. A JSON body names the modelled type by the schema's
/// own name throughout ([`unreadable_sentence`]).
fn runtime_target(target: ShapeType) -> Option<&'static str> {
    match target {
        ShapeType::Blob => Some("a ByteBuffer"),
        ShapeType::String => Some("a CharSequence"),
        _ => None,
    }
}

/// How this front door NAMES the value that arrived at an INSTANT member it could not be read
/// into: the runtime CLASS the encoding's reader hands that scalar to the conversion as, written
/// `class <name>`. `None` for a form whose runtime class this layer states nothing for, for
/// which it states no sentence at all ([`unreadable_sentence`]).
///
/// RECORDED, per target family: the conversion to an instant is the one this front door is
/// recorded naming the CLASS of the submitted value for, where a blob or a string member is
/// recorded naming the value itself ([`WireValue::stated`]) — so the class names are written
/// here and nothing else changes about the sentence. The names are the boxed runtime types a
/// scalar of each wire class arrives as: a whole number and a fractional one are the two numeric
/// boxes, text is the character one, and a flag the boolean one. An aggregate and a byte string
/// name none, so the refusal of one at an instant member is left to the codec, exactly as a form
/// this layer can state no value for is ([`WireValue::stated`]).
fn runtime_class(value: &WireValue) -> Option<&'static str> {
    Some(match value {
        WireValue::Number(number) if number.as_f64().is_some_and(|held| held.fract() != 0.0) => {
            "class java.lang.Double"
        }
        WireValue::Number(_) => "class java.lang.Long",
        WireValue::Text(_) => "class java.lang.String",
        WireValue::Flag(_) => "class java.lang.Boolean",
        // The scalar a tag marks is the value that arrived, so it is that scalar's class that
        // is named — the tag says what the value was MEANT as, not what it is.
        WireValue::Tagged { wrapped, .. } => {
            return wrapped.as_deref().and_then(runtime_class);
        }
        WireValue::Bytes | WireValue::List | WireValue::Map => return None,
        WireValue::Absent | WireValue::Unclassified => return None,
    })
}

/// Whether `value`'s wire class can be READ into a member the model types as `target`.
///
/// Every class but two is the tree's shared rule
/// ([`service_common::json_wire_values::reads_as`]): a number reads into a numeric shape, a
/// string into a string-shaped one, an array into a list, an object into a map, a structure
/// or a union, anything into a document, and a null is absence rather than a type error.
///
/// The two differences are the members whose wire form the two encodings do not share, and both
/// are the ENCODING's rather than the model's:
///
/// * a BLOB. JSON carries one as base64 text, so text reads into one there; CBOR carries it as a
///   byte string, so a byte string reads into one and text does not.
/// * an INSTANT. JSON carries one as the bare epoch value a `@timestampFormat` names, so a
///   number — or the text of a date and time — reads into one there; CBOR carries an instant as
///   a TAGGED item (RFC 8949 section 3.4), so no untagged scalar reads into a timestamp member
///   over that wire, whatever epoch value or date text it spells.
///
/// A TAGGED item is the mirror of that second difference: it reads into a timestamp member when
/// this encoding's reader reads it as an instant, and into no other member, because a tag is a
/// marker this protocol puts on an instant alone — except where the modelled type is one CBOR
/// itself carries as a tagged item (an arbitrary-precision number, RFC 8949 section 3.4.3) or a
/// `document`, which takes any form. A class this layer does not classify, and a null, read into
/// anything: a null is absence at every member on either wire, and refusing on a form this layer
/// cannot name would be refusing on nothing it can state.
fn reads_into(value: &WireValue, target: ShapeType, wire: Wire) -> bool {
    match value {
        WireValue::Unclassified => true,
        WireValue::Absent => true,
        WireValue::Tagged { instant, .. } => match target {
            ShapeType::Timestamp => *instant,
            ShapeType::BigInteger | ShapeType::BigDecimal | ShapeType::Document => true,
            _ => false,
        },
        WireValue::Bytes => matches!(target, ShapeType::Blob | ShapeType::Document),
        WireValue::Text(_) if wire == Wire::Cbor && matches!(target, ShapeType::Blob) => false,
        _ if wire == Wire::Cbor && matches!(target, ShapeType::Timestamp) => false,
        other => reads_as(target, &other.as_json()),
    }
}

/// How this layer refuses the value at a member the model types as `target`, or `None` when
/// there is nothing here to refuse: the value reads into the member, or it does not and this
/// layer can name neither half of a sentence about it, which leaves the codec's own refusal
/// standing.
///
/// The two faults are asked in the order a reader meets them. A value whose CLASS the member
/// cannot be read from never reaches the member's own form, so it is refused by class; a value
/// of the right class whose CONTENT is not the encoding the member's wire form is taken out of
/// is refused by code alone ([`Unreadable::Unstated`]).
fn unreadable(value: &WireValue, target: ShapeType, wire: Wire) -> Option<Unreadable> {
    if !reads_into(value, target, wire) {
        return Some(Unreadable::Stated(unreadable_sentence(
            value, target, wire,
        )?));
    }
    undecodable_blob(value, target, wire).then_some(Unreadable::Unstated)
}

/// Whether `value` is the base64 text a JSON body carries a blob as and the bytes it spells
/// cannot be decoded out of it.
///
/// A blob IS base64 text in a JSON body, so the CLASS of such a value reads into the member;
/// what a body that spells it with characters no base64 alphabet has carries is no blob at
/// all, and the decode is where that is found. It is asked with the decoder the framework's
/// own codec reads a blob with, so this layer and that codec cannot disagree about which text
/// is a blob. CBOR carries a blob as a byte string instead, where there is no text to decode
/// and a text at a blob member is already refused by its class.
fn undecodable_blob(value: &WireValue, target: ShapeType, wire: Wire) -> bool {
    match (wire, target, value) {
        (Wire::Json, ShapeType::Blob, WireValue::Text(text)) => {
            ::aws_smithy_types::base64::decode(text).is_err()
        }
        _ => false,
    }
}

/// The sentence a value that could not be read states — WHAT the request carried at the
/// member and what it could not be converted to — or `None` for a form this layer can state no
/// value for ([`WireValue::stated`]).
///
/// RECORDED, per ENCODING: the two encodings of this protocol are read by different front
/// doors, and each words this refusal its own way.
///
/// * JSON states the CLASS of value that arrived — the tree's shared vocabulary
///   (`service_common::json_wire_values::json_value_class`), which names no value at all — and
///   the member's modelled type as the schema names it
///   (`service_common::json_wire_values::coercion_message`): a number at a string member is
///   `NUMBER_VALUE can not be converted to a String`.
/// * CBOR states the literal the body spells at that member, quoted, and the RUNTIME type the
///   member's modelled type is read into ([`runtime_target`]): the same value is
///   `'12' can not be converted to a CharSequence` there. The one exception is an INSTANT
///   member, where that door states the runtime CLASS of the scalar that arrived rather than
///   the scalar ([`runtime_class`]): a whole number at one is
///   `class java.lang.Long can not be converted to a Timestamp`.
///
/// Either way both halves are built from the REQUEST and the MODEL, so a recorded instance of
/// the sentence (one value at one member) is one row of the rule rather than the rule. The
/// sentence FRAME is the tree's shared one
/// (`service_common::json_wire_values::unreadable_message`), and a target the CBOR door names
/// no runtime type of its own for is named by the schema's own name through the same shared
/// wording.
fn unreadable_sentence(value: &WireValue, target: ShapeType, wire: Wire) -> Option<String> {
    match wire {
        Wire::Json => {
            if matches!(
                value,
                WireValue::Bytes
                    | WireValue::Absent
                    | WireValue::Unclassified
                    | WireValue::Tagged { .. }
            ) {
                return None;
            }
            Some(::service_common::json_wire_values::coercion_message(
                ::service_common::json_wire_values::json_value_class(&value.as_json()),
                target,
            ))
        }
        Wire::Cbor => {
            let stated = match target {
                ShapeType::Timestamp => runtime_class(value)?.to_string(),
                _ => value.stated()?,
            };
            Some(match runtime_target(target) {
                Some(named) => {
                    ::service_common::json_wire_values::unreadable_message(&stated, named)
                }
                None => ::service_common::json_wire_values::coercion_message(&stated, target),
            })
        }
    }
}

/// The wire answer: `400` [`SERIALIZATION_EXCEPTION`] carrying `message` under
/// [`MESSAGE_MEMBER`] when there is one to carry and NO member at all when there is not,
/// encoded by `protocol` — the protocol of the encoding the request arrived in, which also
/// writes the `__type` discriminator and the media type of that encoding. `None` when the body
/// cannot be encoded at all, which leaves the framework's own rendering to answer.
fn serialization_exception(
    protocol: &dyn ServerHttpProtocol,
    message: Option<&str>,
) -> Option<RtResponse> {
    protocol
        .serialize_error(
            &SerializationException {
                message: message.map(str::to_string),
            },
            &SERIALIZATION_EXCEPTION_SCHEMA,
            SERIALIZATION_EXCEPTION,
            SERIALIZATION_EXCEPTION_STATUS,
        )
        .ok()
}

/// The `Message` member of the synthetic [`SERIALIZATION_EXCEPTION`] shape.
static SERIALIZATION_EXCEPTION_MESSAGE: Schema = Schema::new_member(
    ShapeId::from_static(
        "smithy.framework#SerializationException$Message",
        "smithy.framework",
        "Message",
    ),
    ShapeType::String,
    MESSAGE_MEMBER,
    0,
);

/// The synthetic shape of a protocol-level serialization refusal: no model declares it and
/// no operation lists it, because it is the PROTOCOL's own error rather than one of the
/// service's.
static SERIALIZATION_EXCEPTION_SCHEMA: Schema = Schema::new_struct(
    ShapeId::from_static(
        "smithy.framework#SerializationException",
        "smithy.framework",
        "SerializationException",
    ),
    ShapeType::Structure,
    &[&SERIALIZATION_EXCEPTION_MESSAGE],
);

/// The payload of a serialization refusal: what the request could not be read as, and nothing
/// at all for a refusal reported by its code alone ([`Unreadable::Unstated`]).
#[derive(Debug, Clone)]
struct SerializationException {
    message: Option<String>,
}

impl SerializableStruct for SerializationException {
    fn serialize_members(&self, serializer: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        match self.message.as_deref() {
            Some(message) => serializer.write_string(&SERIALIZATION_EXCEPTION_MESSAGE, message),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A member of a test input shape, typed as `shape_type`.
    const fn member(name: &'static str, shape_type: ShapeType, index: usize) -> Schema {
        Schema::new_member(
            ShapeId::from_static("com.test#Input$member", "com.test", "Input"),
            shape_type,
            name,
            index,
        )
    }

    static STREAM_NAME: Schema = member("StreamName", ShapeType::String, 0);
    static DATA: Schema = member("Data", ShapeType::Blob, 1);
    static LIMIT: Schema = member("Limit", ShapeType::Integer, 2);
    static RECORDS: Schema = member("Records", ShapeType::List, 3);
    static TIMESTAMP: Schema = member("Timestamp", ShapeType::Timestamp, 4);
    static INPUT_SCHEMA: Schema = Schema::new_struct(
        ShapeId::from_static("com.test#Input", "com.test", "Input"),
        ShapeType::Structure,
        &[&STREAM_NAME, &DATA, &LIMIT, &RECORDS, &TIMESTAMP],
    );

    /// RULE: a blob member is read from the form its ENCODING carries a blob in — base64
    /// text in JSON, a byte string in CBOR — and from nothing else; every other class reads
    /// into the same targets in both encodings.
    #[test]
    fn a_blob_is_read_from_the_form_its_encoding_carries_it_in() {
        // (case, the value, the modelled target, the encoding, whether it reads)
        let rows: &[(&str, WireValue, ShapeType, Wire, bool)] = &[
            ("base64 text into a JSON blob", WireValue::Text("YQ==".into()), ShapeType::Blob, Wire::Json, true),
            ("text into a CBOR blob", WireValue::Text("notbytes".into()), ShapeType::Blob, Wire::Cbor, false),
            ("a byte string into a CBOR blob", WireValue::Bytes, ShapeType::Blob, Wire::Cbor, true),
            ("a byte string into a string member", WireValue::Bytes, ShapeType::String, Wire::Cbor, false),
            ("a byte string into a document", WireValue::Bytes, ShapeType::Document, Wire::Cbor, true),
            ("text into a string member", WireValue::Text("orders".into()), ShapeType::String, Wire::Cbor, true),
            ("a number into a string member", WireValue::Number(Number::from(12)), ShapeType::String, Wire::Cbor, false),
            ("a number into a string member, in JSON", WireValue::Number(Number::from(12)), ShapeType::String, Wire::Json, false),
            ("a number into an integer member", WireValue::Number(Number::from(12)), ShapeType::Integer, Wire::Cbor, true),
            ("a number past an integer's width", WireValue::Number(Number::from(i64::from(i32::MAX) + 1)), ShapeType::Integer, Wire::Json, false),
            ("a flag into a boolean member", WireValue::Flag(true), ShapeType::Boolean, Wire::Json, true),
            ("a flag into a string member", WireValue::Flag(true), ShapeType::String, Wire::Json, false),
            ("an array into a list member", WireValue::List, ShapeType::List, Wire::Cbor, true),
            ("an array into a string member", WireValue::List, ShapeType::String, Wire::Cbor, false),
            ("a map into a structure member", WireValue::Map, ShapeType::Structure, Wire::Cbor, true),
            ("a null into any member", WireValue::Absent, ShapeType::Integer, Wire::Cbor, true),
            ("a form this layer does not classify", WireValue::Unclassified, ShapeType::String, Wire::Cbor, true),
            // An instant is a TAGGED item over CBOR, which is the form this layer does not
            // classify, so no untagged scalar reads into a timestamp member there.
            ("a tagged item into a CBOR timestamp", WireValue::Unclassified, ShapeType::Timestamp, Wire::Cbor, true),
            ("a whole number into a CBOR timestamp", WireValue::Number(Number::from(1_797_481_958_i64)), ShapeType::Timestamp, Wire::Cbor, false),
            ("a fraction into a CBOR timestamp", WireValue::Number(Number::from_f64(1.5).expect("a fraction")), ShapeType::Timestamp, Wire::Cbor, false),
            ("text into a CBOR timestamp", WireValue::Text("2026-12-17T04:43:47Z".into()), ShapeType::Timestamp, Wire::Cbor, false),
            ("a flag into a CBOR timestamp", WireValue::Flag(true), ShapeType::Timestamp, Wire::Cbor, false),
            ("an array into a CBOR timestamp", WireValue::List, ShapeType::Timestamp, Wire::Cbor, false),
            ("a null into a CBOR timestamp", WireValue::Absent, ShapeType::Timestamp, Wire::Cbor, true),
            // A JSON body carries an instant as the bare epoch value its format names, so the
            // same scalars read there.
            ("an epoch into a JSON timestamp", WireValue::Number(Number::from(1_797_481_958_i64)), ShapeType::Timestamp, Wire::Json, true),
            ("text into a JSON timestamp", WireValue::Text("2026-12-17T04:43:47Z".into()), ShapeType::Timestamp, Wire::Json, true),
        ];
        for (case, value, target, wire, expected) in rows.iter().cloned() {
            let actual = reads_into(&value, target, wire);
            assert_eq!(
                actual, expected,
                "case {case:?} ({value:?} into {target:?} over {wire:?}): expected \
                 reads_into == {expected}, got {actual}"
            );
        }
    }

    /// RULE: the sentence is the one the ENCODING's own front door words. Over CBOR it states
    /// the literal the body spells at the member, single-quoted, and the runtime type that
    /// literal could not be converted to — the schema's own name for a family whose runtime type
    /// it names, the runtime name for the two it does not. Over JSON it states the CLASS of
    /// value that arrived and the member's modelled type as the schema names it. A form this
    /// layer can state no value for yields no sentence at all.
    ///
    /// The rows span what the rule generalises over: the ENCODING, the class the body carried
    /// (text, number, flag, array, object), the literal itself — two DIFFERENT values of one
    /// class at one member, whose CBOR sentences differ because the value is part of them and
    /// whose JSON sentences do not — and the modelled kind of the member, including both
    /// families the CBOR door names a runtime type of its own for.
    #[test]
    fn the_sentence_states_what_the_encoding_states() {
        // (case, the value, the modelled target, the encoding, the sentence)
        let rows: &[(&str, WireValue, ShapeType, Wire, Option<&str>)] = &[
            (
                "text at a blob member",
                WireValue::Text("notbytes".into()),
                ShapeType::Blob,
                Wire::Cbor,
                Some("'notbytes' can not be converted to a ByteBuffer"),
            ),
            (
                "other text at a blob member",
                WireValue::Text("also not bytes".into()),
                ShapeType::Blob,
                Wire::Cbor,
                Some("'also not bytes' can not be converted to a ByteBuffer"),
            ),
            (
                "a number at a blob member",
                WireValue::Number(Number::from(5)),
                ShapeType::Blob,
                Wire::Cbor,
                Some("'5' can not be converted to a ByteBuffer"),
            ),
            (
                "a number at a string member",
                WireValue::Number(Number::from(12)),
                ShapeType::String,
                Wire::Cbor,
                Some("'12' can not be converted to a CharSequence"),
            ),
            (
                // Another number at the same member: another sentence over CBOR, because the
                // value the request carried is the first half of it.
                "a different number at a string member",
                WireValue::Number(Number::from(-7)),
                ShapeType::String,
                Wire::Cbor,
                Some("'-7' can not be converted to a CharSequence"),
            ),
            (
                // The same two values over JSON: one sentence, because that door states the
                // CLASS and no value at all.
                "a number at a string member, over JSON",
                WireValue::Number(Number::from(12)),
                ShapeType::String,
                Wire::Json,
                Some("NUMBER_VALUE can not be converted to a String"),
            ),
            (
                "a different number at a string member, over JSON",
                WireValue::Number(Number::from(-7)),
                ShapeType::String,
                Wire::Json,
                Some("NUMBER_VALUE can not be converted to a String"),
            ),
            (
                "a flag at a string member",
                WireValue::Flag(true),
                ShapeType::String,
                Wire::Cbor,
                Some("'true' can not be converted to a CharSequence"),
            ),
            (
                "the other flag at a string member",
                WireValue::Flag(false),
                ShapeType::String,
                Wire::Cbor,
                Some("'false' can not be converted to a CharSequence"),
            ),
            (
                "a flag at a string member, over JSON",
                WireValue::Flag(true),
                ShapeType::String,
                Wire::Json,
                Some("BOOLEAN_VALUE can not be converted to a String"),
            ),
            (
                "text at an integer member",
                WireValue::Text("lots".into()),
                ShapeType::Integer,
                Wire::Cbor,
                Some("'lots' can not be converted to an Integer"),
            ),
            (
                "text at an integer member, over JSON",
                WireValue::Text("lots".into()),
                ShapeType::Integer,
                Wire::Json,
                Some("STRING_VALUE can not be converted to an Integer"),
            ),
            (
                // An instant member is the one the CBOR door states the runtime CLASS of the
                // scalar for rather than the scalar itself.
                "a whole number at a timestamp member",
                WireValue::Number(Number::from(1_797_481_958_i64)),
                ShapeType::Timestamp,
                Wire::Cbor,
                Some("class java.lang.Long can not be converted to a Timestamp"),
            ),
            (
                // Another whole number at the same member: ONE sentence, because the class and
                // not the value is in it.
                "a different whole number at a timestamp member",
                WireValue::Number(Number::from(-7)),
                ShapeType::Timestamp,
                Wire::Cbor,
                Some("class java.lang.Long can not be converted to a Timestamp"),
            ),
            (
                "a fraction at a timestamp member",
                WireValue::Number(Number::from_f64(1.5).expect("a fraction")),
                ShapeType::Timestamp,
                Wire::Cbor,
                Some("class java.lang.Double can not be converted to a Timestamp"),
            ),
            (
                "a flag at a timestamp member",
                WireValue::Flag(true),
                ShapeType::Timestamp,
                Wire::Cbor,
                Some("class java.lang.Boolean can not be converted to a Timestamp"),
            ),
            (
                "an array at a timestamp member, whose runtime class this door states none for",
                WireValue::List,
                ShapeType::Timestamp,
                Wire::Cbor,
                None,
            ),
            (
                "text at a timestamp member",
                WireValue::Text("half past four".into()),
                ShapeType::Timestamp,
                Wire::Cbor,
                Some("class java.lang.String can not be converted to a Timestamp"),
            ),
            (
                "text at a list member",
                WireValue::Text("one".into()),
                ShapeType::List,
                Wire::Cbor,
                Some("'one' can not be converted to a List"),
            ),
            (
                // An aggregate spells no single literal, so the form that arrived is stated by
                // its class on either door.
                "an array at a string member",
                WireValue::List,
                ShapeType::String,
                Wire::Cbor,
                Some("ARRAY_VALUE can not be converted to a CharSequence"),
            ),
            (
                "an object at a string member",
                WireValue::Map,
                ShapeType::String,
                Wire::Cbor,
                Some("OBJECT_VALUE can not be converted to a CharSequence"),
            ),
            (
                "an array at a string member, over JSON",
                WireValue::List,
                ShapeType::String,
                Wire::Json,
                Some("ARRAY_VALUE can not be converted to a String"),
            ),
            (
                "an object at a string member, over JSON",
                WireValue::Map,
                ShapeType::String,
                Wire::Json,
                Some("OBJECT_VALUE can not be converted to a String"),
            ),
            (
                "text at a structure member",
                WireValue::Text("one".into()),
                ShapeType::Structure,
                Wire::Cbor,
                Some("'one' can not be converted to a Structure"),
            ),
            ("a byte string, which states no value", WireValue::Bytes, ShapeType::String, Wire::Cbor, None),
            (
                "a form this layer does not classify",
                WireValue::Unclassified,
                ShapeType::String,
                Wire::Cbor,
                None,
            ),
        ];
        for (case, value, target, wire, expected) in rows.iter().cloned() {
            let actual = unreadable_sentence(&value, target, wire);
            assert_eq!(
                actual.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// The echo the CBOR door quotes is held to the ceiling one clause of this tree may quote,
    /// so no caller can size a refusal by the value it sends: an oversized value is quoted as a
    /// prefix of itself with the submitted byte count named, and nothing longer reaches the
    /// sentence. (The JSON door quotes no value at all.)
    #[test]
    fn an_oversized_value_is_quoted_up_to_the_ceiling() {
        let submitted = "x".repeat(64 * 1024);
        let stated = unreadable_sentence(
            &WireValue::Text(submitted.clone()),
            ShapeType::Integer,
            Wire::Cbor,
        )
        .expect("text states a value");
        assert_eq!(
            stated,
            format!(
                "'{}' can not be converted to an Integer",
                ::service_common::validation::quoted_echo(&submitted)
            ),
            "case an oversized value: expected the echo held to the tree's ceiling, got \
             {stated:?}"
        );
        assert!(
            stated.len() < submitted.len(),
            "case an oversized value: expected a sentence shorter than the value, got {} bytes",
            stated.len()
        );
    }

    /// RULE: a JSON body's blob member carries the blob as base64 text, so text there whose
    /// content no base64 alphabet spells is refused — by the error code ALONE, with no
    /// sentence — while the same text at a CBOR blob member is the wrong class there and is
    /// refused with the sentence stating it, and decodable text at either is no refusal at all.
    #[test]
    fn a_json_blob_that_does_not_decode_is_refused_without_a_sentence() {
        // (case, the value, the encoding, how this layer refuses it)
        let rows: &[(&str, WireValue, Wire, Option<Unreadable>)] = &[
            (
                "base64 text at a JSON blob member",
                WireValue::Text("bm90".into()),
                Wire::Json,
                None,
            ),
            (
                "padded base64 text at a JSON blob member",
                WireValue::Text("YQ==".into()),
                Wire::Json,
                None,
            ),
            (
                "the empty blob, which is the empty text",
                WireValue::Text(String::new()),
                Wire::Json,
                None,
            ),
            (
                "text outside the base64 alphabet",
                WireValue::Text("not base64!".into()),
                Wire::Json,
                Some(Unreadable::Unstated),
            ),
            (
                "text whose length no base64 encoding has",
                WireValue::Text("abcde".into()),
                Wire::Json,
                Some(Unreadable::Unstated),
            ),
            (
                // CBOR carries a blob as a byte string, so text there is the wrong CLASS and
                // is refused with the sentence stating it rather than by code alone.
                "text at a CBOR blob member",
                WireValue::Text("not base64!".into()),
                Wire::Cbor,
                Some(Unreadable::Stated(
                    "'not base64!' can not be converted to a ByteBuffer".to_string(),
                )),
            ),
            (
                "a byte string at a CBOR blob member",
                WireValue::Bytes,
                Wire::Cbor,
                None,
            ),
        ];
        for (case, value, wire, expected) in rows.iter().cloned() {
            let actual = unreadable(&value, ShapeType::Blob, wire);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE over a whole body: the FIRST value the body carries for a member of the input
    /// shape that the member cannot be read from is the one refused, keys naming no member
    /// are ignored, and a body every member reads from is refused nothing.
    #[test]
    fn the_first_unreadable_value_of_a_json_body_is_the_one_refused() {
        // (case, the body, how the refusal is stated)
        let rows: &[(&str, &str, Option<&str>)] = &[
            ("a body that reads", r#"{"StreamName":"orders","Limit":2}"#, None),
            (
                "a number at a string member",
                r#"{"StreamName":12}"#,
                Some("NUMBER_VALUE can not be converted to a String"),
            ),
            (
                "a key naming no member",
                r#"{"Nonesuch":12,"StreamName":"orders"}"#,
                None,
            ),
            (
                "text at an integer member",
                r#"{"StreamName":"orders","Limit":"two"}"#,
                Some("STRING_VALUE can not be converted to an Integer"),
            ),
            // base64 text IS how JSON carries a blob, so this reads.
            ("base64 text at a blob member", r#"{"Data":"bm90"}"#, None),
            ("an array at a list member", r#"{"Records":[]}"#, None),
            // A JSON body carries an instant as the bare epoch value its format names, so both
            // forms read there.
            ("an epoch at a timestamp member", r#"{"Timestamp":1797481958}"#, None),
            (
                "the text of a date and time at a timestamp member",
                r#"{"Timestamp":"2026-12-17T04:43:47Z"}"#,
                None,
            ),
            ("a body that is not an object", r#"["orders"]"#, None),
            ("bytes that are not JSON at all", "not json", None),
        ];
        for &(case, body, expected) in rows {
            let actual = unreadable_value(&INPUT_SCHEMA, Wire::Json, body.as_bytes());
            assert_eq!(
                actual.as_ref().and_then(Unreadable::stated),
                expected,
                "case {case:?} ({body}): expected {expected:?}, got {actual:?}"
            );
        }

        // The one fault of a JSON body reported by its code alone: text at a blob member whose
        // content no base64 alphabet spells. It is refused, and it states nothing.
        for body in [r#"{"Data":"not base64!"}"#, r#"{"Data":"abcde"}"#] {
            let actual = unreadable_value(&INPUT_SCHEMA, Wire::Json, body.as_bytes());
            assert_eq!(
                actual,
                Some(Unreadable::Unstated),
                "case an undecodable blob ({body}): expected a refusal with no sentence, got \
                 {actual:?}"
            );
        }
    }

    /// The same rule over a CBOR body, read with the CBOR implementation the framework's own
    /// codec is built on: the classes CBOR distinguishes include the byte string a blob is
    /// carried as, and a map written with its length reads like one written indefinitely.
    #[test]
    fn the_first_unreadable_value_of_a_cbor_body_is_the_one_refused() {
        // Each row builds its own body with the encoder, so the bytes are a real CBOR map.
        let definite = {
            let mut encoder = ::aws_smithy_cbor::Encoder::new(Vec::new());
            encoder.map(1).str("StreamName").long(12);
            encoder.into_writer()
        };
        let indefinite = {
            let mut encoder = ::aws_smithy_cbor::Encoder::new(Vec::new());
            encoder.begin_map();
            encoder.str("StreamName");
            encoder.long(12);
            encoder.end();
            encoder.into_writer()
        };
        let text_at_a_blob = {
            let mut encoder = ::aws_smithy_cbor::Encoder::new(Vec::new());
            encoder.begin_map();
            encoder.str("StreamName");
            encoder.str("orders");
            encoder.str("Data");
            encoder.str("notbytes");
            encoder.end();
            encoder.into_writer()
        };
        let bytes_at_a_blob = {
            let mut encoder = ::aws_smithy_cbor::Encoder::new(Vec::new());
            encoder.begin_map();
            encoder.str("Data");
            encoder.blob(&::aws_smithy_types::Blob::new(b"abc".to_vec()));
            encoder.end();
            encoder.into_writer()
        };
        let past_the_widest_signed_form = {
            let mut encoder = ::aws_smithy_cbor::Encoder::new(Vec::new());
            encoder.begin_map();
            encoder.str("Limit");
            let mut body = encoder.into_writer();
            // An unsigned integer whose argument travels in the eight following bytes (RFC 8949
            // section 3, major type 0, argument 27): a whole number no signed form this reader
            // has can hold, written where the encoder's own `long` cannot reach.
            body.push(0x1b);
            body.extend_from_slice(&u64::MAX.to_be_bytes());
            let mut tail = ::aws_smithy_cbor::Encoder::new(Vec::new());
            tail.str("StreamName");
            tail.long(12);
            tail.end();
            body.extend_from_slice(&tail.into_writer());
            body
        };
        let untagged_epoch_at_an_instant = {
            let mut encoder = ::aws_smithy_cbor::Encoder::new(Vec::new());
            encoder.begin_map();
            encoder.str("StreamName");
            encoder.str("orders");
            encoder.str("Timestamp");
            encoder.long(1_797_481_958);
            encoder.end();
            encoder.into_writer()
        };
        let text_at_an_instant = {
            let mut encoder = ::aws_smithy_cbor::Encoder::new(Vec::new());
            encoder.begin_map();
            encoder.str("Timestamp");
            encoder.str("2026-12-17T04:43:47Z");
            encoder.end();
            encoder.into_writer()
        };
        let tagged_instant = {
            let mut encoder = ::aws_smithy_cbor::Encoder::new(Vec::new());
            encoder.begin_map();
            encoder.str("Timestamp");
            encoder.timestamp(&::aws_smithy_types::DateTime::from_secs(1_797_481_958));
            encoder.end();
            encoder.into_writer()
        };
        let reads = {
            let mut encoder = ::aws_smithy_cbor::Encoder::new(Vec::new());
            encoder.begin_map();
            encoder.str("StreamName");
            encoder.str("orders");
            encoder.str("Limit");
            encoder.long(2);
            encoder.end();
            encoder.into_writer()
        };
        // A body carrying one member whose value is written under `tag`, which the encoder has
        // no call for: only the instant tag is a form it writes.
        let under_a_tag = |member: &str, tag: u8, value: &[u8]| {
            let mut encoder = ::aws_smithy_cbor::Encoder::new(Vec::new());
            encoder.begin_map();
            encoder.str(member);
            let mut body = encoder.into_writer();
            // A tag whose number is in its own head byte (RFC 8949 section 3, major type 6).
            body.push(0xc0 | tag);
            body.extend_from_slice(value);
            let mut tail = ::aws_smithy_cbor::Encoder::new(Vec::new());
            tail.end();
            body.extend_from_slice(&tail.into_writer());
            body
        };
        let date_time_text = {
            let mut encoder = ::aws_smithy_cbor::Encoder::new(Vec::new());
            encoder.str("2026-12-17T04:43:47Z");
            encoder.into_writer()
        };
        let epoch_number = {
            let mut encoder = ::aws_smithy_cbor::Encoder::new(Vec::new());
            encoder.long(1_797_481_958);
            encoder.into_writer()
        };
        let date_time_tag_at_an_instant = under_a_tag("Timestamp", 0, &date_time_text);
        let instant_tag_wrapping_text = under_a_tag("Timestamp", 1, &date_time_text);
        let instant_tag_at_a_string = under_a_tag("StreamName", 1, &epoch_number);
        let date_time_tag_at_a_blob = under_a_tag("Data", 0, &date_time_text);
        let tagged_instant_before_an_unreadable_member = {
            let mut encoder = ::aws_smithy_cbor::Encoder::new(Vec::new());
            encoder.begin_map();
            encoder.str("Timestamp");
            encoder.timestamp(&::aws_smithy_types::DateTime::from_secs(1_797_481_958));
            encoder.str("StreamName");
            encoder.long(12);
            encoder.end();
            encoder.into_writer()
        };

        // (case, the body, the sentence)
        let rows: &[(&str, &[u8], Option<&str>)] = &[
            (
                "a number at a string member, length-prefixed",
                &definite,
                Some("'12' can not be converted to a CharSequence"),
            ),
            (
                "a number at a string member, indefinite",
                &indefinite,
                Some("'12' can not be converted to a CharSequence"),
            ),
            (
                "text at a blob member",
                &text_at_a_blob,
                Some("'notbytes' can not be converted to a ByteBuffer"),
            ),
            ("a byte string at a blob member", &bytes_at_a_blob, None),
            (
                // An instant is a TAGGED item on this wire, so an untagged scalar at such a
                // member never became an instant — and the sentence names the runtime class of
                // what arrived rather than the value.
                "a bare epoch value at a timestamp member",
                &untagged_epoch_at_an_instant,
                Some("class java.lang.Long can not be converted to a Timestamp"),
            ),
            (
                "the text of a date and time at a timestamp member",
                &text_at_an_instant,
                Some("class java.lang.String can not be converted to a Timestamp"),
            ),
            ("a tagged instant at a timestamp member", &tagged_instant, None),
            (
                // A TAG is a marker on the value under it: at an instant member the instant tag
                // is the one form that reads, and the sentence for any other names the runtime
                // class of the scalar the tag wraps.
                "a date-and-time-text tag at a timestamp member",
                &date_time_tag_at_an_instant,
                Some("class java.lang.String can not be converted to a Timestamp"),
            ),
            (
                "the instant tag wrapping text at a timestamp member",
                &instant_tag_wrapping_text,
                Some("class java.lang.String can not be converted to a Timestamp"),
            ),
            (
                // Away from an instant member a tagged item reads into nothing, and the value it
                // states is the scalar under the tag.
                "the instant tag at a string member",
                &instant_tag_at_a_string,
                Some("'1797481958' can not be converted to a CharSequence"),
            ),
            (
                "a date-and-time-text tag at a blob member",
                &date_time_tag_at_a_blob,
                Some("'2026-12-17T04:43:47Z' can not be converted to a ByteBuffer"),
            ),
            (
                // A tagged item the member DOES read does not end the walk either: the member
                // after it is still judged.
                "a tagged instant, before an unreadable member",
                &tagged_instant_before_an_unreadable_member,
                Some("'12' can not be converted to a CharSequence"),
            ),
            (
                // A value this reader cannot narrow does not end the walk: the member after it
                // is still judged.
                "a whole number past the widest signed form, before an unreadable member",
                &past_the_widest_signed_form,
                Some("'12' can not be converted to a CharSequence"),
            ),
            ("a body that reads", &reads, None),
            ("bytes that are not CBOR at all", b"not cbor", None),
        ];
        for (case, body, expected) in rows.iter().copied() {
            let actual = unreadable_value(&INPUT_SCHEMA, Wire::Cbor, body);
            assert_eq!(
                actual.as_ref().and_then(Unreadable::stated),
                expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the item a tag wraps starts just past the tag's own head, whose length is the one
    /// CBOR gives that head — the tag number in the head byte, or in the one, two, four or eight
    /// bytes that follow it (RFC 8949 section 3, major type 6).
    #[test]
    fn the_item_a_tag_wraps_starts_past_the_tags_own_head() {
        /// One row: the case, the body, and the bytes the tag at its start wraps.
        type Row = (&'static str, &'static [u8], Option<&'static [u8]>);
        let rows: &[Row] = &[
            ("a tag number in its head byte", &[0xc1, 0x01], Some(&[0x01])),
            (
                "the highest tag number a head byte holds",
                &[0xd7, 0x02],
                Some(&[0x02]),
            ),
            ("a one-byte tag number", &[0xd8, 0x20, 0x03], Some(&[0x03])),
            (
                "a two-byte tag number",
                &[0xd9, 0x01, 0x02, 0x04],
                Some(&[0x04]),
            ),
            (
                "a four-byte tag number",
                &[0xda, 0x00, 0x01, 0x02, 0x03, 0x05],
                Some(&[0x05]),
            ),
            (
                "an eight-byte tag number",
                &[0xdb, 0, 0, 0, 0, 0, 0, 0, 1, 0x06],
                Some(&[0x06]),
            ),
            ("an item that is no tag at all", &[0x01], None),
            ("a body that ends inside the head", &[0xdb, 0, 0], None),
        ];
        for (case, body, expected) in rows.iter().copied() {
            let actual = wrapped_item(body, 0);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
