// SPDX-License-Identifier: CC0-1.0

//! The refusals the RESOURCE-TAGGING layer in front of a service answers with, which are
//! that layer's own error classes rather than any error the serving service's model
//! declares.
//!
//! Several AWS services share one tagging surface (`/tags/{ResourceArn}`, by method) that
//! is answered AHEAD of the service's own resource operations, and that layer refuses the
//! two things it can decide for itself with error codes no such model declares:
//!
//! * a `ResourceArn` it cannot PARSE as an ARN — [`TAG_BAD_REQUEST`], the code
//!   [`TAG_BAD_REQUEST_ERROR_CODE`] with the fixed sentence [`TAG_BAD_REQUEST_MESSAGE`],
//!   answered before any resource is looked up;
//! * an ARN it parsed and resolved to no resource — [`TAG_NOT_FOUND`], the code
//!   [`TAG_NOT_FOUND_ERROR_CODE`] with the fixed sentence [`TAG_NOT_FOUND_MESSAGE`].
//!
//! The two differ in code, because they are different claims about the request: a value the
//! layer could not read is a refusal of the input itself, while an ARN it read and resolved to
//! nothing addresses a resource that is not there. The STATUS each is answered in is a fact of
//! the front door that answers it rather than something either claim implies, so
//! [`TAG_BAD_REQUEST_STATUS`] and [`TAG_NOT_FOUND_STATUS`] are the values recorded for the
//! families that answer them so far, and a family recorded answering a class in another status
//! states that status itself — exactly as a family may word a class in its own fixed sentence
//! ([`TaggingRefusal::worded`]).
//!
//! Each carries its sentence under the single lower-case `message` member, and each
//! sentence is FIXED text — the same whichever value was presented — so neither refusal
//! echoes a value of the request and neither carries the members a service's own
//! not-found error declares.
//!
//! The layer also words the request-validation REPORT of a tag outside a bound the serving
//! model publishes, and [`validation_report_document`] is the one rendering of the document
//! it passes such a report on in. The report itself is the serving service's to build: which
//! member that layer names its tags at, and which clause the broken rule earns, differ per
//! service.
//!
//! Neither shape is in any model, so both are spelled here in the `smithy.framework`
//! namespace the scaffold reserves for a shape no model declares, and they live in this
//! shared crate for the reason the rest of this module tree does: two services answering
//! the same layer must not drift in code, status or wording. What a service still chooses
//! is its own error CHANNEL — the enum that carries either its modelled errors or one of
//! these refusals — because that enum names the service's own scaffold wrapper.

use aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use aws_smithy_schema::{Schema, ShapeId, ShapeType};

/// The sentence the tagging layer's not-found refusal carries: fixed text, naming nothing
/// of the request.
pub const TAG_NOT_FOUND_MESSAGE: &str = "Resource was not found";

/// The wire error code that refusal is identified by (`__type`, and the `x-amzn-errortype`
/// header restJson1 resolves an error shape from). A client branches on this string, so it
/// is the tagging layer's own class name and not the serving service's
/// `ResourceNotFoundException`.
pub const TAG_NOT_FOUND_ERROR_CODE: &str = "NotFoundException";

/// The HTTP status that refusal carries where the answering front door is recorded answering
/// it in the not-found status class.
///
/// Not a rule about the class: it is one recorded value, which a family whose own front door is
/// recorded answering this class in the client-error class instead states for itself (the
/// status a service's tagging front door answers the class in lives with that service, beside
/// the error CHANNEL it lifts the refusal into).
pub const TAG_NOT_FOUND_STATUS: u16 = 404;

/// The sentence the tagging layer's refusal of an unparseable `ResourceArn` carries: fixed
/// text, naming neither the value, the member nor any expression.
pub const TAG_BAD_REQUEST_MESSAGE: &str = "Invalid input resource arn: bad syntax";

/// The wire error code that refusal is identified by. The tagging layer's own class again,
/// distinct from the not-found one above, so a client can tell "this string is not an ARN"
/// from "that ARN names nothing".
pub const TAG_BAD_REQUEST_ERROR_CODE: &str = "BadRequestException";

/// The HTTP status that refusal carries: a value the layer could not parse is a client
/// error.
pub const TAG_BAD_REQUEST_STATUS: u16 = 400;

/// The `message` member of the tagging layer's not-found shape — lower-case on the wire,
/// which is the name a client reads the sentence out of.
static NOT_FOUND_MESSAGE_MEMBER: Schema = Schema::new_member(
    ShapeId::from_static(
        "smithy.framework#NotFoundException$message",
        "smithy.framework",
        "message",
    ),
    ShapeType::String,
    "message",
    0,
);

