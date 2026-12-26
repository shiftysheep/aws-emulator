// SPDX-License-Identifier: CC0-1.0

//! The REST error document an OBJECT STORE answers a refused download with, and the classes it
//! words such a refusal in.
//!
//! Several services hand a caller a PRESIGNED address to fetch an object from later — a Lambda
//! deployment package or layer archive, a Glue job run's or session's system log. Those
//! addresses are object-store addresses: a client follows one with a plain HTTP client or a
//! browser and no `Authorization` header, the credential travelling in the URL's own query
//! instead, and every client of such a URL — the AWS SDKs, the CLI, any S3-style fetcher, a
//! browser-side uploader — reads a refusal of it as an XML `<Error>` document carrying the
//! store's `<Code>` and `<Message>`. A refusal rendered in the announcing service's own API
//! envelope is a body such a client cannot classify at all, whatever its code says.
//!
//! The document and the sentences are the STORE's, not any one announcing service's, so they
//! live here: two services that publish such an address cannot answer the same refusal
//! differently, and neither spells the store's wording a second time.
//!
//! WHICH class a refusal is stays the announcing service's to decide, because only that service
//! knows which of its addresses is an object address and what its own authentication layer
//! reported about the request.
//!
//! Nothing here reads a credential, a secret or any state: a code and a sentence go in and a
//! response comes out.

use ::aws_smithy_runtime_api::http::{Response as RtResponse, StatusCode};
use ::aws_smithy_types::body::SdkBody;

/// The media type an `<Error>` document travels under.
pub const ERROR_DOCUMENT_MEDIA_TYPE: &str = "application/xml";

/// The status an unusable presigned credential is refused at: the store refuses every one of
/// them here and says which way it was unusable in the document's `<Code>`.
pub const UNUSABLE_CREDENTIAL_STATUS: u16 = 403;

/// The status a request that asked for query-string authorization without supplying it is
/// refused at: such a request is MALFORMED rather than unauthorized, so it is a bad request.
pub const MALFORMED_QUERY_STATUS: u16 = 400;

/// The code a request whose query attempts version 4 query-string authorization without stating
/// every parameter that presentation requires is refused with.
pub const MALFORMED_QUERY_CODE: &str = "AuthorizationQueryParametersError";

/// See [`MALFORMED_QUERY_CODE`] — the fixed sentence beside it, listing the parameters the
/// presentation REQUIRES (the fields [`crate::sigv4_presentation`] names for it) and never the
/// ones a given request was missing.
pub const MALFORMED_QUERY_MESSAGE: &str = "Query-string authentication version 4 requires the \
     X-Amz-Algorithm, X-Amz-Credential, X-Amz-Signature, X-Amz-Date, X-Amz-SignedHeaders, and \
     X-Amz-Expires parameters.";

/// The code the store answers a signature it could not verify under the credential the request
/// named — one altered after the address was handed out, and one replayed against another
/// address, because a SigV4 signature covers the path it was minted for.
pub const SIGNATURE_MISMATCH_CODE: &str = "SignatureDoesNotMatch";

/// See [`SIGNATURE_MISMATCH_CODE`] — the fixed sentence the store words that class with, which
/// points the caller at the key and the signing method rather than at the request.
pub const SIGNATURE_MISMATCH_MESSAGE: &str = "The request signature we calculated does not match \
     the signature you provided. Check your key and signing method.";

/// The code every other unusable credential is refused with.
pub const ACCESS_DENIED_CODE: &str = "AccessDenied";

/// See [`ACCESS_DENIED_CODE`] — the sentence for a fetch the store will not serve at all.
pub const ACCESS_DENIED_MESSAGE: &str = "Access Denied";

/// See [`ACCESS_DENIED_CODE`] — the sentence for an address presented after the window it states
/// has passed.
pub const REQUEST_EXPIRED_MESSAGE: &str = "Request has expired";

