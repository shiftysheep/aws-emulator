// SPDX-License-Identifier: CC0-1.0

//! The REQUEST DOCUMENT this protocol normalizes before the codec reads it, and the two rules
//! it judges a body against.
//!
//! The folds and the readings that are about the XML a client SENT, moved out of
//! [`super`] so each file of this module groups one concern: an `@xmlAttribute` member a
//! client wrote on a start tag, a member spelled under the published name its element carries,
//! the whitespace and the character references its text may hold, a boolean written as a mode
//! switch, and a timestamp written in a format the codec does not read. Every rule, and the
//! reason S3 reads a document that way, is stated on the item that holds it; nothing here is
//! about a RESPONSE, which [`super`] writes.

use super::*;

/// `document` with every `@xmlAttribute` member moved out of its element's start tag and
/// into a child element of that element, or `None` when it carries none (in which case
/// nothing is rewritten and the original bytes are used).
///
/// The namespace declarations are left exactly where they were: an unused `xmlns:xsi` is
/// legal, and removing it would change a document the client chose.
pub(super) fn attributes_as_elements(document: &[u8]) -> Option<Vec<u8>> {
    let mut reader = Reader::from_reader(document);
    reader.config_mut().trim_text(false);
    let mut writer = Writer::new(Vec::new());
    let mut moved = false;
    loop {
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(Event::Start(start)) => {
                let (clean, children) = split_attribute_members(&start);
                moved |= !children.is_empty();
                writer.write_event(Event::Start(clean)).ok()?;
                for (element, value) in children {
                    write_text_element(&mut writer, element, &value)?;
                }
            }
            Ok(Event::Empty(empty)) => {
                let (clean, children) = split_attribute_members(&empty);
                if children.is_empty() {
                    writer.write_event(Event::Empty(clean)).ok()?;
                    continue;
                }
                // An element that held its members in attributes alone is self-closing;
                // it has to open and close now that they are children of it.
                moved = true;
                let name = String::from_utf8_lossy(clean.name().as_ref()).into_owned();
                writer.write_event(Event::Start(clean)).ok()?;
                for (element, value) in children {
                    write_text_element(&mut writer, element, &value)?;
                }
                writer.write_event(Event::End(BytesEnd::new(name))).ok()?;
            }
            Ok(other) => {
                writer.write_event(other).ok()?;
            }
            // A document the XML reader cannot walk is left for the framework's own
            // parser to refuse, so the refusal a client sees is the framework's.
            Err(_) => return None,
        }
    }
    moved.then(|| writer.into_inner())
}

/// `start` without the attributes that are really members, beside the elements those
/// members become.
///
/// Both halves carry the attribute's bytes VERBATIM — the kept attributes because
/// `push_attribute` copies an `Attribute`'s raw value unchanged, and a moved one because
/// it is written as pre-escaped character data. XML spells an entity reference the same
/// way in an attribute value and in character data, so the value the codec finally reads
/// is the one the client sent, decoded exactly once.
pub(super) fn split_attribute_members(
    start: &BytesStart<'_>,
) -> (BytesStart<'static>, Vec<(&'static str, Vec<u8>)>) {
    let name = String::from_utf8_lossy(start.name().as_ref()).into_owned();
    let mut clean = BytesStart::new(name).into_owned();
    let mut members: Vec<(&'static str, Vec<u8>)> = Vec::new();
    for attribute in start.attributes().flatten() {
        match member_by_attribute(attribute.key.as_ref()) {
            Some(member) => members.push((member.element, attribute.value.to_vec())),
            None => clean.push_attribute(attribute),
        }
    }
    (clean, members)
}

/// Write `<name>text</name>`, with `text` taken as already-escaped character data.
pub(super) fn write_text_element(writer: &mut Writer<Vec<u8>>, name: &str, text: &[u8]) -> Option<()> {
    let escaped = String::from_utf8_lossy(text).into_owned();
    writer.write_event(Event::Start(BytesStart::new(name))).ok()?;
    writer
        .write_event(Event::Text(BytesText::from_escaped(escaped)))
        .ok()?;
    writer.write_event(Event::End(BytesEnd::new(name))).ok()?;
    Some(())
}

/// One UNION member whose element the API publishes under a name the framework's XML codec
/// does not match it by.
///
/// The codec reads a union's set member from the child element whose local name is the
/// member's own SMITHY name; a union member carrying an `@xmlName` therefore arrives under
/// a name that matches nothing, and the union deserializes as "no member set". The
/// published name is what every S3 client sends, so an incoming document is normalized onto
/// the name the codec binds — the same normalization [`XML_ATTRIBUTE_MEMBERS`] does for a
/// member that travels as an attribute, and for the same reason.
#[derive(Debug, Clone, Copy)]
pub struct XmlNamedUnionMember {
    /// The element the API publishes (`ObjectEncryption$SSEKMS`'s `@xmlName`, `SSE-KMS`).
    pub published: &'static str,
    /// The member's own Smithy name, which is the element the codec binds it from
    /// (`SSEKMS`).
    pub member: &'static str,
}

/// Every union member of this service's model whose `@xmlName` differs from its member
/// name.
///
/// One row today — `ObjectEncryption$SSEKMS`
/// (`smithy_query(query="shape",shape="ObjectEncryption")` reports
/// `SSEKMS: {xmlName: "SSE-KMS"}`) — and the normalization below is written over the TABLE
/// rather than over that row. `tests/all/object_encryption_update.rs` re-derives the set
/// from the model, so a model update that names another one cannot quietly go unmatched.
pub const XML_NAMED_UNION_MEMBERS: &[XmlNamedUnionMember] = &[XmlNamedUnionMember {
    published: "SSE-KMS",
    member: "SSEKMS",
}];

/// The union member the API publishes under the element named `element`, if any.
pub(super) fn union_member_by_published_name(element: &[u8]) -> Option<&'static XmlNamedUnionMember> {
    XML_NAMED_UNION_MEMBERS
        .iter()
        .find(|member| member.published.as_bytes() == element)
}

