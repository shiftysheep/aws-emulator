// SPDX-License-Identifier: CC0-1.0

//! Two refusals this service words itself, both of which the framework would have worded in
//! its constraint envelope.
//!
//! THE RULES under test:
//!
//! 1. an IDENTIFIER a call is addressed by, whose surface publishes a sentence of its own, is
//!    refused with that sentence — naming the identifier and, where the sentence states them,
//!    the bounds read off that member's own expression — instead of the envelope quoting the
//!    expression. It is a property of the IDENTIFIER rather than of one operation: every
//!    operation that carries the member states it alike, and another member of the very same
//!    request keeps the envelope;
//! 2. a body value whose JSON class the modelled member it is bound to cannot be READ from
//!    never became an input at all, so it is refused as a coercion failure — the
//!    deserialization layer's own `SerializationException`, which no model declares, carrying
//!    the CLASS of value sent and the modelled type that value could not become under the
//!    capitalised `Message` — rather than as a constraint violation. It is a property of the
//!    DESERIALIZER, so it holds for every operation of this service, whatever surface it
//!    belongs to;
//! 3. and beside them, the sentence the RECOMMENDATION surface's listing refuses a page token
//!    it cannot resume with, which names the member and discloses no provenance.
//!
//! The rows differ along what each rule generalises over: the operation, the surface, the
//! member, the class of value sent and HOW the value falls outside what the member admits.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves with,
//! so the routes, the status codes and the `restJson1` error bodies are exercised and not just
//! the functions behind them.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

use super::harness::label;

/// The error code the two IDENTIFIER refusals in this suite carry, in the body's
/// discriminator and on the `x-amzn-errortype` header: the modelled shape, for a value that
/// WAS read and then broke a rule the model declares.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The error code a COERCION refusal carries instead: the deserialization layer's own shape,
/// which no model declares, for a value that never became a value at all. RECORDED: this
/// service answers that code for such a request, and it is the code every other request layer
/// of this workspace answers the same sentence under.
const SERIALIZATION_EXCEPTION: &str = "SerializationException";

/// The header a `restJson1` client resolves a failure's error shape from.
const ERROR_TYPE_HEADER: &str = service_common::error_type_locator::ERROR_TYPE_HEADER;

/// The emulator, with request authentication off so a test signs nothing.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(engine));
    router
}

/// One HTTP exchange: the status, the `x-amzn-errortype` header as received, and the body.
struct Call {
    status: u16,
    error_type: Option<String>,
    body: Value,
}

impl Call {
    /// The error shape the body's discriminator names.
    fn code(&self) -> &str {
        self.body.get("__type").and_then(Value::as_str).unwrap_or("")
    }

    /// The sentence under the member this service's modelled errors declare.
    fn message(&self) -> &str {
        self.body.get("message").and_then(Value::as_str).unwrap_or("")
    }

    /// The sentence under the CAPITALISED member a coercion failure is reported in.
    fn capitalised_message(&self) -> &str {
        self.body.get("Message").and_then(Value::as_str).unwrap_or("")
    }
}

/// Send one request to this service's endpoint. The SigV4 credential scope and the host are
/// what route the request here.
async fn send(router: &MultiServiceRouter, method: &str, path: &str, body: Option<Value>) -> Call {
    let payload = body.map_or_else(bytes::Bytes::new, |value| {
        bytes::Bytes::from(value.to_string())
    });
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://bedrock-agentcore.us-east-1.amazonaws.com{path}"
        ))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/bedrock-agentcore/\
             aws4_request, SignedHeaders=host, Signature=0",
        )
        .header("content-type", "application/json")
        .body(payload)
        .expect("build the request");
    let response = router.dispatch(request).await;
    let (parts, received) = response.into_parts();
    Call {
        status: parts.status.as_u16(),
        error_type: parts
            .headers
            .get(ERROR_TYPE_HEADER)
            .and_then(|value| value.to_str().ok())
            .map(ToString::to_string),
        body: serde_json::from_slice(&received).unwrap_or(Value::Null),
    }
}

