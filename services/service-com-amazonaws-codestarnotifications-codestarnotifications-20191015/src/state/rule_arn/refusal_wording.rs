// SPDX-License-Identifier: CC0-1.0

//! The wire answer every operation that names a notification rule by ARN gives a refused
//! `Arn`, driven through this service's own dispatch.
//!
//! The RULE: the two classes [`super::RuleArnRefusal`] names are worded in ONE pair of
//! modelled shapes — `NotAuthorized` as `AccessDeniedException` (HTTP 403) stating the
//! submitted ARN, `OutsideModelledForm` as `ValidationException` (HTTP 400) naming the
//! member, quoting the submitted value and advertising the expression — whichever operation
//! took the value, because [`super::RuleArnRefusal::into_error`] is the one place that
//! mapping lives and each handler supplies only its own two error constructors.
//!
//! The rows are every operation whose input carries the member — the set that each used to
//! re-derive the mapping for itself — crossed with values of both classes that break
//! DIFFERENT fields of the ARN form, so neither the operation, the field nor where the value
//! travels (`UntagResource` carries it in the request URI) can key the answer.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The region every call here is signed for.
const REGION: &str = "us-east-1";

/// The expression `NotificationRuleArn` carries, as the model spells it
/// (`smithy_query(query="shape",shape="NotificationRuleArn")`) — what a constraint refusal
/// advertises for the member.
const MODELLED_PATTERN: &str =
    r"^arn:aws[^:\s]*:codestar-notifications:[^:\s]+:\d{12}:notificationrule\/(.*\S)?$";

/// The class of answer a row expects, with the whole wire answer each class states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    /// The value names a resource no policy for these actions can grant.
    NotAuthorized,
    /// The value names no resource at all, or a rule in a form the expression excludes.
    OutsideModelledForm,
}

impl Class {
    /// The HTTP status of the modelled shape the class is worded in.
    fn status(self) -> u16 {
        match self {
            Self::NotAuthorized => 403,
            Self::OutsideModelledForm => 400,
        }
    }

    /// The wire error code a client branches on.
    fn code(self) -> &'static str {
        match self {
            Self::NotAuthorized => "AccessDeniedException",
            Self::OutsideModelledForm => "ValidationException",
        }
    }

    /// The whole text the class states for `arn`, written out here rather than read back
    /// off the code under test.
    fn message(self, arn: &str) -> String {
        match self {
            Self::NotAuthorized => format!(
                "You don't have sufficient permissions to perform operations on the \
                 following resource: {arn}. For more information, see the notifications \
                 feature documentation in the user guide for the Developer Tools console."
            ),
            Self::OutsideModelledForm => format!(
                "1 validation error detected: Value '{arn}' at 'arn' failed to satisfy \
                 constraint: Member must satisfy regular expression pattern: \
                 {MODELLED_PATTERN}"
            ),
        }
    }
}

