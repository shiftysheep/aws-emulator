// SPDX-License-Identifier: CC0-1.0

//! How this service words a `resourceArn` that falls outside the bounds its shape
//! declares.
//!
//! The rule under test: a string member outside a declared `@length` bound is refused in
//! the counted validation envelope with ONE clause per requirement the value broke, each
//! naming the member path and the declared requirement and stating NO value at all —
//! neither the bytes the request carried, nor a truncation of them, nor a size annotation
//! of any kind. The bound a clause advertises is the one the model declares, not the
//! length of the value that broke it.
//!
//! The rows differ along what the rule generalises over: which operation of the tagging
//! family carries the member (`ListTagsForResource`, `TagResource`, `UntagResource`),
//! which of the shape's two published bounds the value fell outside of (the ceiling, the
//! floor), HOW FAR outside it fell (one character, hundreds), and which constraint class
//! the value broke (a length bound, the pattern). The published bounds come from
//! `smithy_query(query="shape",shape="ResourceArn")` and are pinned at their published
//! values, with a value AT each bound carrying no clause about that bound.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_credentialbrokercontrol_awstesseracontrolplane::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call below is signed for.
const REGION: &str = "us-east-1";

/// The endpoint an SDK addresses this service at (its `endpointPrefix`).
const BROKER_HOST: &str = "credentialbroker-control.us-east-1.amazonaws.com";

/// The longest `ResourceArn` the model admits
/// (`smithy_query(query="shape",shape="ResourceArn")`, `length 1..1010`).
const RESOURCE_ARN_MAX: usize = 1010;

/// The shortest one it admits, from that same shape.
const RESOURCE_ARN_MIN: usize = 1;

/// The expression `ResourceArn` declares, as a clause quotes it: the published pattern
/// without the anchors a whole-value pattern wraps it in.
const RESOURCE_ARN_EXPRESSION: &str = "arn:(aws|aws-cn|aws-us-gov|aws-iso|aws-iso-b):\
     credentialbroker:[a-z0-9-]*:[0-9]{12}:credentialproviderpool/[a-z0-9]+\
     ((/credentialprovider/[a-z0-9]+)?)";

/// A SigV4 credential scope naming this service, which is how the router resolves a
/// request to it. Request authentication is off in the fixture, so the signature itself
/// is never verified.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEMULATORTEST/20260101/{REGION}/credentialbroker/\
         aws4_request, SignedHeaders=host, Signature=00"
    )
}

/// One answered call: the HTTP status and the parsed body.
#[derive(Debug)]
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The refusal message, or the empty string when the body carries none.
    fn message(&self) -> String {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The wire error code (`__type`), as a client matches on it.
    fn error_code(&self) -> String {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string()
    }
}

/// One emulator holding this service over its own engine.
struct Broker {
    router: MultiServiceRouter,
}

impl Broker {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router }
    }

    /// One `restJson1` call to this service.
    async fn post(&self, route: &str, body: &Value) -> Answer {
        let request = http::Request::builder()
            .method(http::Method::POST)
            .uri(format!("https://{BROKER_HOST}{route}"))
            .header("host", BROKER_HOST)
            .header("content-type", "application/json")
            .header("authorization", authorization())
            .body(bytes::Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        Answer { status, body }
    }
}

/// An ARN of the modelled form whose embedded pool id is padded to make the whole ARN
/// exactly `characters` long.
fn arn_of_length(characters: usize) -> String {
    let prefix = format!(
        "arn:aws:credentialbroker:{REGION}:{}:credentialproviderpool/",
        ::engine::emulator_account_id()
    );
    assert!(
        characters > prefix.len(),
        "an ARN of {characters} characters must be longer than the {} the modelled prefix \
         takes",
        prefix.len()
    );
    format!("{prefix}{}", "a".repeat(characters - prefix.len()))
}

/// The whole refusal message a set of broken requirements earns: the counted prefix, one
/// clause per requirement naming the member and the requirement, joined by `; `, and no
/// value anywhere in it.
fn stated_refusal(clauses: &[(&str, String)]) -> String {
    let count = clauses.len();
    let plural = if count == 1 { "error" } else { "errors" };
    let stated = clauses
        .iter()
        .map(|(member, requirement)| {
            format!("Value at '{member}' failed to satisfy constraint: {requirement}")
        })
        .collect::<Vec<_>>()
        .join("; ");
    format!("{count} validation {plural} detected: {stated}")
}

/// The clause stating the ceiling `ResourceArn` declares.
fn arn_ceiling() -> String {
    format!("Member must have length less than or equal to {RESOURCE_ARN_MAX}")
}

/// The clause stating its floor.
fn arn_floor() -> String {
    format!("Member must have length greater than or equal to {RESOURCE_ARN_MIN}")
}

/// The clause stating its pattern.
fn arn_pattern() -> String {
    format!("Member must satisfy regular expression pattern: {RESOURCE_ARN_EXPRESSION}")
}

