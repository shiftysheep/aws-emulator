// SPDX-License-Identifier: CC0-1.0

//! The SERIALIZATION a front door of an AWS QUERY api answers in, when the caller asked for
//! another one.
//!
//! The query protocol's own serialization is XML: a success is
//! `<{Operation}Response><{Operation}Result>…</{Operation}Result><ResponseMetadata>…` and a
//! failure is `<ErrorResponse><Error><Type/><Code/><Message/></Error><RequestId/>`. That is
//! what a request which asks for nothing in particular — an SDK's, which sends no `Accept` or
//! `*/*` — is answered with.
//!
//! A request that ASKS for `application/json` is answered the same document serialized as
//! JSON instead. TWO front doors of this tree owe that negotiation, which is why it is
//! written here once rather than in each:
//!
//! * a service whose protocol IS `awsQuery` and whose callers include code that signs its
//!   requests by hand — without an SDK, and so without an XML parser;
//! * a service that MIGRATED off that protocol (its model declares a JSON protocol with the
//!   `awsQueryCompatible` modifier beside it) and still serves the query request form for the
//!   clients that kept sending it: an old SDK reads the XML that form has always answered,
//!   while a caller that asks for JSON — an API Gateway integration whose configuration maps
//!   `application/json` onto the integration request's `Accept` — reads the same envelope as a
//!   JSON document.
//!
//! # What the JSON document is
//!
//! The DOCUMENT is the one the XML carries, so no value is invented, defaulted or re-derived
//! here: an element's text is its value, an element with children is the object of those
//! children, and a name the element repeats is the array of what each of them holds. Every
//! value is therefore the TEXT the document states it in. A SUCCESS is named by its own
//! response element, the member every answer of a query api states its result under —
//! `{"{Operation}Response":{"{Operation}Result":{…},"ResponseMetadata":{"RequestId":"…"}}}` —
//! and a FAILURE is the members of the error envelope,
//! `{"Error":{"Type":"…","Code":"…","Message":"…"},"RequestId":"…"}`, because
//! `<ErrorResponse>` is the protocol's XML framing of a failure rather than a member of it:
//! what a client reads a refusal off is the `Error` and the `RequestId` that envelope carries.
//!
//! What the JSON document does NOT carry is the protocol's own LIST and MAP FRAMING, because
//! that framing is how XML spells a collection and not a member of the result. A wrapped list
//! is `<Name><member>…</member><member>…</member></Name>` on this wire — the item element is
//! the `@xmlName` of the list's own member, `member` where the model declares none — and a
//! wrapped map is `<Name><entry><key>…</key><value>…</value></entry>…</Name>`, so the JSON
//! document carries the ARRAY of what each item holds and the OBJECT each pair keys,
//! `{"Topics":[{"TopicArn":"…"}]}` and `{"Attributes":{"…":"…"}}`. A collection the model
//! declares `@xmlFlattened` already arrives as repeated sibling elements and is the array a
//! repeated name is.
//!
//! Nothing but the body and the media type is touched: the status, every other header and the
//! document's own elements stay with whatever rendered them, and a response that is not an
//! XML document (a body the renderer streamed, bytes that are no document) is handed back
//! exactly as it came.
//!
//! # Where it is applied
//!
//! A front door reaches it two ways, and both are needed, because a request of one caller must
//! not be answered XML by one layer and JSON by another:
//!
//! * [`as_negotiated`], for the answer an operation (or a layer in front of one) produced;
//! * [`NegotiatedJsonDefinition`], the definition wrapper, for the responses the router renders
//!   OUTSIDE the dispatch path — a request naming no modelled operation, a transport-level
//!   failure, and a refusal taken before any operation ran.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_types::body::SdkBody;
use smithy_server_runtime::{
    ErasedServiceDefinition, OperationRoutingTable, ServerHttpProtocol, ServiceIdentity,
};

use crate::xml_document::Element;

/// The media type a caller asks for to be answered JSON, and the one such an answer
/// announces.
pub const JSON_MEDIA_TYPE: &str = "application/json";

/// The header a request states the serializations it can read in.
const ACCEPT: &str = "accept";