/// `document` with every published union-member element renamed to the member name the
/// codec binds, or `None` when it carries none.
///
/// Only the element NAME changes: its attributes, its children and their text are written
/// back exactly as they arrived.
pub(super) fn published_names_as_members(document: &[u8]) -> Option<Vec<u8>> {
    let mut reader = Reader::from_reader(document);
    reader.config_mut().trim_text(false);
    let mut writer = Writer::new(Vec::new());
    let mut renamed = false;
    loop {
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(Event::Start(start)) => match union_member_by_published_name(start.name().as_ref()) {
                Some(member) => {
                    renamed = true;
                    writer
                        .write_event(Event::Start(renamed_start(&start, member.member)))
                        .ok()?;
                }
                None => {
                    writer.write_event(Event::Start(start)).ok()?;
                }
            },
            Ok(Event::Empty(empty)) => match union_member_by_published_name(empty.name().as_ref()) {
                Some(member) => {
                    renamed = true;
                    writer
                        .write_event(Event::Empty(renamed_start(&empty, member.member)))
                        .ok()?;
                }
                None => {
                    writer.write_event(Event::Empty(empty)).ok()?;
                }
            },
            Ok(Event::End(end)) => match union_member_by_published_name(end.name().as_ref()) {
                Some(member) => {
                    renamed = true;
                    writer
                        .write_event(Event::End(BytesEnd::new(member.member)))
                        .ok()?;
                }
                None => {
                    writer.write_event(Event::End(end)).ok()?;
                }
            },
            Ok(other) => {
                writer.write_event(other).ok()?;
            }
            // A document the XML reader cannot walk is left for the framework's own
            // parser to refuse, so the refusal a client sees is the framework's.
            Err(_) => return None,
        }
    }
    renamed.then(|| writer.into_inner())
}

/// Every ELEMENT a request document of this service carries an OBJECT KEY in, under the name
/// restXml writes it with.
///
/// An object key is bytes the CALLER chose and S3 addresses the object by exactly — "an object
/// that's composed entirely of whitespace characters" is a key `DeleteObjects` names in its own
/// documentation — so the whitespace at either end of such an element's text is part of the
/// value rather than layout around it. The framework's codec reads an element's text TRIMMED,
/// which is right for every value whose own lexical space ignores surrounding whitespace (a
/// boolean, a number, a timestamp) and wrong for a key: a key of spaces arrives as the empty
/// string, which the model's `length {min 1}` then refuses, and a key with a leading space
/// arrives as another key altogether. [`verbatim_text_folded`] is what keeps it.
///
/// ONE element name carries the two members the model targets at `ObjectKey`:
/// `ObjectIdentifier$Key`, the key a batch delete names, and `Tag$Key`, which that shape
/// documents as "name of the object key"
/// (`smithy_query(query="shape",shape="ObjectIdentifier,Tag")`). Both are kept, and for the
/// same reason: whitespace is a character a tag key may carry too (the published tag
/// restrictions admit "letters, whitespace, and numbers representable in UTF-8"), so a tag key
/// stated with it is a tag key with it.
///
/// Source: the members of this service's request documents whose target is the `ObjectKey`
/// shape, re-derived from the model by `tests/all/zzz_batch_probe.rs`.
pub const XML_OBJECT_KEY_DOCUMENT_ELEMENTS: &[&str] = &["Key"];

/// Every ELEMENT a request document of this service carries a caller-chosen IDENTIFIER in,
/// under the name restXml writes it with.
///
/// The same reading as [`XML_OBJECT_KEY_DOCUMENT_ELEMENTS`], for the same reason: such a value
/// is an opaque string the CALLER chose, which the service stores, reports back and matches
/// verbatim, so the whitespace at either end of the element's text is part of the identifier
/// rather than layout around it. The framework's codec reads an element's text TRIMMED, which
/// would make two identifiers that differ only in that whitespace one identifier — and a
/// configuration that names both would then be refused as naming one twice, as
/// `PutBucketLifecycleConfiguration` is recorded accepting two such rule identifiers.
///
/// `ID` is the one element name the four such members of this service's request documents
/// arrive in, so keeping it keeps the rule for all four: `LifecycleRule$ID` ("unique identifier
/// for the rule"), `ReplicationRule$ID` and `CORSRule$ID` (each "a unique identifier for the
/// rule", each bounded in length and required to be unique within its configuration), and the
/// canonical user id an ACL's `Grantee$ID` and `Owner$ID` name a grantee by
/// (`smithy_query(query="shape",shape="LifecycleRule,ReplicationRule,CORSRule,Grantee")`
/// reports no `xmlName` on any of them, so each is spelled by its own declared name).
pub const XML_VERBATIM_IDENTIFIER_DOCUMENT_ELEMENTS: &[&str] = &["ID"];

/// Every element whose text is kept VERBATIM — the two catalogs above as the one list a
/// document is scanned against and walked with, so the fold is one pass whatever a document
/// carries.
pub const XML_VERBATIM_TEXT_DOCUMENT_ELEMENTS: &[&str] = &["Key", "ID"];