/// One value as a URI component: every byte outside the unreserved set travels as the `%XX`
/// of that byte, which is how an ARN's `:` and `/` stay inside ONE path segment
/// (`UntagResource` binds `Arn` to `@httpLabel`).
fn encoded(value: &str) -> String {
    percent_encoding::utf8_percent_encode(value, percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// A target address for the operations that need one, so the `Arn` is the only thing a row
/// puts under test.
const TARGET: &str = "arn:aws:sns:us-east-1:123456789012:refusal-topic";

/// Every operation of this service whose input carries the rule `Arn` — the eight that each
/// held a copy of the class-to-shape mapping — as the request line and body it sends for
/// `arn`.
fn requests_for(arn: &str) -> Vec<(&'static str, String, Value)> {
    vec![
        (
            "DescribeNotificationRule",
            "/describeNotificationRule".to_string(),
            json!({ "Arn": arn }),
        ),
        (
            "DeleteNotificationRule",
            "/deleteNotificationRule".to_string(),
            json!({ "Arn": arn }),
        ),
        (
            "UpdateNotificationRule",
            "/updateNotificationRule".to_string(),
            json!({ "Arn": arn, "Status": "DISABLED" }),
        ),
        (
            "Subscribe",
            "/subscribe".to_string(),
            json!({ "Arn": arn, "Target": { "TargetType": "SNS", "TargetAddress": TARGET } }),
        ),
        (
            "Unsubscribe",
            "/unsubscribe".to_string(),
            json!({ "Arn": arn, "TargetAddress": TARGET }),
        ),
        (
            "TagResource",
            "/tagResource".to_string(),
            json!({ "Arn": arn, "Tags": { "team": "dev" } }),
        ),
        (
            "ListTagsForResource",
            "/listTagsForResource".to_string(),
            json!({ "Arn": arn }),
        ),
        (
            // The one operation that carries neither member in the body.
            "UntagResource",
            format!("/untagResource/{}?tagKeys=team", encoded(arn)),
            json!({}),
        ),
    ]
}

/// POST one restJson1 request to this service behind the router that mounts it, and return
/// its status, its wire error code and its `Message`.
async fn post(router: &MultiServiceRouter, path: &str, body: &Value) -> (u16, String, String) {
    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTFIXTURE/20260101/{REGION}/codestar-notifications/\
         aws4_request, SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
    );
    let request = ::http::Request::builder()
        .method("POST")
        .uri(format!(
            "https://codestar-notifications.{REGION}.amazonaws.com{path}"
        ))
        .header("content-type", "application/json")
        .header("authorization", authorization)
        .body(::bytes::Bytes::from(
            ::serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("<none>")
        .to_string();
    let parsed: Value = if response.body().is_empty() {
        Value::Object(::serde_json::Map::new())
    } else {
        ::serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    let message = parsed
        .get("Message")
        .or_else(|| parsed.get("message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    (status, code, message)
}

/// RULE: a value that cannot name a notification rule of this service earns the modelled
/// shape of its CLASS — `AccessDeniedException` (403) for a value naming a resource no
/// policy for these actions can grant, `ValidationException` (400) for every other value
/// outside the member's modelled expression — with the same status, code and text from
/// EVERY operation that takes the member, because one function words both classes.
///
/// The rows differ in the operation (all eight, body-carried and URI-carried alike) crossed
/// with which field of the ARN form the value breaks: the resource type and the service
/// namespace, which TYPE the resource and so decide the authorization class, against the
/// account field, a value that is no ARN at all and an empty resource field, which name no
/// resource to authorize.
#[tokio::test]
async fn every_operation_words_both_refusal_classes_the_same_way() {
    let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signature verification is the emulator's, not this service's.
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(engine));

    let id = "11111111-1111-4111-8111-111111111111";
    // (which field of the form the value breaks, the submitted value, the class it earns)
    let values: Vec<(&str, String, Class)> = vec![
        (
            "the resource type is not a notification rule",
            format!("arn:aws:codestar-notifications:{REGION}:000000000000:wrongsegment/{id}"),
            Class::NotAuthorized,
        ),
        (
            "another service's namespace",
            format!("arn:aws:codepipeline:{REGION}:000000000000:notificationrule/{id}"),
            Class::NotAuthorized,
        ),
        (
            "an account that is not twelve digits",
            format!("arn:aws:codestar-notifications:{REGION}:12345:notificationrule/{id}"),
            Class::OutsideModelledForm,
        ),
        (
            "an empty resource field, which names no resource to authorize",
            format!("arn:aws:codestar-notifications:{REGION}:000000000000:"),
            Class::OutsideModelledForm,
        ),
        (
            "not an ARN at all",
            "not-an-arn".to_string(),
            Class::OutsideModelledForm,
        ),
    ];

    for (form, value, class) in values {
        for (operation, line, body) in requests_for(&value) {
            let case = format!("{operation} with {form}");
            let (status, code, message) = post(&router, &line, &body).await;
            assert_eq!(
                status,
                class.status(),
                "case {case:?} ({class:?}): expected status {}, got {status} with \
                 {code}: {message:?}",
                class.status()
            );
            assert_eq!(
                code,
                class.code(),
                "case {case:?} ({class:?}): expected {}, got {code} with {message:?}",
                class.code()
            );
            let expected = class.message(&value);
            assert_eq!(
                message, expected,
                "case {case:?} ({class:?}): expected {expected:?}, got {message:?}"
            );
        }
    }
}
