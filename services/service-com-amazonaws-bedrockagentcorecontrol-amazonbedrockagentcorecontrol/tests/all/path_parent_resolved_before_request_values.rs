// SPDX-License-Identifier: CC0-1.0

//! The ORDER in which a nested route answers: the resource its path names is resolved
//! against this service's state before any other value the request carries is judged
//! against that state.
//!
//! RULE UNDER TEST: on a route whose path carries the identifier of a parent resource (an
//! `@httpLabel` member) and whose model declares `ResourceNotFoundException`, an identifier
//! this account holds no such resource under is refused that modelled 404 for the missing
//! parent — whatever else the request carries that could only be judged against stored
//! state, such as a continuation token this service never issued. The request-side refusal
//! is what the SAME call answers once the parent resolves, so a 400 there is never how a
//! caller learns the parent is gone: `ResourceNotFoundException` is the signal a client
//! uses to create-if-missing or to stop retrying, while `ValidationException` says the
//! request itself must be rewritten.
//!
//! The rows span what the rule generalises over: six families of parent (a gateway, a
//! dataset, a harness, a configuration bundle, an agent runtime and a policy engine), the
//! nine nested listings bound under them, both HTTP methods the model binds those listings
//! to, both places the cursor is carried (a query parameter and the request body), each
//! family's own not-found wording, and every form of cursor — none at all, forms outside
//! the codec this service issues, and one of the longest length the member admits. The
//! control rows then show the order exactly: the same cursors against a parent this account
//! DOES hold are the modelled 400, and with no cursor at all that same listing answers the
//! modelled success.
//!
//! Every test drives the service the way the router does: an `http::Request` through
//! [`MultiServiceRouter::dispatch`], so the wire protocol (`restJson1`), the boundary
//! constraint validation and the handlers are all exercised.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The region every request in this suite signs for.
const REGION: &str = "us-west-2";

/// A role ARN inside `RoleArn`'s pattern `^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$`.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/GatewayRole";

/// A `gatewayIdentifier` no create of this account minted, inside the member's modelled
/// pattern `^([0-9a-z][-]?){1,100}-[0-9a-z]{10}$`
/// (`smithy_query(query="operation", operation="ListGatewayRateLimits")`).
const ABSENT_GATEWAY: &str = "absentgateway-0123456789";

/// A `datasetId` nothing was created under, inside `DatasetId`'s pattern
/// `^[a-zA-Z0-9_-]{1,110}$` (`smithy_query(query="operation",
/// operation="ListDatasetVersions")`).
const ABSENT_DATASET: &str = "absent-dataset";

/// A `harnessId` nothing was created under, inside `HarnessId`'s pattern
/// `^[a-zA-Z][a-zA-Z0-9_]{0,39}-[a-zA-Z0-9]{10}$` (`smithy_query(query="operation",
/// operation="ListHarnessVersions")`).
const ABSENT_HARNESS: &str = "absentHarness-0123456789";

/// A `bundleId` nothing was created under, inside `ConfigurationBundleId`'s pattern
/// `^[a-zA-Z][a-zA-Z0-9-_]{0,99}-[a-zA-Z0-9]{10}$` (`smithy_query(query="operation",
/// operation="ListConfigurationBundleVersions")`).
const ABSENT_BUNDLE: &str = "absentBundle-0123456789";

/// An `agentRuntimeId` nothing was created under, inside `AgentRuntimeId`'s pattern
/// `^[a-zA-Z][a-zA-Z0-9_]{0,99}-[a-zA-Z0-9]{10}$` (`smithy_query(query="operation",
/// operation="ListAgentRuntimeVersions")`).
const ABSENT_RUNTIME: &str = "absentRuntime-0123456789";

/// A `policyEngineId` nothing was created under, inside the member's modelled
/// `@length(12..59)` and pattern `^[A-Za-z][A-Za-z0-9_]*-[a-z0-9_]{10}$`
/// (`smithy_query(query="operation", operation="ListPolicies")`).
const ABSENT_POLICY_ENGINE: &str = "absentEngine-0123456789";

/// The sentence this service answers for a GATEWAY it does not hold.
const GATEWAY_NOT_FOUND: &str = "Failed to retrieve gateway because it doesn't exist. Retry \
                                 the request with a different resource identifier.";

/// The sentence the dataset family answers for a dataset it does not hold.
const DATASET_NOT_FOUND: &str =
    "The specified dataset does not exist. Please verify the datasetId and try again.";

/// The sentence the configuration bundle family answers for a bundle it does not hold.
const BUNDLE_NOT_FOUND: &str = "Configuration bundle not found";

