// SPDX-License-Identifier: CC0-1.0

//! How this front door reads the value of every INTEGER request parameter: as the integer the
//! model declares the member to be, refusing a value that is no integer at all in EC2's own
//! words.
//!
//! ## The rule this implements
//!
//! A request whose member carries text outside the type the model declares for it is refused
//! `InvalidParameterValue` — the code an EC2 client branches on for a parameter it has to fix —
//! with the sentence EC2 words for that class, `Invalid integer value <the value sent>`
//! ([`crate::state::invalid_integer_value_message`]). The framework's own reader answers such a
//! body under a code of its own (`MalformedInput`) and reports the PARSER's diagnostic as the
//! message, which is neither the class an EC2 client matches nor a sentence AWS ever sends, so
//! the value is read here first.
//!
//! The rule is about the VALUE and the member's declared TYPE, not about any one operation or
//! member: every member of this model the request writes an integer under is read this way, so an
//! operation added later needs nothing here. A value the request writes at a NESTED position is
//! read the same way by [`Widths`] rather than by the screen in front of the walk, for the reason
//! [`integer_member`] states: the TYPE of a nested position is not resolvable from the input
//! schema at all, and becomes known only where the framework's walk reads it.
//!
//! ## How the refusal reaches the caller's words
//!
//! The framework refuses a request before dispatch in two layers, and only one of them is the
//! service's to word: a body it could not READ renders from the reader's own message, while a
//! value it read and then found outside a rule the model declares is described STRUCTURALLY and
//! handed to this service to state ([`super::parameter_refusals`]). A value outside a member's
//! integer type belongs to the second layer as EC2 answers it — a parameter whose value the
//! service will not take — so the screen reports it as the structural violation it is, under the
//! integer literal form it failed ([`crate::state::INTEGER_LITERAL_FORM`]), and the wording side
//! answers EC2's sentence for that form.
//!
//! ## The two faults a value can have, and where each is answered
//!
//! Text that is no integer AT ALL — outside the literal form, whatever number it might have
//! stated — leaves the member with no value to read, so it is a refusal of the request's own FORM:
//! it is screened in front of everything, the `DryRun` probe included ([`super::dry_run`]). A value
//! that IS such a literal and merely states a number outside the WIDTH the model declares for the
//! member — its own width, or every width there is — is a value outside a bound that member
//! publishes, exactly as a value outside its `@range` is, so it is screened BEHIND the probe's
//! record and answered the same way at every depth of the parameter list: at the top level by
//! [`integer_outside_the_width`], and inside a nested position by [`Widths`], the reader that holds
//! each of those positions to the width its member declares. Both answer the one sentence EC2 words
//! for the class ([`crate::state::invalid_integer_value_message`]).
//!
//! ## What it costs a request it is not about
//!
//! One pass over the request's parameters, resolving each name against the input shape's own
//! members — the walk the recasing reading beside it already makes
//! ([`super::Ec2QueryEnvelope::deserialize_input`]) — and no allocation for a request whose
//! integers all read.

use ::std::cell::RefCell;

use ::aws_smithy_schema::serde::{SerdeError, ShapeDeserializer};
use ::aws_smithy_schema::{Schema, ShapeType};
use ::aws_smithy_schema_server::{Violation, ViolationKind};
use ::aws_smithy_types::{BigDecimal, BigInteger, Blob, DateTime, Document};
use aws_smithy_runtime_api::http::Request as RtRequest;

use super::boolean_parameters::Position;

/// The widest integer any member of this model is declared in.
const WIDEST_DECLARED_WIDTH: u32 = 64;

/// The three narrower widths the model declares a member in, as the schema reports each of them.
const BYTE_WIDTH: u32 = 8;
const SHORT_WIDTH: u32 = 16;
const INTEGER_WIDTH: u32 = 32;

/// Which of the two faults a value under an integer member has.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    /// The text is no integer at all, so the member has no value to read.
    NoIntegerAtAll,
    /// The text is an integer the member's declared width cannot hold.
    OutsideTheWidth,
}