/// The media types a query front door's own renderers announce an XML document under
/// (`vendor/smithy-schema-server/src/query.rs` stamps `text/xml` on a serialized body and on
/// an error envelope), plus the other spelling of the same document, so a response carrying
/// one of them is the document this module re-serializes and anything else is left alone.
const XML_MEDIA_TYPES: &[&str] = &["text/xml", "application/xml"];

/// The root element of the `awsQuery` ERROR document, which is the protocol's XML FRAMING of
/// a failure rather than a member of it: the failure itself is the `<Error>` beside the
/// `<RequestId>` inside it.
const ERROR_ENVELOPE: &str = "ErrorResponse";

/// Whether `request` asked to be answered `application/json`.
///
/// Only an EXPLICIT ask counts: a request that sends no `Accept`, or one that accepts
/// anything (`*/*`, which is what an SDK and a command-line client send), has asked for no
/// serialization in particular and is answered the protocol's own. The header is a list of
/// media ranges with parameters, and a client may send it as several field lines, so every
/// value is read and each entry is matched without its parameters and case-insensitively, as
/// HTTP compares a media type.
#[must_use]
pub fn asks_for_json(request: &RtRequest) -> bool {
    request.headers().get_all(ACCEPT).any(value_asks_for_json)
}

/// The same reading over ONE `Accept` field value, for a caller that holds the value rather
/// than the request it travels on — an API Gateway `AWS` integration, whose `Accept` is the
/// one its `requestParameters` map onto the integration request.
///
/// A value that names JSON among its media ranges asks for it; one that names only other
/// types, or accepts anything (`*/*`), asks for no serialization in particular.
#[must_use]
pub fn value_asks_for_json(accepted: &str) -> bool {
    accepted.split(',').any(is_json_media_range)
}

/// Whether one entry of an `Accept` list names JSON itself.
fn is_json_media_range(range: &str) -> bool {
    range
        .split(';')
        .next()
        .map(str::trim)
        .is_some_and(|media_type| media_type.eq_ignore_ascii_case(JSON_MEDIA_TYPE))
}

/// `resp` as the serialization `request` asked for: the same document as JSON when it asked
/// for JSON, and `resp` itself otherwise.
///
/// Idempotent and total — a response that is already JSON, one whose body is not an XML
/// document, and one whose renderer announced no XML media type are all handed back
/// untouched — so every response can be passed through without the caller having to know
/// which ones carry a document.
///
/// For the answer of a MODELLED call, [`as_negotiated_result`] names every member that call's
/// result declares; this one re-serializes only what the document carries, which is what a
/// response rendered outside a modelled call (a routing failure, a refusal taken ahead of one)
/// has.
#[must_use]
pub fn as_negotiated(request: &RtRequest, resp: RtResponse) -> RtResponse {
    as_negotiated_result(request, resp, None)
}

/// The same negotiation for the answer of a MODELLED call, whose `result` is that operation's
/// output shape.
///
/// The JSON document then names every member that result DECLARES, not only the ones the XML
/// document carried: a serialization of the modelled output states a member it has no value
/// for rather than leaving it out, so an absent optional member is `null` and a collection the
/// protocol spelled as an empty element is the empty array or object it stands for. That is
/// what lets a client read a member off every answer — a paginated listing's continuation
/// token off its last page included — rather than having to tell an absent member from a
/// misspelled one.
#[must_use]
pub fn as_negotiated_result(
    request: &RtRequest,
    mut resp: RtResponse,
    result: Option<&::aws_smithy_schema::Schema>,
) -> RtResponse {
    if !asks_for_json(request) {
        return resp;
    }
    let Some(document) = json_document_of(&resp, result) else {
        return resp;
    };
    let length = document.len();
    *resp.body_mut() = SdkBody::from(document);
    resp.headers_mut().insert("content-type", JSON_MEDIA_TYPE);
    // Only a response that already states its length gets the new one: a renderer that left
    // the framing to the transport keeps doing so.
    if resp.headers().get("content-length").is_some() {
        resp.headers_mut()
            .insert("content-length", length.to_string());
    }
    resp
}

/// The JSON serialization of the document `resp` carries, or `None` when it carries none to
/// re-serialize: a response announced under no XML media type, a body the renderer streamed,
/// and bytes that are no XML document.
#[must_use]
pub fn json_document(resp: &RtResponse) -> Option<String> {
    json_document_of(resp, None)
}