/// ONE refusal of a download request, in the `<Error>` document an object store answers with: its
/// `<Code>` and its `<Message>`, under [`ERROR_DOCUMENT_MEDIA_TYPE`], with the class also named
/// in the header an SDK reads an error type off.
///
/// Every code and sentence a caller passes is a constant written out beside the class it words —
/// never built from the request — and each is still output-encoded on the way into the document,
/// through the one XML escape this workspace's response encoders use.
///
/// `status` is one of the two above; a value no status can be made of is answered at
/// [`UNUSABLE_CREDENTIAL_STATUS`], so a refusal is never a panic in the request path.
#[must_use]
pub fn refusal(status: u16, code: &str, message: &str) -> RtResponse {
    let escape = ::aws_smithy_schema_server::xml_escape;
    let body = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Error><Code>{}</Code>\
         <Message>{}</Message></Error>",
        escape(code),
        escape(message),
    );
    let answered = StatusCode::try_from(status).unwrap_or_else(|_| {
        StatusCode::try_from(UNUSABLE_CREDENTIAL_STATUS)
            .expect("the refusal status of an object store is a constant")
    });
    let mut response = RtResponse::new(answered, SdkBody::from(body));
    response
        .headers_mut()
        .insert("content-type", ERROR_DOCUMENT_MEDIA_TYPE);
    response
        .headers_mut()
        .insert("x-amzn-errortype", code.to_string());
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The document states the class and its sentence, under the media type a client parses it
    /// as, for every class this module words — and a value no status can be made of is still a
    /// refusal rather than a panic.
    #[test]
    fn the_document_states_the_class_and_its_sentence() {
        // The rows are the classes an object store refuses a download with, each at the status
        // that class carries, plus a status no response can be made of.
        let cases: [(&str, u16, &str, &str, u16); 5] = [
            (
                "a signature that does not verify",
                UNUSABLE_CREDENTIAL_STATUS,
                SIGNATURE_MISMATCH_CODE,
                SIGNATURE_MISMATCH_MESSAGE,
                UNUSABLE_CREDENTIAL_STATUS,
            ),
            (
                "a fetch the store will not serve",
                UNUSABLE_CREDENTIAL_STATUS,
                ACCESS_DENIED_CODE,
                ACCESS_DENIED_MESSAGE,
                UNUSABLE_CREDENTIAL_STATUS,
            ),
            (
                "an address whose window has passed",
                UNUSABLE_CREDENTIAL_STATUS,
                ACCESS_DENIED_CODE,
                REQUEST_EXPIRED_MESSAGE,
                UNUSABLE_CREDENTIAL_STATUS,
            ),
            (
                "a presentation stating less than it requires",
                MALFORMED_QUERY_STATUS,
                MALFORMED_QUERY_CODE,
                MALFORMED_QUERY_MESSAGE,
                MALFORMED_QUERY_STATUS,
            ),
            (
                "a status no response can be made of",
                7,
                ACCESS_DENIED_CODE,
                ACCESS_DENIED_MESSAGE,
                UNUSABLE_CREDENTIAL_STATUS,
            ),
        ];
        for (case, status, code, message, answered) in cases {
            let response = refusal(status, code, message);
            assert_eq!(
                response.status().as_u16(),
                answered,
                "case {case:?}: expected HTTP {answered}, got {}",
                response.status().as_u16()
            );
            assert_eq!(
                response.headers().get("content-type"),
                Some(ERROR_DOCUMENT_MEDIA_TYPE),
                "case {case:?}: the refusal travels as {ERROR_DOCUMENT_MEDIA_TYPE}, got {:?}",
                response.headers().get("content-type")
            );
            assert_eq!(
                response.headers().get("x-amzn-errortype"),
                Some(code),
                "case {case:?}: the class is named in the header too, got {:?}",
                response.headers().get("x-amzn-errortype")
            );
            let document = String::from_utf8_lossy(response.body().bytes().unwrap_or_default());
            assert!(
                document.contains(&format!("<Code>{code}</Code>")),
                "case {case:?}: expected the class {code}, got {document}"
            );
            assert!(
                document.contains(&format!("<Message>{message}</Message>")),
                "case {case:?}: expected the sentence {message:?}, got {document}"
            );
        }
    }

    /// A value carrying XML metacharacters is ENCODED into the document rather than closing an
    /// element: the callers pass constants, and the encoding holds whatever they pass.
    #[test]
    fn a_value_is_encoded_into_the_document() {
        let response = refusal(UNUSABLE_CREDENTIAL_STATUS, ACCESS_DENIED_CODE, "a < b & c > d");
        let document = String::from_utf8_lossy(response.body().bytes().unwrap_or_default());
        assert!(
            document.contains("a &lt; b &amp; c &gt; d"),
            "case \"a sentence carrying metacharacters\": expected it encoded, got {document}"
        );
    }
}