/// The account every ARN and refusal of this emulator is scoped to.
fn account() -> String {
    engine::emulator_account_id().to_string()
}

/// The sentence the gateway plane's listings answer for a pagination token they did not
/// issue.
const GATEWAY_CURSOR_SENTENCE: &str = "The nextToken value that you provided is invalid or \
                                       has expired. Get a new nextToken value and retry your \
                                       request with it.";

/// The sentence the rest of the control plane answers for a pagination token it did not
/// issue.
const CONTROL_PLANE_CURSOR_SENTENCE: &str = "The pagination token is invalid or expired. \
                                             Please start a new request without the token to \
                                             get the first page of results.";

/// The longest `nextToken` the model admits: `@length` 1..2048 on this service's pagination
/// members (`smithy_query(query="operation", operation="ListHarnessVersions")`), so a token
/// OF that length still reaches the handler and is judged by it rather than by the boundary
/// walk.
const MODELLED_TOKEN_MAX: usize = 2048;

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service, which is what the router routes on.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20240101/{REGION}/bedrock-agentcore/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization())
        .header("host", "bedrock-agentcore-control.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The error code `restJson1` puts in `__type` / `x-amzn-errortype`.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Where a listing carries its continuation token: the model binds it either as an
/// `@httpQuery` parameter or as a body member (`smithy_query(query="operation",
/// operation="ListDatasetVersions,ListHarnessVersions")`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cursor {
    Query,
    Body,
}

/// One nested listing: how the model binds it, the parent its path names and the sentence
/// its family answers for a parent that is not there.
struct Nested {
    case: &'static str,
    method: &'static str,
    path: String,
    /// `Some` for the operations the model binds to a method that carries a JSON body.
    body: Option<Value>,
    cursor: Cursor,
    not_found: String,
    /// The sentence the same listing answers for a cursor it never issued, once its parent
    /// resolves.
    cursor_sentence: &'static str,
}

/// Every form of `nextToken` outside the codec this service issues, inside the members'
/// modelled `@length` 1..2048 and `@pattern ^\S*$`, so each one reaches the handler.
fn foreign_tokens() -> Vec<(String, String)> {
    vec![
        (
            "a sentence of a token".to_string(),
            "not-a-token-this-service-issued".to_string(),
        ),
        ("no hex digit at all".to_string(), "zzzz".to_string()),
        ("an odd number of hex digits".to_string(), "0".to_string()),
        (
            "hex that decodes to no text".to_string(),
            "ffff".to_string(),
        ),
        (
            format!("the modelled maximum of {MODELLED_TOKEN_MAX} characters"),
            "z".repeat(MODELLED_TOKEN_MAX),
        ),
    ]
}

/// The nested listings of this service that model a not-found error for the parent their
/// path names, each addressed at a parent this account does not hold.
fn nested_listings(gateway: &str, dataset: &str) -> Vec<Nested> {
    vec![
        Nested {
            case: "ListGatewayTargets",
            method: "GET",
            path: format!("/gateways/{gateway}/targets/"),
            body: None,
            cursor: Cursor::Query,
            not_found: GATEWAY_NOT_FOUND.to_string(),
            cursor_sentence: GATEWAY_CURSOR_SENTENCE,
        },
        Nested {
            case: "ListGatewayRules",
            method: "GET",
            path: format!("/gateways/{gateway}/rules"),
            body: None,
            cursor: Cursor::Query,
            not_found: GATEWAY_NOT_FOUND.to_string(),
            cursor_sentence: GATEWAY_CURSOR_SENTENCE,
        },
        Nested {
            case: "ListGatewayRateLimits",
            method: "GET",
            path: format!("/gateways/{gateway}/rate-limits"),
            body: None,
            cursor: Cursor::Query,
            not_found: GATEWAY_NOT_FOUND.to_string(),
            cursor_sentence: GATEWAY_CURSOR_SENTENCE,
        },
        Nested {
            case: "ListDatasetVersions",
            method: "POST",
            path: format!("/datasets/{dataset}/versions/list"),
            body: Some(json!({})),
            cursor: Cursor::Body,
            not_found: DATASET_NOT_FOUND.to_string(),
            cursor_sentence: CONTROL_PLANE_CURSOR_SENTENCE,
        },
        Nested {
            case: "ListDatasetExamples",
            method: "POST",
            path: format!("/datasets/{dataset}/examples/list"),
            body: Some(json!({})),
            cursor: Cursor::Body,
            not_found: DATASET_NOT_FOUND.to_string(),
            cursor_sentence: CONTROL_PLANE_CURSOR_SENTENCE,
        },
    ]
}