/// The ONE restatement of a text value's ends as the XML character references that state the
/// same characters: the workspace's own
/// ([`::service_common::xml_verbatim_text::end_whitespace_as_references`], whose
/// `XML_WHITESPACE_REFERENCES` names them), reached from here so every service that keeps a
/// value's bytes verbatim states that whitespace the same way.
pub(super) use ::service_common::xml_verbatim_text::end_whitespace_as_references;

/// `document` with the leading and trailing whitespace of every element whose text is kept
/// verbatim re-spelled as the character references that state it
/// ([`end_whitespace_as_references`]), or `None` when no such element's text has any (in which
/// case nothing is rewritten and the original bytes are used).
///
/// Only the whitespace AT THE ENDS is re-spelled, and only inside an element of
/// [`XML_VERBATIM_TEXT_DOCUMENT_ELEMENTS`]: the text between those ends is written back
/// exactly as it arrived — a reference the client itself sent included, because the text is
/// handed on pre-escaped and so is decoded exactly once, the way [`attributes_as_elements`]
/// hands on an attribute's value.
pub(super) fn verbatim_text_folded(document: &[u8]) -> Option<Vec<u8>> {
    fold_element_text(
        document,
        XML_VERBATIM_TEXT_DOCUMENT_ELEMENTS,
        &end_whitespace_as_references,
    )
}

/// `document` with the TEXT of every element named in `catalog` replaced by what `folded`
/// states it as, or `None` when `folded` states none of them differently: the workspace's own
/// ONE walk of such a fold ([`::service_common::xml_verbatim_text::fold_element_text`]),
/// reached from here so every fold of this module and every other service's read a document
/// the same way — an element matched by NAME, as the codec matches it, with every attribute,
/// comment and CDATA section written back exactly as it arrived.
pub(super) use ::service_common::xml_verbatim_text::fold_element_text;

/// `start` under the element name `name`, carrying its attributes verbatim —
/// `push_attribute` copies an `Attribute`'s raw value unchanged, so nothing is re-escaped.
pub(super) fn renamed_start(start: &BytesStart<'_>, name: &'static str) -> BytesStart<'static> {
    let mut renamed = BytesStart::new(name).into_owned();
    for attribute in start.attributes().flatten() {
        renamed.push_attribute(attribute);
    }
    renamed
}

/// Every ELEMENT a request document of this service binds a BOOLEAN member from, under the
/// name restXml writes it with (the member's `@xmlName`, else its own name).
///
/// The fold below is keyed on the element name, so this is the catalog that says which
/// elements it may touch: an element naming anything else keeps its text exactly as the
/// client sent it, whatever that text is.
///
/// Source: the members of this service's request documents whose target is a `boolean` shape,
/// re-derived from the model by `tests/all/zzz_batch_probe.rs` so a model update that adds one
/// cannot quietly keep being refused.
pub const XML_BOOLEAN_DOCUMENT_ELEMENTS: &[&str] = &[
    "AllowQuotedRecordDelimiter",
    "BlockPublicAcls",
    "BlockPublicPolicy",
    "BucketKeyEnabled",
    "ExpiredObjectDeleteMarker",
    "IgnorePublicAcls",
    "IsEnabled",
    "Quiet",
    "RestrictPublicBuckets",
];

/// The boolean elements whose text S3 reads in ANY CASE — a subset of
/// [`XML_BOOLEAN_DOCUMENT_ELEMENTS`].
///
/// Recorded behaviour, element by element: `SSEKMSEncryption$BucketKeyEnabled` publishes its two
/// values ("Valid Values: `true` | `false`") and S3 applies the setting a re-encryption spells
/// `TRUE`, where the same spelling in an inventory configuration's `IsEnabled` is a document that
/// did not validate (`tests/all/inventory_probe.rs` holds that one). So the fold is case-blind
/// for the elements named here and exact for every other, and no element is read one way in one
/// document and another way in another.
pub const XML_CASED_BOOLEAN_DOCUMENT_ELEMENTS: &[&str] = &["BucketKeyEnabled"];

/// `document` with every boolean element spelled the numeric way — and every CASED spelling of
/// one the elements that take it ([`XML_CASED_BOOLEAN_DOCUMENT_ELEMENTS`]) — re-spelled as the
/// WORD that spelling states, or `None` when none of them is spelled that way (in which case
/// nothing is rewritten and the original bytes are used).
///
/// The framework's codec reads the two words alone and in lower case, while the published space a
/// request document states a boolean in carries the numeric spelling of each as well
/// (`crate::state::document_boolean`), so each is folded onto the word it states before the codec
/// reads the document, which leaves the VALUE the client stated unchanged.
///
/// Only the TEXT of an element the model declares a boolean changes
/// ([`XML_BOOLEAN_DOCUMENT_ELEMENTS`]), and only when that text states a boolean at all: text
/// in no spelling of one is left exactly as it arrived, every other element, every attribute
/// and every other value with it.
pub(super) fn document_booleans_folded(document: &[u8]) -> Option<Vec<u8>> {
    let spelled = fold_element_text(document, XML_BOOLEAN_DOCUMENT_ELEMENTS, &|raw| {
        let spelled = ::std::str::from_utf8(raw).ok()?;
        let word = match crate::state::document_boolean(spelled)? {
            true => crate::state::DOCUMENT_BOOLEAN_TRUE,
            false => crate::state::DOCUMENT_BOOLEAN_FALSE,
        };
        (word != spelled).then(|| word.to_string())
    });
    let cased = fold_element_text(
        spelled.as_deref().unwrap_or(document),
        XML_CASED_BOOLEAN_DOCUMENT_ELEMENTS,
        &|raw| {
            let spelled = ::std::str::from_utf8(raw).ok()?;
            let word = match crate::state::document_boolean_in_any_case(spelled)? {
                true => crate::state::DOCUMENT_BOOLEAN_TRUE,
                false => crate::state::DOCUMENT_BOOLEAN_FALSE,
            };
            (word != spelled).then(|| word.to_string())
        },
    );
    cased.or(spelled)
}

