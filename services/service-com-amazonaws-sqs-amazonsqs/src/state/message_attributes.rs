// SPDX-License-Identifier: CC0-1.0

//! What a message attribute a send supplies has to look like: the name's form, the value's
//! data type and the typed value itself.
//!
//! One place for the whole set of rules, so `SendMessage` and `SendMessageBatch` refuse the
//! same attribute the same way and a batch entry's failure carries the wording a single
//! send's does.

use super::*;

/// Why Amazon SQS will not take `name` as a message attribute name, or `None` when it
/// will.
///
/// The documented rules (Amazon SQS Developer Guide, message attribute components): the
/// name "can contain alphanumeric characters and the underscore (_), hyphen (-), and
/// period (.)", "can contain up to 256 characters", "must not start or end with a
/// period" and "must not have periods in succession", and the `AWS.` and `Amazon.`
/// prefixes are reserved whatever their casing. A name breaking any of them is refused
/// and nothing is enqueued for it.
pub fn message_attribute_name_refusal(name: &str) -> Option<String> {
    if name.is_empty() {
        return Some(format!(
            "The request must contain non-empty {} names.",
            USER_ATTRIBUTE_WORDING.inner
        ));
    }
    if name.len() > MAX_MESSAGE_ATTRIBUTE_NAME_LEN {
        return Some(format!(
            "Message (user) attribute name must be shorter than \
             {MAX_MESSAGE_ATTRIBUTE_NAME_LEN} bytes."
        ));
    }
    let lowered = name.to_lowercase();
    if RESERVED_MESSAGE_ATTRIBUTE_PREFIXES
        .iter()
        .any(|reserved| lowered.starts_with(reserved))
    {
        return Some(
            "You can't use message attribute names beginning with 'AWS.' or 'Amazon'. \
             These strings are reserved for internal use."
                .to_string(),
        );
    }
    if let Some(character) = name
        .chars()
        .find(|character| !(character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.')))
    {
        return Some(format!(
            "Message (user) attribute name contains invalid non-alphanumeric character \
             '#x{:X}'. You can use only alphanumeric characters, hyphens (-), underscores (_), \
             or periods (.).",
            character as u32
        ));
    }
    if name.starts_with('.') {
        return Some(
            "Message (user) attribute name must not begin with character '.'.".to_string(),
        );
    }
    if name.ends_with('.') {
        return Some(
            "Message (user) attribute name must not end with character '.'.".to_string(),
        );
    }
    if name.contains("..") {
        return Some(
            "Message (user) attribute name must not have successive '.' characters.".to_string(),
        );
    }
    None
}

/// How a refusal NAMES the kind of attribute it is about.
///
/// A send carries attributes in two maps whose values declare exactly the same members and
/// are held to exactly the same type and value rules (`MessageSystemAttributeValue`: "for
/// string data types, the `Value` attribute has the same restrictions on the content as the
/// message body", and the same three logical data types on its `DataType`). So one set of
/// rules judges both, and the only thing that differs in the sentence a refusal words is
/// which of the two maps the value was supplied for.
#[derive(Debug, Clone, Copy)]
pub struct AttributeWording {
    /// What the attribute is called where a sentence OPENS with it.
    leading: &'static str,
    /// What it is called inside a sentence.
    inner: &'static str,
}

/// What a refusal calls an attribute supplied in `MessageAttributes`.
pub const USER_ATTRIBUTE_WORDING: AttributeWording = AttributeWording {
    leading: "Message (user) attribute",
    inner: "message (user) attribute",
};

/// What a refusal calls an attribute supplied in `MessageSystemAttributes`.
pub const SYSTEM_ATTRIBUTE_WORDING: AttributeWording = AttributeWording {
    leading: "Message system attribute",
    inner: "message system attribute",
};

/// Why this message attribute cannot be accepted, or `None` when it can: the name rules
/// above, then the type and value rules below.
pub fn message_attribute_refusal(name: &str, value: &MessageAttributeValue) -> Option<String> {
    message_attribute_name_refusal(name).or_else(|| {
        attribute_value_refusal(USER_ATTRIBUTE_WORDING, name, AttributeParts::from(value))
    })
}

/// Whether any attribute of `attributes` carries one of the two LIST members its shape
/// declares (`StringListValues`, `BinaryListValues`).
///
/// Both members are documented "Not implemented. Reserved for future use."
/// (`MessageAttributeValue$StringListValues` and its `BinaryListValues` sibling, and the same
/// two on `MessageSystemAttributeValue`), so an attribute carrying one asks a send to carry a
/// value this API defines nothing for — there is no transport type for it in the digest
/// Amazon SQS specifies and no field a receive could report it in. That is not a fault in the
/// VALUE the request supplied but a thing the OPERATION does not do, so it is answered as the
/// operation not supporting it ([`attribute_list_values_message`]) rather than as a parameter
/// value this API does not accept, and it is asked of both attribute maps, whose values
/// declare the same two members.
///
/// A member supplied with an EMPTY list is still the member supplied: a request that names it
/// has asked for list values.
pub fn carries_attribute_list_values<'a, V: 'a>(
    attributes: impl IntoIterator<Item = &'a V>,
) -> bool
where
    AttributeParts<'a>: From<&'a V>,
{
    attributes
        .into_iter()
        .any(|value| AttributeParts::from(value).list_member.is_some())
}

/// How a send states that it does not carry message attribute list values, naming the
/// operation the caller called.
///
/// RECORDED: a `SendMessage` whose attribute carries `StringListValues` is refused with the
/// modelled `UnsupportedOperation` class — `AWS.SimpleQueueService.UnsupportedOperation` to a
/// client reading the legacy query code the model binds to it — and this one sentence,
/// whichever of the two attribute maps carried the list and whatever the attribute is called:
/// the refusal is about the operation rather than about one attribute's value, so no
/// attribute name, type or value appears in it. The operation is the variable part, taken
/// from the call being served.
pub fn attribute_list_values_message(operation: &str) -> String {
    format!("Message attribute list values in {operation} operation are not supported.")
}

/// Why Amazon SQS will not take this attribute's `DataType` and value, or `None`.
///
/// The documented rules: the type is one of the logical types in
/// [`MESSAGE_ATTRIBUTE_DATA_TYPES`], optionally with a non-empty custom label; a
/// `String` or `Number` carries its value in `StringValue` and a `Binary` in
/// `BinaryValue` ("for the Number data type, you must use StringValue"), so a value in
/// the other field is not a value of the declared type at all;
/// "Name, type, value and the message body must not be empty or null", so a value
/// carrying no byte is no value either; a `Number`'s value is a number; and a value carried
/// as TEXT holds only the characters this API admits, the same published set a message body
/// is held to.
///
/// Every rule is about the type the request DECLARED, so the refusal names the check that
/// failed for that type rather than one check for every malformed value — and `wording`
/// names the map the value was supplied for, so both maps are judged here
/// ([`AttributeWording`]).
pub(super) fn attribute_value_refusal(
    wording: AttributeWording,
    name: &str,
    parts: AttributeParts<'_>,
) -> Option<String> {
    let AttributeWording { leading, inner } = wording;
    // A declared type is TEXT travelling in the response document the way the body does, so it
    // holds only the characters this API admits ([`invalid_body_character`]) — judged before
    // the type is read at all, because a type holding one of those characters is a fault in
    // what the type is WRITTEN with rather than in the type it names.
    if let Some(character) = invalid_body_character(parts.data_type) {
        return Some(invalid_attribute_type_character_message(
            wording, name, character,
        ));
    }
    // "Name, type, value and the message body must not be empty or null": an attribute whose
    // `DataType` holds no character declared no type at all, which is a fault in the TYPE the
    // attribute carries rather than in the prefix a type names — so it is stated as the type
    // being empty rather than as one of the published prefixes being missing. A request that
    // leaves the member out entirely says exactly as much as one that supplies it empty, and
    // is read as the same attribute (`crate::service::absent_attribute_type`).
    if parts.data_type.is_empty() {
        return Some(format!(
            "{leading} '{name}' must contain a non-empty attribute type."
        ));
    }
    let Some(logical_type) = attribute_logical_type(parts.data_type) else {
        return Some(format!(
            "The type of {inner} '{name}' is invalid. You must use only the \
             following supported type prefixes: Binary, Number, String."
        ));
    };
    let binary = logical_type == "Binary";
    // "Name, type, value and the message body must not be empty or null" names ONE value for
    // an attribute, and the digest Amazon SQS defines over an attribute encodes one transport
    // type and one value for it, so an attribute supplying BOTH value fields has not said
    // which value it carries. That is a fault in HOW MANY values it supplied rather than in
    // which field the declared type reads its value from, so it is stated before the field is
    // looked at: a caller has to remove the second value, not change the type.
    if parts.string_value.is_some() && parts.binary_value.is_some() {
        return Some(format!("{leading} '{name}' must have a single value."));
    }
    // Which FIELD carries the value of that type: "for the Number data type, you must
    // use StringValue", so only `Binary` is carried in `BinaryValue`. A value supplied
    // in the other field is not a value of the type the attribute declares, and one
    // absent from its field or empty in it is no value at all.
    let (field, carried, in_the_other_field) = if binary {
        (
            "Binary",
            parts.binary_value.map(<[u8]>::len),
            parts.string_value.is_some(),
        )
    } else {
        (
            "String",
            parts.string_value.map(str::len),
            parts.binary_value.is_some(),
        )
    };
    if in_the_other_field {
        return Some(format!(
            "{leading} '{name}' with type '{logical_type}' must use field '{field}'."
        ));
    }
    // The two refusals name the type differently, and each names the one the caller has to
    // act on. A value in the wrong FIELD is about the field, which the BASE type decides
    // (every `String.…` is carried in `String`), so that refusal names the base type; a
    // value that is absent or empty is about the TYPE THE REQUEST DECLARED, so that refusal
    // names the `DataType` as submitted — custom label and all, since "you can also append
    // custom labels" and a caller shown only the base type cannot see what it sent. The
    // declared type is echoed only once it is known to be one this service reads
    // ([`attribute_logical_type`]), so it is inside that bound and holds only the
    // characters a type may.
    if carried.is_none_or(|length| length == 0) {
        return Some(format!(
            "{leading} '{name}' must contain a non-empty value of type '{}'.",
            parts.data_type
        ));
    }
    if logical_type == "Number" {
        if let Some(value) = parts.string_value {
            return number_value_refusal(wording, name, value);
        }
    }
    // A value carried as TEXT travels in the response document the way the message body
    // does, so it holds only the characters this API admits — the same published set a
    // message body is held to ([`invalid_body_character`]). Bytes carried as `Binary` are
    // not text and are not held to it.
    if !binary {
        if let Some(character) = parts.string_value.and_then(invalid_body_character) {
            return Some(invalid_attribute_character_message(wording, name, character));
        }
    }
    None
}

/// How a refusal states that a message attribute's text value holds `character`, which is
/// outside the set this API admits: the attribute it was supplied for, the character as the
/// code point the published set is written in, and that set.
///
/// RECORDED: a `SendMessage` whose `String` attribute value holds a control character is
/// refused with this sentence. The attribute NAME and the code point are its variable parts
/// — both of them what the caller has to act on — and the value itself is never echoed.
pub fn invalid_attribute_character_message(
    wording: AttributeWording,
    name: &str,
    character: char,
) -> String {
    format!(
        "{} '{name}' value contains invalid binary character \
         '#x{:X}'. You must use only the following supported characters: #x9 | #xA | #xD | \
         [#x20-#xD7FF] | [#xE000-#xFFFD] | [#x10000-#x10FFFF].",
        wording.leading,
        character as u32
    )
}

/// How a refusal states that a message attribute's declared `DataType` holds `character`,
/// which is outside the set this API admits: the attribute it was supplied for, the
/// character as the code point the published set is written in, and that set.
///
/// RECORDED: a `SendMessage` whose `DataType` is one of the published prefixes with a custom
/// label holding a control character is refused with this sentence — a fault in the TYPE's
/// text, not in the prefix it names. The attribute NAME and the code point are its variable
/// parts, and the type itself is never echoed.
pub fn invalid_attribute_type_character_message(
    wording: AttributeWording,
    name: &str,
    character: char,
) -> String {
    format!(
        "{} '{name}' type contains invalid binary character \
         '#x{:X}'. You must use only the following sets of supported characters: #x9 | #xA | \
         #xD | [#x20-#xD7FF] | [#xE000-#xFFFD] | [#x10000-#x10FFFF].",
        wording.leading,
        character as u32
    )
}

/// Why Amazon SQS will not take `value` as a `Number` attribute's value, or `None`.
///
/// The documented rules for the type (Amazon SQS Developer Guide, message attribute data
/// types): "numbers are positive or negative integers or floating-point numbers", "a
/// number can have up to 38 digits of precision, and it must be within the range
/// -10^128 to 10^126" — a bound on the value's MAGNITUDE, so a value too large or too
/// small to be one of those numbers is refused and nothing is enqueued for it. The value
/// is reported back as the request wrote it, never as the number it names, because that is
/// the text the caller has to fix.
pub(super) fn number_value_refusal(
    wording: AttributeWording,
    name: &str,
    value: &str,
) -> Option<String> {
    let AttributeWording { leading, inner } = wording;
    let Some(number) = DecimalNumber::parse(value) else {
        return Some(format!(
            "Can't cast the value of {inner} '{name}' to a number."
        ));
    };
    if number.precision_digits() > MAX_NUMBER_PRECISION_DIGITS {
        return Some(format!(
            "{leading} '{name}' number value [{value}] must contain fewer \
             than {MAX_NUMBER_PRECISION_DIGITS} precision digits."
        ));
    }
    if !number.within_magnitude_range() {
        // The two bounds the magnitude has to lie between, which is the one thing the
        // caller has to change the value by, and the value as the request wrote it.
        return Some(format!(
            "{leading} '{name}' number value [{value}] must be between \
             10^-128 and 10^126."
        ));
    }
    None
}

/// Store every `Number` attribute's value in the plain decimal form Amazon SQS keeps it
/// in, so a value written with an exponent, with leading zeros or with insignificant
/// trailing ones comes back as the number it names and both digests cover what the queue
/// actually holds.
///
/// A `Number` attribute carries a NUMBER, not the text of one, so the value a receive
/// reports is that number written out plainly — `1e3` is the number one thousand and
/// `0042.50` is forty-two and a half, and that is what comes back. Every other data type
/// is text or bytes and is kept exactly as sent. Applied after validation, which reports
/// the value as the request wrote it.
pub fn store_message_attributes_canonically(
    attributes: &mut BTreeMap<String, MessageAttributeValue>,
) {
    for value in attributes.values_mut() {
        if attribute_logical_type(&value.data_type) != Some("Number") {
            continue;
        }
        let plain = value
            .string_value
            .as_deref()
            .and_then(DecimalNumber::parse)
            .filter(DecimalNumber::within_magnitude_range)
            .map(DecimalNumber::plain);
        if let Some(plain) = plain {
            value.string_value = Some(plain);
        }
    }
}

/// One `Number` attribute value, taken apart: its sign, its digits in order, and where
/// its decimal point falls among them once the exponent has moved it.
///
/// The digits are MOVED, never parsed into a float, so a value carrying more precision
/// than any float holds keeps every digit it was sent with.
#[derive(Debug, Clone)]
pub(super) struct DecimalNumber {
    /// Whether the value carried a `-` sign.
    pub(super) negative: bool,
    /// Every digit of the significand, in order, leading zeros included.
    pub(super) digits: String,
    /// How many of those digits stand before the decimal point. Zero or negative puts
    /// the point before the first digit.
    pub(super) point: i64,
}

impl DecimalNumber {
    /// `value` taken apart, or `None` when it is not a number of the kind the `Number`
    /// data type carries: "numbers are positive or negative integers or floating-point
    /// numbers", written plainly or with a decimal exponent.
    pub(super) fn parse(value: &str) -> Option<Self> {
        let all_digits =
            |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
        let negative = value.starts_with('-');
        let unsigned = value.strip_prefix(['+', '-']).unwrap_or(value);
        let (significand, exponent) = match unsigned.split_once(['e', 'E']) {
            Some((significand, exponent)) => {
                let unsigned_exponent = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
                if !all_digits(unsigned_exponent) {
                    return None;
                }
                (significand, exponent.parse::<i64>().ok()?)
            }
            None => (unsigned, 0),
        };
        let (whole, fraction) = match significand.split_once('.') {
            Some((whole, fraction)) => (whole, Some(fraction)),
            None => (significand, None),
        };
        if !all_digits(whole) || !fraction.is_none_or(all_digits) {
            return None;
        }
        let digits = format!("{whole}{}", fraction.unwrap_or_default());
        // Zero carries no significant digit, so there is no digit for an exponent to move
        // the point away from: every spelling of zero names the one number zero and is
        // held as that number, rather than as a point an arbitrary distance from nothing.
        // That is also what keeps the written form below bounded by the magnitude rule.
        if digits.bytes().all(|byte| byte == b'0') {
            return Some(Self {
                negative,
                digits: "0".to_string(),
                point: 0,
            });
        }
        Some(Self {
            point: i64::try_from(whole.len()).ok()?.checked_add(exponent)?,
            negative,
            digits,
        })
    }

    /// How many digits of precision the value carries: its digits without the leading
    /// zeros, which stand for no precision.
    pub(super) fn precision_digits(&self) -> usize {
        self.digits.trim_start_matches('0').len()
    }

    /// The power of ten the value's magnitude stands under: the `e` for which the
    /// magnitude lies in `[10^(e-1), 10^e)`, or `None` for zero, which stands under none
    /// and is held with no exponent at all ([`parse`](Self::parse)).
    ///
    /// The digits carry the significand with the point [`point`](Self::point) digits into
    /// them, so dropping the leading zeros — which carry no magnitude — leaves a
    /// significand in `[0.1, 1)` scaled by exactly that power.
    pub(super) fn decimal_exponent(&self) -> Option<i64> {
        let significant = self.digits.trim_start_matches('0');
        if significant.is_empty() {
            return None;
        }
        let leading_zeros = i64::try_from(self.digits.len() - significant.len()).ok()?;
        self.point.checked_sub(leading_zeros)
    }

    /// Whether the value's magnitude is one the `Number` data type carries
    /// ([`NUMBER_MAGNITUDE_EXPONENT_RANGE`]). Zero carries no magnitude and is always one
    /// of its numbers — and it is held with no exponent, so admitting it bounds the form
    /// it is written in as tightly as the range bounds every other value's.
    pub(super) fn within_magnitude_range(&self) -> bool {
        let (low, high) = NUMBER_MAGNITUDE_EXPONENT_RANGE;
        self.decimal_exponent()
            .is_none_or(|exponent| exponent >= low && exponent <= high)
    }

    /// The value in plain decimal notation, carrying only the digits that are part of the
    /// number: no exponent, no leading `+`, no leading zero before another digit and no
    /// trailing zero after the last significant one in the fraction — `1e3` is `1000`,
    /// `007` is `7`, `1e-3` is `0.001`, `0042.50` is `42.5` and `0.00` is `0`.
    ///
    /// How many zeros the written form takes is bounded by the RULE rather than by what a
    /// request wrote: the point of a value of an admitted magnitude stands at most
    /// [`NUMBER_MAGNITUDE_EXPONENT_RANGE`] places from the first significant digit, and
    /// zero is held with no exponent at all ([`parse`](Self::parse)), so no exponent a
    /// caller supplies sizes this.
    pub(super) fn plain(self) -> String {
        let digits = &self.digits;
        let length = i64::try_from(digits.len()).unwrap_or(i64::MAX);
        let (low, high) = NUMBER_MAGNITUDE_EXPONENT_RANGE;
        let furthest = (-low).max(high).saturating_add(1);
        let zeros = |count: i64| "0".repeat(usize::try_from(count.clamp(0, furthest)).unwrap_or(0));
        let written = if self.point <= 0 {
            format!("0.{}{digits}", zeros(-self.point))
        } else if self.point >= length {
            format!("{digits}{}", zeros(self.point - length))
        } else {
            let at = usize::try_from(self.point).unwrap_or(0);
            format!("{}.{}", &digits[..at], &digits[at..])
        };
        // A leading zero only stands before the decimal point: `007` is `7`, `0.5` stays
        // `0.5`.
        let (integral, fraction) = match written.split_once('.') {
            Some((integral, fraction)) => (integral, Some(fraction)),
            None => (written.as_str(), None),
        };
        let trimmed = integral.trim_start_matches('0');
        let integral = if trimmed.is_empty() { "0" } else { trimmed };
        // And a zero in the fraction standing after every significant digit is no part of
        // the number either: it names the same number without it, which is why the
        // trailing zeros of a fraction go the way the leading zeros of the integer part
        // do. A zero in the INTEGER part stays: it carries the magnitude.
        let fraction = fraction
            .map(|fraction| fraction.trim_end_matches('0'))
            .filter(|fraction| !fraction.is_empty());
        // Zero is zero, however many digits and whichever sign it was written with.
        let zero = integral == "0" && fraction.is_none();
        let sign = if self.negative && !zero { "-" } else { "" };
        match fraction {
            Some(fraction) => format!("{sign}{integral}.{fraction}"),
            None => format!("{sign}{integral}"),
        }
    }
}

/// The logical type `data_type` names, or `None` when it names none.
///
/// "You can also append custom labels" — `Number.float` is a `Number` — so the logical
/// type is what stands before the first period, and a label that is present must hold
/// something. The whole type is bounded like an attribute name (Amazon SQS Developer
/// Guide, message attribute components: the type "can be up to 256 characters long").
///
/// What a label may be WRITTEN with is not restricted beyond the characters this API admits
/// at all ([`invalid_body_character`], judged by [`attribute_value_refusal`] before the type
/// is read): the label is the sender's own, so a type whose prefix is one of the three names
/// that logical type whatever the label spells — periods in succession included, since the
/// label begins after the FIRST period and everything past it is the sender's text. Only the
/// label being absent of content is no label at all.
pub fn attribute_logical_type(data_type: &str) -> Option<&'static str> {
    if data_type.chars().count() > MAX_MESSAGE_ATTRIBUTE_NAME_LEN {
        return None;
    }
    let (logical, label) = match data_type.split_once('.') {
        Some((logical, label)) => (logical, Some(label)),
        None => (data_type, None),
    };
    if label.is_some_and(str::is_empty) {
        return None;
    }
    MESSAGE_ATTRIBUTE_DATA_TYPES
        .into_iter()
        .find(|supported| *supported == logical)
}

/// Why this message SYSTEM attribute cannot be accepted, or `None` when it can.
///
/// "Currently, the only supported message system attribute is AWSTraceHeader. Its type must
/// be String and its value must be a correctly formatted X-Ray trace header string"
/// (`SendMessageRequest$MessageSystemAttributes`), and the map's own key shape
/// ([`MESSAGE_SYSTEM_ATTRIBUTE_NAME_FOR_SENDS_VALUES`]) publishes that one name. Those two
/// sentences state two different kinds of thing, and this service answers them differently:
///
/// * what the request SUPPLIES for the attribute is a requirement on the request — the
///   name has to be the published one, and the value has to be one the type the request
///   DECLARED carries, supplied in the field that type names — and a request breaking either
///   of them is refused with nothing
///   enqueued. Which value is one of the declared type's is the same question a sender's own
///   attribute raises, and it is answered by the same rules
///   ([`attribute_value_refusal`]), worded for this map: a value absent or empty for its
///   declared type, one carried in the field another type names, one supplying both value
///   fields, a `Number` that is not a number and text holding a
///   character this API does not admit are each refused for the rule they break, rather
///   than every one of them being reported as the same fault. A value carried in one of the
///   list members the shape reserves for future use is answered ahead of all of them, as the
///   operation not supporting list values at all ([`carries_attribute_list_values`]).
///   WHICH type the request declared
///   is no such requirement: "its type must be String" says what
///   the attribute's content IS, and RECORDED behaviour accepts a `Binary` or `Number`
///   declaration carrying a non-empty value of that type — the send answers 200 and the
///   attribute is folded into `MD5OfMessageSystemAttributes` — so a declared type other than
///   `String` carries no trace header rather than refusing the send
///   ([`propagates_message_system_attribute`]);
/// * what the supplied value MEANS is content the service either reads or does not. This
///   operation's model declares no error for a value that is not the thing the attribute
///   carries — "its value must be a correctly formatted X-Ray trace header string" says
///   what a value MEANS, which the service either reads or does not — and the header
///   travels BESIDE the message rather than as part of it ("the size of a message system
///   attribute doesn't count towards the total size of a message"). So a value this service
///   cannot read as a trace header is accepted and simply not propagated: the message is
///   sent and merely untraced. See [`propagates_message_system_attribute`], which is what
///   decides whether the attribute reaches the queue at all.
pub fn message_system_attribute_refusal(
    name: &str,
    value: &MessageSystemAttributeValue,
) -> Option<String> {
    if !MESSAGE_SYSTEM_ATTRIBUTE_NAME_FOR_SENDS_VALUES.contains(&name) {
        return Some(format!("Message system attribute name '{name}' is invalid."));
    }
    let parts = AttributeParts::from(value);
    // Whether the request supplied a value of the type it DECLARED is judged by the rules
    // every attribute a send carries is judged by, so a malformed value is refused for the
    // rule it actually broke — "for the Number data type, you must use StringValue" and,
    // for a string type, "the Value attribute has the same restrictions on the content as
    // the message body" (`MessageSystemAttributeValue`) are the same sentences that govern
    // a sender's own attribute.
    attribute_value_refusal(SYSTEM_ATTRIBUTE_WORDING, name, parts)
}

/// The type a message system attribute's content is read from: `AWSTraceHeader` "must be
/// String" — that type exactly, custom label and all excluded — so a value declared with any
/// other `DataType` carries no header to propagate
/// ([`propagates_message_system_attribute`]).
const MESSAGE_SYSTEM_ATTRIBUTE_TYPE: &str = "String";

/// Put the tracing context the REQUEST carried on the message as its `AWSTraceHeader`, when
/// the send supplied no such attribute of its own.
///
/// "For X-Ray traces, all Amazon Web Services services use the X-Amzn-Trace-Id header from
/// the HTTP request" — the context a tracer propagates travels on that header, not as a
/// message member, so a send made by a traced client carries the trace there and the message
/// it enqueues is the next hop of that same chain. A send that names the attribute itself has
/// said what the message's trace is, so the explicit value stands; a send carrying neither
/// enqueues a message with no trace at all.
///
/// What a tracing header IS is the shared reading every service in this tree applies
/// ([`::service_common::xray_trace::tracing_header`]), so text this service cannot read as
/// one carries nothing to put on the message — the same rule that decides whether an
/// explicitly supplied value is propagated ([`propagates_message_system_attribute`]).
pub fn adopt_request_trace_header(
    attributes: &mut BTreeMap<String, MessageSystemAttributeValue>,
    parts: &::http::request::Parts,
) {
    let Some(name) = MESSAGE_SYSTEM_ATTRIBUTE_NAME_FOR_SENDS_VALUES.first() else {
        return;
    };
    if attributes.contains_key(*name) {
        return;
    }
    let Some(header) = parts
        .headers
        .get(::service_common::xray_trace::TRACE_HEADER)
        .and_then(|value| value.to_str().ok())
        .and_then(::service_common::xray_trace::tracing_header)
    else {
        return;
    };
    attributes.insert(
        (*name).to_string(),
        MessageSystemAttributeValue {
            string_value: Some(header.to_string()),
            data_type: MESSAGE_SYSTEM_ATTRIBUTE_TYPE.to_string(),
            ..MessageSystemAttributeValue::default()
        },
    );
}

/// Whether the value supplied for message system attribute `name` carries content this
/// service can put ON the message, so that a receive selecting the attribute reports it.
///
/// `AWSTraceHeader`'s content is one thing — "a correctly formatted X-Ray trace header
/// string", whose type "must be String" — so a value declared with any other `DataType`, one
/// holding no text, or text this service cannot read as that header, carries
/// nothing to propagate. RECORDED: a header declared `Binary`, `Number` or `String` with a
/// custom label appended is sent and comes back carrying no trace header, where the one
/// declared `String` comes back carrying it. Such a value is DROPPED rather than refused (see
/// [`message_system_attribute_refusal`]): the message is sent carrying everything the
/// request put on it, and merely untraced, while the digest the send answers with still
/// covers every attribute the request supplied.
///
/// What a tracing header IS is the shared reading every service in this tree that carries
/// one applies ([`::service_common::xray_trace::tracing_header`]), so the header this queue
/// propagates and the header another service reads off a message cannot be judged by two
/// different rules.
pub fn propagates_message_system_attribute(
    name: &str,
    value: &MessageSystemAttributeValue,
) -> bool {
    if !MESSAGE_SYSTEM_ATTRIBUTE_NAME_FOR_SENDS_VALUES.contains(&name) {
        return false;
    }
    let parts = AttributeParts::from(value);
    if parts.data_type != MESSAGE_SYSTEM_ATTRIBUTE_TYPE {
        return false;
    }
    parts
        .string_value
        .and_then(::service_common::xray_trace::tracing_header)
        .is_some()
}
