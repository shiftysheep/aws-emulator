// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHEN `UpdateFunctionCode` decides its `RevisionId` precondition.
//!
//! RULE: the deployment package a request names is resolved and FOLLOWED before the revision
//! precondition is decided, so a request naming a package Lambda cannot fetch is refused for that
//! package — relaying the object store's own API, error code and message — whatever revision it
//! carried; the precondition refuses only a request whose package Lambda could store.
//!
//! Why it matters to a client: told its revision is stale when the real fault is a missing object,
//! a caller re-reads the revision and retries forever, because the package it keeps naming is still
//! not there.
//!
//! The rows differ along what the rule generalises over: whether the object store HOLDS the object
//! the location names, and which revision the request carries (none, a revision the function never
//! had, the one it is at) — so the two checks are crossed and the order is observed from which
//! answer comes back.
//!
//! Amazon S3 is mounted BESIDE Lambda on one engine, the shape `core/router/src/lib.rs` mounts them
//! in: the object Lambda follows is written through S3's own surface, so the refusal asserted here
//! is the one the object store answered rather than one this test composed.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{make_activation_due, Answer, ROLE};

/// Where `CreateFunction` and the function writes are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The bucket the deployment packages live in, and the key it HOLDS one under.
const BUCKET: &str = "lambda-code-object-order";
const HELD_KEY: &str = "held.zip";

/// A key the bucket holds nothing under, which is what the object store refuses the read of.
const MISSING_KEY: &str = "not-there.zip";

/// The function this suite updates.
const FUNCTION: &str = "code-source-before-revision";

/// A `RevisionId` the function never had, as the model's own `RevisionId` values are spelled.
const FOREIGN_REVISION: &str = "11111111-2222-3333-4444-555555555555";

/// The error classes the two refusals fall in, with the status each is answered at
/// (`smithy_query(query="operation", operation="UpdateFunctionCode")`).
const REFUSED_PACKAGE: (u16, &str) = (400, "InvalidParameterValueException");
const STALE_REVISION: (u16, &str) = (412, "PreconditionFailedException");

/// Amazon S3's own refusal of a read of an object it does not hold, as its `GetObject` error
/// response words it, and the API the read was made with.
const NO_SUCH_KEY: &str = "NoSuchKey";
const NO_SUCH_KEY_SENTENCE: &str = "The specified key does not exist.";
const READ_CALL: &str = "GetObject";

/// The sentence a `RevisionId` precondition that did not hold is refused with.
const REVISION_SENTENCE: &str = "The Revision Id provided does not match the latest Revision Id. \
     Call the GetFunction/GetAlias API to retrieve the latest Revision Id";

/// The sentence Lambda refuses a package the object store would not hand over with: the API it
/// called, and the code and message that store answered.
fn relayed_refusal(code: &str, sentence: &str) -> String {
    format!("Error occurred while {READ_CALL}. S3 Error Code: {code}. S3 Error Message: {sentence}")
}

/// Lambda and Amazon S3 on one engine.
fn emulator(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(engine)),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(engine),
    ));
    router
}

/// One request against a service's REST surface, signed for that service's own scope.
async fn rest_call(
    router: &MultiServiceRouter,
    service: &str,
    method: &str,
    path: &str,
    content_type: &str,
    body: Vec<u8>,
) -> Answer {
    let host = format!("{service}.us-east-1.amazonaws.com");
    let request = ::http::Request::builder()
        .method(method)
        .uri(format!("http://{host}{path}"))
        .header("host", host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=emulator-test-key/20260101/us-east-1/{service}/\
                 aws4_request, SignedHeaders=host, Signature=not-verified"
            ),
        )
        .header("content-type", content_type)
        .body(bytes::Bytes::from(body))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

/// One Lambda call, whose body is the JSON the restJson1 surface carries.
async fn lambda(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: &Value,
) -> Answer {
    let payload = if body.is_null() {
        Vec::new()
    } else {
        serde_json::to_vec(body).expect("the test request body serializes")
    };
    rest_call(router, "lambda", method, path, "application/json", payload).await
}

/// One Amazon S3 call on the path-style address.
async fn s3(router: &MultiServiceRouter, method: &str, path: &str, body: Vec<u8>) -> Answer {
    rest_call(
        router,
        "s3",
        method,
        path,
        "application/octet-stream",
        body,
    )
    .await
}

/// The `message` of an answer, under either casing this model's error shapes spell it.
fn message(answer: &Answer) -> String {
    let body = answer.json();
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .map_or_else(
            || String::from_utf8_lossy(&answer.body).to_string(),
            str::to_string,
        )
}

/// Which revision a row's request carries.
#[derive(Clone, Copy)]
enum Revision {
    /// No `RevisionId` at all, so the precondition is not asked for.
    None,
    /// A revision the function never had.
    Foreign,
    /// The revision the function is at when the row runs.
    Current,
}