/// Every ELEMENT a request document of this service binds a TIMESTAMP member from — under the
/// name restXml writes it with (the member's `@xmlName`, else its own name) — with the
/// `@timestampFormat` that member declares.
///
/// The fold and the refusal below are keyed on the element name, so this is the catalog that
/// says which elements they may touch: an element naming anything else keeps its text exactly
/// as the client sent it, whatever that text is. The FORMAT is what says which spellings of an
/// instant that element may carry: the one the codec reads
/// ([`DOCUMENT_TIMESTAMP_FORMAT`]) and, when the member declares another, that one too —
/// because an SDK writes the member in the format the model declares for it.
///
/// Source: the members of this service's request documents whose target is a `timestamp`
/// shape, with each member's own `@timestampFormat` — `LifecycleExpiration$Date`,
/// `Transition$Date` and `ObjectLockRetention$RetainUntilDate` declare `date-time` and
/// `ObjectIdentifier$LastModifiedTime` declares `http-date`
/// (`smithy_query(query="shape",shape="LifecycleExpiration,Transition,ObjectLockRetention,ObjectIdentifier")`).
/// Re-derived from the model by `tests/all/boundary_refusal_wording.rs`, so a model update that
/// adds one, or moves one to another format, cannot quietly go unread.
pub const REQUEST_DOCUMENT_TIMESTAMP_ELEMENTS: &[(&str, ::aws_smithy_types::date_time::Format)] = &[
    ("Date", ::aws_smithy_types::date_time::Format::DateTime),
    (
        "LastModifiedTime",
        ::aws_smithy_types::date_time::Format::HttpDate,
    ),
    (
        "RetainUntilDate",
        ::aws_smithy_types::date_time::Format::DateTime,
    ),
];

/// The format the body codec reads EVERY timestamp of a request document in — `date-time`,
/// whatever `@timestampFormat` the member itself declares
/// (`aws_smithy_schema_server::xml`'s element deserializer reads one with
/// `Format::DateTime` and is handed no member schema to ask).
///
/// So a document member whose own declared format is another one — `ObjectIdentifier`'s
/// `LastModifiedTime` is `http-date` — arrives in a spelling that codec cannot read, which is
/// what [`document_timestamps_folded`] re-spells.
pub(super) const DOCUMENT_TIMESTAMP_FORMAT: ::aws_smithy_types::date_time::Format =
    ::aws_smithy_types::date_time::Format::DateTime;

/// The declared format of the timestamp element `element`, or `None` for an element no
/// timestamp member of a request document is bound from.
pub(super) fn document_timestamp_format(element: &str) -> Option<::aws_smithy_types::date_time::Format> {
    REQUEST_DOCUMENT_TIMESTAMP_ELEMENTS
        .iter()
        .find(|(named, _)| *named == element)
        .map(|(_, format)| *format)
}

/// Every element name of [`REQUEST_DOCUMENT_TIMESTAMP_ELEMENTS`], as the one list a document is
/// scanned against and walked with.
pub(super) fn timestamp_document_elements() -> Vec<&'static str> {
    REQUEST_DOCUMENT_TIMESTAMP_ELEMENTS
        .iter()
        .map(|(element, _)| *element)
        .collect()
}

/// `document` with the text of every timestamp element re-spelled in the format the body
/// codec reads ([`DOCUMENT_TIMESTAMP_FORMAT`]), or `None` when every one of them already
/// states an instant that way (in which case nothing is rewritten and the original bytes are
/// used).
///
/// The INSTANT is what is preserved: the text is read in the format the MEMBER declares and
/// written back in the one the codec reads, which names the same instant to the second. Text
/// that already states an instant that way is left alone, and so is text that states no
/// instant in either — such a document does not validate against the published schema, which
/// is the refusal [`document_timestamp_violation`] makes.
///
/// Only the TEXT of an element the model declares a timestamp changes
/// ([`REQUEST_DOCUMENT_TIMESTAMP_ELEMENTS`]); every other element, every attribute and every
/// other value travels through unchanged.
pub(super) fn document_timestamps_folded(document: &[u8]) -> Option<Vec<u8>> {
    let mut folded: Option<Vec<u8>> = None;
    for (element, declared) in REQUEST_DOCUMENT_TIMESTAMP_ELEMENTS {
        if *declared == DOCUMENT_TIMESTAMP_FORMAT {
            continue;
        }
        let current: &[u8] = folded.as_deref().unwrap_or(document);
        if let Some(document) = fold_element_text(current, &[element], &|raw| {
            let spelled = ::std::str::from_utf8(raw).ok()?;
            as_declared_timestamp(spelled.trim(), *declared)
        }) {
            folded = Some(document);
        }
    }
    folded
}

