// SPDX-License-Identifier: CC0-1.0

//! The parameter an ec2Query request states that the shape it is placed ON does not declare,
//! and the refusal EC2 answers it with.
//!
//! ## The rule this implements
//!
//! An ec2Query request states its input as a flat list of `<key>=<value>` pairs, where the key
//! is the path of dotted segments naming the member each value belongs to
//! (`LaunchTemplateData.ImageId`, `Filter.1.Name`). A segment that names NO member of the shape
//! at the position it sits at is a parameter the API does not have, and the request is refused
//! HTTP 400 [`UNKNOWN_PARAMETER`] naming that segment
//! ([`unrecognized_parameter_message`]) rather than served with the value dropped: a client that
//! misspells a member, or places one at the wrong nesting level, otherwise gets a success and a
//! resource it believes carries that setting.
//!
//! The rule is about the parameter LIST against the shapes the model declares, not about any one
//! operation or member, so it is read for every operation and at every depth of the list: the
//! member of an input shape, of a structure nested under one, and of a structure that is an
//! element of a list, are the same reading at three positions.
//!
//! ## Why it is read along the walk rather than ahead of it
//!
//! A member schema carries its own name and kind rather than the shape it TARGETS, so the shape
//! nested under a member is not reachable from the input schema at all (the limit
//! [`super::member_at`] and [`super::integer_parameters`] both state). The shape at a nested
//! position becomes known only when the framework's walk reads it — the generated reader hands
//! its own schema to `read_struct` — so the reading rides along that walk, as the reading of a
//! boolean parameter does ([`super::boolean_parameters`]): [`Declared`] wraps the reader the
//! framework would have read the request with, and asks, at each structure the walk reaches,
//! whether every parameter the request stated directly under that position names a member of it.
//!
//! The walk is stopped at the first such parameter, so no handler runs and nothing is stored for
//! a request EC2 would have refused; the parameter is held for the span of the call
//! ([`unrecognized_parameter`]) and this service's front door answers the refusal with it.
//! EC2 reports ONE parameter at a time, so the first one found is the whole refusal.
//!
//! ## What it costs a request it is not about
//!
//! The parameter list is READ ONCE, into the parameters each position of it states directly
//! ([`StatedKeys`]) — the way the framework's own reader indexes a parameter list once rather
//! than scanning it per shape — so no position of the walk scans the list. The index holds at
//! most [`super::request_parameters::MAX_PARAMETERS_READ`] parameters each split into at most
//! [`MAX_ADDRESSED_SEGMENTS`] segments, and every recorded parameter is compared against the
//! members of ONE shape, once: the work is linear in the parameter list and independent of how
//! many structures the walk reads, however many elements the request writes under a list. A
//! structure no parameter is stated under costs one lookup and nothing else.
//!
//! A parameter list that addresses a position deeper than [`MAX_ADDRESSED_SEGMENTS`], that
//! writes a list in the WRAPPED layout (`Filter.member.1.Name`) ec2Query does not use — its
//! lists are always flattened (`vendor/smithy-schema-server/src/query.rs`) — or that names a
//! member by a spelling other than the one the wire keys it under, states no position this
//! reading recognises, so nothing under it is judged: a parameter is refused for naming no
//! member, never for sitting somewhere this reading could not place.

use ::std::cell::RefCell;
use ::std::collections::{HashMap, HashSet};
use ::std::rc::Rc;

use ::aws_smithy_schema::serde::{SerdeError, ShapeDeserializer};
use ::aws_smithy_schema::{Schema, ShapeId, StringTrait};
use ::aws_smithy_types::{BigDecimal, BigInteger, Blob, DateTime, Document};

use super::boolean_parameters::Position;

/// EC2's error code for a request that stated a parameter the API does not have.
pub const UNKNOWN_PARAMETER: &str = "UnknownParameter";

/// How EC2 words that refusal: fixed text around the one variable part, the offending
/// parameter as the client spelled it.
pub fn unrecognized_parameter_message(parameter: &str) -> String {
    format!("The parameter {parameter} is not recognized")
}

