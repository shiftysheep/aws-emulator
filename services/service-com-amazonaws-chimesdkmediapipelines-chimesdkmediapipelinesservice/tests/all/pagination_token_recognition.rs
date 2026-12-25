// SPDX-License-Identifier: CC0-1.0

//! Which `next-token` values a listing of this service RESUMES from, and how it refuses every
//! other one, end to end over HTTP.
//!
//! Every assertion goes through the wire: the suite reuses the configuration lifecycle suite's
//! `Emulator` harness, which mounts this service on the real `MultiServiceRouter` and
//! dispatches `http::Request`s, so what it pins is the emulator's HTTP behaviour and not an
//! internal helper.
//!
//! The rules under test, each one level above the recorded case (one listing, one token):
//!
//! > 1. A continuation token carries the position it names INSIDE it, so a listing resumes
//! >    only from a value it ISSUED itself: every other value — however well-formed — is
//! >    refused with this service's modelled 400 `BadRequestException`, carrying `Code`
//! >    `BadRequest`, the one fixed sentence it words an unrecognized token with and a
//! >    `RequestId`, and never served a page.
//! > 2. A `next-token` the member's own `@pattern` does not account for END TO END is refused
//! >    by MEMBER VALIDATION instead, ahead of any handler: the boundary's 400
//! >    `ValidationException` carrying AWS's envelope over a clause naming the submitted
//! >    value, the member's wire path and the declared expression — never this service's
//! >    `BadRequestException`, because a malformed value and an unrecognized one are different
//! >    failures a client branches on differently.
//!
//! The rows span what the rules generalise over: every listing this service publishes (so the
//! rule is about the service's pagination and not about one operation), every FORM an
//! unissued value takes (text that is no token at all, an issued token altered, shortened,
//! lengthened or minted under another store's key, a bare cursor carrying no authenticator,
//! the empty value the member's length admits) and every line terminator the declared
//! expression's `.` cannot match, wherever in the value it sits.

use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmediapipelines_chimesdkmediapipelinesservice::state::PageTokenKey;

use crate::media_insights_pipeline_configuration_lifecycle::{
    Emulator, Response, BAD_REQUEST_EXCEPTION, ROLE_ARN, VALIDATION_EXCEPTION,
};

/// The `ErrorCode` value this service's `BadRequestException` carries in its body `Code`
/// member. Source: `smithy_query(query="shape",shape="ErrorCode")` — `BadRequest | Conflict |
/// Forbidden | NotFound | …`.
const ERROR_CODE_BAD_REQUEST: &str = "BadRequest";

/// The sentence this service words an unrecognized pagination token with. The model states no
/// text for it, so this is RECORDED behaviour: fixed text with no variable parts — it quotes
/// neither the token the request carried nor the collection it was offered for.
const NOT_RECOGNIZED: &str = "The provided NextToken is not recognized";

/// The expression the model declares for every `NextToken` of this service, which a clause
/// quotes as published. Source: `smithy_query(query="operation",
/// operation="ListMediaCapturePipelines")` — `NextToken` targets `String` with `@length`
/// 0..4096 and `@pattern` `.*`.
const NEXT_TOKEN_PATTERN: &str = ".*";

/// The member path a clause about `NextToken` names: the member's own lowerCamel wire
/// spelling, which is what the framework's walk reports a violation at.
const NEXT_TOKEN_PATH: &str = "nextToken";

/// The modelled maximum of `NextToken`, from the same query: the length past which the
/// boundary's own `@length` check refuses a value.
const NEXT_TOKEN_MAX: usize = 4096;

/// One paginated listing of this service: the route it is served at, and the member its page
/// of records arrives in. Source: `smithy_query(query="digest")`.
struct Listing {
    case: &'static str,
    path: &'static str,
    items: &'static str,
}

/// Every listing this service publishes, so a rule about its pagination is asserted on all of
/// them rather than on the one the divergence was recorded against.
const LISTINGS: [Listing; 4] = [
    Listing {
        case: "ListMediaCapturePipelines",
        path: "/sdk-media-capture-pipelines",
        items: "MediaCapturePipelines",
    },
    Listing {
        case: "ListMediaPipelines",
        path: "/sdk-media-pipelines",
        items: "MediaPipelines",
    },
    Listing {
        case: "ListMediaInsightsPipelineConfigurations",
        path: "/media-insights-pipeline-configurations",
        items: "MediaInsightsPipelineConfigurations",
    },
    Listing {
        case: "ListMediaPipelineKinesisVideoStreamPools",
        path: "/media-pipeline-kinesis-video-stream-pools",
        items: "KinesisVideoStreamPools",
    },
];