/// `value` re-spelled in the format the body codec reads, for a document element whose member
/// declares `declared` — or `None` when it already states an instant that way, and when it
/// states one in neither.
///
/// The counterpart of [`as_bound_timestamp`] for a document's text: there the member's own
/// format is what the codec reads and the HTTP-date a client sends is what is re-spelled, here
/// the codec reads `date-time` and the member's declared format is what is re-spelled.
pub(super) fn as_declared_timestamp(
    value: &str,
    declared: ::aws_smithy_types::date_time::Format,
) -> Option<String> {
    if DateTime::from_str(value, DOCUMENT_TIMESTAMP_FORMAT).is_ok() {
        return None;
    }
    DateTime::from_str(value, declared)
        .ok()?
        .fmt(DOCUMENT_TIMESTAMP_FORMAT)
        .ok()
}

/// Whether `text` states no instant in either form the element `element` may carry one in: the
/// `date-time` the codec reads ([`DOCUMENT_TIMESTAMP_FORMAT`]) and the format that element's
/// own member declares, which is what [`as_declared_timestamp`] re-spells.
///
/// The ONE reading of that question, so the fold that re-spells a readable instant and the
/// refusal of an unreadable one cannot disagree about which texts state one.
pub(super) fn states_no_instant(element: &str, text: &str) -> bool {
    let declared = document_timestamp_format(element).unwrap_or(DOCUMENT_TIMESTAMP_FORMAT);
    DateTime::from_str(text, DOCUMENT_TIMESTAMP_FORMAT).is_err()
        && DateTime::from_str(text, declared).is_err()
}

