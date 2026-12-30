// SPDX-License-Identifier: CC0-1.0

//! The refusal this API serves as a SENTENCE rather than as an error document.
//!
//! # What the wire shows
//!
//! Every modelled answer of this service is a JSON document, and the framework's `restJson1`
//! renderer writes a refusal as the error shape's own members — `{"message":"…"}` — under the
//! JSON media type. One refusal of this API is not served that way: the read of one security
//! group it will not resolve answers the sentence ALONE as the whole body, under a text media
//! type.
//!
//! ```text
//! HTTP/1.1 401 Unauthorized
//! content-type: text/html; charset=utf-8
//!
//! invalid security group request
//! ```
//!
//! A client reads that refusal as TEXT: handed a JSON object instead, it either fails to
//! parse the body or reports the whole envelope as the message, and media-type sniffing in
//! SDK middleware routes the response down the wrong decoder.
//!
//! # What it reaches, and what it deliberately does not
//!
//! One operation's one refusal at a time, exactly as [`crate::service::untyped_refusal`]
//! does: [`as_sentence`] is applied to the STATUS that refusal travels at, for the one
//! operation the service fronts with it ([`crate::service`]). Every other answer of that
//! operation — a success, a refusal of another class — and every answer of every other
//! operation keeps the document its renderer wrote.
//!
//! The status, the sentence itself and every other header stay exactly as the framework
//! rendered them: the sentence served is the one the service states for that refusal, written
//! only where the rendered document states that very sentence — so no prose a caller
//! influenced can reach a body served under a text media type. The service's response envelope
//! is applied LAST, after the body is rewritten, because its entity tag is a function of the
//! bytes the client receives.

use aws_smithy_runtime_api::http::Response as RtResponse;
use aws_smithy_types::body::SdkBody;
use serde_json::Value;

/// The media type the sentence travels under, as the recorded wire announces it.
pub const SENTENCE_MEDIA_TYPE: &str = "text/html; charset=utf-8";

/// The response header carrying the media type.
const CONTENT_TYPE: &str = "content-type";

/// The header a renderer announces a body's length in, which has to be corrected when the
/// body is rewritten under it.
const CONTENT_LENGTH: &str = "content-length";

/// The member the framework's error renderer states a refusal's prose in, which is the
/// sentence this refusal serves as its whole body: the member every error shape of this
/// service declares it in.
const MESSAGE_MEMBER: &str = "message";

/// `resp` as this API answers the refusal `sentence_status` identifies: `sentence` as the
/// WHOLE body, under [`SENTENCE_MEDIA_TYPE`].
///
/// Any other response — a success, a refusal of another class — is handed back exactly as its
/// renderer wrote it: status, headers and every body byte. So is one at that status whose
/// rendered document states anything OTHER than `sentence`: the refusal this rule covers is
/// entirely FIXED text, so a document carrying different prose is a different answer and keeps
/// the form its renderer gave it. That is also what keeps request-derived text out of a body
/// served under a text media type — the bytes written here are the service's own constant and
/// never a value a caller influenced.
#[must_use]
pub fn as_sentence(mut resp: RtResponse, sentence_status: u16, sentence: &str) -> RtResponse {
    if resp.status().as_u16() != sentence_status {
        return resp;
    }
    {
        // An error body is built in memory by its renderer, so these bytes are readable
        // here; a streamed body is not an error body and is left alone.
        let Some(bytes) = resp.body().bytes() else {
            return resp;
        };
        if stated_sentence(bytes).as_deref() != Some(sentence) {
            return resp;
        }
    }
    let _ = resp
        .headers_mut()
        .try_insert(CONTENT_TYPE, SENTENCE_MEDIA_TYPE);
    // Only a renderer that announced a length needs it corrected; the framework's error
    // renderers set `content-type` alone and leave framing to the transport.
    if resp.headers().get(CONTENT_LENGTH).is_some() {
        let length = sentence.len().to_string();
        let _ = resp.headers_mut().try_insert(CONTENT_LENGTH, length);
    }
    *resp.body_mut() = SdkBody::from(sentence.to_string());
    resp
}

