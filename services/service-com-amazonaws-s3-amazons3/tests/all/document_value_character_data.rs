// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for ONE rule about every request document this service reads: an element's
//! VALUE is the character data between its tags, whichever of the forms XML spells that data in
//! — and an element that states only WHITESPACE states character data too, so whether an
//! element states a value at all is a question about the element rather than about the trimmed
//! value a handler is handed.
//!
//! XML 1.0 writes character data three ways — plain text, a CDATA section (§2.7, "used to escape
//! blocks of text containing characters which would otherwise be recognized as markup") and a
//! character or entity reference (§4.1) — and all three state the same value. A reader that
//! notes only plain text reads an element whose value is written in either other form as an
//! element carrying NOTHING, so a document that does state a value is refused for stating none,
//! and one that states a value the service refuses is accepted as stating nothing. The codec
//! behind a handler drops the whitespace that SURROUNDS an element's data as markup, so an
//! element stating only whitespace and one stating nothing reach it alike, and only the
//! document the request carried can tell them apart.
//!
//! The rule is pinned where this service judges a document's values itself, in BOTH directions,
//! so neither a value spelled in another form being read as absent nor one being read as
//! unjudged can come back:
//!
//! * the website configuration's `RedirectAllRequestsTo.HostName`, whose presence that container
//!   stands or falls by;
//! * the `Protocol` of either member that carries one, a published pair of values;
//! * a notification configuration's `Event`, a published vocabulary;
//! * the website document's `HttpRedirectCode`, which the published schema types as a NUMBER.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour a client sees.

use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{create_bucket, router, send, Answer};

/// The XML namespace a client's S3 payload carries.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The sentence S3 refuses a redirect-everything container that provides no host with.
const MISSING_HOST_NAME: &str =
    "A host name must be provided to redirect all requests (e.g. \"example.com\").";

/// The sentence S3 refuses a `Protocol` outside the two published schemes with.
const UNSUPPORTED_PROTOCOL: &str = "Invalid protocol, protocol can be http or https. If not \
                                    defined the protocol will be selected automatically.";

/// The sentence the code for a document that does not validate against the published schema
/// carries.
const MALFORMED_XML: &str =
    "The XML you provided was not well-formed or did not validate against our published schema";

/// The sentence S3 refuses an `Events` entry outside the published set with.
const UNSUPPORTED_EVENT: &str = "The event is not supported for notifications";

/// A queue of this emulator's account, in the form the `Queue` member publishes.
const QUEUE_ARN: &str = "arn:aws:sqs:us-east-1:123456789012:object-events";

/// `PUT /<bucket>?website` with `configuration` as the payload.
async fn put_website(router: &MultiServiceRouter, bucket: &str, configuration: &str) -> Answer {
    let document = format!("<WebsiteConfiguration xmlns=\"{XMLNS}\">{configuration}</WebsiteConfiguration>");
    send(router, "PUT", &format!("/{bucket}?website"), &[], &document).await
}

/// `GET /<bucket>?website` — what the stored configuration reads back as.
async fn get_website(router: &MultiServiceRouter, bucket: &str) -> Answer {
    send(router, "GET", &format!("/{bucket}?website"), &[], "").await
}

/// `PUT /<bucket>?notification` with one `QueueConfiguration` naming `event`, spelled as the
/// caller wrote it.
async fn put_notification(router: &MultiServiceRouter, bucket: &str, event: &str) -> Answer {
    let document = format!(
        "<NotificationConfiguration xmlns=\"{XMLNS}\"><QueueConfiguration>\
         <Queue>{QUEUE_ARN}</Queue><Event>{event}</Event></QueueConfiguration>\
         </NotificationConfiguration>"
    );
    send(
        router,
        "PUT",
        &format!("/{bucket}?notification"),
        &[],
        &document,
    )
    .await
}

/// The three forms one value — `www.example.com` — is spelled in, beside the mixture of two of
/// them a document may also write it as: every row states the SAME host name.
///
/// The reference is a CHARACTER reference (`&#119;` is `w`), which the reader behind the walk
/// reports as an event of its own.
const HOST_NAME_FORMS: &[(&str, &str)] = &[
    ("plain text", "www.example.com"),
    ("a CDATA section", "<![CDATA[www.example.com]]>"),
    ("a character reference", "&#119;ww.example.com"),
    (
        "text beside a CDATA section",
        "www.<![CDATA[example]]>.com",
    ),
];

/// The host every row of [`HOST_NAME_FORMS`] states.
const HOST_NAME: &str = "www.example.com";