/// The nested listings whose parent this suite never creates: the families whose create
/// needs resources outside this service are covered by the absent-parent rows alone, which
/// is where the rule is observable.
fn nested_listings_of_absent_parents() -> Vec<Nested> {
    let mut rows = nested_listings(ABSENT_GATEWAY, ABSENT_DATASET);
    rows.push(Nested {
        case: "ListHarnessVersions",
        method: "GET",
        path: format!("/harnesses/{ABSENT_HARNESS}/versions"),
        body: None,
        cursor: Cursor::Query,
        not_found: format!("Agent with name {ABSENT_HARNESS} not found."),
        cursor_sentence: CONTROL_PLANE_CURSOR_SENTENCE,
    });
    rows.push(Nested {
        case: "ListConfigurationBundleVersions",
        method: "POST",
        path: format!("/configuration-bundles/{ABSENT_BUNDLE}/versions"),
        body: Some(json!({})),
        cursor: Cursor::Query,
        not_found: BUNDLE_NOT_FOUND.to_string(),
        cursor_sentence: CONTROL_PLANE_CURSOR_SENTENCE,
    });
    rows.push(Nested {
        case: "ListAgentRuntimeVersions",
        method: "POST",
        path: format!("/runtimes/{ABSENT_RUNTIME}/versions/"),
        body: Some(json!({})),
        cursor: Cursor::Query,
        not_found: format!(
            "Agent with agentId: {ABSENT_RUNTIME}, accountId: {} not found!",
            account()
        ),
        cursor_sentence: CONTROL_PLANE_CURSOR_SENTENCE,
    });
    rows.push(Nested {
        case: "ListPolicies",
        method: "GET",
        path: format!("/policy-engines/{ABSENT_POLICY_ENGINE}/policies"),
        body: None,
        cursor: Cursor::Query,
        not_found: format!("Policy engine with ID {ABSENT_POLICY_ENGINE} not found"),
        cursor_sentence: CONTROL_PLANE_CURSOR_SENTENCE,
    });
    rows
}

/// The request one row makes with `token` as its continuation cursor, carried where the
/// model binds it.
fn with_cursor(listing: &Nested, token: Option<&str>) -> (String, Option<Value>) {
    match (token, listing.cursor) {
        (None, _) => (listing.path.clone(), listing.body.clone()),
        (Some(token), Cursor::Query) => (
            format!("{}?nextToken={token}", listing.path),
            listing.body.clone(),
        ),
        (Some(token), Cursor::Body) => {
            let mut body = listing.body.clone().unwrap_or_else(|| json!({}));
            body["nextToken"] = json!(token);
            (listing.path.clone(), Some(body))
        }
    }
}