thread_local! {
    /// The parameter this thread's request stated that the shape it placed it on does not
    /// declare, held from the walk that found it until the front door answers the call.
    ///
    /// # The invariant this rests on
    ///
    /// The two sides of it are one poll apart and nothing is awaited between them: the
    /// framework's sequence reads the request through the reader this service hands it and
    /// returns the failure that reading gave without yielding
    /// (`smithy_server_runtime::run_operation_http`), so the parameter read back is the one the
    /// call being answered stated. The run about to serve a call CLEARS the slot
    /// ([`forget_unrecognized_parameter`]) before anything is dispatched, so an empty slot is
    /// what every call that stated no such parameter reads — never another call's.
    static UNRECOGNIZED: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Hold `parameter` as the one this thread's request stated and no shape declares.
fn hold_unrecognized_parameter(parameter: &str) {
    UNRECOGNIZED.with(|slot| *slot.borrow_mut() = Some(parameter.to_string()));
}

/// Forget whatever parameter this thread may still hold, before a call is served.
pub fn forget_unrecognized_parameter() {
    UNRECOGNIZED.with(|slot| *slot.borrow_mut() = None);
}

/// The parameter this thread's request stated that no shape of the model declares, if the walk
/// over it found one.
pub fn unrecognized_parameter() -> Option<String> {
    UNRECOGNIZED.with(|slot| slot.borrow().clone())
}

/// Whether `segment` is an index, which is how a parameter list positions an element of a list
/// or an entry of a map: digits, as the framework's own reader of those positions reads them.
///
/// The ONE reading of a flattened-list position this front door has: the resolution this service
/// answers ahead of a refusal the model's own rules have earned asks it too
/// ([`super::resolution_order`]), so the two cannot drift about what counts as one.
pub(super) fn is_an_index(segment: &str) -> bool {
    !segment.is_empty() && segment.bytes().all(|byte| byte.is_ascii_digit())
}

/// The parameters an ec2Query request states BESIDE the members of the operation's input: the
/// two fields the protocol itself carries — the `Action` it routes on and the API `Version` it
/// states — and the fields a SigV4 query presentation signs a presigned call with, which travel
/// in the same list as the parameters when the request states them in its URI (AWS General
/// Reference, *Authenticating requests: using query parameters*; the `X-Amz-` family is matched
/// by its prefix, the Signature Version 2 fields by name).
const PROTOCOL_PARAMETERS: [&str; 7] = [
    "Action",
    "Version",
    "AWSAccessKeyId",
    "Signature",
    "SignatureMethod",
    "SignatureVersion",
    "Timestamp",
];

/// The prefix every field of a SigV4 query presentation shares.
const SIGV4_QUERY_PREFIX: &str = "X-Amz-";

/// Whether `segment` is one of those, rather than a member the input shape has to declare.
fn is_a_protocol_parameter(segment: &str) -> bool {
    PROTOCOL_PARAMETERS
        .iter()
        .any(|parameter| parameter.eq_ignore_ascii_case(segment))
        || segment
            .get(..SIGV4_QUERY_PREFIX.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(SIGV4_QUERY_PREFIX))
}

/// The most segments of one parameter key this reading places: a bound on the index built from a
/// request, well above the deepest position a parameter of this API addresses (a member of a
/// structure inside an element of a list inside the input is four), so no request is split past
/// it. A key that addresses a deeper position is recorded down to this depth and judged there;
/// nothing deeper is judged at all.
const MAX_ADDRESSED_SEGMENTS: usize = 16;

/// The parameters ONE request states, by the POSITION each of them is stated directly under.
///
/// Built once per request, in one pass over the parameter list: for every key, each of its
/// segments is recorded as a parameter stated under the position its preceding segments name.
/// The position is that prefix in lower case — the case of a request key decides nothing here,
/// the way this front door reads every request key — and the parameter is kept exactly as the
/// client sent it, because that is what the refusal names.
#[derive(Debug, Default)]
pub struct StatedKeys {
    /// The parameters stated directly under each position, in the order the request stated
    /// them, so the first unrecognized one is the first the request wrote.
    under: HashMap<String, Vec<String>>,
}

impl StatedKeys {
    /// The positions `parameters` — one ec2Query parameter list, form-urlencoded — states, at
    /// most [`super::request_parameters::MAX_PARAMETERS_READ`] parameters of it, which is the
    /// bound every gate of this front door reads a parameter list under.
    #[must_use]
    pub fn of(parameters: &[u8]) -> Self {
        let mut under: HashMap<String, Vec<String>> = HashMap::new();
        for (name, _) in ::form_urlencoded::parse(parameters)
            .take(super::request_parameters::MAX_PARAMETERS_READ)
        {
            let mut position = String::new();
            for (depth, segment) in name.split('.').enumerate() {
                if depth >= MAX_ADDRESSED_SEGMENTS {
                    break;
                }
                under
                    .entry(position.clone())
                    .or_default()
                    .push(segment.to_string());
                if depth > 0 {
                    position.push('.');
                }
                position.push_str(&segment.to_ascii_lowercase());
            }
        }
        Self { under }
    }

    /// The parameters stated directly under `position`, which is empty for a position no
    /// parameter of the request addresses.
    fn stated_under(&self, position: &str) -> &[String] {
        self.under.get(position).map_or(&[], Vec::as_slice)
    }

    /// The ELEMENT positions stated under `position`: every index a parameter addresses there,
    /// each once and in ascending order, which is the order the framework's reader hands the
    /// elements of a flattened list to its consumer.
    fn indices_under(&self, position: &str) -> Vec<String> {
        let mut seen: HashSet<&str> = HashSet::new();
        let mut indices: Vec<(u64, &str)> = Vec::new();
        for stated in self.stated_under(position) {
            if !is_an_index(stated) {
                continue;
            }
            let Ok(index) = stated.parse::<u64>() else {
                continue;
            };
            if seen.insert(stated.as_str()) {
                indices.push((index, stated.as_str()));
            }
        }
        indices.sort_by_key(|(index, _)| *index);
        indices
            .into_iter()
            .map(|(_, stated)| stated.to_string())
            .collect()
    }
}

/// The first parameter of `stated` that `schema` declares no member for, or `None` when every
/// one of them names a member of it.
///
/// At the input shape itself — the position no segment has been taken from, which is what
/// `root` says — the fields the PROTOCOL carries beside the input's members are recognized too
/// ([`is_a_protocol_parameter`]).
///
/// A parameter names a member when it matches ANY name the model declares that member under —
/// its `@ec2QueryName`, its `@xmlName` or its member name — each without regard to ASCII case,
/// the way this front door reads every request key ([`super::member_is_named`] reads the latter
/// two the same way). So what is refused is a parameter that names no member of the shape at
/// all, never one that names a member by a spelling other than the one the wire keys it under.
///
/// The names are read once for the whole position rather than per parameter.
fn unrecognized_under(schema: &Schema, stated: &[String], root: bool) -> Option<String> {
    if stated.is_empty() {
        return None;
    }
    let members = schema.members();
    let mut declared: Vec<&str> = Vec::with_capacity(members.len() * NAMES_PER_MEMBER);
    for member in members {
        declared.extend(ec2_query_name(member));
        declared.extend(member.xml_name().map(|xml_name| xml_name.value()));
        declared.extend(member.member_name());
    }
    stated
        .iter()
        .find(|parameter| {
            !(root && is_a_protocol_parameter(parameter))
                && !declared
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(parameter))
        })
        .cloned()
}

