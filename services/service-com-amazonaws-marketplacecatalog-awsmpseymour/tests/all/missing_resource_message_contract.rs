// SPDX-License-Identifier: CC0-1.0

//! Every "does not exist" sentence this service states holds the id it names to the
//! contract of the member that carries it, whichever surface built it.
//!
//! The rule under test: a `ResourceNotFoundException$Message` naming the resource a request
//! asked for is held to `ExceptionMessageContent`'s `@length(1, 2048)` and
//! `@pattern("^(.)+$")` (`smithy_query(query="shape",
//! shape="ResourceNotFoundException,ExceptionMessageContent")`) where the SENTENCE is
//! built, not by a bound some of the callers happen to impose on the id. The surfaces
//! addressed by an entity id hold it to the published entity-id form before the lookup; the
//! surfaces addressed by a resource ARN pass the id segment THAT ARN carried
//! (`^arn:[\w+=/,.@-]+:aws-marketplace:[\w+=/,.@-]*:[0-9]+:[\w+=,.@-]+(/[\w+=,.@-]+)*$`,
//! `smithy_query(query="shape", shape="ResourceARN")`), which no entity-id form has judged
//! — so its characters and its length are only what that pattern admits.
//!
//! The rows span what the rule generalises over: the resource KIND the ARN names (the three
//! kinds this catalog's ARNs name, each with its own sentence), the characters of the id
//! segment (every class the ARN's own segment pattern admits beyond the entity-id form),
//! the length of the id (one character, and the longest an ARN of the published length
//! leaves room for), and the surface the refusal came from (each operation addressed by a
//! resource ARN). The last test drives the sentence builders themselves with the ids no
//! caller bounds, which is what the ARN-addressed callers would pass if that pattern were
//! ever widened.
//!
//! The first two tests go through the router, so each case exercises routing,
//! deserialization, the handler and serialization.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_marketplacecatalog_awsmpseymour::state::{
    assessment_not_found, change_set_not_found, entity_missing_message,
};
use service_com_amazonaws_marketplacecatalog_awsmpseymour::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service's signing name (`aws-marketplace`), which
/// is what routes a request here. Its region is the one the ARNs this service mints name.
const SIGNED_FOR_EU_WEST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/aws-marketplace/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The region [`SIGNED_FOR_EU_WEST_1`] signs for.
const REGION: &str = "eu-west-1";

/// The account every emulated ARN carries.
const ACCOUNT: &str = "000000000000";

/// The catalog every operation's `Catalog` member documents as its fixed value, which is
/// also the first segment of a resource ARN of this catalog.
const CATALOG: &str = "AWSMarketplace";

/// How long a message may be: `ExceptionMessageContent`'s `@length(max)`
/// (`smithy_query(query="shape", shape="ExceptionMessageContent")`), written out here
/// rather than read from the crate so a wrong implementation cannot make this suite pass
/// by quoting its own bound.
const MESSAGE_MAX: usize = 2048;

/// How long a resource ARN may be: `ResourceARN`'s `@length(max)`
/// (`smithy_query(query="shape", shape="ResourceARN")`), written out here for the same
/// reason — it is what bounds the id segment the ARN-addressed surfaces pass on.
const RESOURCE_ARN_MAX: usize = 255;

/// The line terminators a message member admits none of — the characters `.` does not
/// match, which is what makes `^(.)+$` a single line.
///
/// `(the name of the case, the character, the escape a message shows it as)`.
const LINE_TERMINATORS: &[(&str, char, &str)] = &[
    ("a line feed (U+000A)", '\n', r"\n"),
    ("a carriage return (U+000D)", '\r', r"\r"),
    ("a next line (U+0085)", '\u{85}', r"\u0085"),
    ("a line separator (U+2028)", '\u{2028}', r"\u2028"),
    ("a paragraph separator (U+2029)", '\u{2029}', r"\u2029"),
];

/// How a row of this suite words the sentence its resource kind is stated in: the id in,
/// the whole sentence out.
type Sentence = fn(&str) -> String;

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The wire error code (`__type`), or the empty string on a success.
    fn error_code(&self) -> &str {
        let raw = self.body["__type"].as_str().unwrap_or_default();
        raw.rsplit('#').next().unwrap_or(raw)
    }

    /// The `Message` of a refusal, under either casing a protocol spells it.
    fn message(&self) -> String {
        let reported = self
            .body
            .pointer("/Message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if reported.is_empty() {
            return self
                .body
                .pointer("/message")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
        }
        reported.to_string()
    }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "catalog.marketplace.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_EU_WEST_1);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// `value` as a query-string parameter carries it: every byte outside the unreserved set
