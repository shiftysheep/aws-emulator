// SPDX-License-Identifier: CC0-1.0

//! The LENGTH of the identifier a destination configuration of a bucket's notification
//! configuration carries.
//!
//! The rule under test: **a configuration's `Id` is "an optional unique identifier for
//! configurations in a notification configuration" whose length the published schema bounds at
//! [`MAX_NOTIFICATION_ID_CHARS`] CHARACTERS; a container carrying a longer identifier is one
//! that does not validate against that schema, so it is refused as the DOCUMENT it is — HTTP
//! 400 `MalformedXML` with that code's own fixed sentence, naming no argument — and not as an
//! argument the API could not use. An identifier within the limit is stored and read back.**
//!
//! Where the limit comes from: `NotificationId` carries no `@length` in the model
//! (`smithy_query(query="shape",shape="NotificationId",
//! model_path="services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json")`),
//! so the published XML schema is what bounds it, which is why a longer one is a document that
//! does not validate rather than a value the API refuses by name.
//!
//! The rows differ along what the rule generalises over: which DESTINATION the configuration
//! publishes to, how far past the limit the identifier sits (the limit itself, one past it and
//! far past it), whether its characters are one byte or several — the limit is counted in
//! CHARACTERS, so an identifier of multi-byte characters is judged by how many it has rather
//! than by how long it is in bytes — and WHICH configuration of a container carries it. The
//! recorded call that filed the issue is one row.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour a client sees: status, code, message and the error document's own members.

use service_com_amazonaws_s3_amazons3::state::MAX_NOTIFICATION_ID_CHARS;

use super::bucket_lifecycle::{router, Answer};
use super::notification_document_vocabulary::{bucket_on, put, read, Destination, XMLNS};

/// The refusal an identifier past the limit earns: the code, the status it is rendered with,
/// and the sentence that code states. Spelled here rather than imported, so a wording regression
/// fails this suite.
const MALFORMED_XML: &str = "MalformedXML";
const MALFORMED_XML_STATUS: u16 = 400;
const MALFORMED_XML_MESSAGE: &str =
    "The XML you provided was not well-formed or did not validate against our published schema";

/// The body of `answer`, for an assertion that failed.
fn body_of(answer: &Answer) -> String {
    String::from_utf8_lossy(&answer.body).to_string()
}

/// A container carrying one configuration per entry of `ids`, each publishing to `destination`
/// and notified about one event, with that entry as its `Id`.
fn payload(destination: Destination, ids: &[&str]) -> String {
    let mut body = format!("<NotificationConfiguration xmlns=\"{XMLNS}\">");
    for id in ids {
        body.push_str(&format!(
            "<{element}><Id>{id}</Id><{member}>{reference}</{member}>\
             <Event>s3:ObjectCreated:Put</Event></{element}>",
            element = destination.element(),
            member = destination.member(),
            reference = destination.reference(),
        ));
    }
    body.push_str("</NotificationConfiguration>");
    body
}

/// An identifier of `characters` repetitions of `character`.
fn identifier(character: char, characters: usize) -> String {
    std::iter::repeat_n(character, characters).collect()
}