/// Create a gateway and hand back the `gatewayId` it minted.
async fn create_gateway(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = send(
        router,
        "POST",
        "/gateways/",
        Some(&json!({
            "name": name,
            "roleArn": ROLE_ARN,
            "authorizerType": "AWS_IAM",
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup {name:?}: expected HTTP 202 from CreateGateway, got {status} ({created})"
    );
    text(&created, "gatewayId")
}

/// Create a dataset and hand back the `datasetId` it minted.
async fn create_dataset(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = send(
        router,
        "POST",
        "/datasets",
        Some(&json!({"datasetName": name})),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup {name:?}: expected HTTP 202 from CreateDataset, got {status} ({created})"
    );
    text(&created, "datasetId")
}

/// RULE: the resource a nested route's path names is resolved before any cursor the request
/// carries is judged, so a page asked of a parent this account does not hold is that
/// parent's modelled 404 `ResourceNotFoundException`, in the family's own words, whatever
/// form the cursor takes and whether or not one was carried at all.
#[tokio::test]
async fn an_absent_path_parent_is_reported_before_the_cursor_is_judged() {
    let router = router();

    for listing in nested_listings_of_absent_parents() {
        let mut cursors: Vec<(String, Option<String>)> = vec![("no cursor at all".to_string(), None)];
        cursors.extend(
            foreign_tokens()
                .into_iter()
                .map(|(form, token)| (form, Some(token))),
        );

        for (form, token) in cursors {
            let case = format!("{} of an absent parent with {form}", listing.case);
            let (uri, body) = with_cursor(&listing, token.as_deref());
            let (status, answered) = send(&router, listing.method, &uri, body.as_ref()).await;
            assert_eq!(
                status, 404,
                "case {case:?}: expected HTTP 404 — the resource the path names is resolved \
                 before any cursor the request carries — got {status} ({answered})"
            );
            assert_eq!(
                error_code(&answered),
                "ResourceNotFoundException",
                "case {case:?}: expected the modelled ResourceNotFoundException, got {answered}"
            );
            assert_eq!(
                text(&answered, "message"),
                listing.not_found,
                "case {case:?}: expected the family's own missing-parent sentence, got {}",
                text(&answered, "message")
            );
        }
    }
}

/// RULE, on a route that is not a listing: a change asked of a resource this account does
/// not hold is that resource's modelled 404 before the body's own reference to another
/// resource is resolved — `UpdateEvaluator` carries an `evaluatorId` in its path
/// (`smithy_query(query="operation", operation="UpdateEvaluator")`) and a code-based
/// configuration naming a Lambda function in its body, and no Lambda is mounted in this
/// router, so nothing resolves that function: a caller whose evaluator is gone must still
/// read the evaluator's 404 rather than a complaint about the function.
///
/// The rows differ along what the rule generalises over: whether the body names a function
/// at all, and which members the change carries beside it.
#[tokio::test]
async fn an_absent_evaluator_is_reported_before_the_body_reference_is_resolved() {
    let router = router();

    /// An `evaluatorId` in `EvaluatorId`'s customer branch
    /// `^[a-zA-Z][a-zA-Z0-9-_]{0,99}-[a-zA-Z0-9]{10}$` that no create of this account minted.
    const ABSENT_EVALUATOR: &str = "absentEvaluator-0123456789";

    /// The sentence the evaluator family answers for an evaluator it does not hold.
    const EVALUATOR_NOT_FOUND: &str = "Evaluator does not exist";

    /// A function ARN inside `LambdaArn`'s pattern that no mounted service resolves.
    const ABSENT_LAMBDA: &str = "arn:aws:lambda:us-west-2:000000000000:function:absentJudge";

    let rows = [
        (
            "a change pointing the evaluator at a function nothing resolves",
            json!({
                "evaluatorConfig": {"codeBased": {"lambdaConfig": {"lambdaArn": ABSENT_LAMBDA}}}
            }),
        ),
        (
            "the same change carrying a description and a level as well",
            json!({
                "description": "a changed evaluator",
                "level": "TOOL_CALL",
                "evaluatorConfig": {"codeBased": {"lambdaConfig": {
                    "lambdaArn": ABSENT_LAMBDA,
                    "lambdaTimeoutInSeconds": 30
                }}}
            }),
        ),
        (
            "a change naming no function at all",
            json!({"description": "only a description"}),
        ),
    ];

    for (case, body) in rows {
        let (status, answered) = send(
            &router,
            "PUT",
            &format!("/evaluators/{ABSENT_EVALUATOR}"),
            Some(&body),
        )
        .await;
        assert_eq!(
            (
                status,
                error_code(&answered),
                text(&answered, "message").as_str()
            ),
            (
                404,
                "ResourceNotFoundException".to_string(),
                EVALUATOR_NOT_FOUND
            ),
            "case {case:?}: expected HTTP 404 ResourceNotFoundException \
             {EVALUATOR_NOT_FOUND:?} — the resource the path names is resolved before the \
             body's reference — got {status} ({answered})"
        );
    }
}

/// RULE, the other half: once the parent the path names resolves, the cursor is judged — so
/// the same foreign cursors against a parent this account DOES hold are the modelled 400
/// `ValidationException` carrying that plane's fixed sentence, and the same listing with no
/// cursor at all answers the modelled success.
#[tokio::test]
async fn a_held_path_parent_still_has_its_cursor_judged() {
    let router = router();
    let gateway = create_gateway(&router, "orderedgateway").await;
    let dataset = create_dataset(&router, "orderedDataset").await;

    for listing in nested_listings(&gateway, &dataset) {
        for (form, token) in foreign_tokens() {
            let case = format!("{} of a held parent with {form}", listing.case);
            let (uri, body) = with_cursor(&listing, Some(&token));
            let (status, answered) = send(&router, listing.method, &uri, body.as_ref()).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400 for a cursor this service never issued, got \
                 {status} ({answered})"
            );
            assert_eq!(
                error_code(&answered),
                "ValidationException",
                "case {case:?}: expected the modelled ValidationException, got {answered}"
            );
            assert_eq!(
                text(&answered, "message"),
                listing.cursor_sentence,
                "case {case:?}: expected the plane's fixed cursor sentence, got {}",
                text(&answered, "message")
            );
        }

        let case = format!("{} of a held parent with no cursor at all", listing.case);
        let (uri, body) = with_cursor(&listing, None);
        let (status, answered) = send(&router, listing.method, &uri, body.as_ref()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the modelled success, got {status} ({answered})"
        );
    }
}