/// percent-encoded, so an id segment reaches the handler as sent.
fn encoded(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(*byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// The first line terminator `text` carries, or `None` when it is a single line.
fn line_terminator(text: &str) -> Option<char> {
    text.chars()
        .find(|c| LINE_TERMINATORS.iter().any(|(_, excluded, _)| excluded == c))
}

/// An ARN of this catalog's own form, naming `id` under `resource_type`.
fn catalog_arn(resource_type: &str, id: &str) -> String {
    format!("arn:aws:aws-marketplace:{REGION}:{ACCOUNT}:{CATALOG}/{resource_type}/{id}")
}

/// Assert `message` is a sentence a `ResourceNotFoundException$Message` may carry: inside
/// `ExceptionMessageContent`'s length, and one line.
fn assert_in_message_contract(case: &str, message: &str) {
    let length = message.chars().count();
    assert!(
        (1..=MESSAGE_MAX).contains(&length),
        "case {case:?}: a message is 1 to {MESSAGE_MAX} characters, got {length} in \
         {message:?}"
    );
    assert!(
        line_terminator(message).is_none(),
        "case {case:?}: a message member admits no line terminator, got {:?} in {message:?}",
        line_terminator(message)
    );
}

/// The id segments one resource ARN of `resource_type` can carry, spanning the segment
/// class that ARN's own `@pattern` admits (`[\w+=,.@-]`, which is wider than the entity-id
/// form in `_`, `+`, `=`, `,` and `@`) and the lengths it admits (one character, and the
/// longest this ARN's remaining room leaves).
fn id_rows(resource_type: &str) -> Vec<(&'static str, String)> {
    let room = RESOURCE_ARN_MAX - catalog_arn(resource_type, "").chars().count();
    vec![
        ("a plain id", "prod-1a2b3c4d5e6f7".to_string()),
        ("an id carrying an underscore", "prod_1a2b3c".to_string()),
        (
            "an id carrying a plus, an equals and a comma",
            "prod+1=2,3".to_string(),
        ),
        ("an id carrying an at sign", "prod@1a2b3c".to_string()),
        ("an id carrying a dot", "prod.1a2b3c".to_string()),
        ("a one-character id", "p".to_string()),
        (
            "the longest id an ARN of the published length leaves room for",
            "p".repeat(room),
        ),
    ]
}

/// RULE: a surface addressed by a resource ARN reports the resource that ARN named missing
/// in the one sentence this service words a missing resource of that KIND in, naming the id
/// segment the ARN carried, and that sentence is inside the message member's contract —
/// whichever characters and whatever length the ARN's own pattern let that segment have.
///
/// The rows differ along the resource kind the ARN names (the three this catalog's ARNs
/// name, each with its own sentence) and along the id segment, over [`id_rows`].
#[tokio::test]
async fn an_arn_addressed_read_names_the_id_the_arn_carried() {
    let router = emulator();

    // (the resource type segment, the sentence a missing resource of that kind is stated
    // in). `AmiProduct` is an entity type this catalog has; the other two are the other two
    // kinds its ARNs name.
    let kinds: &[(&str, Sentence)] = &[
        ("AmiProduct", |id| {
            format!("Requested entity '{id}' does not exist.")
        }),
        ("ChangeSet", |id| {
            format!("Requested change set '{id}' does not exist.")
        }),
        ("Assessment", |id| {
            format!("Requested assessment '{id}' does not exist.")
        }),
    ];

    for (resource_type, sentence) in kinds {
        for (row, id) in id_rows(resource_type) {
            let case = format!("ListTagsForResource: {resource_type} named by {row}");
            let arn = catalog_arn(resource_type, &id);
            let refused = call(
                &router,
                "POST",
                "/ListTagsForResource",
                Some(json!({ "ResourceArn": arn })),
            )
            .await;
            assert_eq!(
                (refused.status, refused.error_code(), refused.message()),
                (404, "ResourceNotFoundException", sentence(&id)),
                "case {case:?}: expected 404 ResourceNotFoundException stating {:?}, got {} \
                 {:?} with {:?}",
                sentence(&id),
                refused.status,
                refused.error_code(),
                refused.body
            );
            assert_in_message_contract(&case, &refused.message());
        }
    }
}

/// The same rule across the SURFACES: every operation addressed by a resource ARN states
/// the missing resource in that one sentence, naming the id segment the ARN carried.
///
/// The ARN each case sends names a resource TYPE this catalog does not have, which is no
/// entity resource of this catalog on any of these surfaces — so each of them reaches its
/// own 404 for the same ARN, and the rows differ along the surface and along the id
/// segment.
#[tokio::test]
async fn every_arn_addressed_surface_states_the_one_sentence() {
    let router = emulator();

    // A resource type this catalog does not have, so no surface here finds an entity under
    // it whatever the id is.
    let resource_type = "Bucket";

    for (row, id) in id_rows(resource_type) {
        let arn = catalog_arn(resource_type, &id);
        let expected = format!("Requested entity '{id}' does not exist.");
        // (the operation, its method, its URI, its body)
        let surfaces: Vec<(&str, &str, String, Option<Value>)> = vec![
            (
                "DeleteResourcePolicy",
                "DELETE",
                format!("/DeleteResourcePolicy?resourceArn={}", encoded(&arn)),
                None,
            ),
            (
                "GetResourcePolicy",
                "GET",
                format!("/GetResourcePolicy?resourceArn={}", encoded(&arn)),
                None,
            ),
            (
                "PutResourcePolicy",
                "POST",
                "/PutResourcePolicy".to_string(),
                Some(json!({
                    "ResourceArn": arn,
                    "Policy": "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\
                        \"Allow\",\"Principal\":\"*\",\"Action\":\
                        \"aws-marketplace:DescribeEntity\"}]}",
                })),
            ),
            (
                "TagResource",
                "POST",
                "/TagResource".to_string(),
                Some(json!({
                    "ResourceArn": arn,
                    "Tags": [{"Key": "owner", "Value": "catalog"}],
                })),
            ),
            (
                "UntagResource",
                "POST",
                "/UntagResource".to_string(),
                Some(json!({"ResourceArn": arn, "TagKeys": ["owner"]})),
            ),
            (
                "ListTagsForResource",
                "POST",
                "/ListTagsForResource".to_string(),
                Some(json!({"ResourceArn": arn})),
            ),
        ];

        for (operation, method, uri, body) in surfaces {
            let case = format!("{operation}: an unheld resource type named by {row}");
            let refused = call(&router, method, &uri, body).await;
            assert_eq!(
                (refused.status, refused.error_code(), refused.message()),
                (404, "ResourceNotFoundException", expected.clone()),
                "case {case:?}: expected 404 ResourceNotFoundException stating {expected:?}, \
                 got {} {:?} with {:?}",
                refused.status,
                refused.error_code(),
                refused.body
            );
            assert_in_message_contract(&case, &refused.message());
        }
    }
}

/// RULE, at the sentence itself: each of the three "does not exist" sentences holds the id
/// it names to the message member's contract — an id inside the published forms is quoted
/// whole and the sentence reads exactly as it always has, while an id no caller bounds is
/// rendered as a single line and cut to what the sentence leaves room for.
///
/// This is where the rule bites: the ARN-addressed callers pass an id only the resource
/// ARN's own pattern bounds, so the sentence cannot rest on the entity-id form its other
/// callers impose.
///
/// The rows differ along the id's characters (each line terminator a message member
/// excludes) and its length (a plain id, the longest an ARN leaves room for, and one far
/// past what a message can carry).
#[test]
fn every_missing_resource_sentence_holds_its_id_to_the_message_contract() {
    // (the noun the sentence names the kind by, the sentence builder under test)
    let sentences: &[(&str, Sentence)] = &[
        ("entity", entity_missing_message),
        ("change set", |id| {
            change_set_not_found(id).message.unwrap_or_default()
        }),
        ("assessment", |id| {
            assessment_not_found(id).message.unwrap_or_default()
        }),
    ];

    // (the name of the case, the id, what the sentence must show for it)
    let mut rows: Vec<(String, String, Option<String>)> = vec![
        (
            "a plain id".to_string(),
            "prod-1a2b3c4d5e6f7".to_string(),
            Some("prod-1a2b3c4d5e6f7".to_string()),
        ),
        (
            "the longest id a resource ARN leaves room for".to_string(),
            "p".repeat(RESOURCE_ARN_MAX - catalog_arn("Bucket", "").chars().count()),
            Some("p".repeat(RESOURCE_ARN_MAX - catalog_arn("Bucket", "").chars().count())),
        ),
        (
            "an id far longer than a message".to_string(),
            "z".repeat(4000),
            None,
        ),
    ];
    for (terminator, character, escape) in LINE_TERMINATORS {
        rows.push((
            format!("an id carrying {terminator}"),
            format!("a{character}b"),
            Some(format!("a{escape}b")),
        ));
    }

    for (noun, sentence) in sentences {
        for (row, id, shown) in &rows {
            let case = format!("the missing-{noun} sentence for {row}");
            let message = sentence(id);
            assert_in_message_contract(&case, &message);
            let prefix = format!("Requested {noun} '");
            assert!(
                message.starts_with(&prefix),
                "case {case:?}: the sentence must open with {prefix:?}, got {message:?}"
            );
            match shown {
                // An id the sentence has room for is named whole, and the sentence is
                // exactly the one every caller of this service reads.
                Some(shown) => assert_eq!(
                    message,
                    format!("Requested {noun} '{shown}' does not exist."),
                    "case {case:?}: the id must be named as sent, got {message:?}"
                ),
                // An id past that room is named as far as it fits, with the sentence's own
                // words still whole on both sides of it.
                None => {
                    assert!(
                        message.ends_with("' does not exist."),
                        "case {case:?}: the sentence itself must stay whole, got {message:?}"
                    );
                    assert!(
                        message.contains("..."),
                        "case {case:?}: an id that was cut must say so, got {message:?}"
                    );
                }
            }
        }
    }
}