/// Put two records in every collection this service lists, so each listing has a second page
/// to offer a token for.
async fn seeded() -> Emulator {
    let emulator = Emulator::new();
    for index in 0..2 {
        let pipeline = emulator
            .call(
                "POST",
                "/sdk-media-capture-pipelines",
                Some(json!({
                    "SourceType": "ChimeSdkMeeting",
                    "SourceArn": format!("arn:aws:chime:us-west-2:000000000000:meeting/m{index}"),
                    "SinkType": "S3Bucket",
                    "SinkArn": format!("arn:aws:s3:::bucket/capture-{index}"),
                })),
            )
            .await;
        assert_eq!(
            pipeline.status, 201,
            "setup: a capture pipeline must be created, got {} body {:?}",
            pipeline.status, pipeline.body
        );
        let configuration = emulator
            .call(
                "POST",
                "/media-insights-pipeline-configurations",
                Some(json!({
                    "MediaInsightsPipelineConfigurationName": format!("paged-configuration-{index}"),
                    "ResourceAccessRoleArn": ROLE_ARN,
                    "Elements": [
                        {
                            "Type": "AmazonTranscribeProcessor",
                            "AmazonTranscribeProcessorConfiguration": { "LanguageCode": "en-US" },
                        },
                        {
                            "Type": "KinesisDataStreamSink",
                            "KinesisDataStreamSinkConfiguration": {
                                "InsightsTarget": "arn:aws:kinesis:us-west-2:000000000000:stream/insights",
                            },
                        },
                    ],
                })),
            )
            .await;
        assert_eq!(
            configuration.status, 201,
            "setup: a configuration must be created, got {} body {:?}",
            configuration.status, configuration.body
        );
        let pool = emulator
            .call(
                "POST",
                "/media-pipeline-kinesis-video-stream-pools",
                Some(json!({
                    "PoolName": format!("paged-pool-{index}"),
                    "StreamConfiguration": { "Region": "us-west-2" },
                })),
            )
            .await;
        assert_eq!(
            pool.status, 201,
            "setup: a pool must be created, got {} body {:?}",
            pool.status, pool.body
        );
    }
    emulator
}

/// `value` as a client puts it in a query string: every byte outside the unreserved set
/// percent-encoded, so a token travels back exactly as it was issued and a value carrying a
/// control character reaches the member at all.
fn query_encoded(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// The records one page reports, by their position in the listing's own member.
fn page_items(listing: &Listing, response: &Response) -> Vec<Value> {
    response
        .body
        .pointer(&format!("/{}", listing.items))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The first page of `listing` at a page size of one, and the token it offers to resume from.
async fn first_page(emulator: &Emulator, listing: &Listing) -> (Vec<Value>, String) {
    let page = emulator
        .call("GET", &format!("{}?max-results=1", listing.path), None)
        .await;
    assert_eq!(
        page.status, 200,
        "case {:?}: the first page must be served, got {} body {:?}",
        listing.case, page.status, page.body
    );
    let token = page
        .body
        .get("NextToken")
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: a second record remains, so a NextToken is due, got {:?}",
                listing.case, page.body
            )
        })
        .to_string();
    (page_items(listing, &page), token)
}

/// Values of the SHAPE a caller can assemble that no listing of this service issued, built
/// around a token one of them did.
///
/// The forms span what "not a token this service issued" covers: text that is no token at all,
/// an issued token altered, cut short or lengthened, a value of the right shape minted under
/// ANOTHER store's key (the case only the authenticator can refuse), a bare cursor
/// carrying no authenticator at all — which is the form this service's tokens took before the
/// position travelled authenticated — and the EMPTY token, a value the member's `@length`
/// admits and no listing ever issued.
fn unissued_tokens(issued: &str) -> Vec<(String, String)> {
    let altered = {
        let mut characters: Vec<char> = issued.chars().collect();
        let last = characters.len() - 1;
        characters[last] = if characters[last] == '0' { '1' } else { '0' };
        characters.into_iter().collect::<String>()
    };
    // The cursor a page of this service resumes at is a fixed-width hexadecimal sequence
    // number; a store's own key is what authenticates it, and `PageTokenKey::new()` is
    // another store's.
    let under_another_key = ::hex::encode(PageTokenKey::new().mint("0000000000000000"));
    vec![
        (
            "text that is no token at all".to_string(),
            "not-a-token-this-service-issued".to_string(),
        ),
        ("an issued token altered".to_string(), altered),
        (
            "an issued token cut short".to_string(),
            issued[..issued.len() - 2].to_string(),
        ),
        (
            "an issued token with two more digits".to_string(),
            format!("{issued}00"),
        ),
        (
            "a token of the right shape minted under another store's key".to_string(),
            under_another_key,
        ),
        (
            "a bare cursor carrying no authenticator".to_string(),
            "0000000000000000".to_string(),
        ),
        (
            "a value of an issued token's length carrying no authenticator".to_string(),
            "0".repeat(issued.len()),
        ),
        (
            "a value that is not hexadecimal at all".to_string(),
            "zzzz".to_string(),
        ),
        (
            "a value at the member's modelled maximum".to_string(),
            "a".repeat(NEXT_TOKEN_MAX),
        ),
        (
            "the empty token, which the member's length admits".to_string(),
            String::new(),
        ),
    ]
}