/// Schema for the tagging layer's not-found shape.
///
/// Deliberately in the `smithy.framework` namespace: the shape is in no service's model, so
/// it must not collide with a modelled one. The wire error code comes from the serving
/// operation's error channel, not from this schema.
pub static TAG_NOT_FOUND_SCHEMA: Schema = Schema::new_struct(
    ShapeId::from_static(
        "smithy.framework#NotFoundException",
        "smithy.framework",
        "NotFoundException",
    ),
    ShapeType::Structure,
    &[&NOT_FOUND_MESSAGE_MEMBER],
);

/// The `message` member of the tagging layer's bad-request shape — lower-case on the wire
/// for the same reason as the not-found one.
static BAD_REQUEST_MESSAGE_MEMBER: Schema = Schema::new_member(
    ShapeId::from_static(
        "smithy.framework#BadRequestException$message",
        "smithy.framework",
        "message",
    ),
    ShapeType::String,
    "message",
    0,
);

/// Schema for the tagging layer's bad-request shape, in the `smithy.framework` namespace
/// for the same reason.
pub static TAG_BAD_REQUEST_SCHEMA: Schema = Schema::new_struct(
    ShapeId::from_static(
        "smithy.framework#BadRequestException",
        "smithy.framework",
        "BadRequestException",
    ),
    ShapeType::Structure,
    &[&BAD_REQUEST_MESSAGE_MEMBER],
);

/// One refusal class of the resource-tagging layer: everything that distinguishes it on the
/// wire, in one place, so the classes differ only in these values and share every line of
/// rendering below.
pub struct TaggingRefusalClass {
    /// The wire error code a client branches on.
    pub error_code: &'static str,
    /// The HTTP status the refusal carries.
    pub http_status: u16,
    /// The fixed sentence, which is the whole of what the body says.
    pub message: &'static str,
    /// The shape the body is written through.
    pub schema: &'static Schema,
    /// That shape's single lower-case `message` member.
    pub message_member: &'static Schema,
}

/// The tagging layer's refusal of an ARN it resolved to no resource.
pub static TAG_NOT_FOUND: TaggingRefusalClass = TaggingRefusalClass {
    error_code: TAG_NOT_FOUND_ERROR_CODE,
    http_status: TAG_NOT_FOUND_STATUS,
    message: TAG_NOT_FOUND_MESSAGE,
    schema: &TAG_NOT_FOUND_SCHEMA,
    message_member: &NOT_FOUND_MESSAGE_MEMBER,
};

/// The tagging layer's refusal of a `ResourceArn` it could not parse as an ARN.
pub static TAG_BAD_REQUEST: TaggingRefusalClass = TaggingRefusalClass {
    error_code: TAG_BAD_REQUEST_ERROR_CODE,
    http_status: TAG_BAD_REQUEST_STATUS,
    message: TAG_BAD_REQUEST_MESSAGE,
    schema: &TAG_BAD_REQUEST_SCHEMA,
    message_member: &BAD_REQUEST_MESSAGE_MEMBER,
};

/// The payload of one of those refusals: the class it belongs to, and the one fixed
/// sentence that class states, as its single member.
#[derive(Clone)]
pub struct TaggingRefusal {
    /// Which of the layer's classes this is.
    class: &'static TaggingRefusalClass,
    /// The sentence, always the class's own [`TaggingRefusalClass::message`].
    message: String,
}

impl TaggingRefusal {
    /// The refusal of `class`, as the tagging layer words it.
    #[must_use]
    pub fn new(class: &'static TaggingRefusalClass) -> Self {
        Self {
            class,
            message: class.message.to_string(),
        }
    }

    /// The refusal of `class` in the SENTENCE the front door that answered it states.
    ///
    /// The code, the status and the shape are the layer's — they are what a client branches
    /// on, and two services answering the layer must not differ in them — while a family of
    /// services fronted by one layer may word a class in its own fixed text. The sentence is
    /// still FIXED: it is a `&'static str` of the caller's, so nothing of the request can be
    /// interpolated into it here either.
    #[must_use]
    pub fn worded(class: &'static TaggingRefusalClass, message: &'static str) -> Self {
        Self {
            class,
            message: message.to_string(),
        }
    }

