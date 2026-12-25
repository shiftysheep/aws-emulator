// SPDX-License-Identifier: CC0-1.0

//! The ONE id a call of this service is answered under, decided before the call is served.
//!
//! The id a response reports belongs to the response, so the framework's renderer mints it as
//! the answer is written (`vendor/smithy-schema-server`'s ec2Query renderer writes the success
//! envelope's lowercase `<requestId>`) and no layer inside the request can see it. But this
//! service publishes EVENTS about what a call did — an EBS volume's or snapshot's outcome, an
//! AMI's state move — and each of those events names the CALL it belongs to by the id that
//! call's answer reports, so a consumer pairs an event with the response the caller holds.
//! That id therefore has to exist while the handler is still running.
//!
//! So it is decided before the walk begins
//! (`service_common::query_error_envelope::answered_under_one_request_id`, applied by
//! [`super::FinishedEnvelope`]), read by whatever needs it while the call is served
//! (`service_common::query_error_envelope::served_request_id`), and reported on the way out by
//! [`naming_the_answered_request`] — which states that same id in the success envelope the
//! renderer wrote, so the caller, the audit record of the call
//! ([`super::management_events`]) and the events the call caused all name one id for one call.
//! The refusal envelope this service writes itself states the same decided id
//! (`super::with_error_request_id`).
//!
//! Nothing else about the answer changes: the status, every header and every other element of
//! the body are left exactly as the renderer wrote them.

use ::aws_smithy_runtime_api::http::Response as RtResponse;
use ::aws_smithy_types::body::SdkBody;

/// The element an ec2Query SUCCESS envelope names the request it answers with: the lowercase
/// `requestId` the framework's renderer writes as the envelope's last child, where this
/// service's own REFUSAL envelope writes the capitalised `RequestID` the EC2 API Reference
/// documents (`super::ERROR_REQUEST_ID_ELEMENT`). XML is case-sensitive, so the two are
/// distinct elements and a reader of one never finds the other.
pub const SUCCESS_REQUEST_ID_ELEMENT: &str = "requestId";

/// `response` with `request_id` stated as the request its SUCCESS envelope answers.
///
/// Idempotent and lossless: a body that states no such element, one that is not text and one
/// that already states this very id are returned byte for byte, so applying this twice to one
/// answer leaves it as it was and a refusal envelope (which names the request in its own
/// element) is never touched here.
pub fn naming_the_answered_request(mut response: RtResponse, request_id: &str) -> RtResponse {
    let restated = response
        .body()
        .bytes()
        .and_then(|body| restating_request_id(body, request_id));
    if let Some(body) = restated {
        *response.body_mut() = SdkBody::from(body);
    }
    response
}

/// `body` with the text of its LAST [`SUCCESS_REQUEST_ID_ELEMENT`] replaced by `request_id`,
/// or `None` when there is nothing to restate.
///
/// The LAST, because the id belongs to the envelope and is written as its final child: an
/// element of the same name nested in a reported resource comes before it. The reading is
/// textual, exactly as the audit leg's reading of the same element is
/// ([`super::management_events`]) and as the writer of the refusal envelope's element is
/// (`super::with_error_request_id`) — one element of this service's own rendering, whose
/// value is hexadecimal and dashes, rather than a parse of the document.
fn restating_request_id(body: &[u8], request_id: &str) -> Option<Vec<u8>> {
    let text = ::std::str::from_utf8(body).ok()?;
    let close = format!("</{SUCCESS_REQUEST_ID_ELEMENT}>");
    let end = text.rfind(&close)?;
    let open = format!("<{SUCCESS_REQUEST_ID_ELEMENT}>");
    let start = text[..end].rfind(&open)? + open.len();
    if &text[start..end] == request_id {
        return None;
    }
    Some(format!("{}{request_id}{}", &text[..start], &text[end..]).into_bytes())
}

#[cfg(test)]
mod tests {
    use super::{naming_the_answered_request, SUCCESS_REQUEST_ID_ELEMENT};
    use ::aws_smithy_runtime_api::http::Response as RtResponse;
    use ::aws_smithy_types::body::SdkBody;

    /// The id every row below states.
    const DECIDED: &str = "11112222-3333-4444-5555-666677778888";

    /// One rendered answer carrying `body`.
    fn answered(body: &str) -> RtResponse {
        RtResponse::new(
            ::aws_smithy_runtime_api::http::StatusCode::try_from(200u16).expect("200"),
            SdkBody::from(body.to_string()),
        )
    }

    /// The body of `response` as text.
    fn text(response: &RtResponse) -> String {
        String::from_utf8(response.body().bytes().unwrap_or_default().to_vec())
            .expect("the body is text")
    }

    /// THE RULE: the id the call was answered under is stated in the success envelope's own
    /// element, whatever else the body holds, and nothing else about the body changes.
    ///
    /// The rows span what the rule generalises over: an envelope with no members beside the
    /// id, one whose members come before it, one that holds an element whose name ENDS in the
    /// same word (which is a different element and must be left alone), one that already
    /// states this very id, a refusal envelope naming the request in the capitalised element
    /// this service writes itself, and a body that names no request at all.
    #[test]
    fn the_success_envelope_states_the_id_the_call_was_answered_under() {
        let close = format!("</{SUCCESS_REQUEST_ID_ELEMENT}>");
        let open = format!("<{SUCCESS_REQUEST_ID_ELEMENT}>");
        for (case, body, expected) in [
            (
                "an envelope carrying the id alone",
                format!("<AResponse>{open}00000000-0000-0000-0000-000000000001{close}</AResponse>"),
                format!("<AResponse>{open}{DECIDED}{close}</AResponse>"),
            ),
            (
                "members before the id",
                format!(
                    "<AResponse><return>true</return>{open}\
                     00000000-0000-0000-0000-000000000002{close}</AResponse>"
                ),
                format!("<AResponse><return>true</return>{open}{DECIDED}{close}</AResponse>"),
            ),
            (
                "a member whose name ends in the same word",
                format!(
                    "<AResponse><spotInstanceRequestId>sir-1</spotInstanceRequestId>{open}\
                     00000000-0000-0000-0000-000000000003{close}</AResponse>"
                ),
                format!(
                    "<AResponse><spotInstanceRequestId>sir-1</spotInstanceRequestId>{open}\
                     {DECIDED}{close}</AResponse>"
                ),
            ),
            (
                "an envelope already stating this id",
                format!("<AResponse>{open}{DECIDED}{close}</AResponse>"),
                format!("<AResponse>{open}{DECIDED}{close}</AResponse>"),
            ),
            (
                "a refusal naming the request in its own element",
                "<Response><Errors/><RequestID>00000000-0000-0000-0000-000000000004\
                 </RequestID></Response>"
                    .to_string(),
                "<Response><Errors/><RequestID>00000000-0000-0000-0000-000000000004\
                 </RequestID></Response>"
                    .to_string(),
            ),
            (
                "a body naming no request",
                "<AResponse><return>true</return></AResponse>".to_string(),
                "<AResponse><return>true</return></AResponse>".to_string(),
            ),
        ] {
            let answered = naming_the_answered_request(answered(&body), DECIDED);
            let actual = text(&answered);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            // Applying the report again changes nothing, so two layers of this service
            // cannot state two ids for one call.
            let again = text(&naming_the_answered_request(answered, DECIDED));
            assert_eq!(
                again, expected,
                "case {case:?}: the report is idempotent, got {again:?}"
            );
        }
    }
}
