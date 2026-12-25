// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the AMI watermark names an image recipe attaches to its output
//! AMI.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is what a
//! signed AWS SDK request observes.
//!
//! The rule under test: `amiWatermarks` is "a list of AMI watermark names to attach to the
//! output AMI. Names are case-sensitive. The recipe does not allow duplicate names."
//! (`smithy_query(query="doc",shape="AmiWatermarksList")`) — so a list naming one watermark
//! twice refuses the create HTTP 400 `InvalidParameterValueException`, addressing the entry that
//! repeated the name, and the refused recipe is not readable; a list whose names are distinct —
//! including two that differ only in case, which are two names — is stored and read back in the
//! order the request carried it.
//!
//! The rows span what the rule generalises over: how many names the list holds, which entry
//! repeats one, how many times a name repeats, the case of the names, and the characters the
//! member's own pattern admits in one.

use std::sync::Arc;

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call here is signed for; the ARNs it creates carry it.
const REGION: &str = "us-west-2";

/// The canonical emulator account (`engine::EMULATOR_ACCOUNT_ID`) every ARN carries.
const ACCOUNT: &str = "000000000000";

/// The error this service refuses a parameter value with
/// (`smithy_query(query="shape",shape="InvalidParameterValueException")`: a client error,
/// `@httpError` 400).
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// The error this service reports a resource a read cannot find with
/// (`smithy_query(query="shape",shape="ResourceNotFoundException")`: a client error,
/// `@httpError` 404).
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// A Marketplace product id, which this service resolves against no catalog of its own — so the
/// recipes below are about their watermarks and nothing else.
const PARENT_IMAGE: &str = "prod-7y6s3l5i4rrgo";

/// One emulator: imagebuilder alone on a shared engine behind the production router.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_imagebuilder_imagebuilder::EmulatedService::new(engine),
    );
    router
}

/// A request signed for `imagebuilder` in [`REGION`].
fn request(method: &str, uri: &str, body: Option<&Value>) -> http::Request<bytes::Bytes> {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("imagebuilder.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDIMAGEBUILDER/20260101/{REGION}/imagebuilder/\
                 aws4_request, SignedHeaders=host, Signature=0000"
            ),
        );
    let payload = match body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            bytes::Bytes::from(serde_json::to_vec(value).expect("serialize the request body"))
        }
        None => bytes::Bytes::new(),
    };
    builder.body(payload).expect("a well-formed test request")
}

/// Status and parsed body of one imagebuilder call; the error code is folded into the body as
/// `__type`, so the header and the body are read as one.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let response = router.dispatch(request(method, uri, body)).await;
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
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    if let (Some(error_type), Value::Object(map)) = (error_type, &mut parsed) {
        map.entry("__type")
            .or_insert_with(|| Value::String(error_type));
    }
    (status, parsed)
}

/// `CreateImageRecipe` for `name` carrying `watermarks`.
async fn create_recipe(
    router: &MultiServiceRouter,
    name: &str,
    watermarks: &[&str],
) -> (u16, Value) {
    let mut body = Map::new();
    body.insert("name".to_string(), json!(name));
    body.insert("semanticVersion".to_string(), json!("1.0.0"));
    body.insert("parentImage".to_string(), json!(PARENT_IMAGE));
    body.insert("clientToken".to_string(), json!(format!("recipe-{name}")));
    body.insert("amiWatermarks".to_string(), json!(watermarks));
    call(
        router,
        "PUT",
        "/CreateImageRecipe",
        Some(&Value::Object(body)),
    )
    .await
}

/// `GetImageRecipe` for `arn`.
async fn get_recipe(router: &MultiServiceRouter, arn: &str) -> (u16, Value) {
    call(
        router,
        "GET",
        &format!("/GetImageRecipe?imageRecipeArn={arn}"),
        None,
    )
    .await
}

/// The ARN an image recipe of `name` at its first version carries in [`REGION`].
fn recipe_arn(name: &str) -> String {
    format!("arn:aws:imagebuilder:{REGION}:{ACCOUNT}:image-recipe/{name}/1.0.0")
}