/// RULE 1: a listing resumes only from a token it ISSUED, and refuses every other value with
/// this service's modelled `BadRequestException` — on every listing it publishes, and for
/// every form an unissued value takes.
#[tokio::test]
async fn a_listing_resumes_only_from_a_token_it_issued() {
    let emulator = seeded().await;
    for listing in &LISTINGS {
        let (first, token) = first_page(&emulator, listing).await;
        assert_eq!(
            first.len(),
            1,
            "case {:?}: a page size of one reports one record, got {first:?}",
            listing.case
        );

        // The token it DID issue resumes the walk, so the rule is "only what it issued" and
        // not "nothing at all".
        let resumed = emulator
            .call(
                "GET",
                &format!(
                    "{}?max-results=1&next-token={}",
                    listing.path,
                    query_encoded(&token)
                ),
                None,
            )
            .await;
        assert_eq!(
            resumed.status, 200,
            "case {:?}: an issued token must resume the listing, got {} body {:?}",
            listing.case, resumed.status, resumed.body
        );
        let second = page_items(listing, &resumed);
        assert_eq!(
            second.len(),
            1,
            "case {:?}: the second page reports the one record that remains, got {second:?}",
            listing.case
        );
        assert_ne!(
            second, first,
            "case {:?}: the second page must report the record the first did not, got \
             {second:?} after {first:?}",
            listing.case
        );
        assert!(
            resumed.body.get("NextToken").is_none(),
            "case {:?}: nothing remains beyond the second page, so no NextToken is due, got \
             {:?}",
            listing.case,
            resumed.body
        );

        for (form, unissued) in unissued_tokens(&token) {
            let case = format!("{} / {form}", listing.case);
            let refused = emulator
                .call(
                    "GET",
                    &format!("{}?next-token={}", listing.path, query_encoded(&unissued)),
                    None,
                )
                .await;
            assert_eq!(
                refused.status, 400,
                "case {case:?}: expected 400, got {} body {:?}",
                refused.status, refused.body
            );
            assert_eq!(
                refused.error_code(),
                BAD_REQUEST_EXCEPTION,
                "case {case:?}: expected this service's modelled error, got {:?}",
                refused.body
            );
            assert_eq!(
                str_at(&refused, "/Code"),
                ERROR_CODE_BAD_REQUEST,
                "case {case:?}: expected the modelled error code, got {:?}",
                refused.body
            );
            assert_eq!(
                str_at(&refused, "/Message"),
                NOT_RECOGNIZED,
                "case {case:?}: expected the recorded sentence, got {:?}",
                refused.body
            );
            assert!(
                !str_at(&refused, "/RequestId").is_empty(),
                "case {case:?}: every error of this service reports a RequestId, got {:?}",
                refused.body
            );
            assert!(
                page_items(listing, &refused).is_empty(),
                "case {case:?}: a refused token must be served no page, got {:?}",
                refused.body
            );
        }
    }
}

/// The clause a `@pattern` violation is stated with: the submitted value, the member's wire
/// path and the expression the value had to satisfy.
fn pattern_clause(value: &str) -> String {
    format!(
        "Value '{value}' at '{NEXT_TOKEN_PATH}' failed to satisfy constraint: Member must \
         satisfy regular expression pattern: {NEXT_TOKEN_PATTERN}"
    )
}