/// [`json_document`] for the answer of a modelled call, whose `result` names the members that
/// answer declares (see [`as_negotiated_result`]).
#[must_use]
pub fn json_document_of(
    resp: &RtResponse,
    result: Option<&::aws_smithy_schema::Schema>,
) -> Option<String> {
    let announced = resp.headers().get("content-type")?;
    let announced = announced.split(';').next().map(str::trim)?;
    if !XML_MEDIA_TYPES
        .iter()
        .any(|media_type| announced.eq_ignore_ascii_case(media_type))
    {
        return None;
    }
    let root = crate::xml_document::read(resp.body().bytes()?).ok()?;
    let value = as_document(&root);
    // A FAILURE's document is the members of the error envelope — the `Error` and the
    // `RequestId` — because that envelope element is the protocol's XML framing and not a
    // member of what it carries; a SUCCESS is named by its own response element, which is
    // the member every answer of a query api states its result under.
    if root.name == ERROR_ENVELOPE {
        return Some(value.to_string());
    }
    let mut document = ::serde_json::Map::new();
    document.insert(root.name.clone(), value);
    if let Some(result) = result {
        name_every_result_member(&mut document, &root.name, result);
    }
    Some(::serde_json::Value::Object(document).to_string())
}

/// The suffix the `awsQuery` envelope names a RESPONSE element with, and the one it names the
/// RESULT element inside it with: `<{Operation}Response><{Operation}Result>…`, which is the
/// envelope that protocol states every served call in.
const RESPONSE_ELEMENT_SUFFIX: &str = "Response";
const RESULT_ELEMENT_SUFFIX: &str = "Result";

/// Name in `document` every member `result` declares, under the result element of the envelope
/// rooted at `root` (see [`as_negotiated_result`]).
///
/// A member the XML document carried keeps the value it carried; one it did not is the value an
/// answer with nothing for it states — the empty array for a declared list, the empty object for
/// a declared map, and `null` for everything else, because an element with no children is how
/// this protocol spells a collection with no items.
fn name_every_result_member(
    document: &mut ::serde_json::Map<String, ::serde_json::Value>,
    root: &str,
    result: &::aws_smithy_schema::Schema,
) {
    let Some(stem) = root.strip_suffix(RESPONSE_ELEMENT_SUFFIX) else {
        return;
    };
    let declared: Vec<(String, ::serde_json::Value)> = result
        .members()
        .iter()
        .filter_map(|member| Some((document_member_name(member)?.to_string(), unstated(member))))
        .collect();
    if declared.is_empty() {
        return;
    }
    let Some(::serde_json::Value::Object(response)) = document.get_mut(root) else {
        return;
    };
    let named = response
        .entry(format!("{stem}{RESULT_ELEMENT_SUFFIX}"))
        .or_insert_with(|| ::serde_json::Value::Object(::serde_json::Map::new()));
    // A result element the renderer wrote with no children at all carries the empty text, which
    // is how an answer whose every member is unstated arrives.
    if named.as_str() == Some("") {
        *named = ::serde_json::Value::Object(::serde_json::Map::new());
    }
    let ::serde_json::Value::Object(members) = named else {
        return;
    };
    for (name, nothing) in declared {
        // A member the document carried as the empty text is a COLLECTION with no items where
        // the model declares one, which is the array or object it stands for.
        let empty_collection = members.get(&name).and_then(::serde_json::Value::as_str)
            == Some("")
            && !nothing.is_null();
        if empty_collection {
            members.insert(name, nothing);
            continue;
        }
        members.entry(name).or_insert(nothing);
    }
}

/// The name a structure member is carried under: its `@xmlName` else its member name — the
/// resolution this protocol prescribes, and the name the document already carries it under.
fn document_member_name(member: &::aws_smithy_schema::Schema) -> Option<&str> {
    member
        .xml_name()
        .map(|name| name.value())
        .or_else(|| member.member_name())
}

/// The value an answer that states nothing for `member` carries: the empty array for a declared
/// list, the empty object for a declared map, and `null` for every other shape.
fn unstated(member: &::aws_smithy_schema::Schema) -> ::serde_json::Value {
    match member.shape_type() {
        ::aws_smithy_schema::ShapeType::List => ::serde_json::Value::Array(Vec::new()),
        ::aws_smithy_schema::ShapeType::Map => {
            ::serde_json::Value::Object(::serde_json::Map::new())
        }
        _ => ::serde_json::Value::Null,
    }
}