/// The whole sentence the capacity-provider surface refuses a malformed identifier with.
const INVALID_CAPACITY_PROVIDER_ID: &str = "Invalid capacity provider ID format";

/// The whole sentence the dataset surface refuses a malformed identifier with: the bounds are
/// the ones `DatasetId`'s own expression declares (`^[a-zA-Z0-9_-]{1,110}$`, source:
/// `smithy_query(query="operation", operation="GetDatasetGeneration")`).
const INVALID_DATASET_ID: &str =
    "Specify a datasetId containing 1 to 110 letters, numbers, underscores, or hyphens";

/// A `capacityProviderId` inside the form its member declares, so a row about the other member
/// of that request is refused for that member alone.
const CAPACITY_PROVIDER_ID: &str = "demo-0123456789";

/// A `datasetId` inside the form its member declares, for the same reason.
const DATASET_ID: &str = "dataset-1";

/// The identifier surfaces state their own sentence for a value outside the form their member
/// declares, whichever operation carried it, while another member of the same request keeps
/// the envelope.
///
/// The rows span what the rule generalises over: the identifier, the operation and method that
/// carried it (every dataset operation the model binds the member on, and the capacity-provider
/// session delete), and HOW the value falls outside the form — a character the class does not
/// admit, a value past the repetition's maximum, and a shape the expression's own terms reject.
#[tokio::test]
async fn an_addressed_identifier_is_refused_in_its_surfaces_own_words() {
    let router = emulator();
    // A dataset id of 111 characters, one past what the expression's repetition admits.
    let too_long = "d".repeat(111);
    // A `StartDatasetGeneration` body the model admits, so a row about that operation is
    // refused for its dataset id alone.
    let generation_request = json!({
        "name": "nightly_run",
        "scenarioType": "FIXED",
        "source": {"traceGeneration": {"sourceConfig": {"cloudWatchLogs": {
            "serviceNames": ["checkout-agent"],
            "logGroupNames": ["/aws/bedrock-agentcore/checkout"],
        }}}},
    });
    // (case, method, path, body, the whole message the refusal must carry)
    let rows: Vec<(&str, &str, String, Option<Value>, &str)> = vec![
        (
            "DeleteCapacityProviderSession with an id of no form at all",
            "DELETE",
            format!(
                "/capacity-providers/{}/sessions/{}",
                label("not-an-id"),
                label("session-1")
            ),
            None,
            INVALID_CAPACITY_PROVIDER_ID,
        ),
        (
            "DeleteCapacityProviderSession with an id carrying no suffix",
            "DELETE",
            format!(
                "/capacity-providers/{}/sessions/{}",
                label("capacityproviderid"),
                label("session-1")
            ),
            None,
            INVALID_CAPACITY_PROVIDER_ID,
        ),
        (
            "DeleteCapacityProviderSession with a suffix of the wrong length",
            "DELETE",
            format!(
                "/capacity-providers/{}/sessions/{}",
                label("demo-012345678"),
                label("session-1")
            ),
            None,
            INVALID_CAPACITY_PROVIDER_ID,
        ),
        (
            "DeleteDatasetGeneration with a character the class does not admit",
            "DELETE",
            format!(
                "/datasets/{}/generations/{}",
                label("dataset one"),
                label("generation-0123456789")
            ),
            None,
            INVALID_DATASET_ID,
        ),
        (
            "DeleteDatasetGeneration with a dataset id past its maximum",
            "DELETE",
            format!(
                "/datasets/{}/generations/{}",
                label(&too_long),
                label("generation-0123456789")
            ),
            None,
            INVALID_DATASET_ID,
        ),
        (
            "GetDatasetGeneration with a character the class does not admit",
            "GET",
            format!(
                "/datasets/{}/generations/{}",
                label("dataset.one"),
                label("generation-0123456789")
            ),
            None,
            INVALID_DATASET_ID,
        ),
        (
            "ListDatasetGenerations with a character the class does not admit",
            "GET",
            format!("/datasets/{}/generations", label("dataset:one")),
            None,
            INVALID_DATASET_ID,
        ),
        (
            // An operation no report cited: the sentence belongs to the MEMBER, so it needs
            // nothing added for this one.
            "StartDatasetGeneration with a dataset id past its maximum",
            "POST",
            format!("/datasets/{}/generations", label(&too_long)),
            Some(generation_request),
            INVALID_DATASET_ID,
        ),
    ];
    for (case, method, path, body, expected) in rows {
        let refused = send(&router, method, &path, body).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400, got {} with {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.code(),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected {VALIDATION_EXCEPTION}, got {:?}",
            refused.body
        );
        assert_eq!(
            refused.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            refused.message()
        );
    }
}

