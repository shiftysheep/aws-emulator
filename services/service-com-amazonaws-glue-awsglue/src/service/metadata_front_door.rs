// SPDX-License-Identifier: CC0-1.0

//! The REFUSAL DOCUMENT the front end serving this service's business-metadata surface
//! carries beside the body it answered with.
//!
//! # The rule
//!
//! A refusal the business-glossary, glossary-term, metadata-form-type and attachment
//! operations answer with travels through the front end that serves that surface, and that
//! front end carries the DOCUMENT the service behind it wrote as the TEXT of a lowercase
//! `message` member, beside that document's own members. So one refusal body states its
//! sentence twice over: once in the modelled `Message` the error shape declares — the
//! sentence itself, as every refusal of this service words it — and once as the whole
//! document under `message`, which is the member an SDK reads a JSON error's text out of
//! FIRST (botocore fills `Error.Message` from `body.get("message", body.get("Message",
//! "")))`, so it reports the document where the body's own member holds the sentence). A
//! refusal whose class is the whole statement — one that carries no sentence at all —
//! therefore carries the EMPTY document, `{}`, rather than nothing.
//!
//! # Which answers it owns
//!
//! The front end carries what the service BEHIND it answered, so only a body that service
//! wrote is given the document: a failure whose class is one of the error shapes those
//! operations model ([`MODELLED_ERROR_SHAPES`]). A refusal the front end answers ITSELF —
//! the constraint envelope it renders for a request it will not pass on, which carries its
//! own lowercase `message` — is its own answer and is left exactly as it was written, which
//! is also why this layer never overwrites a `message` a body already carries.
//!
//! RECORDED, per operation ([`FRONT_DOOR_OPERATIONS`]), for the reason every other
//! per-operation table of this service is: WHICH front end answers for an operation is a
//! property of the surface and not of the error set the model declares for it — every
//! operation of this API models the same error shapes — so it cannot be read off the model.
//!
//! # What it leaves alone
//!
//! The status, the `__type` discriminator, the `x-amzn-errortype` header, the modelled
//! `Message` and every other member stay with the renderer that owns them, and a SUCCESS is
//! answered byte for byte as that renderer wrote it.

use aws_smithy_runtime_api::http::Response as RtResponse;

/// The operations whose refusals the front end serving the business-metadata surface carries
/// the answered document on: the business glossary, its terms, the metadata form types and
/// the attachments of an asset.
///
/// RECORDED, per operation — see this module's documentation. The recordings behind it are
/// the glossary, glossary-term and form-type refusals (an identifier that resolves to
/// nothing, a name already taken, a name outside what the form type surface admits) and the
/// attachment delete that resolves to nothing, whose carried document is the empty object;
/// the remaining calls on those same four resources are listed with them, because what a
/// refusal of one of them travels through is the resource's own front end rather than one
/// call's.
pub(super) const FRONT_DOOR_OPERATIONS: [&str; 16] = [
    "CreateGlossary",
    "CreateGlossaryTerm",
    "DeleteAttachment",
    "DeleteFormType",
    "DeleteGlossary",
    "DeleteGlossaryTerm",
    "GetFormType",
    "GetGlossary",
    "GetGlossaryTerm",
    "ListFormTypes",
    "ListGlossaries",
    "ListGlossaryTerms",
    "PutAttachment",
    "PutFormType",
    "UpdateGlossary",
    "UpdateGlossaryTerm",
];

/// Every error shape the operations above model, by the wire code (`__type`) it renders
/// under (`smithy_query(query="operation", operation="GetGlossary,CreateGlossaryTerm,
/// PutFormType,DeleteAttachment,ListGlossaries")`, whose error sets are these eight shapes).
///
/// The rule is keyed on THIS set, so a failure the front end itself answered — the
/// constraint validator's envelope, an authentication refusal, the scaffold's 501 — is
/// answered as its own renderer wrote it.
const MODELLED_ERROR_SHAPES: [&str; 8] = [
    "AccessDeniedException",
    "AlreadyExistsException",
    "ConcurrentModificationException",
    "ConflictException",
    "EntityNotFoundException",
    "InternalServiceException",
    "InvalidInputException",
    "ThrottlingException",
];

/// The member the carried document travels under: the lowercase spelling of a JSON error's
/// detail member, which no error shape of this model declares — the modelled one is
/// `Message` — and which an SDK reads before that one.
const CARRIED_DOCUMENT_MEMBER: &str = "message";