/// The element a WRAPPED list carries each of its items in: the `@xmlName` of the list's own
/// member, which is `member` for a list whose model declares none — the name every collection
/// of the services this module serves arrives under.
const LIST_ITEM_ELEMENT: &str = "member";

/// The element a WRAPPED map carries each of its pairs in, and the two elements one pair holds.
const MAP_ENTRY_ELEMENT: &str = "entry";
const MAP_KEY_ELEMENT: &str = "key";
const MAP_VALUE_ELEMENT: &str = "value";

/// `element` as the JSON document its tree carries, with the query protocol's own list and map
/// FRAMING removed (see the [module docs](self)).
///
/// An element with no children is the TEXT it holds; one whose children are the items of a
/// wrapped list is the ARRAY of what each item holds; one whose children are the pairs of a
/// wrapped map is the OBJECT those pairs key; and anything else is the object of its children,
/// where a name the element repeats is the array of what each of them holds — which is how a
/// `@xmlFlattened` collection arrives.
fn as_document(element: &Element) -> ::serde_json::Value {
    if element.children.is_empty() {
        return ::serde_json::Value::String(element.text.clone());
    }
    if let Some(items) = as_list(element) {
        return items;
    }
    if let Some(pairs) = as_map(element) {
        return pairs;
    }
    let mut members = ::serde_json::Map::new();
    for child in &element.children {
        let value = as_document(child);
        match members.get_mut(&child.name) {
            // The second element of a repeated name turns what was read into the array the
            // protocol means by repeating it.
            Some(::serde_json::Value::Array(values)) => values.push(value),
            Some(held) => {
                let first = held.clone();
                members.insert(
                    child.name.clone(),
                    ::serde_json::Value::Array(vec![first, value]),
                );
            }
            None => {
                members.insert(child.name.clone(), value);
            }
        }
    }
    ::serde_json::Value::Object(members)
}

/// The array a WRAPPED list carries, or `None` for an element that is not one: every child of
/// such an element is one item, named by the item element and nothing else.
fn as_list(element: &Element) -> Option<::serde_json::Value> {
    if !element
        .children
        .iter()
        .all(|child| child.name == LIST_ITEM_ELEMENT)
    {
        return None;
    }
    Some(::serde_json::Value::Array(
        element.children.iter().map(as_document).collect(),
    ))
}

/// The object a WRAPPED map keys, or `None` for an element that is not one: every child of
/// such an element is one pair, named by the entry element and holding the pair's key.
///
/// A pair carrying no `<value>` keys the empty text, which is the value the document states
/// for it — the same reading an element with no text carries everywhere here.
fn as_map(element: &Element) -> Option<::serde_json::Value> {
    if !element
        .children
        .iter()
        .all(|child| child.name == MAP_ENTRY_ELEMENT && child.child(MAP_KEY_ELEMENT).is_some())
    {
        return None;
    }
    let mut members = ::serde_json::Map::new();
    for entry in &element.children {
        let key = entry.child(MAP_KEY_ELEMENT)?.text.clone();
        let value = entry
            .child(MAP_VALUE_ELEMENT)
            .map_or_else(|| ::serde_json::Value::String(String::new()), as_document);
        members.insert(key, value);
    }
    Some(::serde_json::Value::Object(members))
}

/// A service's model-derived half with the responses the router renders OUTSIDE the dispatch
/// path answered in the serialization the request asked for (see the [module docs](self)).
///
/// Identity, the routing table and the protocol come from the wrapped definition untouched —
/// nothing model-derived is restated here. Generic over that definition rather than over an
/// engine, so this wrapper names no engine type.
pub struct NegotiatedJsonDefinition<D> {
    inner: D,
}

impl<D: ErasedServiceDefinition> NegotiatedJsonDefinition<D> {
    /// Wrap a definition, so what it renders is answered in the serialization the request
    /// asked for.
    pub fn new(inner: D) -> Self {
        Self { inner }
    }

    /// The definition this wraps, for a service that asks it a question of its OWN rather than
    /// one of the definition seam — whether the generated routing table can serve a request
    /// ([`crate::query_error_envelope::RequestIdEnvelopeDefinition::routes`]), which is what
    /// decides whether such a service claims it for its operation wrapper.
    pub fn inner(&self) -> &D {
        &self.inner
    }
}