#[tokio::test]
async fn a_host_name_is_read_in_every_form_its_character_data_is_spelled_in() {
    let router = router();
    let bucket = "website-host-name-character-data";
    create_bucket(&router, bucket, None, None).await;

    for (case, spelled) in HOST_NAME_FORMS {
        let answer = put_website(
            &router,
            bucket,
            &format!("<RedirectAllRequestsTo><HostName>{spelled}</HostName></RedirectAllRequestsTo>"),
        )
        .await;
        let body = String::from_utf8_lossy(&answer.body).into_owned();
        assert_eq!(
            answer.status, 200,
            "case {case:?}: a configuration whose HostName is spelled as {case} states a host, \
             so the put must be accepted; got HTTP {} with body {body:?}",
            answer.status
        );
        // Read back through the implemented reader, so what is pinned is the value that was
        // STORED rather than only the status the put answered.
        let read = get_website(&router, bucket).await;
        assert_eq!(
            read.element("HostName").as_deref(),
            Some(HOST_NAME),
            "case {case:?}: expected the stored host name {HOST_NAME:?}, got {:?} in {:?}",
            read.element("HostName"),
            String::from_utf8_lossy(&read.body)
        );
    }
}

/// The ways a `HostName` element states character data that is nothing but WHITESPACE — which
/// is character data all the same, so the container does state a host.
///
/// The rows differ along WHICH whitespace the element states and how much of it: the blank, the
/// tab and the line break a document may spell inside an element.
const WHITESPACE_HOST_NAMES: &[(&str, &str)] = &[
    ("a single blank", "<HostName> </HostName>"),
    ("several blanks", "<HostName>   </HostName>"),
    ("a tab", "<HostName>\t</HostName>"),
    ("a line break and indentation", "<HostName>\n  </HostName>"),
];

#[tokio::test]
async fn a_host_name_element_stating_only_whitespace_states_a_host() {
    let router = router();
    let bucket = "website-host-name-whitespace";
    create_bucket(&router, bucket, None, None).await;

    for (case, spelled) in WHITESPACE_HOST_NAMES {
        let answer = put_website(
            &router,
            bucket,
            &format!("<RedirectAllRequestsTo>{spelled}</RedirectAllRequestsTo>"),
        )
        .await;
        let body = String::from_utf8_lossy(&answer.body).into_owned();
        assert_eq!(
            answer.status, 200,
            "case {case:?}: an element that states {case} states character data, so the \
             container provides a host name and the put must be accepted; got HTTP {} with \
             body {body:?}",
            answer.status
        );
        // The configuration was recorded: the read reports the redirect-everything container
        // rather than the bucket's previous state.
        let read = get_website(&router, bucket).await;
        let reported = String::from_utf8_lossy(&read.body).into_owned();
        assert!(
            reported.contains("<RedirectAllRequestsTo>"),
            "case {case:?}: the accepted put must be what the bucket now carries, got \
             {reported:?}"
        );
    }
}

/// The ways a `HostName` element states NO character data at all: both are a container that
/// provides no host, whichever form the document could have stated one in.
const EMPTY_HOST_NAMES: &[(&str, &str)] = &[
    ("an element opened and closed around nothing", "<HostName></HostName>"),
    ("a self-closing element", "<HostName/>"),
];

#[tokio::test]
async fn a_host_name_element_that_carries_no_character_data_still_provides_no_host() {
    let router = router();
    let bucket = "website-host-name-absent-character-data";
    create_bucket(&router, bucket, None, None).await;

    for (case, spelled) in EMPTY_HOST_NAMES {
        let answer = put_website(
            &router,
            bucket,
            &format!("<RedirectAllRequestsTo>{spelled}</RedirectAllRequestsTo>"),
        )
        .await;
        let body = String::from_utf8_lossy(&answer.body).into_owned();
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} with body {body:?}",
            answer.status
        );
        assert_eq!(
            answer.error_code(),
            "InvalidRequest",
            "case {case:?}: expected the code \"InvalidRequest\", got {:?} in {body:?}",
            answer.error_code()
        );
        assert_eq!(
            answer.error_message(),
            MISSING_HOST_NAME,
            "case {case:?}: expected the sentence {MISSING_HOST_NAME:?}, got {:?}",
            answer.error_message()
        );
    }
}

/// A `Protocol` the two published schemes carry and one they do not, each spelled in a form a
/// walk over plain text alone does not see: the SAME reading has to accept the first and refuse
/// the second, so neither direction of the rule can be satisfied by ignoring the element.
///
/// Source of the two schemes: `smithy_query(query="shape",shape="Protocol")`, whose values are
/// `http` and `https`.
const PROTOCOL_FORMS: &[(&str, &str, bool)] = &[
    ("a published scheme in a CDATA section", "<![CDATA[https]]>", true),
    ("a published scheme as a character reference", "&#104;ttp", true),
    ("an unpublished scheme in a CDATA section", "<![CDATA[ftp]]>", false),
    ("an unpublished scheme as a character reference", "&#102;tp", false),
];