/// The member an awsJson error body names its error shape in, which belongs to the PROTOCOL's
/// envelope and not to the document the service behind the front end wrote.
const SHAPE_DISCRIMINATOR: &str = "__type";

/// The lowest status an answer of this service carries a refusal at, below which a response is
/// a success and nothing here reads it.
const FIRST_FAILURE_STATUS: u16 = 400;

/// Whether the front end that carries the answered document serves `operation`
/// ([`FRONT_DOOR_OPERATIONS`]).
pub(super) fn serves(operation: &str) -> bool {
    FRONT_DOOR_OPERATIONS.contains(&operation)
}

/// `resp` as the front end serving this surface carries it: the document the service behind it
/// answered with, carried as the text of the lowercase `message` member of that same body.
///
/// A success, a streamed body, a failure whose class is none of [`MODELLED_ERROR_SHAPES`] and
/// a body that already carries that member are answered byte for byte as the renderer wrote
/// them — the last of which is what keeps this idempotent and keeps a refusal the front end
/// worded itself in its own words.
#[must_use]
pub(super) fn as_the_front_door_carries_it(resp: RtResponse) -> RtResponse {
    let Some(document) = answered_document(&resp) else {
        return resp;
    };
    ::service_common::error_detail_member::with_error_body_members(
        resp,
        &MODELLED_ERROR_SHAPES,
        &[(CARRIED_DOCUMENT_MEMBER, &document)],
    )
}