impl<D: ErasedServiceDefinition> ErasedServiceDefinition for NegotiatedJsonDefinition<D> {
    fn identity(&self) -> &ServiceIdentity {
        self.inner.identity()
    }

    fn protocol(&self) -> &dyn ServerHttpProtocol {
        self.inner.protocol()
    }

    fn routing_table(&self) -> &OperationRoutingTable {
        self.inner.routing_table()
    }

    fn routing_error_response(&self, req: &RtRequest) -> RtResponse {
        as_negotiated(req, self.inner.routing_error_response(req))
    }

    fn framework_error_response(
        &self,
        error: ::aws_smithy_schema_server::ProtocolError,
        req: &RtRequest,
    ) -> RtResponse {
        as_negotiated(req, self.inner.framework_error_response(error, req))
    }

    fn refusal_response(
        &self,
        error: ::aws_smithy_schema_server::ProtocolError,
        chosen: Option<::smithy_server_runtime::Refused>,
        req: &RtRequest,
    ) -> RtResponse {
        as_negotiated(req, self.inner.refusal_response(error, chosen, req))
    }

    fn wire_protocol(&self, req: &RtRequest) -> ::smithy_server_runtime::WireProtocol<'_> {
        self.inner.wire_protocol(req)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_smithy_runtime_api::http::StatusCode;

    /// A request asking for `accepted`, if anything.
    fn asking(accepted: Option<&str>) -> RtRequest {
        let mut request = RtRequest::new(SdkBody::from("Action=SendMessage"));
        if let Some(accepted) = accepted {
            request.headers_mut().insert("accept", accepted.to_string());
        }
        request
    }

    /// One response, as a renderer hands it over.
    fn rendered(status: u16, media_type: Option<&str>, body: &str) -> RtResponse {
        let mut resp = RtResponse::new(
            StatusCode::try_from(status).expect("the status is valid"),
            SdkBody::from(body.to_string()),
        );
        if let Some(media_type) = media_type {
            resp.headers_mut()
                .insert("content-type", media_type.to_string());
        }
        resp
    }

    /// The body of a response, as text.
    fn body_of(resp: &RtResponse) -> String {
        String::from_utf8(resp.body().bytes().expect("an in-memory body").to_vec())
            .expect("a UTF-8 body")
    }

    /// The two documents a query front door renders.
    const SUCCESS: &str = "<SendMessageResponse><SendMessageResult><MessageId>m-1</MessageId>\
                           <MD5OfMessageBody>d</MD5OfMessageBody></SendMessageResult>\
                           <ResponseMetadata><RequestId>r-1</RequestId></ResponseMetadata>\
                           </SendMessageResponse>";
    const REFUSAL: &str = "<ErrorResponse><Error><Type>Sender</Type>\
                           <Code>MissingParameter</Code><Message>The request must contain the \
                           parameter MessageGroupId.</Message></Error><RequestId>r-2</RequestId>\
                           </ErrorResponse>";