/// The values the declared expression does not account for end to end: one carrying a line
/// terminator, which its `.` matches none of.
///
/// The rows span every line terminator of the expression grammar and where in the value it
/// sits; the recorded case — a line feed inside the token — is the first row.
fn values_carrying_a_line_terminator() -> Vec<(&'static str, String)> {
    vec![
        ("a line feed inside the token", "sim2real\ntoken".to_string()),
        ("a line feed ending the token", "sim2real-token\n".to_string()),
        ("a line feed opening the token", "\nsim2real-token".to_string()),
        (
            "a carriage return inside the token",
            "sim2real\rtoken".to_string(),
        ),
        (
            "CRLF inside the token",
            "sim2real\r\ntoken".to_string(),
        ),
        (
            "the next-line character inside the token",
            "sim2real\u{0085}token".to_string(),
        ),
        (
            "a line separator inside the token",
            "sim2real\u{2028}token".to_string(),
        ),
        (
            "a paragraph separator inside the token",
            "sim2real\u{2029}token".to_string(),
        ),
    ]
}

/// RULE 2: a `next-token` the member's declared expression does not account for end to end is
/// refused by MEMBER VALIDATION — the boundary's `ValidationException` over AWS's envelope,
/// naming the submitted value, the member and the expression — and never by the handler's
/// unrecognized-token refusal.
#[tokio::test]
async fn a_next_token_outside_the_declared_expression_is_the_boundarys_validation_exception() {
    let emulator = seeded().await;
    for listing in &LISTINGS {
        for (form, value) in values_carrying_a_line_terminator() {
            let case = format!("{} / {form}", listing.case);
            let refused = emulator
                .call(
                    "GET",
                    &format!("{}?next-token={}", listing.path, query_encoded(&value)),
                    None,
                )
                .await;
            assert_eq!(
                refused.status, 400,
                "case {case:?}: expected 400, got {} body {:?}",
                refused.status, refused.body
            );
            assert_eq!(
                refused.error_code(),
                VALIDATION_EXCEPTION,
                "case {case:?}: expected the boundary's error code and not the handler's, got \
                 {:?}",
                refused.body
            );
            let message = message_of(&refused);
            assert_eq!(
                message,
                format!("1 validation error detected: {}", pattern_clause(&value)),
                "case {case:?}: expected AWS's validation message, got {message:?}"
            );
            assert!(
                !message.contains(NOT_RECOGNIZED),
                "case {case:?}: a malformed value is not an unrecognized token, got {message:?}"
            );
        }
    }
}

/// RULE 2, where the same value breaks a constraint the boundary's own walk DOES apply: both
/// clauses are stated in ONE counted refusal, so a request breaking the expression and the
/// declared length is not two refusals and not one clause short.
#[tokio::test]
async fn a_value_breaking_the_expression_and_the_length_is_one_refusal_with_both_clauses() {
    let emulator = seeded().await;
    // One character past the modelled maximum, carrying the line terminator the expression
    // cannot account for.
    let value = format!("{}\n{}", "a".repeat(NEXT_TOKEN_MAX), "b");
    let refused = emulator
        .call(
            "GET",
            &format!(
                "{}?next-token={}",
                LISTINGS[0].path,
                query_encoded(&value)
            ),
            None,
        )
        .await;
    let case = "a value past the modelled maximum carrying a line feed";
    assert_eq!(
        refused.status, 400,
        "case {case:?}: expected 400, got {} body {:?}",
        refused.status, refused.body
    );
    assert_eq!(
        refused.error_code(),
        VALIDATION_EXCEPTION,
        "case {case:?}: expected the boundary's error code, got {:?}",
        refused.body
    );
    let message = message_of(&refused);
    assert!(
        message.starts_with("2 validation errors detected: "),
        "case {case:?}: expected one refusal counting both clauses, got {message:?}"
    );
    assert!(
        message.contains(&pattern_clause(&value)),
        "case {case:?}: expected the expression clause, got {message:?}"
    );
    assert!(
        message.contains(&format!(
            "at '{NEXT_TOKEN_PATH}' failed to satisfy constraint: Member must have length less \
             than or equal to {NEXT_TOKEN_MAX}"
        )),
        "case {case:?}: expected the declared-length clause, got {message:?}"
    );
}

/// The `message` of an error answer, whichever casing the layer that produced it spells.
fn message_of(response: &Response) -> String {
    response
        .body
        .pointer("/message")
        .or_else(|| response.body.pointer("/Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The string one member of an answer's body carries, empty when it carries none.
fn str_at(response: &Response, pointer: &str) -> String {
    response
        .body
        .pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}