/// Another member of the very same request keeps the envelope naming the member and the
/// requirement: the sentence above is the identifier's, not the operation's.
#[tokio::test]
async fn another_member_of_the_same_request_keeps_the_envelope() {
    let router = emulator();
    // (case, method, path, the whole message the refusal must carry)
    let rows: Vec<(&str, &str, String, String)> = vec![
        (
            "DeleteCapacityProviderSession, the session id at fault",
            "DELETE",
            format!(
                "/capacity-providers/{}/sessions/{}",
                label(CAPACITY_PROVIDER_ID),
                label("!not-a-session")
            ),
            "1 validation error detected: Value at 'sessionId' failed to satisfy constraint: \
             Member must satisfy regular expression pattern: [a-zA-Z0-9][a-zA-Z0-9-_]*"
                .to_string(),
        ),
        (
            "GetDatasetGeneration, the generation id at fault",
            "GET",
            format!("/datasets/{}/generations/{}", label(DATASET_ID), label("nope")),
            "1 validation error detected: Value at 'generationId' failed to satisfy constraint: \
             Member must satisfy regular expression pattern: \
             [a-zA-Z][a-zA-Z0-9-_]{0,99}-[a-zA-Z0-9]{10}"
                .to_string(),
        ),
    ];
    for (case, method, path, expected) in rows {
        let refused = send(&router, method, &path, None).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400, got {} with {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.message(),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            refused.message()
        );
    }
}

/// A body value the modelled member it is bound to cannot be read from is refused as the
/// coercion failure it is, under the capitalised member, for every operation of this service.
///
/// The rows span what the rule generalises over: the operation and the surface it belongs to,
/// the member the value was bound to, the modelled type that member declares (a string, an
/// enumerated type — which is a string shape, held to its value set by the constraint walk
/// rather than by the codec — and an integer), and the class of value sent.
#[tokio::test]
async fn an_unreadable_body_value_is_refused_as_a_coercion_failure() {
    let router = emulator();
    let browser_session_start = format!("/browsers/{}/sessions/start", label("aws.browser.v1"));
    // (case, method, path, body, the whole sentence the refusal must carry)
    let rows: Vec<(&str, &str, String, Value, &str)> = vec![
        (
            "GetPaymentInstrumentBalance with a number where a string is declared",
            "POST",
            "/payments/getPaymentInstrumentBalance".to_string(),
            json!({"paymentManagerArn": 7}),
            "NUMBER_VALUE cannot be converted to String",
        ),
        (
            "GetPaymentInstrumentBalance with a number where an enumerated type is declared",
            "POST",
            "/payments/getPaymentInstrumentBalance".to_string(),
            json!({"chain": 7}),
            "NUMBER_VALUE cannot be converted to String",
        ),
        (
            "GetPaymentInstrumentBalance with an object where a string is declared",
            "POST",
            "/payments/getPaymentInstrumentBalance".to_string(),
            json!({"paymentInstrumentId": {"id": "one"}}),
            "OBJECT_VALUE cannot be converted to String",
        ),
        (
            "StartBrowserSession with a number where a string is declared",
            "PUT",
            browser_session_start.clone(),
            json!({"name": 7}),
            "NUMBER_VALUE cannot be converted to String",
        ),
        (
            "StartBrowserSession with a flag where a string is declared",
            "PUT",
            browser_session_start.clone(),
            json!({"name": true}),
            "BOOLEAN_VALUE cannot be converted to String",
        ),
        (
            "StartBrowserSession with a quoted literal where an integer is declared",
            "PUT",
            browser_session_start.clone(),
            json!({"sessionTimeoutSeconds": "3600"}),
            "STRING_VALUE cannot be converted to Integer",
        ),
        (
            "StartBrowserSession with a fraction where an integer is declared",
            "PUT",
            browser_session_start.clone(),
            json!({"sessionTimeoutSeconds": 3600.5}),
            "NUMBER_VALUE cannot be converted to Integer",
        ),
    ];
    for (case, method, path, body, expected) in rows {
        let refused = send(&router, method, &path, Some(body)).await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400, got {} with {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_type.as_deref().unwrap_or(""),
            SERIALIZATION_EXCEPTION,
            "case {case:?}: expected {ERROR_TYPE_HEADER} {SERIALIZATION_EXCEPTION}, got {:?}",
            refused.error_type
        );
        assert_eq!(
            refused.capitalised_message(),
            expected,
            "case {case:?}: expected {expected:?} under 'Message', got {:?}",
            refused.body
        );
        // The sentence is the coercion failure's own, so it is not also stated as a
        // constraint clause under the member a modelled error declares.
        assert!(
            refused.message().is_empty(),
            "case {case:?}: expected no constraint clause beside it, got {:?}",
            refused.message()
        );
    }
}