/// The document the service behind the front end wrote for this answer: its error body with the
/// protocol's own discriminator taken off, as text — `{}` for a refusal that states nothing
/// about the request, which is the whole document of a body carrying no member but that
/// discriminator.
///
/// `None` for a response there is no such document on: a success, a body that is not read back
/// in memory, and one that is not a JSON object. WHICH of those bodies the member is then
/// written on is [`::service_common::error_detail_member::with_error_body_members`]'s decision,
/// so this reading and that writing cannot disagree about it.
fn answered_document(resp: &RtResponse) -> Option<String> {
    if resp.status().as_u16() < FIRST_FAILURE_STATUS {
        return None;
    }
    let mut document: ::serde_json::Value = ::serde_json::from_slice(resp.body().bytes()?).ok()?;
    document.as_object_mut()?.remove(SHAPE_DISCRIMINATOR);
    ::serde_json::to_string(&document).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_smithy_types::body::SdkBody;
    use serde_json::Value;

    /// A response at `status` carrying `body`.
    fn response(status: u16, body: &str) -> RtResponse {
        RtResponse::new(
            aws_smithy_runtime_api::http::StatusCode::try_from(status).expect("a valid status"),
            SdkBody::from(body.to_string()),
        )
    }

    /// The body of `resp` as JSON.
    fn decoded(resp: &RtResponse) -> Value {
        serde_json::from_slice(resp.body().bytes().expect("an in-memory body"))
            .expect("the body is JSON")
    }

    /// RULE: a refusal the service behind the front end answered carries that whole document as
    /// the text of the lowercase `message` member, while the modelled `Message` keeps the
    /// sentence itself.
    ///
    /// Each row states the DOCUMENT the service behind the front end wrote; the body the
    /// renderer produced is that document inside the protocol's envelope, which is the
    /// discriminator beside it. The rows differ along what the rule generalises over: which
    /// modelled class the refusal is, whether the body states a sentence at all, what the
    /// sentence carries (a quote, a backslash, a brace — the characters a document has to
    /// escape), how many members the document holds, and the status the failure is answered at.
    #[test]
    fn a_refusal_carries_the_answered_document_in_the_lowercase_member() {
        // (case, status, the class, the document the service behind the front end wrote)
        let rows: Vec<(&str, u16, &str, Value)> = vec![
            (
                "an identifier that resolves to nothing",
                400,
                "EntityNotFoundException",
                serde_json::json!({ "Message": "Business glossary abc not found." }),
            ),
            (
                "a name already taken, whose sentence quotes it",
                400,
                "AlreadyExistsException",
                serde_json::json!({ "Message": "A glossary with name 'g' already exists." }),
            ),
            (
                "a clause quoting an expression, whose backslash a document escapes",
                400,
                "InvalidInputException",
                serde_json::json!({
                    "Message": r"1 validation error detected: Value at 'name' failed to satisfy \
                        constraint: Member must satisfy regular expression pattern: ^[A-Z]\w*$",
                }),
            ),
            (
                "a refusal that states nothing about the request",
                400,
                "EntityNotFoundException",
                serde_json::json!({}),
            ),
            (
                "a refusal carrying a second member beside its sentence",
                400,
                "EntityNotFoundException",
                serde_json::json!({
                    "FromFederationSource": false,
                    "Message": "Business glossary term t not found.",
                }),
            ),
            (
                "a server fault",
                500,
                "InternalServiceException",
                serde_json::json!({ "Message": "the Glue glossary store is unavailable" }),
            ),
        ];

        for (case, status, class, written) in rows {
            let mut rendered = written.clone();
            rendered
                .as_object_mut()
                .expect("the row's document is an object")
                .insert(SHAPE_DISCRIMINATOR.to_string(), Value::String(class.to_string()));
            let answered = as_the_front_door_carries_it(response(status, &rendered.to_string()));
            assert_eq!(
                answered.status().as_u16(),
                status,
                "case {case:?}: the status is the renderer's own"
            );
            let document = decoded(&answered);
            let carried = document
                .get(CARRIED_DOCUMENT_MEMBER)
                .and_then(Value::as_str);
            let expected = written.to_string();
            assert_eq!(
                carried,
                Some(expected.as_str()),
                "case {case:?}: expected the carried document {expected:?}, got {document}"
            );
            assert_eq!(
                document.get("Message"),
                written.get("Message"),
                "case {case:?}: the modelled Message keeps the sentence itself, got {document}"
            );
            assert_eq!(
                document.get(SHAPE_DISCRIMINATOR).and_then(Value::as_str),
                Some(class),
                "case {case:?}: the discriminator is the protocol's own, got {document}"
            );
            // The document a client parses out of that member is the body the service behind
            // the front end wrote, so it parses and states the same sentence.
            let reparsed: Value = serde_json::from_str(carried.unwrap_or_default())
                .unwrap_or_else(|e| panic!("case {case:?}: the carried document must parse ({e})"));
            assert_eq!(
                reparsed.get("Message"),
                written.get("Message"),
                "case {case:?}: the carried document states the same sentence, got {reparsed}"
            );
        }
    }

    /// RULE: a body this layer does not own is answered byte for byte as its renderer wrote it
    /// — a success, a failure whose class these operations do not model (the constraint
    /// envelope the front end itself answers, the scaffold's 501), and one that already carries
    /// the member.
    #[test]
    fn a_body_the_front_door_does_not_own_is_answered_unchanged() {
        // (case, status, the body)
        let rows: &[(&str, u16, &str)] = &[
            (
                "a success whose members are the modelled output's",
                200,
                r#"{"Id":"abc","Name":"glossary"}"#,
            ),
            (
                "the constraint envelope the front end answers itself",
                400,
                r#"{"__type":"ValidationException","message":"1 validation error detected: Value at 'identifier' failed to satisfy constraint: Member must have length less than or equal to 256"}"#,
            ),
            (
                "a class these operations do not model",
                501,
                r#"{"__type":"NotImplemented","message":"not implemented in this emulator"}"#,
            ),
            (
                "a body already carrying the member",
                400,
                r#"{"__type":"EntityNotFoundException","Message":"Business glossary abc not found.","message":"{}"}"#,
            ),
            (
                "a body that is not a JSON object",
                400,
                r#"["not an object"]"#,
            ),
        ];

        for (case, status, body) in rows {
            let answered = as_the_front_door_carries_it(response(*status, body));
            assert_eq!(
                answered.body().bytes().expect("an in-memory body"),
                body.as_bytes(),
                "case {case:?}: expected the body unchanged"
            );
        }
    }

    /// RULE: the front end carries the document for the operations of the business-metadata
    /// surface and for no other operation of this service.
    #[test]
    fn the_front_door_serves_the_business_metadata_surface_alone() {
        for operation in FRONT_DOOR_OPERATIONS {
            assert!(
                serves(operation),
                "case {operation:?}: the surface's own operation must be served by it"
            );
        }
        // One operation per OTHER surface of this service, each answering its own refusals.
        for operation in [
            "GetDatabase",
            "GetTable",
            "GetAssetType",
            "GetAsset",
            "SearchAssets",
            "GetJob",
            "ListRegistries",
        ] {
            assert!(
                !serves(operation),
                "case {operation:?}: an operation of another surface states its own refusals"
            );
        }
    }
}
