// SPDX-License-Identifier: CC0-1.0

//! The FRAMING of a document this service rewrites: a layer that changes a
//! finished response corrects the length that response announced.
//!
//! RULE: after a rewrite, a response's `content-length` is the number of bytes of
//! the body it carries — and a response that announced no length still announces
//! none. A client reads exactly as many bytes as the header announces and then
//! waits for the rest of the message, so a header left over from the document
//! BEFORE the rewrite leaves the connection hanging until the client's own read
//! timeout: the call never answers, whatever the status and the document say.
//!
//! Two layers of this crate rewrite a finished document, and the rows below drive
//! each of them over the documents it changes and the documents it leaves alone:
//!
//! * the awsQuery error envelope's `<RequestId>`
//!   (`src/service/query_error_envelope.rs`), which GROWS an error document;
//! * the one resolution every instant is reported at
//!   (`src/service/reported_instants.rs`), which grows a document reporting an
//!   instant on the whole second and shrinks one carrying a finer fraction.

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

use aws_smithy_runtime_api::http::{Response as RtResponse, StatusCode};
use aws_smithy_types::body::SdkBody;

/// The header a response announces its body's length in.
const CONTENT_LENGTH: &str = "content-length";

/// One document to hand a rewriter.
struct Document {
    case: &'static str,
    status: u16,
    body: &'static str,
}

/// The error documents the envelope writer is handed: one it grows, and ones it
/// leaves alone (a document already carrying the element, and a success).
const ERROR_DOCUMENTS: &[Document] = &[
    Document {
        case: "an error envelope with no request id",
        status: 400,
        body: "<?xml version=\"1.0\"?><ErrorResponse xmlns=\"ns\"><Error><Type>Sender</Type>\
               <Code>ValidationError</Code><Message>1 validation error detected</Message>\
               </Error></ErrorResponse>",
    },
    Document {
        case: "an error envelope that already carries one",
        status: 400,
        body: "<ErrorResponse><Error><Code>InvalidParameterValue</Code></Error>\
               <RequestId>already</RequestId></ErrorResponse>",
    },
    Document {
        case: "a success envelope, which carries its own",
        status: 200,
        body: "<DescribeApplicationsResponse><DescribeApplicationsResult/>\
               <ResponseMetadata><RequestId>a</RequestId></ResponseMetadata>\
               </DescribeApplicationsResponse>",
    },
];

/// The documents the resolution rule is handed: one whose instant GROWS (a whole
/// second gains a fraction), one that SHRINKS (a microsecond fraction is cut to
/// milliseconds), one already in the reported form, and one reporting no instant.
const INSTANT_DOCUMENTS: &[Document] = &[
    Document {
        case: "an instant on the whole second, which gains a fraction",
        status: 200,
        body: "<CreateApplicationResponse><Application>\
               <DateCreated>2026-12-10T06:48:38Z</DateCreated>\
               <DateUpdated>2026-12-10T06:48:38Z</DateUpdated>\
               </Application></CreateApplicationResponse>",
    },
    Document {
        case: "a microsecond fraction, which is cut to milliseconds",
        status: 200,
        body: "<DescribeInstancesHealthResponse><RefreshedAt>2026-12-10T06:48:38.911565Z\
               </RefreshedAt></DescribeInstancesHealthResponse>",
    },
    Document {
        case: "a document already in the reported form",
        status: 200,
        body: "<Application><DateCreated>2026-12-10T06:48:38.911Z</DateCreated></Application>",
    },
    Document {
        case: "a document reporting no instant at all",
        status: 200,
        body: "<CheckDNSAvailabilityResult><Available>true</Available>\
               </CheckDNSAvailabilityResult>",
    },
];

/// `body` as a response of `status` announcing its own length, the way a renderer
/// that frames its document hands one on.
fn announcing_its_length(status: u16, body: &'static str) -> RtResponse {
    let mut response = RtResponse::new(
        StatusCode::try_from(status).expect("a modelled status"),
        SdkBody::from(body),
    );
    let _ = response
        .headers_mut()
        .try_insert(CONTENT_LENGTH, body.len().to_string());
    response
}

/// `body` as a response of `status` that announces NO length, the way the
/// framework's own error renderers hand one on (they set `content-type` alone and
/// leave the framing to the transport).
fn announcing_nothing(status: u16, body: &'static str) -> RtResponse {
    RtResponse::new(
        StatusCode::try_from(status).expect("a modelled status"),
        SdkBody::from(body),
    )
}

/// What `response` announced, and how long its body really is.
fn announced_and_actual(response: &RtResponse) -> (Option<String>, usize) {
    let announced = response
        .headers()
        .get(CONTENT_LENGTH)
        .map(ToString::to_string);
    let actual = response
        .body()
        .bytes()
        .expect("a document built in memory")
        .len();
    (announced, actual)
}

/// The rule over one rewritten response.
fn assert_frames_its_body(case: &str, layer: &str, response: &RtResponse) {
    let (announced, actual) = announced_and_actual(response);
    assert_eq!(
        announced,
        Some(actual.to_string()),
        "case {case:?} through {layer}: expected the announced length to be the body's {actual} \
         bytes, got {announced:?} for {:?}",
        String::from_utf8_lossy(response.body().bytes().expect("a document built in memory"))
    );
}

/// RULE, for the layer that adds the awsQuery envelope's `<RequestId>`.
#[test]
fn the_request_id_writer_frames_the_document_it_hands_on() {
    for Document { case, status, body } in ERROR_DOCUMENTS {
        let rewritten = eb::service::query_error_envelope::with_request_id(announcing_its_length(
            *status, body,
        ));
        assert_frames_its_body(case, "the request-id writer", &rewritten);

        // And a response that announced nothing still announces nothing: the
        // framing is the transport's for a document whose renderer left it there.
        let untouched = eb::service::query_error_envelope::with_request_id(announcing_nothing(
            *status, body,
        ));
        let (announced, _) = announced_and_actual(&untouched);
        assert_eq!(
            announced, None,
            "case {case:?}: expected no length announced where the renderer announced none, got \
             {announced:?}"
        );
    }
}

/// RULE, for the layer that holds every reported instant to one resolution.
#[test]
fn the_instant_resolution_rule_frames_the_document_it_hands_on() {
    for Document { case, status, body } in INSTANT_DOCUMENTS {
        let rewritten = eb::service::reported_instants::as_reported(announcing_its_length(
            *status, body,
        ));
        assert_frames_its_body(case, "the instant-resolution rule", &rewritten);

        let untouched =
            eb::service::reported_instants::as_reported(announcing_nothing(*status, body));
        let (announced, _) = announced_and_actual(&untouched);
        assert_eq!(
            announced, None,
            "case {case:?}: expected no length announced where the renderer announced none, got \
             {announced:?}"
        );
    }
}

/// RULE, over the two layers IN THE ORDER a response passes through them — the
/// resolution rule first, the envelope element after it — which is the order
/// `RequestIdEnvelopeOperation` hands a served response on in.
#[test]
fn a_response_through_both_layers_frames_the_document_it_hands_on() {
    for Document { case, status, body } in ERROR_DOCUMENTS.iter().chain(INSTANT_DOCUMENTS) {
        let answered = eb::service::query_error_envelope::with_request_id(
            eb::service::reported_instants::as_reported(announcing_its_length(*status, body)),
        );
        assert_frames_its_body(case, "both layers", &answered);
    }
}
