// SPDX-License-Identifier: CC0-1.0

//! How the front end serving this service's business-metadata CATALOG states the two members a
//! refusal of that catalog carries its text in.
//!
//! # The rule
//!
//! The business glossaries, glossary terms, metadata form types, assets, asset types and
//! attachments of this API are served by a CATALOG behind the API's front end, and a refusal
//! of one of them is the body that catalog wrote, carried out through that front end as the
//! text of the modelled `Message` — which for a refusal about an ENTITY is that catalog's own
//! error document, `{"Message":"<sentence>"}` (written where the sentence itself is worded,
//! [`crate::state::catalog_refusal_document`]).
//!
//! Beside it, the front end reports the refusal's SENTENCE under a lowercase `message` member.
//! That member is the one an SDK reads a JSON error's text out of FIRST (botocore fills
//! `Error.Message` from `body.get("message", body.get("Message", ""))`), so whatever it holds
//! is the message every client is told this refusal states: it holds the sentence itself and
//! nothing wrapping it — so where the catalog's answer is a document, the sentence is the text
//! that document states, not the document. A refusal whose class is the whole statement — one
//! that carries no sentence at all — therefore carries no such member either, rather than one
//! holding a stand-in for the sentence it does not have.
//!
//! # Which answers it owns
//!
//! The front end carries what the catalog BEHIND it answered, so only a body that catalog
//! wrote is given the member: a failure whose class is one of the error shapes those
//! operations model ([`MODELLED_ERROR_SHAPES`]). A refusal the front end answers ITSELF —
//! the constraint envelope it renders for a request it will not pass on, which carries its
//! own lowercase `message` — is its own answer and is left exactly as it was written, which
//! is also why this layer never overwrites a `message` a body already carries.
//!
//! RECORDED, per SURFACE ([`FRONT_DOOR_OPERATIONS`]), for the reason every other table of
//! this service's surfaces is: WHICH front end answers for an operation is a property of the
//! surface and not of the error set the model declares for it — every operation of this API
//! models the same error shapes — so it cannot be read off the model. It is the WHOLE catalog
//! surface rather than the operations one recording happens to cover: an asset, an asset type
//! and a glossary are served by the one catalog behind the one front end, so a refusal of any
//! of them is carried out the same way.
//!
//! # What it leaves alone
//!
//! The status, the `__type` discriminator, the `x-amzn-errortype` header, the modelled
//! `Message` and every other member stay with the renderer that owns them, and a SUCCESS is
//! answered byte for byte as that renderer wrote it.

use aws_smithy_runtime_api::http::Response as RtResponse;

/// The operations whose refusals the front end serving the business-metadata surface reports
/// the sentence of: the assets with their attachments and iterable forms, the asset types,
/// the metadata form types, the business glossaries and their terms — the ONE list this
/// service keeps of that surface's operations ([`super::METADATA_CATALOG_OPERATIONS`]), so
/// the front end a refusal of the catalog travels out through and the dialect that refusal is
/// worded in cannot disagree about which operations the catalog serves.
///
/// RECORDED, per SURFACE — see this module's documentation. The recordings behind it are the
/// glossary, glossary-term, form-type, asset and asset-type refusals (an identifier that
/// resolves to nothing, a name already taken, a name outside what the form type surface
/// admits) and the attachment delete that resolves to nothing, which states no sentence at
/// all; the remaining calls on those same resources are listed with them, because what a
/// refusal of one of them travels through is the resource's own front end rather than one
/// call's.
pub(super) const FRONT_DOOR_OPERATIONS: &[&str] = &super::METADATA_CATALOG_OPERATIONS;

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

/// The member the sentence is carried in: the lowercase spelling of a JSON error's detail
/// member, which no error shape of this model declares — the modelled one is
/// [`MODELLED_DETAIL_MEMBER`] — and which an SDK reads before that one.
const CARRIED_DETAIL_MEMBER: &str = "message";

/// The member the model's own error shapes declare their detail text in, which is where the
/// sentence this layer carries is read from.
const MODELLED_DETAIL_MEMBER: &str = "Message";

/// The lowest status an answer of this service carries a refusal at, below which a response is
/// a success and nothing here reads it.
const FIRST_FAILURE_STATUS: u16 = 400;