/// One row: whether the object store holds the package, which revision the request carries, and
/// what the call must be answered with.
struct Row {
    case: &'static str,
    key: &'static str,
    revision: Revision,
    /// `None` where the update must be SERVED.
    refusal: Option<(u16, &'static str, String)>,
}

/// The rows, the two checks crossed. The served row comes last: it is the only one that changes
/// the function.
fn rows() -> Vec<Row> {
    let relayed = Some((
        REFUSED_PACKAGE.0,
        REFUSED_PACKAGE.1,
        relayed_refusal(NO_SUCH_KEY, NO_SUCH_KEY_SENTENCE),
    ));
    vec![
        Row {
            case: "a package the store does not hold, at a revision the function never had",
            key: MISSING_KEY,
            revision: Revision::Foreign,
            refusal: relayed.clone(),
        },
        Row {
            case: "a package the store does not hold, carrying no revision at all",
            key: MISSING_KEY,
            revision: Revision::None,
            refusal: relayed.clone(),
        },
        Row {
            case: "a package the store does not hold, at the function's own revision",
            key: MISSING_KEY,
            revision: Revision::Current,
            refusal: relayed,
        },
        Row {
            case: "a package the store HOLDS, at a revision the function never had",
            key: HELD_KEY,
            revision: Revision::Foreign,
            refusal: Some((
                STALE_REVISION.0,
                STALE_REVISION.1,
                REVISION_SENTENCE.to_string(),
            )),
        },
        Row {
            case: "a package the store HOLDS, at the function's own revision",
            key: HELD_KEY,
            revision: Revision::Current,
            refusal: None,
        },
    ]
}

/// The `RevisionId` the function is at, read through the real `GetFunctionConfiguration`.
async fn current_revision(router: &MultiServiceRouter, case: &str) -> String {
    let answer = lambda(
        router,
        "GET",
        &format!("{FUNCTIONS_URI}/{FUNCTION}/configuration"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: GetFunctionConfiguration must answer 200, got {} {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    answer
        .json()
        .get("RevisionId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a RevisionId, got {}",
                String::from_utf8_lossy(&answer.body)
            )
        })
        .to_string()
}

/// A .zip archive holding no entries: the 22-byte end-of-central-directory record — its signature
/// and then the five counts, the directory's size and offset, and a zero comment length, all zero
/// — which is a complete archive a reader opens and finds empty.
fn empty_archive() -> Vec<u8> {
    let mut archive = b"PK\x05\x06".to_vec();
    archive.extend_from_slice(&[0_u8; 18]);
    archive
}

/// RULE: the code source is followed before the revision precondition is decided.
#[tokio::test]
async fn the_code_source_is_followed_before_the_revision_precondition() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = emulator(&engine);

    let bucket = s3(&router, "PUT", &format!("/{BUCKET}"), Vec::new()).await;
    assert_eq!(
        bucket.status,
        200,
        "setup: CreateBucket must answer 200, got {} {}",
        bucket.status,
        String::from_utf8_lossy(&bucket.body)
    );
    let planted = s3(
        &router,
        "PUT",
        &format!("/{BUCKET}/{HELD_KEY}"),
        empty_archive(),
    )
    .await;
    assert_eq!(
        planted.status,
        200,
        "setup: PutObject({HELD_KEY:?}) must answer 200, got {} {}",
        planted.status,
        String::from_utf8_lossy(&planted.body)
    );

    let created = lambda(
        &router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": FUNCTION,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Code": { "S3Bucket": BUCKET, "S3Key": HELD_KEY },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "setup: CreateFunction must answer 201, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    // "When the code is Creating, you can't invoke or modify the function", and this suite is
    // about which of two refusals a MODIFY earns, so the clock-owed activation is brought
    // forward rather than waited for.
    make_activation_due(&engine);

    for row in rows() {
        let case = row.case;
        let mut request = json!({ "S3Bucket": BUCKET, "S3Key": row.key });
        match row.revision {
            Revision::None => {}
            Revision::Foreign => request["RevisionId"] = json!(FOREIGN_REVISION),
            Revision::Current => {
                request["RevisionId"] = json!(current_revision(&router, case).await);
            }
        }
        let answer = lambda(
            &router,
            "PUT",
            &format!("{FUNCTIONS_URI}/{FUNCTION}/code"),
            &request,
        )
        .await;

        match &row.refusal {
            Some((status, code, sentence)) => {
                assert_eq!(
                    (answer.status, answer.error_code()),
                    (*status, (*code).to_string()),
                    "case {case:?}: expected {status} {code}, got {} {} {}",
                    answer.status,
                    answer.error_code(),
                    String::from_utf8_lossy(&answer.body)
                );
                assert_eq!(
                    message(&answer),
                    *sentence,
                    "case {case:?}: expected the sentence {sentence:?}, got {:?}",
                    message(&answer)
                );
            }
            None => assert_eq!(
                answer.status,
                200,
                "case {case:?}: expected the update to be served, got {} {}",
                answer.status,
                String::from_utf8_lossy(&answer.body)
            ),
        }
    }
}