/// A body whose values all READ is left to the layers behind the deserializer: whatever they
/// answer, it is not this refusal.
#[tokio::test]
async fn a_readable_body_is_not_a_coercion_failure() {
    let router = emulator();
    // (case, method, path, body)
    let rows: Vec<(&str, &str, String, Value)> = vec![
        (
            "StartBrowserSession with the values its members admit",
            "PUT",
            format!("/browsers/{}/sessions/start", label("aws.browser.v1")),
            json!({"name": "a-session", "sessionTimeoutSeconds": 3600}),
        ),
        (
            "StartBrowserSession with an explicit null, which is absence",
            "PUT",
            format!("/browsers/{}/sessions/start", label("aws.browser.v1")),
            json!({"name": null}),
        ),
        (
            "GetPaymentInstrumentBalance with a key its input declares no member for",
            "POST",
            "/payments/getPaymentInstrumentBalance".to_string(),
            json!({"notAMemberOfThisInput": 7}),
        ),
    ];
    for (case, method, path, body) in rows {
        let answered = send(&router, method, &path, Some(body)).await;
        assert!(
            answered.capitalised_message().is_empty(),
            "case {case:?}: expected no coercion refusal, got {:?}",
            answered.body
        );
    }
}

/// The recommendation surface's listing refuses a page token it cannot resume with its own
/// fixed sentence, naming the member and disclosing nothing about the token's provenance.
///
/// The rows span the ways a value is no token of this listing: text that is not a token at
/// all, base64 that reads back as no cursor, and a token another listing of this service
/// issued.
#[tokio::test]
async fn the_recommendation_listing_refuses_a_page_token_in_its_own_words() {
    let router = emulator();
    for (case, token) in [
        ("text that is no token at all", "not-a-token"),
        ("base64 that reads back as no cursor", "YWJjZGVm"),
        ("a token shaped like another listing's", "bWVtb3J5I2FjdG9ycyMx"),
    ] {
        let refused = send(
            &router,
            "GET",
            &format!("/recommendations?nextToken={}", label(token)),
            None,
        )
        .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400, got {} with {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.code(),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected {VALIDATION_EXCEPTION}, got {:?}",
            refused.body
        );
        assert_eq!(
            refused.message(),
            "Invalid nextToken",
            "case {case:?}: expected the surface's own sentence, got {:?}",
            refused.message()
        );
    }
}