/// Every container refused for an identifier past the limit: the case, the destination it
/// publishes to, the identifiers its configurations carry, and the one the refusal is about.
fn refusal_rows() -> Vec<(String, Destination, Vec<String>, String)> {
    let mut rows: Vec<(String, Destination, Vec<String>, String)> = Vec::new();

    // One past the limit, far past it, and — because the limit counts CHARACTERS — one past it
    // in characters that take two and four bytes each, which are well within it by bytes.
    for (character, characters) in [
        ('i', MAX_NOTIFICATION_ID_CHARS + 1),
        ('i', MAX_NOTIFICATION_ID_CHARS * 4),
        ('é', MAX_NOTIFICATION_ID_CHARS + 1),
        ('𝄞', MAX_NOTIFICATION_ID_CHARS + 1),
    ] {
        let id = identifier(character, characters);
        rows.push((
            format!("an identifier of {characters} {character:?} characters"),
            Destination::Queue,
            vec![id.clone()],
            id,
        ));
    }

    // The same limit on each destination kind, so the refusal is about the identifier rather
    // than about the configuration that carries it.
    for destination in [Destination::Topic, Destination::Queue, Destination::Function] {
        let id = identifier('d', MAX_NOTIFICATION_ID_CHARS + 1);
        rows.push((
            format!("an over-long identifier on a {} ", destination.element()),
            destination,
            vec![id.clone()],
            id,
        ));
    }

    // And in the SECOND configuration of a container whose first is within the limit: the
    // refusal names the identifier that is too long, not the one that is not.
    let over_long = identifier('s', MAX_NOTIFICATION_ID_CHARS + 7);
    rows.push((
        "an over-long identifier on the second configuration of a container".to_string(),
        Destination::Queue,
        vec!["within-the-limit".to_string(), over_long.clone()],
        over_long,
    ));

    rows
}

#[tokio::test]
async fn an_identifier_past_the_published_limit_is_refused_as_a_malformed_document() {
    let router = router();

    for (index, (case, destination, ids, _named)) in refusal_rows().into_iter().enumerate() {
        let bucket = format!("notification-id-length-{index}");
        bucket_on(&router, &bucket).await;

        let spelled: Vec<&str> = ids.iter().map(String::as_str).collect();
        let answer = put(&router, &bucket, &payload(destination, &spelled)).await;
        assert_eq!(
            answer.status,
            MALFORMED_XML_STATUS,
            "case {case:?}: expected HTTP {MALFORMED_XML_STATUS}, got {} with body {:?}",
            answer.status,
            body_of(&answer)
        );
        assert_eq!(
            answer.error_code(),
            MALFORMED_XML,
            "case {case:?}: expected the code {MALFORMED_XML}, got {:?} with body {:?}",
            answer.error_code(),
            body_of(&answer)
        );
        assert_eq!(
            answer.error_message(),
            MALFORMED_XML_MESSAGE,
            "case {case:?}: expected the sentence that code states, got {:?}",
            answer.error_message()
        );
        assert_eq!(
            answer.element("ArgumentName"),
            None,
            "case {case:?}: a document that does not validate names no argument, got body {:?}",
            body_of(&answer)
        );

        // Nothing of the refused container reached the bucket: a bucket with no notification
        // configuration reports an empty container.
        let reported = read(&router, &bucket).await;
        assert_eq!(
            reported.element("Id"),
            None,
            "case {case:?}: a refused container must store no configuration, got body {:?}",
            body_of(&reported)
        );
    }
}

#[tokio::test]
async fn an_identifier_within_the_published_limit_is_stored_and_reported_back() {
    let router = router();

    // The limit itself, in one-byte and in multi-byte characters, and a short identifier — the
    // rows on the other side of each refusal above.
    let rows = [
        ("a short identifier".to_string(), "object-events".to_string()),
        (
            format!("an identifier of exactly the {MAX_NOTIFICATION_ID_CHARS} characters allowed"),
            identifier('i', MAX_NOTIFICATION_ID_CHARS),
        ),
        (
            format!("{MAX_NOTIFICATION_ID_CHARS} multi-byte characters, past the limit in bytes"),
            identifier('é', MAX_NOTIFICATION_ID_CHARS),
        ),
    ];

    for (index, (case, id)) in rows.into_iter().enumerate() {
        let bucket = format!("notification-id-within-{index}");
        bucket_on(&router, &bucket).await;

        let answer = put(&router, &bucket, &payload(Destination::Queue, &[&id])).await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: expected the modelled 200, got {} with body {:?}",
            answer.status,
            body_of(&answer)
        );

        let reported = read(&router, &bucket).await;
        assert_eq!(
            reported.element("Id").as_deref(),
            Some(id.as_str()),
            "case {case:?}: expected the stored configuration to report the identifier it was \
             given, got body {:?}",
            body_of(&reported)
        );
    }
}