/// The error code a refusal carries, from `__type`.
fn error_code(case: &str, body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected an error shape, got {body}"))
        .rsplit(['#', '/'])
        .next()
        .expect("a non-empty error type")
        .to_string()
}

/// The `message` of a refusal.
fn error_message(case: &str, body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a message member in {body}"))
        .to_string()
}

/// RULE: a recipe's watermark names have to be distinct under their own case; a list repeating
/// one refuses the create at the entry that repeated it and stores nothing, and a list of
/// distinct names is stored in the order the request carried it.
#[tokio::test]
async fn a_recipe_naming_one_watermark_twice_is_refused() {
    // (case, the names, the position of the entry that repeated one — `None` when none does)
    let rows: &[(&str, &[&str], Option<usize>)] = &[
        ("one name", &["gold"], None),
        ("five distinct names", &["a-1", "b-2", "c-3", "d-4", "e-5"], None),
        (
            "two names differing only in case, which the member's own documentation makes two \
             names",
            &["Gold", "gold"],
            None,
        ),
        ("the same name twice", &["gold", "gold"], Some(1)),
        ("a name repeated after another", &["gold", "silver", "gold"], Some(2)),
        (
            "the first of two repeats",
            &["gold", "silver", "silver", "gold"],
            Some(2),
        ),
        (
            "a name repeated three times, refused at its first repeat",
            &["gold", "gold", "gold"],
            Some(1),
        ),
        (
            "a repeated name carrying the punctuation the member's pattern admits",
            &["release (2024)/eu-west", "release (2024)/eu-west"],
            Some(1),
        ),
    ];

    for (index, (case, watermarks, repeated)) in rows.iter().enumerate() {
        let router = emulator();
        let name = format!("watermark-case-{index}");
        let (status, body) = create_recipe(&router, &name, watermarks).await;
        let arn = recipe_arn(&name);
        match repeated {
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the create to be accepted, got {status} with {body}"
                );
                // The stored recipe reports the names it was created with, in order.
                let (read_status, read_body) = get_recipe(&router, &arn).await;
                assert_eq!(
                    read_status, 200,
                    "case {case:?}: expected the recipe to read back, got {read_status} with \
                     {read_body}"
                );
                let stored: Vec<String> = read_body
                    .get("imageRecipe")
                    .and_then(|recipe| recipe.get("amiWatermarks"))
                    .and_then(Value::as_array)
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: expected stored watermarks in {read_body}")
                    })
                    .iter()
                    .filter_map(|value| value.as_str().map(str::to_string))
                    .collect();
                let expected: Vec<String> =
                    watermarks.iter().map(|name| (*name).to_string()).collect();
                assert_eq!(
                    stored, expected,
                    "case {case:?}: expected the stored watermarks {expected:?}, got {stored:?}"
                );
            }
            Some(position) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400, got {status} with {body}"
                );
                let actual_code = error_code(case, &body);
                assert_eq!(
                    actual_code, INVALID_PARAMETER_VALUE,
                    "case {case:?}: expected the error code {INVALID_PARAMETER_VALUE:?}, got \
                     {actual_code:?} with {body}"
                );
                let expected_message = format!(
                    "The value supplied for parameter 'amiWatermarks[{position}]' is not valid. \
                     Duplicate watermark name: '{}'.",
                    watermarks[*position]
                );
                let actual_message = error_message(case, &body);
                assert_eq!(
                    actual_message, expected_message,
                    "case {case:?}: expected the message {expected_message:?}, got \
                     {actual_message:?}"
                );
                // The refused recipe is not readable: nothing of it was stored.
                let (read_status, read_body) = get_recipe(&router, &arn).await;
                assert_eq!(
                    read_status, 404,
                    "case {case:?}: expected the refused recipe to be unreadable, got \
                     {read_status} with {read_body}"
                );
                let read_code = error_code(case, &read_body);
                assert_eq!(
                    read_code, RESOURCE_NOT_FOUND,
                    "case {case:?}: expected {RESOURCE_NOT_FOUND:?} for the refused recipe, got \
                     {read_code:?} with {read_body}"
                );
            }
        }
    }
}
