// SPDX-License-Identifier: CC0-1.0

//! How this endpoint words a request whose COLLECTION member breaks the `@length` the model
//! publishes for it, driven as `restJson1` requests through the same `MultiServiceRouter` the
//! production emulator mounts — so what is asserted is what a signed AWS SDK request observes.
//!
//! The rule under test ([`super`]): such a request is refused with HTTP 400 and the modelled
//! `ValidationException`, carrying the constraint report whose clause QUOTES the collection the
//! request carried — a map as `{<key>=<value>, …}` over its entries, a list as
//! `[<element>, …]` — against the member's position alone, which is what every clause about a
//! scalar still states.
//!
//! The rows span what the rule generalises over: which collection a clause is about (a map and
//! a list), which bound it broke (a maximum, one entry past it, and a minimum, with nothing in
//! it), which operation took the request (two creates and a read), and whether the refusal
//! carries another member's clause beside it. The bounds are the model's:
//! `smithy_query(query="operation",operation="CreateS3TableIntegration,CreateTelemetryRule,\
//! ListResourceTelemetryForOrganization,CreateTelemetryPipeline")`.

use ::std::sync::Arc;

use ::serde_json::{json, Map, Value};
use ::smithy_server_runtime::MultiServiceRouter;

/// The region every request below signs for.
const REGION: &str = "us-west-2";

/// The most entries a tag map may carry, and the fewest: the `@length` of the `TagMapInput`
/// every `Tags` member of this model targets
/// (`smithy_query(query="shape",shape="TagMapInput")`).
const MAX_TAGS: usize = 50;

/// See [`MAX_TAGS`].
const MIN_TAGS: usize = 1;

/// The most account identifiers a request may list: the `@length` maximum of the
/// `AccountIdentifiers` list (`smithy_query(query="shape",shape="AccountIdentifiers")`).
const MAX_ACCOUNT_IDENTIFIERS: usize = 10;

/// A role ARN satisfying `ResourceArn`'s own modelled `@length` and `@pattern`, so a refusal
/// of one of these requests is a refusal of the collection member alone.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/telemetry-s3-tables";

/// One emulator with an empty store, mounted exactly as the router mounts it.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(engine));
    router
}

/// A request signed for `observabilityadmin` in [`REGION`], which is what the router routes on.
fn request(uri: &str, body: &Value) -> ::http::Request<::bytes::Bytes> {
    ::http::Request::builder()
        .method("POST")
        .uri(uri)
        .header("host", format!("observabilityadmin.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDOBSTEST/20260101/{REGION}/observabilityadmin/\
                 aws4_request, SignedHeaders=host, Signature=0000"
            ),
        )
        .body(::bytes::Bytes::from(
            ::serde_json::to_vec(body).expect("serialize the request body"),
        ))
        .expect("a well-formed test request")
}

/// Status and parsed body of one call, with the `x-amzn-errortype` header folded into the
/// body so one accessor reads the error shape whichever way the protocol carries it.
async fn call(router: &MultiServiceRouter, uri: &str, body: &Value) -> (u16, Value) {
    let response = router.dispatch(request(uri, body)).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let raw = response.into_body();
    let mut parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        ::serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    if let (Some(error_type), Value::Object(map)) = (error_type, &mut parsed) {
        map.entry("__type")
            .or_insert_with(|| Value::String(error_type));
    }
    (status, parsed)
}

/// The modelled error shape a failed call reported.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or("<no __type>")
        .to_string()
}