/// The violation the first integer parameter of `request` that is NO INTEGER AT ALL earns, or
/// `None` when every value the request writes under an integer member reads as one.
///
/// EC2 reports ONE parameter at a time, so the first value at fault is the whole refusal.
///
/// A value of ANY text is read, the EMPTY one included: a member the request wrote nothing
/// under still carried a value for that member, and an empty text is no integer, where a member
/// the request did not write at all carries nothing to read and is left to the absent-member
/// refusal the framework and this service already word for it.
pub fn unreadable_integer(request: &RtRequest, input_schema: &Schema) -> Option<Violation> {
    first_value_at_fault(request, input_schema, Fault::NoIntegerAtAll)
}

/// The violation the first integer parameter of `request` that IS an integer but outside the
/// width its member declares earns, or `None` when every such value is one its member can hold.
///
/// Screened after [`unreadable_integer`] and after the `DryRun` probe's own record, because the
/// width a member publishes is a bound on the VALUE rather than a statement about the request's
/// form ([`super::dry_run`]).
pub fn integer_outside_the_width(request: &RtRequest, input_schema: &Schema) -> Option<Violation> {
    first_value_at_fault(request, input_schema, Fault::OutsideTheWidth)
}

/// The violation the first value of `request` whose fault is `fault` earns, under a member of
/// `input_schema` the model declares as an integer.
fn first_value_at_fault(
    request: &RtRequest,
    input_schema: &Schema,
    fault: Fault,
) -> Option<Violation> {
    super::request_parameters::request_parameters(
        request,
        super::request_parameters::MAX_PARAMETERS_READ,
    )
    .find_map(|(name, value)| {
        let (member, bits) = integer_member(input_schema, &name)?;
        if crate::state::is_integer_literal_of_width(&value, bits) {
            return None;
        }
        // Which fault the value has is read from its FORM, not from how wide a number it
        // states: a literal of digits past every integer width is still a number outside the
        // bound its member publishes, which is what the caller has to fix, where text that is no
        // integer at all leaves the member no value to read.
        let has = if reads_as_an_integer(&value) {
            Fault::OutsideTheWidth
        } else {
            Fault::NoIntegerAtAll
        };
        (has == fault).then(|| Violation {
            // The member as the constraint walk paths one — lowerCamel — so the wording side
            // reads this violation exactly as it reads the framework's own.
            path: ::aws_smithy_schema_server::constraints::path::member(member),
            kind: ViolationKind::Pattern(crate::state::INTEGER_LITERAL_FORM.to_string()),
            // Bounded where the sentence is written
            // ([`crate::state::invalid_integer_value_message`]), the way every echoed
            // caller-chosen value of this crate is.
            value: Some(value.into_owned()),
            sensitive: false,
        })
    })
}

/// Whether `value` is inside the integer LITERAL form an integer member's value has to take — an
/// optional sign and decimal digits ([`crate::state::INTEGER_LITERAL_FORM`]), whatever width the
/// number it states needs, and read with the surrounding whitespace the wire's own reader trims.
///
/// What tells the two faults apart: a literal past every width a member can be declared in is a
/// number outside the bound its member publishes, exactly as one past that member's own width is,
/// while text outside the form is no value of the member's type at all.
fn reads_as_an_integer(value: &str) -> bool {
    let stated = value.trim();
    let digits = stated.strip_prefix('-').unwrap_or(stated);
    !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
}