    /// The refusal of `class` carrying a request-validation REPORT the serving service built
    /// about the collection it was handed.
    ///
    /// The one sentence here that is not fixed text, and for the one reason a sentence of this
    /// layer may not be: a report about a collection QUOTES that collection
    /// ([`validation_report_document`]'s own subject), so its text is a function of the request
    /// and cannot be a `&'static str`. Everything a client branches on is still the layer's —
    /// the code, the status and the shape — and the report itself is built by the shared
    /// renderings in [`crate::validation_message`], so a service reaching this states no
    /// sentence of its own invention. A family whose front door passes the report on inside the
    /// layer's own document renders it with [`validation_report_document`] first; one whose
    /// recordings show the report as the whole sentence hands it over as it stands.
    #[must_use]
    pub fn reporting(class: &'static TaggingRefusalClass, report: String) -> Self {
        Self {
            class,
            message: report,
        }
    }

    /// The refusal of an ARN naming no resource of the serving service.
    #[must_use]
    pub fn not_found() -> Self {
        Self::new(&TAG_NOT_FOUND)
    }

    /// The refusal of a `ResourceArn` the layer could not parse as an ARN, which it answers
    /// before any resource is looked up.
    #[must_use]
    pub fn malformed_resource_arn() -> Self {
        Self::new(&TAG_BAD_REQUEST)
    }

    /// The wire error code this refusal is identified by.
    #[must_use]
    pub fn error_code(&self) -> &'static str {
        self.class.error_code
    }

    /// The HTTP status it carries.
    #[must_use]
    pub fn http_status(&self) -> u16 {
        self.class.http_status
    }

    /// The shape its body is written through.
    #[must_use]
    pub fn schema(&self) -> &'static Schema {
        self.class.schema
    }
}

impl std::fmt::Debug for TaggingRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TaggingRefusal")
            .field("error_code", &self.class.error_code)
            .field("http_status", &self.class.http_status)
            .field("message", &self.message)
            .finish()
    }
}

impl std::fmt::Display for TaggingRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.class.error_code, self.message)
    }
}

impl std::error::Error for TaggingRefusal {}

impl SerializableStruct for TaggingRefusal {
    fn serialize_members(&self, serializer: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        serializer.write_string(self.class.message_member, self.message.as_str())?;
        Ok(())
    }
}

/// Whether `message` is one of the documents [`validation_report_document`] renders: the
/// layer's own one-member document, with the report inside it.
///
/// Read as a CONSUMER reads one — the apostrophe quoting undone, the document parsed, and its
/// one `message` member found — rather than by its opening characters, so a sentence that
/// merely begins and ends like a document is not mistaken for one. That quoting is what tells
/// the layer's framing apart from a plain JSON encoding, so a document is recognised only where
/// undoing it leaves exactly one member and nothing else.
#[must_use]
pub fn frames_a_validation_report(message: &str) -> bool {
    let Ok(document) = serde_json::from_str::<serde_json::Value>(&message.replace("\\'", "'"))
    else {
        return false;
    };
    document
        .as_object()
        .is_some_and(|members| members.len() == 1 && members.get("message").is_some_and(serde_json::Value::is_string))
}

/// `body` as the layer HANDS a request-validation report on: the document it rendered,
/// unnested — or `None` when the body carries no such document.
///
/// The layer does not wrap the document in an envelope of its own: it passes the document on,
/// so the payload a client reads IS that document, apostrophe quoting and all. A body is one
/// of these when it carries exactly one `message` member whose value is such a document
/// ([`frames_a_validation_report`]); every other failure body \u2014 the layer's own fixed
/// sentences among them \u2014 reads as `None` here and is answered exactly as it was rendered.
#[must_use]
pub fn handed_on_validation_report(body: &[u8]) -> Option<Vec<u8>> {
    let document: serde_json::Value = serde_json::from_slice(body).ok()?;
    let members = document.as_object()?;
    if members.len() != 1 {
        return None;
    }
    let report = members.get("message")?.as_str()?;
    frames_a_validation_report(report).then(|| report.as_bytes().to_vec())
}