/// The first element of `document` named in [`REQUEST_DOCUMENT_TIMESTAMP_ELEMENTS`] whose text
/// states no instant, as `(element, the text it spelled)` — or `None` when every one of them
/// states one.
///
/// An element the document spells EMPTY — written self-closing, or opened and closed with no
/// text between — states no instant either: there is nothing in it to read as one.
pub(super) fn first_unreadable_timestamp(document: &[u8]) -> Option<(String, String)> {
    let named = |name: &[u8]| {
        let name = String::from_utf8_lossy(name).into_owned();
        document_timestamp_format(&name).map(|_| name)
    };
    let mut reader = Reader::from_reader(document);
    reader.config_mut().trim_text(false);
    // The timestamp element being read, and the text seen inside it so far.
    let mut open: Option<(String, String)> = None;
    loop {
        match reader.read_event() {
            Ok(Event::Start(start)) => {
                open = named(start.name().as_ref()).map(|name| (name, String::new()));
            }
            Ok(Event::Empty(empty)) => {
                if let Some(name) = named(empty.name().as_ref()) {
                    return Some((name, String::new()));
                }
            }
            Ok(Event::Text(text)) => {
                if let Some((_, spelled)) = open.as_mut() {
                    if let Ok(decoded) = text.xml10_content() {
                        spelled.push_str(&decoded);
                    }
                }
            }
            Ok(Event::End(_)) => {
                if let Some((name, spelled)) = open.take() {
                    if states_no_instant(&name, spelled.trim()) {
                        return Some((name, spelled));
                    }
                }
            }
            // A document the XML reader cannot walk is left for the framework's own parser
            // to refuse, so the refusal a client sees is the framework's.
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
    }
}

/// The form a request document's timestamp element has to state an instant in, as the refusal
/// above names the rule its text broke: the ISO 8601 `date-time`
/// ("the date value must conform to the ISO 8601 format", `LifecycleExpiration$Date`).
///
/// It names the rule and never reaches a client: the refusal that carries it is answered with
/// the code and the FIXED sentence S3 publishes for a document that does not validate
/// (`crate::state::MALFORMED_XML_MESSAGE`).
pub(super) const DOCUMENT_TIMESTAMP_RULE: &str = "ISO 8601 date-time";

/// The violation to refuse `request` with when its body is an XML DOCUMENT one of whose
/// TIMESTAMP elements states no instant at all, or `None` when every one of them does (and
/// for every request whose body is not a document).
///
/// A timestamp element carries an instant: "the date value must conform to the ISO 8601
/// format" (`LifecycleExpiration$Date`). Text that states none in any form a client writes
/// one in ([`states_no_instant`]) is therefore a document the published schema does not
/// validate, which is S3's `MalformedXML` (`crate::service::s3_refusal` chooses the code from
/// the member the violation names). Refused HERE, before the codec reads the body, because
/// the codec reports the same text as a timestamp-parse failure it has no S3 code for, and a
/// client would then read the framework's own generic one instead — for the WHOLE request,
/// where a document whose other members are readable is refused for the one element that is
/// not.
pub(super) fn document_timestamp_violation(request: &Request, input_schema: &Schema) -> Option<Violation> {
    let payload = input_schema
        .members()
        .iter()
        .find(|member| is_xml_document_payload(member))?;
    let payload_member = path::member(payload.member_name()?);
    let document = request.body().bytes()?;
    if !timestamp_document_elements()
        .iter()
        .any(|element| holds(document, format!("<{element}").as_bytes()))
    {
        return None;
    }
    let (element, spelled) = first_unreadable_timestamp(document)?;
    Some(Violation {
        path: ::aws_smithy_schema_server::constraints::path::join(&[
            payload_member,
            path::member(&element),
        ]),
        kind: ViolationKind::Pattern(DOCUMENT_TIMESTAMP_RULE.to_string()),
        value: Some(spelled),
        sensitive: false,
    })
}

/// Every ELEMENT a request document of this service turns a MODE ON with, under the name
/// restXml writes it with.
///
/// Such an element states no value the service keeps BEYOND whether it is on: its published
/// rule is that ADDING it with the value `true` turns the switch on, so the only thing it can
/// state is that. `Delete$Quiet` is one — "Element to enable quiet mode for the request. When
/// you add this element, you must set its value to `true`"
/// (`smithy_query(query="doc",shape="Delete",member="Quiet")`), the mode being the one
/// `DeleteObjects` documents as "the operation supports two modes for the response: verbose and
/// quiet. By default, the operation uses verbose mode" — and so is each of the four switches of
/// a `PublicAccessBlockConfiguration`, every one of which is published as "specifies whether
/// Amazon S3 should … Setting this element to TRUE causes the following behavior"
/// (`smithy_query(query="shape",shape="PublicAccessBlockConfiguration")`), with no third state
/// a reader could report. Text that states no `true` therefore
/// leaves the switch OFF — the reading the member's own absence has — rather than making the
/// document one that does not validate, which is why such an element is folded onto a word the
/// codec reads instead of being left for it to refuse.
///
/// Every entry is also one of [`XML_BOOLEAN_DOCUMENT_ELEMENTS`], the model-derived catalog of
/// the elements a request document binds a boolean from; `tests/all/zzz_batch_probe.rs`
/// re-checks that, so an element named here cannot drift away from the member it belongs to.
pub const XML_MODE_SWITCH_DOCUMENT_ELEMENTS: &[&str] = &[
    "BlockPublicAcls",
    "BlockPublicPolicy",
    "IgnorePublicAcls",
    "Quiet",
    "RestrictPublicBuckets",
];

/// The two words a mode-switch element is folded onto: the mode on, and the mode off.
///
/// The words rather than any other spelling of a boolean, because the codec reads those two
/// alone (`crate::state::DOCUMENT_BOOLEAN_TRUE`).
pub(super) const MODE_ON: &str = "true";
/// The mode off — see [`MODE_ON`].
pub(super) const MODE_OFF: &str = "false";

/// `document` with the text of every mode-switch element
/// ([`XML_MODE_SWITCH_DOCUMENT_ELEMENTS`]) re-spelled as the state it puts that switch in —
/// [`MODE_ON`] where its text states true in any case, [`MODE_OFF`] for text
/// that states no true at all, an element carrying no text included — or `None` when it carries
/// no such element whose text is not already that word (in which case nothing is rewritten and
/// the original bytes are used).
///
/// Only the TEXT of an element the catalog names changes: every other element, every attribute
/// and every other value is written back exactly as it arrived, and a document in which such an
/// element carries anything but text is left for the framework's own parser to refuse.
///
/// A walk of its own rather than one of [`fold_element_text`]'s: that walk hands an element's
/// text to its fold as the BYTES it arrived as and writes what comes back where that text was,
/// which is what keeps an object key's escaping untouched and what a fold re-spelling a VALUE
/// needs. This one answers a different question — which state the element puts the mode in —
/// so it reads the text DECODED, and it must be able to write a word into an element that
/// carried no text at all (`<Quiet></Quiet>`, `<Quiet/>`), where there is no text event to fold.
pub(super) fn mode_switch_booleans_folded(document: &[u8]) -> Option<Vec<u8>> {
    let names = |name: &[u8]| {
        XML_MODE_SWITCH_DOCUMENT_ELEMENTS
            .iter()
            .any(|element| element.as_bytes() == name)
    };
    let mut reader = Reader::from_reader(document);
    reader.config_mut().trim_text(false);
    let mut writer = Writer::new(Vec::new());
    let mut changed = false;
    // The start tag of the mode-switch element being read and the text it has carried so far.
    // Written at its END tag rather than as each event arrives, because an element carrying no
    // text at all still states which state the mode is in.
    let mut reading: Option<(BytesStart<'static>, String)> = None;
    loop {
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(Event::Start(start)) if reading.is_none() && names(start.name().as_ref()) => {
                reading = Some((start.into_owned(), String::new()));
            }
            Ok(Event::Empty(empty)) if reading.is_none() && names(empty.name().as_ref()) => {
                changed = true;
                let start = empty.into_owned();
                let end =
                    BytesEnd::new(::std::str::from_utf8(start.name().as_ref()).ok()?.to_owned());
                writer.write_event(Event::Start(start)).ok()?;
                writer
                    .write_event(Event::Text(BytesText::from_escaped(MODE_OFF)))
                    .ok()?;
                writer.write_event(Event::End(end)).ok()?;
            }
            Ok(Event::Text(text)) if reading.is_some() => {
                if let Some((_, carried)) = reading.as_mut() {
                    carried.push_str(&text.xml10_content().unwrap_or_default());
                }
            }
            Ok(Event::End(end)) if reading.is_some() => {
                let (start, carried) = reading.take()?;
                // The state the text puts the switch in: ON only where it states the boolean
                // true, which is read in any case
                // (`crate::state::document_switch_is_on`) — text stating no true leaves the
                // switch off, the reading the element's own absence has.
                let stated = match crate::state::document_switch_is_on(&carried) {
                    true => MODE_ON,
                    false => MODE_OFF,
                };
                changed |= carried != stated;
                writer.write_event(Event::Start(start)).ok()?;
                writer
                    .write_event(Event::Text(BytesText::from_escaped(stated)))
                    .ok()?;
                writer.write_event(Event::End(end)).ok()?;
            }
            // Anything else inside such an element is no text a boolean can be read from, so
            // the document is left exactly as it arrived.
            Ok(_) if reading.is_some() => return None,
            Ok(other) => {
                writer.write_event(other).ok()?;
            }
            // A document the XML reader cannot walk is left for the framework's own parser to
            // refuse, so the refusal a client sees is the framework's.
            Err(_) => return None,
        }
    }
    // A start tag the document never closed is not one this walk can have written back whole.
    if reading.is_some() {
        return None;
    }
    changed.then(|| writer.into_inner())
}

/// Every ELEMENT a request document of this service states a RETENTION PERIOD in, under the
/// name restXml writes it with.
///
/// The two units a period is stated in: "the `DefaultRetention` period can be either `Days` or
/// `Years` but you must select one" (`smithy_query(query="shape",shape="DefaultRetention")`,
/// whose `Days` and `Years` are both `integer`), the same pair the default event hold's own
/// duration is stated in (`EventHoldDuration$Days` and `$Years`).
pub(super) const XML_RETENTION_PERIOD_DOCUMENT_ELEMENTS: &[&str] = &["Days", "Years"];

/// `document` with every retention-period element that states NO NUMBER AT ALL re-spelled as
/// the count of none it states — or `None` when it carries no such element (in which case
/// nothing is rewritten and the original bytes are used).
///
/// An element the caller opened and closed around nothing (`<Years></Years>`, `<Years/>`)
/// states a period of no years, which is a count the operation then refuses for what it is —
/// no positive period (`crate::state::DEFAULT_RETENTION_PERIOD_NOT_POSITIVE_MESSAGE`), named
/// with the element and the text as submitted — rather than a document the published schema
/// cannot read. Text that states something which is no integer at all is left exactly as it
/// arrived, so the document really does not validate against the published schema and earns
/// that refusal instead.
///
/// A walk of its own rather than one of [`fold_element_text`]'s, for the reason
/// [`mode_switch_booleans_folded`] has one: there is no text event to fold in an element that
/// carried no text, and writing the count into it is the whole of what this does.
pub(super) fn unstated_retention_periods_as_zero(document: &[u8]) -> Option<Vec<u8>> {
    let names = |name: &[u8]| {
        XML_RETENTION_PERIOD_DOCUMENT_ELEMENTS
            .iter()
            .any(|element| element.as_bytes() == name)
    };
    let mut reader = Reader::from_reader(document);
    reader.config_mut().trim_text(false);
    let mut writer = Writer::new(Vec::new());
    let mut changed = false;
    // The start tag of the period element being read and the text it has carried so far, as the
    // BYTES it arrived as — written at its END tag rather than as each event arrives, because an
    // element carrying no text at all still states a count.
    let mut reading: Option<(BytesStart<'static>, Vec<u8>)> = None;
    loop {
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(Event::Start(start)) if reading.is_none() && names(start.name().as_ref()) => {
                reading = Some((start.into_owned(), Vec::new()));
            }
            Ok(Event::Empty(empty)) if reading.is_none() && names(empty.name().as_ref()) => {
                changed = true;
                let start = empty.into_owned();
                let end =
                    BytesEnd::new(::std::str::from_utf8(start.name().as_ref()).ok()?.to_owned());
                writer.write_event(Event::Start(start)).ok()?;
                writer
                    .write_event(Event::Text(BytesText::from_escaped(NO_PERIOD)))
                    .ok()?;
                writer.write_event(Event::End(end)).ok()?;
            }
            Ok(Event::Text(text)) if reading.is_some() => {
                if let Some((_, carried)) = reading.as_mut() {
                    carried.extend_from_slice(text.as_ref());
                }
            }
            Ok(Event::End(end)) if reading.is_some() => {
                let (start, carried) = reading.take()?;
                // Text that states no number at all is the count of none the element states;
                // every other text is written back as the bytes it arrived as, for the codec to
                // read as a number or to refuse.
                let stated: &[u8] = match carried.iter().all(u8::is_ascii_whitespace) {
                    true => {
                        changed = true;
                        NO_PERIOD.as_bytes()
                    }
                    false => &carried,
                };
                let stated = ::std::str::from_utf8(stated).ok()?.to_owned();
                writer.write_event(Event::Start(start)).ok()?;
                writer
                    .write_event(Event::Text(BytesText::from_escaped(stated)))
                    .ok()?;
                writer.write_event(Event::End(end)).ok()?;
            }
            // Anything else inside such an element is no text a number can be read from, so the
            // document is left exactly as it arrived.
            Ok(_) if reading.is_some() => return None,
            Ok(other) => {
                writer.write_event(other).ok()?;
            }
            // A document the XML reader cannot walk is left for the framework's own parser to
            // refuse, so the refusal a client sees is the framework's.
            Err(_) => return None,
        }
    }
    // A start tag the document never closed is not one this walk can have written back whole.
    if reading.is_some() {
        return None;
    }
    changed.then(|| writer.into_inner())
}

/// The count a retention-period element stating no number at all is re-spelled as — see
/// [`unstated_retention_periods_as_zero`].
pub(super) const NO_PERIOD: &str = "0";

/// Every ELEMENT a request document of this service states a figure in whose published schema
/// BOUNDS it at neither end, under the name restXml writes it with.
///
/// One element today: a cors rule's cache time ("the time in seconds that your browser is to
/// cache the preflight response for the specified resource", `CORSRule$MaxAgeSeconds`), which
/// the model types `integer` and bounds by nothing at all — the shape carries no `@range`
/// (`smithy_query(query="shape",shape="CORSRule")`). Every other integer element of these
/// documents states a figure its own member bounds — a retention period, a transition day, an
/// object size, a page bound — and a figure outside such a bound is that member's own refusal,
/// which must keep stating the limit it broke rather than being folded onto one.
///
/// The fold below is keyed on the element name, so this is the catalog that says which elements
/// it may touch: an element naming anything else keeps its text exactly as the client sent it.
pub const XML_UNBOUNDED_INTEGER_DOCUMENT_ELEMENTS: &[&str] = &["MaxAgeSeconds"];

/// `document` with the text of every [`XML_UNBOUNDED_INTEGER_DOCUMENT_ELEMENTS`] element that
/// states a figure past the WIDTH of the member it binds re-spelled as the figure that member
/// holds, or `None` when none of them states one (in which case nothing is rewritten and the
/// original bytes are used).
///
/// The lexical space the published schema gives such an element is that of an XML integer —
/// "a finite-length sequence of decimal digits with an optional leading sign", which is
/// UNBOUNDED (`crate::state::document_states_an_integer` names that source) — while the member
/// it binds is a 32-bit `integer`, so a figure written in that space and past that width is a
/// value the codec cannot build and the whole document would be refused for a schema it
/// satisfies. S3 SERVES such a document, so the figure is folded onto the largest (or, for a
/// negative one, the smallest) value the member carries and the request is served under it —
/// the reading this service already gives a page bound stated past its member's type
/// (`crate::state::states_a_page_bound_past_the_type`).
///
/// Only the TEXT of an element the catalog names changes, and only when that text states an
/// integer at all: text in no spelling of one is left exactly as it arrived, so the document
/// really does not validate against the published schema and earns that refusal instead.
pub(super) fn unbounded_integers_at_the_member_width(document: &[u8]) -> Option<Vec<u8>> {
    fold_element_text(
        document,
        XML_UNBOUNDED_INTEGER_DOCUMENT_ELEMENTS,
        &|raw| {
            let spelled = ::std::str::from_utf8(raw).ok()?.trim();
            // A figure the member's own type holds is handed to the codec exactly as it
            // arrived, and text that is no integer at all is left for the refusal it earns.
            if !crate::state::document_states_an_integer(spelled)
                || spelled.parse::<i32>().is_ok()
            {
                return None;
            }
            let held = match spelled.starts_with('-') {
                true => i32::MIN,
                false => i32::MAX,
            };
            Some(held.to_string())
        },
    )
}

/// Whether `document` STATES an element named `element` — a start tag or a self-closing one of
/// that name, wherever it arrives.
///
/// What tells an element the document carries with NO TEXT in it from one it never named: the
/// text reading ([`super::spelled_in_request`]) answers `None` for both, an element with no text
/// having no text event to read. Walked with the same XML reader the codec reads a document
/// with, so markup that merely MENTIONS the name — a comment, a CDATA section — states no
/// element, which a byte scan of the document could not tell apart.
pub(super) fn states_element(document: &[u8], element: &str) -> bool {
    let mut reader = Reader::from_reader(document);
    reader.config_mut().trim_text(false);
    loop {
        match reader.read_event() {
            Ok(Event::Start(start)) if start.name().as_ref() == element.as_bytes() => return true,
            Ok(Event::Empty(empty)) if empty.name().as_ref() == element.as_bytes() => return true,
            // A document the XML reader cannot walk states nothing this reading reports: such a
            // body is refused as the document it is not before anything reads it
            // ([`super::xml_well_formedness_violation`]).
            Ok(Event::Eof) | Err(_) => return false,
            Ok(_) => {}
        }
    }
}

/// `document` with every element named `element` — and everything inside it — DROPPED, or
/// `None` when it names none (in which case nothing is rewritten and the original bytes are
/// used).
///
/// What WITHHOLDS one value of a document from the codec while leaving the rest of the document
/// for it to read: a value the OPERATION rather than the boundary refuses has to reach the
/// handler unparsed, and the members beside it still state what the request asked for. The
/// element is matched by NAME, which is what the codec matches it by too, and every other
/// element, attribute, comment and CDATA section is written back exactly as it arrived.
///
/// The codec is then handed a document whose member is ABSENT, which is what a handler reading
/// the withheld value tells from a request that really stated none
/// (`super::spelled_in_request` is where that value still exists).
pub(super) fn without_element(document: &[u8], element: &str) -> Option<Vec<u8>> {
    let mut reader = Reader::from_reader(document);
    reader.config_mut().trim_text(false);
    let mut writer = Writer::new(Vec::new());
    let mut dropped = false;
    // How many elements of that name the walk is INSIDE, whose own children go with them: a
    // count rather than a flag, so an element of the same name nested inside one being dropped
    // ends the drop with its OWN end tag and not with the outer element's.
    let mut dropping = 0usize;
    loop {
        match reader.read_event() {
            Ok(Event::Eof) => break,
            Ok(Event::Start(start)) if start.name().as_ref() == element.as_bytes() => {
                dropped = true;
                dropping += 1;
            }
            Ok(Event::Empty(empty)) if empty.name().as_ref() == element.as_bytes() => {
                dropped = true;
            }
            Ok(Event::End(end)) if end.name().as_ref() == element.as_bytes() => {
                dropping = dropping.saturating_sub(1);
            }
            Ok(_) if dropping > 0 => {}
            Ok(other) => {
                // The writer writes into a `Vec`, which cannot fail to be written to; a write
                // that somehow did fail leaves the document exactly as it arrived, which is the
                // same answer this walk gives for a document it cannot read.
                writer.write_event(other).ok()?;
            }
            // A document the XML reader cannot walk is left for the framework's own parser to
            // refuse, so the refusal a client sees is the framework's.
            Err(_) => return None,
        }
    }
    dropped.then(|| writer.into_inner())
}