/// How many names one member can be declared under: its `@ec2QueryName`, its `@xmlName` and its
/// member name.
const NAMES_PER_MEMBER: usize = 3;

/// The key the ec2Query wire gives `member`: its `@ec2QueryName` where the model declares one,
/// else its `@xmlName`, else its member name — the order the framework's own reader resolves a
/// member's key in (`vendor/smithy-schema-server/src/query.rs`, `member_key`), which capitalises
/// the first letter of the latter two. The case is left here for the comparison to ignore.
fn keyed_as(member: &Schema) -> &str {
    ec2_query_name(member)
        .or_else(|| member.xml_name().map(|xml_name| xml_name.value()))
        .or_else(|| member.member_name())
        .unwrap_or_default()
}

/// The shape id codegen carries a member's `@ec2QueryName` under: the trait has no dedicated
/// accessor on `aws-smithy-schema`, so it travels on the member's generic trait map as a string
/// trait, which is how the framework's own reader of a parameter list reads it back.
const EC2_QUERY_NAME: ShapeId =
    ShapeId::from_static("smithy.api#ec2QueryName", "smithy.api", "ec2QueryName");

/// The member's `@ec2QueryName`, if the model declares one.
fn ec2_query_name(member: &Schema) -> Option<&str> {
    let declared = member.traits()?.get(&EC2_QUERY_NAME)?;
    Some(declared.as_any().downcast_ref::<StringTrait>()?.value())
}