/// The sentence `body` states, or `None` when it states none: the body is not a JSON object,
/// or names no `message` member.
fn stated_sentence(body: &[u8]) -> Option<String> {
    serde_json::from_slice::<Value>(body)
        .ok()?
        .get(MESSAGE_MEMBER)?
        .as_str()
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::untyped_security_group_refusal::REFUSED_SECURITY_GROUP_READ_STATUS;
    use crate::state::SECURITY_GROUP_READ_REFUSED_MESSAGE;

    /// A response at `status` carrying `body`, announced as the JSON document the
    /// framework's error renderer writes.
    fn response(status: u16, body: &str) -> RtResponse {
        let mut resp = RtResponse::new(
            aws_smithy_runtime_api::http::StatusCode::try_from(status).expect("a valid status"),
            SdkBody::from(body),
        );
        resp.headers_mut()
            .insert(CONTENT_TYPE, "application/json".to_string());
        resp
    }

    /// The body of `resp` as text.
    fn served(resp: &RtResponse) -> String {
        String::from_utf8(resp.body().bytes().expect("an in-memory body").to_vec())
            .expect("the body is text")
    }

    /// RULE: at the status this refusal travels at, a document stating the refusal's own fixed
    /// sentence is served as that sentence alone, under the text media type. The rows differ
    /// along what the rule generalises over: which members the document carried beside the
    /// sentence, and whether the renderer named the error shape in it.
    #[test]
    fn the_refusal_is_served_as_the_sentence_alone() {
        // (case, the body as rendered)
        let rows: &[(&str, &str)] = &[
            (
                "the sentence alone",
                r#"{"message":"invalid security group request"}"#,
            ),
            (
                "the sentence under a named error shape",
                r#"{"__type":"UnauthorizedError","message":"invalid security group request"}"#,
            ),
            (
                "the sentence beside another member",
                r#"{"message":"invalid security group request","reasons":null}"#,
            ),
        ];

        for (case, body) in rows {
            let answered = as_sentence(
                response(REFUSED_SECURITY_GROUP_READ_STATUS, body),
                REFUSED_SECURITY_GROUP_READ_STATUS,
                SECURITY_GROUP_READ_REFUSED_MESSAGE,
            );
            assert_eq!(
                answered.status().as_u16(),
                REFUSED_SECURITY_GROUP_READ_STATUS,
                "case {case:?}: the status stays the renderer's, got {}",
                answered.status().as_u16()
            );
            assert_eq!(
                served(&answered),
                SECURITY_GROUP_READ_REFUSED_MESSAGE,
                "case {case:?}: expected the bare sentence \
                 {SECURITY_GROUP_READ_REFUSED_MESSAGE:?}, got {:?}",
                served(&answered)
            );
            assert_eq!(
                answered.headers().get(CONTENT_TYPE),
                Some(SENTENCE_MEDIA_TYPE),
                "case {case:?}: expected the text media type, got {:?}",
                answered.headers().get(CONTENT_TYPE)
            );
        }
    }

    /// RULE: every other answer is handed back exactly as its renderer wrote it — a success, a
    /// refusal of another class, a body that states no sentence at all, and one at this very
    /// status whose prose is NOT this refusal's fixed sentence (which is how prose a caller
    /// influenced can never be served as text).
    #[test]
    fn an_answer_this_rule_does_not_own_is_returned_unchanged() {
        // (case, the status answered, the body)
        let rows: &[(&str, u16, &str)] = &[
            (
                "a security group a read reports",
                200,
                r#"{"securityGroup":{"id":"0"}}"#,
            ),
            (
                "a bot read's not-found",
                404,
                r#"{"message":"Bot not found"}"#,
            ),
            (
                "a refused member",
                422,
                r#"{"reasons":[{"field":"networkName"}]}"#,
            ),
            (
                "a body at this status stating no sentence",
                REFUSED_SECURITY_GROUP_READ_STATUS,
                r#"{"__type":"UnauthorizedError"}"#,
            ),
            (
                "a body at this status that is not JSON",
                REFUSED_SECURITY_GROUP_READ_STATUS,
                "<Error/>",
            ),
            (
                "another sentence at this status",
                REFUSED_SECURITY_GROUP_READ_STATUS,
                r#"{"message":"Access Denied"}"#,
            ),
            (
                "prose carrying a submitted value at this status",
                REFUSED_SECURITY_GROUP_READ_STATUS,
                r#"{"message":"<script>alert(1)</script>"}"#,
            ),
        ];

        for (case, status, body) in rows {
            let answered = as_sentence(
                response(*status, body),
                REFUSED_SECURITY_GROUP_READ_STATUS,
                SECURITY_GROUP_READ_REFUSED_MESSAGE,
            );
            assert_eq!(
                served(&answered),
                *body,
                "case {case:?}: the body must be byte-identical, got {:?}",
                served(&answered)
            );
            assert_eq!(
                answered.headers().get(CONTENT_TYPE),
                Some("application/json"),
                "case {case:?}: the media type stays as rendered, got {:?}",
                answered.headers().get(CONTENT_TYPE)
            );
        }
    }

    /// RULE: a renderer that announced a body length has it corrected to the bytes the client
    /// receives, so the framing cannot disagree with the body.
    #[test]
    fn an_announced_body_length_follows_the_served_sentence() {
        let body = r#"{"__type":"UnauthorizedError","message":"invalid security group request"}"#;
        let mut given = response(REFUSED_SECURITY_GROUP_READ_STATUS, body);
        given
            .headers_mut()
            .insert(CONTENT_LENGTH, body.len().to_string());
        let answered = as_sentence(
            given,
            REFUSED_SECURITY_GROUP_READ_STATUS,
            SECURITY_GROUP_READ_REFUSED_MESSAGE,
        );
        let length = served(&answered).len().to_string();
        assert_eq!(
            answered.headers().get(CONTENT_LENGTH),
            Some(length.as_str()),
            "case \"an announced length\": expected {length}, got {:?}",
            answered.headers().get(CONTENT_LENGTH)
        );
    }
}