/// The sentence a constraint report carries: the LOWERCASE `message` member the framework
/// layer states its text under.
fn reported(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// `count` distinct tags, keyed so that the keys sort in the order they were built — the
/// entries a clause quotes are stated in KEY order.
fn tags(count: usize) -> Map<String, Value> {
    (1..=count)
        .map(|at| {
            (
                format!("label-{at:02}"),
                Value::String(format!("value-{at:02}")),
            )
        })
        .collect()
}

/// Those same tags as a clause quotes them: `{<key>=<value>, …}` in key order.
fn quoted_tags(count: usize) -> String {
    let entries: Vec<String> = (1..=count)
        .map(|at| format!("label-{at:02}=value-{at:02}"))
        .collect();
    format!("{{{}}}", entries.join(", "))
}

/// `count` distinct account identifiers, each the 12 digits `AccountIdentifier` admits.
fn account_identifiers(count: usize) -> Vec<String> {
    (1..=count).map(|at| format!("{at:012}")).collect()
}

/// Those same identifiers as a clause quotes them: `[<element>, …]` in the order the request
/// carried them.
fn quoted_account_identifiers(count: usize) -> String {
    format!("[{}]", account_identifiers(count).join(", "))
}

/// One row: the request, and the whole sentence this endpoint answers it with.
struct Quoted {
    case: String,
    uri: &'static str,
    body: Value,
    expected: String,
}

/// Every row of the rule, built from the model's own bounds.
fn quoted_rows() -> Vec<Quoted> {
    let over = MAX_TAGS + 1;
    vec![
        Quoted {
            case: format!("a create carrying {over} tags, one past the published maximum"),
            uri: "/CreateS3TableIntegration",
            body: json!({
                "RoleArn": ROLE_ARN,
                "Encryption": { "SseAlgorithm": "AES256" },
                "Tags": tags(over),
            }),
            expected: format!(
                "1 validation error detected: Value '{}' at 'tags' failed to satisfy \
                 constraint: Member must have length less than or equal to {MAX_TAGS}",
                quoted_tags(over)
            ),
        },
        Quoted {
            case: "a create carrying an empty tag map, under the published minimum".to_string(),
            uri: "/CreateS3TableIntegration",
            body: json!({
                "RoleArn": ROLE_ARN,
                "Encryption": { "SseAlgorithm": "AES256" },
                "Tags": tags(0),
            }),
            expected: format!(
                "1 validation error detected: Value '{{}}' at 'tags' failed to satisfy \
                 constraint: Member must have length greater than or equal to {MIN_TAGS}"
            ),
        },
        Quoted {
            case: format!("another create carrying {over} tags"),
            uri: "/CreateTelemetryRule",
            body: json!({
                "RuleName": "quoted-collection-rule",
                "Rule": { "TelemetryType": "Logs" },
                "Tags": tags(over),
            }),
            expected: format!(
                "1 validation error detected: Value '{}' at 'tags' failed to satisfy \
                 constraint: Member must have length less than or equal to {MAX_TAGS}",
                quoted_tags(over)
            ),
        },
        Quoted {
            case: format!(
                "a read listing {} account identifiers, one past the published maximum",
                MAX_ACCOUNT_IDENTIFIERS + 1
            ),
            uri: "/ListResourceTelemetryForOrganization",
            body: json!({
                "AccountIdentifiers": account_identifiers(MAX_ACCOUNT_IDENTIFIERS + 1),
            }),
            expected: format!(
                "1 validation error detected: Value '{}' at 'accountIdentifiers' failed to \
                 satisfy constraint: Member must have length less than or equal to \
                 {MAX_ACCOUNT_IDENTIFIERS}",
                quoted_account_identifiers(MAX_ACCOUNT_IDENTIFIERS + 1)
            ),
        },
        Quoted {
            case: "a read listing no account identifier at all".to_string(),
            uri: "/ListResourceTelemetryForOrganization",
            body: json!({ "AccountIdentifiers": [] }),
            expected: "1 validation error detected: Value '[]' at 'accountIdentifiers' failed \
                       to satisfy constraint: Member must have length greater than or equal \
                       to 1"
                .to_string(),
        },
        Quoted {
            // The quoted clause beside a clause about a SCALAR member: the collection is
            // quoted, the scalar's position is stated alone, and the two are counted and
            // ordered by member path in the one envelope.
            case: format!("a read carrying {over} resource tags and a page size of {over}"),
            uri: "/ListResourceTelemetryForOrganization",
            body: json!({
                "ResourceTags": tags(over),
                "MaxResults": over,
            }),
            expected: format!(
                "2 validation errors detected: Value at 'maxResults' failed to satisfy \
                 constraint: Member must have value less than or equal to {MAX_TAGS}; Value \
                 '{}' at 'resourceTags' failed to satisfy constraint: Member must have length \
                 less than or equal to {MAX_TAGS}",
                quoted_tags(over)
            ),
        },
    ]
}

#[tokio::test]
async fn a_collection_outside_its_published_length_is_refused_quoting_what_was_submitted() {
    let router = emulator();
    for Quoted {
        case,
        uri,
        body,
        expected,
    } in quoted_rows()
    {
        let (status, response) = call(&router, uri, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a 400 from {uri}, got {status} {response:?}"
        );
        assert_eq!(
            error_code(&response),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {response:?}"
        );
        assert_eq!(
            reported(&response),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            reported(&response)
        );
    }
}

#[tokio::test]
async fn a_clause_about_a_scalar_member_still_states_its_position_alone() {
    // The other side of the one exception: a member with a text rendering of its own is
    // stated by POSITION, so quoting a collection cannot leak into any other clause.
    let router = emulator();
    let rows: Vec<(&str, &str, Value, &str)> = vec![
        (
            "a pipeline name shorter than the published minimum",
            "/CreateTelemetryPipeline",
            json!({
                "Name": "ab",
                "Configuration": { "Body": "source:\n  http: {}\nsink:\n  - cloudwatch_logs: {}\n" },
            }),
            "1 validation error detected: Value at 'name' failed to satisfy constraint: \
             Member must have length greater than or equal to 3",
        ),
        (
            "a page size above the published maximum",
            "/ListResourceTelemetryForOrganization",
            json!({ "MaxResults": 51 }),
            "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: \
             Member must have value less than or equal to 50",
        ),
    ];
    for (case, uri, body, expected) in rows {
        let (status, response) = call(&router, uri, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a 400 from {uri}, got {status} {response:?}"
        );
        assert_eq!(
            reported(&response),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            reported(&response)
        );
    }
}

#[tokio::test]
async fn a_collection_inside_its_published_length_reaches_the_handler() {
    // The accepted side of the same bound: every count the bound admits is INSIDE the
    // published length, so no layer may refuse one for its size — the create at the maximum
    // is served and reports the integration it minted.
    let router = emulator();
    let body = json!({
        "RoleArn": ROLE_ARN,
        "Encryption": { "SseAlgorithm": "AES256" },
        "Tags": tags(MAX_TAGS),
    });
    let (status, response) = call(&router, "/CreateS3TableIntegration", &body).await;
    assert_eq!(
        status, 200,
        "a create at the published maximum is served, got {status} {response:?}"
    );
    assert!(
        response
            .get("Arn")
            .and_then(Value::as_str)
            .is_some_and(|arn| arn.contains(":observabilityadmin:")),
        "the served create reports the integration it minted, got {response:?}"
    );
}