/// `position` with one more segment taken from it, in the lower case the index is keyed by.
fn joined(position: &str, segment: &str) -> String {
    let mut inside = String::with_capacity(position.len() + segment.len() + 1);
    inside.push_str(position);
    if !position.is_empty() {
        inside.push('.');
    }
    for character in segment.chars() {
        inside.push(character.to_ascii_lowercase());
    }
    inside
}

/// The reader this service reads an ec2Query request with, asking at every structure it reaches
/// whether the request stated a parameter that structure does not declare.
///
/// Every container reading hands the consumer another [`Declared`], positioned one segment
/// deeper, so the question is asked at every depth of the parameter list; every reading of a
/// VALUE is the wrapped reader's, untouched.
pub struct Declared<P> {
    /// The reader the framework would have read this position with.
    at: P,
    /// Where in the parameter list this position sits, as [`StatedKeys`] keys a position;
    /// `None` for a position no parameter of the request addresses, which states nothing for
    /// this reading to judge.
    position: Option<String>,
    /// The parameters the request stated, shared by every position of the one walk.
    keys: Rc<StatedKeys>,
}

impl<P: Position> Declared<P> {
    /// Read the whole request at `at`, against the parameters it stated.
    pub fn over(at: P, keys: StatedKeys) -> Self {
        Self {
            at,
            position: Some(String::new()),
            keys: Rc::new(keys),
        }
    }

    /// One position inside that request.
    fn inside(at: P, position: Option<String>, keys: Rc<StatedKeys>) -> Self {
        Self { at, position, keys }
    }

    /// The parameters the request stated directly under this position.
    fn stated_here(&self) -> &[String] {
        match self.position.as_deref() {
            Some(position) => self.keys.stated_under(position),
            None => &[],
        }
    }
}