    /// RULE: a request that asks for `application/json` is answered the same document
    /// serialized as JSON — the success named by its own response element and the failure by
    /// the members of its error envelope — and one that asks for nothing in particular keeps
    /// the protocol's own XML.
    ///
    /// The rows differ along which document the response carries and how the request states
    /// what it accepts.
    #[test]
    fn a_request_asking_for_json_is_answered_the_same_document_as_json() {
        let success = ::serde_json::json!({
            "SendMessageResponse": {
                "SendMessageResult": {"MessageId": "m-1", "MD5OfMessageBody": "d"},
                "ResponseMetadata": {"RequestId": "r-1"},
            },
        });
        let refusal = ::serde_json::json!({
            "Error": {
                "Type": "Sender",
                "Code": "MissingParameter",
                "Message": "The request must contain the parameter MessageGroupId.",
            },
            "RequestId": "r-2",
        });
        // (case, what the request accepts, the document rendered, its status, the JSON owed)
        type Row<'a> = (
            &'a str,
            Option<&'a str>,
            &'a str,
            u16,
            Option<::serde_json::Value>,
        );
        let rows: Vec<Row<'_>> = vec![
            (
                "a served call asked for as JSON",
                Some(JSON_MEDIA_TYPE),
                SUCCESS,
                200,
                Some(success.clone()),
            ),
            (
                "a refusal asked for as JSON",
                Some(JSON_MEDIA_TYPE),
                REFUSAL,
                400,
                Some(refusal.clone()),
            ),
            (
                "JSON with a quality parameter",
                Some("application/json; q=0.9"),
                REFUSAL,
                400,
                Some(refusal.clone()),
            ),
            (
                "JSON beside another type",
                Some("text/plain, application/json"),
                SUCCESS,
                200,
                Some(success.clone()),
            ),
            ("no header at all", None, SUCCESS, 200, None),
            ("anything at all", Some("*/*"), SUCCESS, 200, None),
            ("another type alone", Some("text/xml"), SUCCESS, 200, None),
        ];

        for (case, accepted, document, status, owed) in rows {
            let answered = as_negotiated(
                &asking(accepted),
                rendered(status, Some("text/xml"), document),
            );
            assert_eq!(
                answered.status().as_u16(),
                status,
                "case {case:?}: the status must not change"
            );
            match owed {
                Some(expected) => {
                    assert_eq!(
                        answered.headers().get("content-type"),
                        Some(JSON_MEDIA_TYPE),
                        "case {case:?}: expected the media type the caller asked for, got {:?}",
                        answered.headers().get("content-type")
                    );
                    let parsed: ::serde_json::Value =
                        ::serde_json::from_str(&body_of(&answered)).expect("the answer is JSON");
                    assert_eq!(
                        parsed,
                        expected,
                        "case {case:?}: expected the document the XML carries, got {}",
                        body_of(&answered)
                    );
                }
                None => assert_eq!(
                    (
                        answered.headers().get("content-type"),
                        body_of(&answered).as_str()
                    ),
                    (Some("text/xml"), document),
                    "case {case:?}: a request asking for no serialization in particular keeps \
                     the protocol's own"
                ),
            }
        }
    }

    /// A response that carries no XML document to re-serialize is handed back exactly as it
    /// came, however the request asked: a body of another media type, and bytes that are no
    /// document at all.
    #[test]
    fn a_response_that_carries_no_document_is_untouched() {
        for (case, media_type, body) in [
            ("a JSON body", Some(JSON_MEDIA_TYPE), "{\"already\":true}"),
            ("a body announced under no media type", None, "<Response/>"),
            ("bytes that are no document", Some("text/xml"), "not xml <"),
        ] {
            let answered = as_negotiated(
                &asking(Some(JSON_MEDIA_TYPE)),
                rendered(200, media_type, body),
            );
            assert_eq!(
                (answered.headers().get("content-type"), body_of(&answered)),
                (media_type, body.to_string()),
                "case {case:?}: expected the response to be handed back as it came"
            );
        }
    }

    /// RULE: the JSON document carries the result's MEMBERS and not the query protocol's own
    /// collection framing — a wrapped list's item elements are the array of what each item
    /// holds, and a wrapped map's `<entry>` pairs are the object those pairs key — while a
    /// collection the model flattens arrives as repeated siblings and is that same array.
    ///
    /// The rows differ along what the rule generalises over: the collection's kind (a wrapped
    /// list of structures, of scalars, of one item, a wrapped map, a flattened list), the
    /// COUNT it carries, how deeply it nests, and the shapes that are NOT collections at all
    /// (a structure, a scalar, a structure carrying a pair element that is no map entry).
    #[test]
    fn the_json_document_drops_the_protocols_collection_framing() {
        // (case, the document rendered, the JSON it carries)
        let rows: &[(&str, &str, ::serde_json::Value)] = &[
            (
                "a wrapped list of structures, as a paginated listing answers one",
                "<ListTopicsResponse><ListTopicsResult><Topics>\
                 <member><TopicArn>arn:aws:sns:us-east-1:1:a</TopicArn></member>\
                 <member><TopicArn>arn:aws:sns:us-east-1:1:b</TopicArn></member>\
                 </Topics><NextToken>2</NextToken></ListTopicsResult>\
                 <ResponseMetadata><RequestId>r-1</RequestId></ResponseMetadata>\
                 </ListTopicsResponse>",
                ::serde_json::json!({
                    "ListTopicsResponse": {
                        "ListTopicsResult": {
                            "Topics": [
                                { "TopicArn": "arn:aws:sns:us-east-1:1:a" },
                                { "TopicArn": "arn:aws:sns:us-east-1:1:b" },
                            ],
                            "NextToken": "2",
                        },
                        "ResponseMetadata": { "RequestId": "r-1" },
                    },
                }),
            ),
            (
                "a wrapped list holding exactly one item, which is still a list",
                "<ListTopicsResponse><ListTopicsResult><Topics>\
                 <member><TopicArn>arn:aws:sns:us-east-1:1:only</TopicArn></member>\
                 </Topics></ListTopicsResult></ListTopicsResponse>",
                ::serde_json::json!({
                    "ListTopicsResponse": {
                        "ListTopicsResult": {
                            "Topics": [{ "TopicArn": "arn:aws:sns:us-east-1:1:only" }],
                        },
                    },
                }),
            ),
            (
                "a wrapped list of scalars",
                "<ListResponse><ListResult><Numbers><member>+15550100</member>\
                 <member>+15550101</member></Numbers></ListResult></ListResponse>",
                ::serde_json::json!({
                    "ListResponse": {
                        "ListResult": { "Numbers": ["+15550100", "+15550101"] },
                    },
                }),
            ),
            (
                "a wrapped map, as an attribute read answers one",
                "<GetTopicAttributesResponse><GetTopicAttributesResult><Attributes>\
                 <entry><key>DisplayName</key><value>orders</value></entry>\
                 <entry><key>SubscriptionsConfirmed</key><value>2</value></entry>\
                 </Attributes></GetTopicAttributesResult></GetTopicAttributesResponse>",
                ::serde_json::json!({
                    "GetTopicAttributesResponse": {
                        "GetTopicAttributesResult": {
                            "Attributes": {
                                "DisplayName": "orders",
                                "SubscriptionsConfirmed": "2",
                            },
                        },
                    },
                }),
            ),
            (
                "a wrapped map whose pair carries no value element",
                "<GetTopicAttributesResponse><GetTopicAttributesResult><Attributes>\
                 <entry><key>DisplayName</key></entry>\
                 </Attributes></GetTopicAttributesResult></GetTopicAttributesResponse>",
                ::serde_json::json!({
                    "GetTopicAttributesResponse": {
                        "GetTopicAttributesResult": {
                            "Attributes": { "DisplayName": "" },
                        },
                    },
                }),
            ),
            (
                "a flattened list, which arrives as repeated siblings",
                "<ReceiveMessageResponse><ReceiveMessageResult>\
                 <Message><MessageId>m-1</MessageId></Message>\
                 <Message><MessageId>m-2</MessageId></Message>\
                 </ReceiveMessageResult></ReceiveMessageResponse>",
                ::serde_json::json!({
                    "ReceiveMessageResponse": {
                        "ReceiveMessageResult": {
                            "Message": [{ "MessageId": "m-1" }, { "MessageId": "m-2" }],
                        },
                    },
                }),
            ),
            (
                "a structure, which is no collection and keeps every member it names",
                "<CreateTopicResponse><CreateTopicResult>\
                 <TopicArn>arn:aws:sns:us-east-1:1:a</TopicArn></CreateTopicResult>\
                 </CreateTopicResponse>",
                ::serde_json::json!({
                    "CreateTopicResponse": {
                        "CreateTopicResult": { "TopicArn": "arn:aws:sns:us-east-1:1:a" },
                    },
                }),
            ),
            (
                "a structure carrying an entry element that keys nothing, which is no map",
                "<GetResponse><GetResult><Pairs><entry><name>a</name></entry></Pairs>\
                 </GetResult></GetResponse>",
                ::serde_json::json!({
                    "GetResponse": {
                        "GetResult": { "Pairs": { "entry": { "name": "a" } } },
                    },
                }),
            ),
        ];
        for (case, document, expected) in rows {
            let answered = as_negotiated(
                &asking(Some(JSON_MEDIA_TYPE)),
                rendered(200, Some("text/xml"), document),
            );
            let body = body_of(&answered);
            let read: ::serde_json::Value = ::serde_json::from_str(&body)
                .unwrap_or_else(|error| panic!("case {case:?}: {error}: {body}"));
            assert_eq!(
                &read, expected,
                "case {case:?}: expected {expected}, got {read}"
            );
        }
    }
}