/// One row: a request carrying a `resourceArn`, and the sentence it must be refused with.
struct Row {
    case: &'static str,
    route: &'static str,
    request: Value,
    /// The value the request carried, so the assertions can prove the refusal quotes
    /// none of it.
    carried: String,
    expected: String,
}

/// RULE: a `resourceArn` outside a declared `@length` bound is refused with one counted
/// clause per broken requirement, naming the member and the DECLARED bound and stating no
/// value, no truncation of it and no size annotation — whichever operation of the tagging
/// family carries the member, whichever bound the value fell outside of, and however far
/// outside it fell.
#[tokio::test]
async fn a_resource_arn_outside_its_declared_bounds_states_no_value_and_no_size() {
    let broker = Broker::new();

    let one_past_ceiling = arn_of_length(RESOURCE_ARN_MAX + 1);
    let far_past_ceiling = arn_of_length(RESOURCE_ARN_MAX + 777);

    let rows = vec![
        Row {
            case: "a tag listing of an ARN one character past the ceiling",
            route: "/ListTagsForResource",
            request: json!({"resourceArn": one_past_ceiling}),
            carried: one_past_ceiling.clone(),
            expected: stated_refusal(&[("resourceArn", arn_ceiling())]),
        },
        Row {
            case: "a tag write carrying the same over-long ARN",
            route: "/TagResource",
            request: json!({"resourceArn": one_past_ceiling, "tags": {"team": "identity"}}),
            carried: one_past_ceiling.clone(),
            expected: stated_refusal(&[("resourceArn", arn_ceiling())]),
        },
        Row {
            case: "a tag removal carrying the same over-long ARN",
            route: "/UntagResource",
            request: json!({"resourceArn": one_past_ceiling, "tagKeys": ["team"]}),
            carried: one_past_ceiling.clone(),
            expected: stated_refusal(&[("resourceArn", arn_ceiling())]),
        },
        Row {
            case: "a tag listing of an ARN hundreds of characters past the ceiling, which \
                   earns the identical sentence",
            route: "/ListTagsForResource",
            request: json!({"resourceArn": far_past_ceiling}),
            carried: far_past_ceiling.clone(),
            expected: stated_refusal(&[("resourceArn", arn_ceiling())]),
        },
        Row {
            case: "a tag listing of an empty ARN, one character under the floor",
            route: "/ListTagsForResource",
            request: json!({"resourceArn": ""}),
            carried: String::new(),
            expected: stated_refusal(&[
                ("resourceArn", arn_floor()),
                ("resourceArn", arn_pattern()),
            ]),
        },
        Row {
            case: "a tag listing of an ARN at the floor, which breaks only the pattern",
            route: "/ListTagsForResource",
            request: json!({"resourceArn": "a".repeat(RESOURCE_ARN_MIN)}),
            carried: "a".repeat(RESOURCE_ARN_MIN),
            expected: stated_refusal(&[("resourceArn", arn_pattern())]),
        },
    ];

    for row in &rows {
        let case = row.case;
        let refused = broker.post(row.route, &row.request).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: a value outside a declared bound is the modelled 400, got \
             {refused:?}"
        );
        assert_eq!(
            refused.error_code(),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {}",
            refused.error_code()
        );
        let message = refused.message();
        assert_eq!(
            message, row.expected,
            "case {case:?}: expected {:?}, got {message:?}",
            row.expected
        );
        // The two ways a value leaks into a clause: quoted whole or quoted truncated, and
        // annotated with how long it was.
        if row.carried.len() >= 40 {
            assert!(
                !message.contains(&row.carried[..40]),
                "case {case:?}: the refusal must quote none of the rejected value, got \
                 {message:?}"
            );
        }
        assert!(
            !message.contains("bytes"),
            "case {case:?}: the refusal must carry no size annotation, got {message:?}"
        );
    }
}

/// RULE: a value AT a published bound is not outside it, so no clause about that bound is
/// stated — the refusal a value at the ceiling earns is about what else it broke, and it
/// still quotes no value.
#[tokio::test]
async fn a_resource_arn_at_the_ceiling_earns_no_clause_about_that_ceiling() {
    let broker = Broker::new();

    let at_ceiling = arn_of_length(RESOURCE_ARN_MAX);
    let refused = broker
        .post("/ListTagsForResource", &json!({"resourceArn": at_ceiling}))
        .await;
    let message = refused.message();
    assert_eq!(
        refused.status, 400,
        "an ARN that embeds an id longer than one can be is still refused, got {refused:?}"
    );
    assert!(
        !message.is_empty(),
        "the refusal must state a sentence, got {refused:?}"
    );
    assert!(
        !message.contains(&arn_ceiling()),
        "an ARN of exactly {RESOURCE_ARN_MAX} characters is within the declared bound, so no \
         clause may state it, got {message:?}"
    );
    assert!(
        !message.contains(&at_ceiling[..40]),
        "the refusal must quote none of the rejected value, got {message:?}"
    );
    assert!(
        !message.contains("bytes"),
        "the refusal must carry no size annotation, got {message:?}"
    );
}