impl<P: Position> ShapeDeserializer for Declared<P> {
    /// The one reading that is this service's own: a structure is read only once every
    /// parameter the request stated directly under it names a member of it, and the walk is
    /// stopped at the first one that does not.
    fn read_struct(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(&Schema, &mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        let root = self.position.as_deref() == Some("");
        if let Some(parameter) = unrecognized_under(schema, self.stated_here(), root) {
            hold_unrecognized_parameter(&parameter);
            return Err(SerdeError::custom(unrecognized_parameter_message(
                &parameter,
            )));
        }
        let position = self.position.clone();
        let keys = Rc::clone(&self.keys);
        self.at.reader().read_struct(schema, &mut |member, inner| {
            let inside = position
                .as_deref()
                .map(|position| joined(position, keyed_as(member)));
            consumer(
                member,
                &mut Declared::inside(inner, inside, Rc::clone(&keys)),
            )
        })
    }

    fn read_list(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(&mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        let position = self.position.clone();
        let keys = Rc::clone(&self.keys);
        // The elements this request addresses under the list, in the order the reader below
        // hands them over, so each element is read at the position its own parameters were
        // stated under. An element the index does not reach — one the request wrote past the
        // bound the list was read under — is a position nothing is judged at.
        let mut elements = position
            .as_deref()
            .map(|position| keys.indices_under(position))
            .unwrap_or_default()
            .into_iter();
        self.at.reader().read_list(schema, &mut |inner| {
            let inside = elements
                .next()
                .zip(position.as_deref())
                .map(|(index, position)| joined(position, &index));
            consumer(&mut Declared::inside(inner, inside, Rc::clone(&keys)))
        })
    }

    fn read_map(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(String, &mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        let position = self.position.clone();
        let keys = Rc::clone(&self.keys);
        // The VALUE of each entry sits one segment inside the entry's own position, under the
        // value member's own name — the same two segments the framework's reader descends
        // through (`vendor/smithy-schema-server/src/query.rs`).
        let value_segment = map_value_segment(schema);
        let mut entries = position
            .as_deref()
            .map(|position| keys.indices_under(position))
            .unwrap_or_default()
            .into_iter();
        self.at.reader().read_map(schema, &mut |key, inner| {
            let inside = entries
                .next()
                .zip(position.as_deref())
                .map(|(index, position)| joined(&joined(position, &index), &value_segment));
            consumer(
                key,
                &mut Declared::inside(inner, inside, Rc::clone(&keys)),
            )
        })
    }

    fn read_boolean(&mut self, schema: &Schema) -> Result<bool, SerdeError> {
        self.at.reader().read_boolean(schema)
    }

    fn read_byte(&mut self, schema: &Schema) -> Result<i8, SerdeError> {
        self.at.reader().read_byte(schema)
    }

    fn read_short(&mut self, schema: &Schema) -> Result<i16, SerdeError> {
        self.at.reader().read_short(schema)
    }

    fn read_integer(&mut self, schema: &Schema) -> Result<i32, SerdeError> {
        self.at.reader().read_integer(schema)
    }

    fn read_long(&mut self, schema: &Schema) -> Result<i64, SerdeError> {
        self.at.reader().read_long(schema)
    }

    fn read_float(&mut self, schema: &Schema) -> Result<f32, SerdeError> {
        self.at.reader().read_float(schema)
    }

    fn read_double(&mut self, schema: &Schema) -> Result<f64, SerdeError> {
        self.at.reader().read_double(schema)
    }

    fn read_big_integer(&mut self, schema: &Schema) -> Result<BigInteger, SerdeError> {
        self.at.reader().read_big_integer(schema)
    }

    fn read_big_decimal(&mut self, schema: &Schema) -> Result<BigDecimal, SerdeError> {
        self.at.reader().read_big_decimal(schema)
    }

    fn read_string(&mut self, schema: &Schema) -> Result<String, SerdeError> {
        self.at.reader().read_string(schema)
    }

    fn read_blob(&mut self, schema: &Schema) -> Result<Blob, SerdeError> {
        self.at.reader().read_blob(schema)
    }

    fn read_timestamp(&mut self, schema: &Schema) -> Result<DateTime, SerdeError> {
        self.at.reader().read_timestamp(schema)
    }

    fn read_document(&mut self, schema: &Schema) -> Result<Document, SerdeError> {
        self.at.reader().read_document(schema)
    }

    fn is_null(&self) -> bool {
        self.at.asked().is_null()
    }

    fn read_null(&mut self) -> Result<(), SerdeError> {
        self.at.reader().read_null()
    }

    fn container_size(&self) -> Option<usize> {
        self.at.asked().container_size()
    }
}

/// The segment a map entry's VALUE sits under: the value member's `@xmlName`, else the Smithy
/// default `value`, read as the framework's own reader reads it.
fn map_value_segment(schema: &Schema) -> String {
    schema
        .member()
        .and_then(|member| member.xml_name())
        .map(|xml_name| xml_name.value().to_string())
        .unwrap_or_else(|| "value".to_string())
}