#[tokio::test]
async fn a_protocol_is_judged_in_every_form_its_character_data_is_spelled_in() {
    let router = router();
    let bucket = "website-protocol-character-data";
    create_bucket(&router, bucket, None, None).await;

    for (case, spelled, published) in PROTOCOL_FORMS {
        let answer = put_website(
            &router,
            bucket,
            &format!(
                "<RedirectAllRequestsTo><HostName>{HOST_NAME}</HostName>\
                 <Protocol>{spelled}</Protocol></RedirectAllRequestsTo>"
            ),
        )
        .await;
        let body = String::from_utf8_lossy(&answer.body).into_owned();
        match published {
            true => assert_eq!(
                answer.status, 200,
                "case {case:?}: the element states a published scheme, so the put must be \
                 accepted; got HTTP {} with body {body:?}",
                answer.status
            ),
            false => {
                assert_eq!(
                    answer.status, 400,
                    "case {case:?}: expected HTTP 400, got {} with body {body:?}",
                    answer.status
                );
                assert_eq!(
                    answer.error_message(),
                    UNSUPPORTED_PROTOCOL,
                    "case {case:?}: expected the sentence {UNSUPPORTED_PROTOCOL:?}, got {:?}",
                    answer.error_message()
                );
            }
        }
    }
}

/// An `Event` the published set carries and one it does not, each spelled so that only a reader
/// of every form of character data sees the value at all.
const EVENT_FORMS: &[(&str, &str, Option<&str>)] = &[
    (
        "a published event in a CDATA section",
        "<![CDATA[s3:ObjectCreated:Put]]>",
        None,
    ),
    (
        "a published event as a character reference",
        "&#115;3:ObjectCreated:Put",
        None,
    ),
    (
        "an unpublished event in a CDATA section",
        "<![CDATA[s3:ObjectCreated:Rename]]>",
        Some("s3:ObjectCreated:Rename"),
    ),
];

#[tokio::test]
async fn an_event_is_judged_in_every_form_its_character_data_is_spelled_in() {
    let router = router();
    let bucket = "notification-event-character-data";
    create_bucket(&router, bucket, None, None).await;

    for (case, spelled, refused_value) in EVENT_FORMS {
        let answer = put_notification(&router, bucket, spelled).await;
        let body = String::from_utf8_lossy(&answer.body).into_owned();
        match refused_value {
            // A published event, whichever form states it: the configuration is recorded and
            // reads back under the value the document stated.
            None => {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: the element states a published event, so the put must be \
                     accepted; got HTTP {} with body {body:?}",
                    answer.status
                );
                let read = send(
                    &router,
                    "GET",
                    &format!("/{bucket}?notification"),
                    &[],
                    "",
                )
                .await;
                assert_eq!(
                    read.element("Event").as_deref(),
                    Some("s3:ObjectCreated:Put"),
                    "case {case:?}: expected the stored event, got {:?} in {:?}",
                    read.element("Event"),
                    String::from_utf8_lossy(&read.body)
                );
            }
            // And one outside the set is refused as the ARGUMENT it is, echoing the value the
            // document stated rather than the nothing a plain-text reader would have seen.
            Some(value) => {
                assert_eq!(
                    answer.status, 400,
                    "case {case:?}: expected HTTP 400, got {} with body {body:?}",
                    answer.status
                );
                assert_eq!(
                    answer.error_message(),
                    UNSUPPORTED_EVENT,
                    "case {case:?}: expected the sentence {UNSUPPORTED_EVENT:?}, got {:?}",
                    answer.error_message()
                );
                assert_eq!(
                    answer.element("ArgumentValue").as_deref(),
                    Some(*value),
                    "case {case:?}: expected the refusal to echo {value:?}, got {:?} in {body:?}",
                    answer.element("ArgumentValue")
                );
            }
        }
    }
}

/// An `HttpRedirectCode` the published schema types as a NUMBER, spelled in each form of
/// character data: text that is no number does not validate against that schema whichever form
/// states it, and a number inside the published class is accepted whichever form states it.
const REDIRECT_CODE_FORMS: &[(&str, &str, u16)] = &[
    ("a redirect code in a CDATA section", "<![CDATA[307]]>", 200),
    ("a redirect code as a character reference", "&#51;07", 200),
    ("text that is no number in a CDATA section", "<![CDATA[abc]]>", 400),
];

#[tokio::test]
async fn a_numeric_element_is_judged_in_every_form_its_character_data_is_spelled_in() {
    let router = router();
    let bucket = "website-redirect-code-character-data";
    create_bucket(&router, bucket, None, None).await;

    for (case, spelled, status) in REDIRECT_CODE_FORMS {
        let answer = put_website(
            &router,
            bucket,
            &format!(
                "<IndexDocument><Suffix>index.html</Suffix></IndexDocument><RoutingRules>\
                 <RoutingRule><Redirect><HttpRedirectCode>{spelled}</HttpRedirectCode>\
                 </Redirect></RoutingRule></RoutingRules>"
            ),
        )
        .await;
        let body = String::from_utf8_lossy(&answer.body).into_owned();
        assert_eq!(
            answer.status, *status,
            "case {case:?}: expected HTTP {status}, got {} with body {body:?}",
            answer.status
        );
        if *status == 400 {
            assert_eq!(
                answer.error_code(),
                "MalformedXML",
                "case {case:?}: expected the code \"MalformedXML\", got {:?} in {body:?}",
                answer.error_code()
            );
            assert_eq!(
                answer.error_message(),
                MALFORMED_XML,
                "case {case:?}: expected the sentence {MALFORMED_XML:?}, got {:?}",
                answer.error_message()
            );
        }
    }
}