/// A request-validation report as the resource-tagging layer PASSES IT ON: the report as the
/// one `message` member of the layer's own document, which is what becomes the value of the
/// refusal's `message` member — the layer hands on the document it rendered, not the report
/// inside it.
///
/// `report` is the report in prose, with the apostrophes it quotes a value and a member name
/// with written plain. The string is encoded by `serde_json`, so every character a JSON
/// string cannot hold raw — the double quote, the backslash, a control character — is
/// escaped as JSON escapes it, whatever a refused request put in the value the report echoes.
/// On top of that the layer escapes the APOSTROPHE as well, which JSON does not ask for: a
/// client undoes that one quoting before it parses the document.
///
/// It lives here for the reason the rest of this module does: this is one layer's rendering,
/// in front of every service it fronts, so two of those services must not word it
/// differently. Each service still builds its own report — the member that layer names its
/// tags at and the clause the broken rule earns are the service's to state — and WHERE the
/// document travels is the front door's: a family whose front door hands it on as the whole
/// payload answers [`handed_on_validation_report`] with it, while one that nests it answers
/// the document as its refusal's `message`.
#[must_use]
pub fn validation_report_document(report: &str) -> String {
    // `Value`'s rendering of a string is infallible, which a `to_string` of the `&str`
    // itself is not: it is the same encoding without a `Result` to answer for.
    let encoded = serde_json::Value::from(report).to_string();
    format!("{{\"message\": {}}}", encoded.replace('\'', "\\'"))
}

#[cfg(test)]
mod tests {
    use super::{handed_on_validation_report, validation_report_document, TAG_NOT_FOUND_MESSAGE};
    use serde_json::Value;