/// The MEMBER NAME `key` names and the WIDTH the model declares it in, when it names a member
/// of `input_schema` the model declares as an INTEGER; `None` for every other key.
///
/// Only a key naming a member of the input shape ITSELF resolves: a key naming a position
/// INSIDE a member (`ExportToS3.DiskImageFormat`, `Filter.1.Name`) does not resolve to a TYPE
/// from this schema at all — a member schema carries its own name and kind rather than the shape
/// it targets — so the type of a nested position is not knowable here and such a value is left
/// to the framework's own reading, exactly as the recasing reading beside this one leaves it
/// ([`super::member_at`] states that limit).
///
/// Every integer width the model declares is read, each against its own: what the sentence
/// states is that the value is not an integer the member can hold. The member's own `@range`,
/// where it declares one, is the boundary walk's to enforce on a value that IS one.
fn integer_member<'a>(input_schema: &'a Schema, key: &str) -> Option<(&'a str, u32)> {
    if key.contains('.') {
        return None;
    }
    let member = input_schema
        .members()
        .iter()
        .find(|member| super::member_is_named(member, key))?;
    let bits = match member.shape_type() {
        ShapeType::Byte => BYTE_WIDTH,
        ShapeType::Short => SHORT_WIDTH,
        ShapeType::Integer => INTEGER_WIDTH,
        ShapeType::Long => WIDEST_DECLARED_WIDTH,
        _ => return None,
    };
    Some((member.member_name()?, bits))
}