/// Whether the front end that reports the refusal's sentence serves `operation`
/// ([`FRONT_DOOR_OPERATIONS`]).
pub(super) fn serves(operation: &str) -> bool {
    FRONT_DOOR_OPERATIONS.contains(&operation)
}

/// `resp` as the front end serving this surface carries it: the sentence the catalog behind it
/// stated, reported under the lowercase `message` member of that same body.
///
/// A success, a streamed body, a failure whose class is none of [`MODELLED_ERROR_SHAPES`], one
/// that states no sentence at all and a body that already carries that member are answered
/// byte for byte as the renderer wrote them — the last of which is what keeps this idempotent
/// and keeps a refusal the front end worded itself in its own words.
#[must_use]
pub(super) fn as_the_front_door_carries_it(resp: RtResponse) -> RtResponse {
    let Some(sentence) = answered_sentence(&resp) else {
        return resp;
    };
    ::service_common::error_detail_member::with_error_body_members(
        resp,
        &MODELLED_ERROR_SHAPES,
        &[(CARRIED_DETAIL_MEMBER, &sentence)],
    )
}

/// The sentence the catalog behind the front end stated for this answer: the text of its error
/// body's own [`MODELLED_DETAIL_MEMBER`], and where that text is the catalog's own error
/// DOCUMENT ([`crate::state::catalog_refusal_document`]), the sentence that document states.
///
/// `None` for a response there is no such sentence on: a success, a body that is not read back
/// in memory, one that is not a JSON object, and a refusal whose class is the whole statement
/// — which carries that member with no text or none of it at all. WHICH of those bodies the
/// member is then written on is
/// [`::service_common::error_detail_member::with_error_body_members`]'s decision, so this
/// reading and that writing cannot disagree about it.
fn answered_sentence(resp: &RtResponse) -> Option<String> {
    if resp.status().as_u16() < FIRST_FAILURE_STATUS {
        return None;
    }
    let document: ::serde_json::Value = ::serde_json::from_slice(resp.body().bytes()?).ok()?;
    let stated = document.get(MODELLED_DETAIL_MEMBER)?.as_str()?;
    Some(crate::state::sentence_of_catalog_refusal(stated))
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_smithy_types::body::SdkBody;
    use serde_json::Value;

    /// The member an awsJson error body names its error shape in, which belongs to the
    /// PROTOCOL's envelope and not to the body the service behind the front end wrote.
    const SHAPE_DISCRIMINATOR: &str = "__type";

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

    /// RULE: a refusal the catalog behind the front end answered reports its SENTENCE under the
    /// lowercase `message` member — the text itself, with nothing wrapping it, so where that
    /// catalog's answer is its own error DOCUMENT the member states the sentence that document
    /// states — while the modelled `Message` stays exactly what the catalog answered.
    ///
    /// Each row states the BODY the catalog behind the front end wrote; the body the
    /// renderer produced is that one inside the protocol's envelope, which is the
    /// discriminator beside it. The rows differ along what the rule generalises over: which
    /// modelled class the refusal is, whether the catalog answered a document or a bare
    /// sentence, what the sentence carries (a quote, a backslash, a brace — the characters a
    /// JSON string has to escape), how many members the body holds, and the status the failure
    /// is answered at.
    #[test]
    fn a_refusal_states_its_sentence_in_the_lowercase_member() {
        // (case, status, the class, the sentence, the body the catalog behind the front end
        // wrote)
        let rows: Vec<(&str, u16, &str, &str, Value)> = vec![
            (
                "an identifier that resolves to nothing",
                400,
                "EntityNotFoundException",
                "Business glossary abc not found.",
                serde_json::json!({
                    "Message": crate::state::catalog_refusal_document(
                        "Business glossary abc not found.",
                    ),
                }),
            ),
            (
                "a name already taken, whose sentence quotes it",
                400,
                "AlreadyExistsException",
                "A glossary with name 'g' already exists.",
                serde_json::json!({
                    "Message": crate::state::catalog_refusal_document(
                        "A glossary with name 'g' already exists.",
                    ),
                }),
            ),
            (
                "a clause quoting an expression, whose backslash a document escapes",
                400,
                "InvalidInputException",
                r"1 validation error detected: Value at 'name' failed to satisfy \
                        constraint: Member must satisfy regular expression pattern: ^[A-Z]\w*$",
                serde_json::json!({
                    "Message": r"1 validation error detected: Value at 'name' failed to satisfy \
                        constraint: Member must satisfy regular expression pattern: ^[A-Z]\w*$",
                }),
            ),
            (
                "a refusal carrying a second member beside its sentence",
                400,
                "EntityNotFoundException",
                "Business glossary term t not found.",
                serde_json::json!({
                    "FromFederationSource": false,
                    "Message": crate::state::catalog_refusal_document(
                        "Business glossary term t not found.",
                    ),
                }),
            ),
            (
                "an asset miss whose sentence carries a brace",
                400,
                "EntityNotFoundException",
                "Asset not found: a{b}",
                serde_json::json!({
                    "Message": crate::state::catalog_refusal_document("Asset not found: a{b}"),
                }),
            ),
            (
                "a server fault",
                500,
                "InternalServiceException",
                "the Glue glossary store is unavailable",
                serde_json::json!({ "Message": "the Glue glossary store is unavailable" }),
            ),
        ];

        for (case, status, class, sentence, written) in rows {
            let mut rendered = written.clone();
            rendered
                .as_object_mut()
                .expect("the row's body is an object")
                .insert(SHAPE_DISCRIMINATOR.to_string(), Value::String(class.to_string()));
            let answered = as_the_front_door_carries_it(response(status, &rendered.to_string()));
            assert_eq!(
                answered.status().as_u16(),
                status,
                "case {case:?}: the status is the renderer's own"
            );
            let document = decoded(&answered);
            let carried = document.get(CARRIED_DETAIL_MEMBER).and_then(Value::as_str);
            assert_eq!(
                carried,
                Some(sentence),
                "case {case:?}: expected the sentence {sentence:?} itself, got {document}"
            );
            assert_eq!(
                document.get(MODELLED_DETAIL_MEMBER),
                written.get(MODELLED_DETAIL_MEMBER),
                "case {case:?}: the modelled Message keeps what the catalog answered, \
                 got {document}"
            );
            assert_eq!(
                document.get(SHAPE_DISCRIMINATOR).and_then(Value::as_str),
                Some(class),
                "case {case:?}: the discriminator is the protocol's own, got {document}"
            );
            // Carrying the same answer out twice carries it once.
            let again = as_the_front_door_carries_it(as_the_front_door_carries_it(response(
                status,
                &rendered.to_string(),
            )));
            assert_eq!(
                decoded(&again),
                document,
                "case {case:?}: carrying the answer out twice must carry it once"
            );
        }
    }

    /// RULE: a body this layer does not own is answered byte for byte as its renderer wrote it
    /// — a success, a failure whose class these operations do not model (the constraint
    /// envelope the front end itself answers, the scaffold's 501), one that states no sentence
    /// at all, and one that already carries the member.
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
                "a refusal whose class is the whole statement",
                400,
                r#"{"__type":"EntityNotFoundException"}"#,
            ),
            (
                "a body already carrying the member beside the catalog's document",
                400,
                r#"{"__type":"EntityNotFoundException","Message":"{\"Message\":\"Business glossary abc not found.\"}","message":"Business glossary abc not found."}"#,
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

    /// RULE: the front end reports the sentence for every operation of the business-metadata
    /// catalog — its assets and asset types among them — and for no other operation of this
    /// service.
    #[test]
    fn the_front_door_serves_the_business_metadata_surface_alone() {
        for &operation in FRONT_DOOR_OPERATIONS {
            assert!(
                serves(operation),
                "case {operation:?}: the surface's own operation must be served by it"
            );
        }
        // The catalog's ASSET and ASSET TYPE operations are that surface's too, named here as
        // well as in the list above: a refusal about one of them is the same catalog's answer
        // as a refusal about a glossary.
        for operation in [
            "GetAsset",
            "GetAssetType",
            "PutAsset",
            "UpdateAsset",
            "DeleteAsset",
            "ListAssetTypes",
            "BatchGetIterableForms",
            "AssociateGlossaryTerms",
        ] {
            assert!(
                serves(operation),
                "case {operation:?}: the catalog's asset surface is served by the same front end"
            );
        }
        // One operation per OTHER surface of this service, each answering its own refusals.
        // `SearchAssets` is the catalog's own operation that is NOT among them: it is served
        // by the front end that answers in its own media type.
        for operation in [
            "GetDatabase",
            "GetTable",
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