    /// What a client does with one of these documents: undo the apostrophe quoting the layer
    /// applies on top of the JSON encoding, parse the one document that leaves, and read the
    /// report out of its single `message` member. Written the way a CONSUMER reads it, not the
    /// way the renderer builds it, so an error in the rendering cannot be mirrored here.
    fn report_a_client_reads(case: &str, document: &str) -> String {
        let undone = document.replace("\\'", "'");
        let parsed: Value = serde_json::from_str(&undone).unwrap_or_else(|error| {
            panic!(
                "case {case:?}: expected a JSON document once the apostrophe quoting is \
                 undone, got {document:?}: {error}"
            )
        });
        let members = parsed.as_object().unwrap_or_else(|| {
            panic!("case {case:?}: expected a JSON object, got {parsed:?}")
        });
        assert_eq!(
            members.len(),
            1,
            "case {case:?}: expected the one message member, got {parsed:?}"
        );
        members
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the report under `message`, got {parsed:?}")
            })
            .to_string()
    }

    /// RULE: a report the resource-tagging layer words travels as the single `message` member
    /// of that layer's own JSON document — never as the bare report — and a client gets the
    /// report back out of it unchanged, whatever the refused request put in the value the
    /// report echoes.
    ///
    /// The rows span what the rule generalises over: which collection's report it is (a map a
    /// call merges, a list of keys it removes), and which characters the echoed value carries
    /// — the apostrophes the report itself quotes with, the double quote and backslash a JSON
    /// string cannot hold raw, a control character, text outside ASCII, a backslash directly
    /// before an apostrophe (where the two quotings meet), prose that already looks like such
    /// a document, and no prose at all.
    #[test]
    fn a_report_travels_as_the_one_message_member_of_the_layers_document() {
        let rows: Vec<(&str, String)> = vec![
            (
                "a report of a map a call merges",
                "1 validation error detected: Value '{env=prod}' at 'addedTags' failed to \
                 satisfy constraint: Map keys must satisfy constraint: [Member must have \
                 length less than or equal to 128]"
                    .to_string(),
            ),
            (
                "a report of a list of keys a call removes",
                "1 validation error detected: Value '[env]' at 'removedTagKeys' failed to \
                 satisfy constraint: Member must satisfy constraint: [Member must have length \
                 greater than or equal to 1]"
                    .to_string(),
            ),
            (
                "an echoed value carrying the characters a JSON string escapes",
                "Value '{a\"b\\c=v}' at 'addedTags' failed".to_string(),
            ),
            (
                "an echoed value carrying a control character",
                "Value '{a\nb\tc=v}' at 'addedTags' failed".to_string(),
            ),
            (
                "an echoed value carrying an apostrophe of its own",
                "Value '{it's=v}' at 'addedTags' failed".to_string(),
            ),
            (
                "an echoed value carrying a backslash before an apostrophe",
                "Value '{a\\'b=v}' at 'addedTags' failed".to_string(),
            ),
            (
                "an echoed value outside ASCII",
                "Value '{ключ=значение}' at 'addedTags' failed".to_string(),
            ),
            (
                "prose that already looks like one of these documents",
                "{\"message\": \"already a document\"}".to_string(),
            ),
            ("no prose at all", String::new()),
        ];

        for (case, report) in rows {
            let document = validation_report_document(&report);

            assert_ne!(
                document, report,
                "case {case:?}: the report must be carried in the layer's document, not bare"
            );
            assert!(
                document.starts_with("{\"message\": \"") && document.ends_with("\"}"),
                "case {case:?}: expected the layer's one-member document, got {document:?}"
            );
            // Every apostrophe is quoted, so splitting on that quoting leaves none behind.
            assert!(
                !document.split("\\'").any(|piece| piece.contains('\'')),
                "case {case:?}: expected every apostrophe quoted, got {document:?}"
            );
            if report.contains('\'') {
                // That quoting is not JSON's, so the document parses only once it is undone:
                // this is what tells the layer's framing apart from a plain JSON encoding.
                assert!(
                    serde_json::from_str::<Value>(&document).is_err(),
                    "case {case:?}: expected the quoting to precede the parse, got {document:?}"
                );
            }

            let recovered = report_a_client_reads(case, &document);
            assert_eq!(
                recovered, report,
                "case {case:?}: expected {report:?} back out of {document:?}, got {recovered:?}"
            );
        }
    }

    /// The bytes of one such document, spelled out literally and sharing nothing with the
    /// code that renders it: the braces, the `message` key with its one space, the JSON
    /// encoding of the report, and the apostrophes quoted on top of it — and not one
    /// character more.
    #[test]
    fn the_bytes_of_one_document_are_spelled_out_whole() {
        let document = validation_report_document(
            "1 validation error detected: Value '[kk]' at 'removedTagKeys' failed",
        );
        assert_eq!(
            document,
            "{\"message\": \"1 validation error detected: Value \\'[kk]\\' at \
             \\'removedTagKeys\\' failed\"}",
            "the document's bytes must be the layer's framing of the report, got {document:?}"
        );
    }

    /// RULE: a refusal body that CARRIES one of these documents as its one `message` member is
    /// the layer handing that document on, so the document itself is what goes out; a body that
    /// carries anything else is not, and is answered exactly as it was rendered.
    ///
    /// The rows span what the rule generalises over: whose report it is (a map a call merges, a
    /// list of keys it removes), the sentences the layer and the serving service word of their
    /// own — which are no documents — a body that carries the document BESIDE another member,
    /// one that carries no `message` at all, an empty body, a body that is no JSON object (a
    /// bare string, a list), and a body that is not JSON at all.
    #[test]
    fn a_body_carrying_the_layers_document_hands_that_document_on() {
        let merged = validation_report_document(
            "1 validation error detected: Value '{env=prod}' at 'addedTags' failed",
        );
        let removed = validation_report_document(
            "1 validation error detected: Value '[env]' at 'removedTagKeys' failed",
        );
        // (case, the rendered body, the document it hands on)
        let rows: Vec<(&str, String, Option<String>)> = vec![
            (
                "a report of a map a call merges",
                serde_json::json!({ "message": merged.clone() }).to_string(),
                Some(merged.clone()),
            ),
            (
                "a report of a list of keys a call removes",
                serde_json::json!({ "message": removed.clone() }).to_string(),
                Some(removed),
            ),
            (
                "the layer's own fixed sentence",
                serde_json::json!({ "message": TAG_NOT_FOUND_MESSAGE }).to_string(),
                None,
            ),
            (
                "a sentence the serving service words itself",
                serde_json::json!({ "message": "Invalid ARN specified in the request" })
                    .to_string(),
                None,
            ),
            (
                "the document beside another member",
                serde_json::json!({ "message": merged.clone(), "__type": "BadRequestException" })
                    .to_string(),
                None,
            ),
            (
                "a body carrying no message at all",
                serde_json::json!({ "reason": merged.clone() }).to_string(),
                None,
            ),
            (
                "a message that opens and closes like a document but carries two members",
                serde_json::json!({
                    "message": "{\"message\": \"one\", \"other\": \"two\"}"
                })
                .to_string(),
                None,
            ),
            (
                "a message that opens and closes like a document and parses as nothing",
                serde_json::json!({ "message": "{\"message\": unquoted}" }).to_string(),
                None,
            ),
            ("an empty body", String::new(), None),
            (
                "a body that is a bare JSON string",
                serde_json::Value::from(merged.as_str()).to_string(),
                None,
            ),
            ("a body that is a JSON list", "[]".to_string(), None),
            ("a body that is not JSON at all", "not json".to_string(), None),
        ];

        for (case, body, handed_on) in rows {
            let got = handed_on_validation_report(body.as_bytes())
                .map(|bytes| String::from_utf8(bytes).expect("the document is text"));
            assert_eq!(
                got, handed_on,
                "case {case:?}: expected {handed_on:?} handed on out of {body:?}, got {got:?}"
            );
        }
    }
}