thread_local! {
    /// The value this thread's request wrote under an integer member of a NESTED position that
    /// the member's declared type cannot read, held from the reading that found it until the front
    /// door answers the call.
    ///
    /// # The invariant this rests on
    ///
    /// The two sides of it are one poll apart and nothing is awaited between them: the framework's
    /// sequence reads the request through the reader this service hands it and returns the failure
    /// that reading gave without yielding (`smithy_server_runtime::run_operation_http`), so the
    /// value read back is the one the call being answered stated. The run about to serve a call
    /// CLEARS the slot ([`forget_the_value_outside_a_width`]) before anything is dispatched, so an
    /// empty slot is what every call whose integers all read reads — never another call's value.
    static OUTSIDE_A_WIDTH: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Hold `stated` as the value this thread's request wrote under an integer member that cannot
/// read it, so the front door answers the stopped call in EC2's own words
/// ([`value_outside_a_width`]). The value is held as the REQUEST wrote it, which is what that
/// sentence names.
fn hold_the_value(stated: &str) {
    OUTSIDE_A_WIDTH.with(|slot| *slot.borrow_mut() = Some(stated.to_string()));
}

/// Forget whatever value this thread may still hold, before a call is served.
pub fn forget_the_value_outside_a_width() {
    OUTSIDE_A_WIDTH.with(|slot| *slot.borrow_mut() = None);
}

/// The value this thread's request wrote under a nested integer member that cannot read it, if
/// the reading over it found one.
pub fn value_outside_a_width() -> Option<String> {
    OUTSIDE_A_WIDTH.with(|slot| slot.borrow().clone())
}

/// The stopped walk a value outside the WIDTH its member declares earns, with the value recorded
/// and the call recorded as one the framework refused against a VALUE the request stated — so a
/// `DryRun` probe of it is answered the verdict ([`super::dry_run`]) exactly as a probe carrying a
/// value outside the member's `@range` is.
fn outside_the_width(stated: &str, bits: u32) -> SerdeError {
    hold_the_value(stated);
    super::dry_run::refused_against_a_value_outside_a_width();
    SerdeError::custom(format!("number {stated} does not fit in i{bits}"))
}

/// The stopped walk a value that is NO INTEGER AT ALL earns, with the value recorded: nothing is
/// recorded for the flag, because text no integer member can read leaves the member with no value
/// at all — a refusal of the request's own form, which a probe does not stand in front of.
fn no_integer_at_all(stated: &str) -> SerdeError {
    hold_the_value(stated);
    SerdeError::custom(format!("invalid integer `{stated}`"))
}

/// The reader this service reads the INTEGER positions of an ec2Query request with: every one of
/// them held to the width the model declares there, at every depth of the parameter list.
///
/// WHY it rides along the walk rather than sitting in front of it: a member schema carries its own
/// name and kind rather than the shape it TARGETS, so the type of a position inside a member is
/// not reachable from the input schema ([`integer_member`] states that limit) and becomes known
/// only where the framework's walk reads it — the same reason the reading of a boolean parameter
/// rides along it ([`super::boolean_parameters`]). The value a position carries is read as the
/// integer the model declares there and, where that width cannot hold it, the call is stopped with
/// the value recorded, so the front door answers it under the parameter-value code EC2's clients
/// branch on rather than under the transport code the framework's reader gives a body it could not
/// read.
///
/// Every container reading hands the consumer another [`Widths`], so the rule reaches an integer
/// however deep the request writes it; every other reading is the framework's unchanged.
pub struct Widths<P> {
    at: P,
}

impl<P: Position> Widths<P> {
    /// Read the position `at` this way.
    pub fn over(at: P) -> Self {
        Self { at }
    }

    /// The number this position states, read as the integer a member of `bits` width can hold:
    /// the value is taken as the text the request wrote it as — the reading the framework's own
    /// reader of this position makes, whitespace trimmed and all
    /// (`vendor/smithy-schema-server/src/query.rs`) — and judged against the member's declared
    /// width, so which values read is exactly what the model declares.
    ///
    /// A position carrying no scalar at all — an integer a request wrote as a structure or a list
    /// — is no value this reading can judge, so the framework's own reading of it is kept,
    /// whatever that answers.
    fn stated_integer(&mut self, schema: &Schema, bits: u32) -> Result<i64, SerdeError> {
        let reader = self.at.reader();
        let Ok(stated) = reader.read_string(schema) else {
            return reader.read_long(schema);
        };
        match stated.trim().parse::<i64>() {
            Ok(number) if crate::state::is_integer_literal_of_width(&stated, bits) => Ok(number),
            // A number this member's width cannot hold, and a literal of digits past every width
            // there is: both are values outside the bound the member publishes.
            Ok(_) => Err(outside_the_width(&stated, bits)),
            Err(_) if reads_as_an_integer(&stated) => Err(outside_the_width(&stated, bits)),
            // Text the member's type cannot read at all, which leaves it no value.
            Err(_) => Err(no_integer_at_all(&stated)),
        }
    }
}

impl<P: Position> ShapeDeserializer for Widths<P> {
    fn read_struct(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(&Schema, &mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        self.at
            .reader()
            .read_struct(schema, &mut |member, inner| {
                consumer(member, &mut Widths::over(inner))
            })
    }

    fn read_list(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(&mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        self.at
            .reader()
            .read_list(schema, &mut |inner| consumer(&mut Widths::over(inner)))
    }

    fn read_map(
        &mut self,
        schema: &Schema,
        consumer: &mut dyn FnMut(String, &mut dyn ShapeDeserializer) -> Result<(), SerdeError>,
    ) -> Result<(), SerdeError> {
        self.at.reader().read_map(schema, &mut |key, inner| {
            consumer(key, &mut Widths::over(inner))
        })
    }

    fn read_boolean(&mut self, schema: &Schema) -> Result<bool, SerdeError> {
        self.at.reader().read_boolean(schema)
    }

    /// The value as the 8-bit integer the model declares here, or the stopped walk a value it
    /// cannot read earns ([`Widths::stated_integer`]).
    fn read_byte(&mut self, schema: &Schema) -> Result<i8, SerdeError> {
        let stated = self.stated_integer(schema, BYTE_WIDTH)?;
        i8::try_from(stated).map_err(|_| outside_the_width(&stated.to_string(), BYTE_WIDTH))
    }

    /// The same reading, as the 16-bit integer the model declares here.
    fn read_short(&mut self, schema: &Schema) -> Result<i16, SerdeError> {
        let stated = self.stated_integer(schema, SHORT_WIDTH)?;
        i16::try_from(stated).map_err(|_| outside_the_width(&stated.to_string(), SHORT_WIDTH))
    }

    /// The same reading, as the 32-bit integer the model declares here — the width every
    /// `Integer` member of this model is declared in.
    fn read_integer(&mut self, schema: &Schema) -> Result<i32, SerdeError> {
        let stated = self.stated_integer(schema, INTEGER_WIDTH)?;
        i32::try_from(stated).map_err(|_| outside_the_width(&stated.to_string(), INTEGER_WIDTH))
    }

    /// The same reading, as the widest integer the model declares a member in.
    fn read_long(&mut self, schema: &Schema) -> Result<i64, SerdeError> {
        self.stated_integer(schema, WIDEST_DECLARED_WIDTH)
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
