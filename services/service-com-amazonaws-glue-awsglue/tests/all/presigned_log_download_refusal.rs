// SPDX-License-Identifier: CC0-1.0

//! How a request that FOLLOWS one of the presigned LOG DOWNLOAD addresses this service hands out
//! is refused, on an emulator that verifies request signatures.
//!
//! THE RULE UNDER TEST: `SystemLogsUrl` — "The URL to download the system logs for the job run",
//! and the same member for a session — is an OBJECT STORE address a client follows with no
//! `Authorization` header, so a refusal of it is that store's XML `<Error>` document under
//! `application/xml` at HTTP 403, carrying the `<Code>` a client branches on and that code's
//! fixed sentence: a signature altered after the address was handed out, or presented over
//! another address, is `SignatureDoesNotMatch`, and a credential the store will not admit at all
//! is `AccessDenied`. The address exactly as it was handed out still serves the log.
//!
//! The rows differ along what the rule generalises over: WHICH address is followed (a job run's
//! system log and a session's, the two logs this service publishes an address for) and HOW the
//! presented address differs from the one handed out (one digit of the signature rewritten, the
//! credential scope naming a key id nothing was issued under, the signature presented over the
//! OTHER log's path).
//!
//! Every row drives the production `MultiServiceRouter` with request authentication ON — the
//! `--auth on` path a developer runs the emulator on — and follows the address the way a client
//! follows a presigned URL: no credential of any kind beyond the one the URL itself carries.
//! Nothing here waits for a span: every row alters the address rather than letting a window run
//! out, so no outcome depends on how fast the host runs.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The endpoint every call below is addressed to, and so the host every address is signed over.
const SERVICE_HOST: &str = "glue.us-east-1.amazonaws.com";

/// The base URL this emulator is reached at, which every address handed out leads back to.
const BASE: &str = "https://glue.us-east-1.amazonaws.com";

/// The Region every call is signed for, which the endpoint above names.
const REGION: &str = "us-east-1";

/// The signing name the emulator verifies a request to this service under.
const SIGNING_NAME: &str = "glue";

/// A role ARN of the form the modelled role members require.
const ROLE: &str = "arn:aws:iam::000000000000:role/GlueDownloadRole";

/// The job whose run's log is downloaded, and the session whose log is.
const JOB: &str = "download-refusal-job";
const SESSION: &str = "download-refusal-session";

/// The media type an object store's refusal travels under.
const ERROR_CONTENT_TYPE: &str = "application/xml";

/// The query field a presigned address carries its signature in, and the one it states the
/// credential scope in.
const SIGNATURE_FIELD: &str = "X-Amz-Signature";
const CREDENTIAL_FIELD: &str = "X-Amz-Credential";

/// The status the object store refuses an unusable presigned credential at.
const REFUSAL_STATUS: u16 = 403;

/// The class a signature that does not verify over the request presented is refused as, and its
/// fixed sentence — written out here rather than imported, so the assertions pin the published
/// text.
const SIGNATURE_MISMATCH_CODE: &str = "SignatureDoesNotMatch";
/// See [`SIGNATURE_MISMATCH_CODE`].
const SIGNATURE_MISMATCH_MESSAGE: &str = "The request signature we calculated does not match \
     the signature you provided. Check your key and signing method.";

/// The class an address whose credential the store will not admit at all is refused as, and the
/// sentence the store words it with.
const ACCESS_DENIED_CODE: &str = "AccessDenied";
/// See [`ACCESS_DENIED_CODE`].
const ACCESS_DENIED_MESSAGE: &str = "Access Denied";

/// An access key id of the published form that this emulator issued to nobody, so the layer
/// resolves it to no credential at all.
const UNISSUED_KEY_ID: &str = "AKIAIOSFODNN7EXAMPLE";

/// What a dispatched request answered.
struct Answered {
    status: u16,
    content_type: String,
    body: bytes::Bytes,
}

impl Answered {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    fn summary(&self) -> String {
        format!("{} {}", self.status, self.text())
    }

    /// The text of `<name>…</name>` the body states, or the empty string when it states none —
    /// enough of an XML reading for the two-element `<Error>` document a store refuses with.
    fn element(&self, name: &str) -> String {
        self.text()
            .split_once(&format!("<{name}>"))
            .and_then(|(_before, rest)| rest.split_once(&format!("</{name}>")))
            .map_or_else(String::new, |(text, _after)| text.to_string())
    }
}

/// This service on its own engine, on a router that VERIFIES every request signature.
fn authenticating_router() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(true);
    router.set_url_base(
        smithy_server_runtime::EndpointUrl::parse(BASE).expect("the test base URL must parse"),
    );
    router.register_service(service_com_amazonaws_glue_awsglue::EmulatedService::new(
        Arc::new(engine::InMemoryEngine::new()),
    ));
    router
}

/// One API call, SigV4-signed with the keys this emulator process publishes.
async fn signed_call(router: &MultiServiceRouter, operation: &str, body: &Value) -> Answered {
    let keys = ::emulator_server::request_authentication::SigV4Authenticator::for_this_process();
    let mut request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{SERVICE_HOST}/"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AWSGlue.{operation}"))
        .body(serde_json::to_vec(body).expect("the test request body must serialize"))
        .expect("the test request must build");
    ::service_common::in_process_sigv4::sign_in_process_request_as(
        &mut request,
        SIGNING_NAME,
        REGION,
        &keys.access_key_id,
        &keys.secret_access_key,
    )
    .await
    .expect("the test request must sign");
    let (parts, body) = request.into_parts();
    let response = router
        .dispatch(http::Request::from_parts(parts, bytes::Bytes::from(body)))
        .await;
    let (parts, body) = response.into_parts();
    Answered {
        status: parts.status.as_u16(),
        content_type: content_type_of(&parts.headers),
        body,
    }
}

/// Follow an address this service handed out, the way a client follows a presigned URL: a bare
/// `GET` of the address itself, carrying no credential of its own.
async fn follow(router: &MultiServiceRouter, url: &str) -> Answered {
    let host = url
        .split_once("://")
        .and_then(|(_, rest)| rest.split('/').next())
        .unwrap_or_default()
        .to_string();
    let request = http::Request::builder()
        .method("GET")
        .uri(url)
        .header("host", host)
        .body(bytes::Bytes::new())
        .expect("the download request must build");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answered {
        status: parts.status.as_u16(),
        content_type: content_type_of(&parts.headers),
        body,
    }
}

/// The `content-type` a response announced, or the empty string for one announcing none.
fn content_type_of(headers: &http::HeaderMap) -> String {
    headers
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string()
}

/// The value a URL's query states for `field`.
fn query_field(case: &str, url: &str, field: &str) -> String {
    let query = url
        .split_once('?')
        .map(|(_, query)| query)
        .unwrap_or_else(|| panic!("case {case:?}: the address carries a query, got {url}"));
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(name, _)| *name == field)
        .map(|(_, value)| value.to_string())
        .unwrap_or_else(|| panic!("case {case:?}: the address states {field}, got {url}"))
}

/// `url` with one character of its signature rewritten, which is the alteration a tampered
/// address carries.
fn with_an_altered_signature(case: &str, url: &str) -> String {
    let signature = query_field(case, url, SIGNATURE_FIELD);
    let first = signature.chars().next().unwrap_or('0');
    let altered: String = if first == '0' { "1" } else { "0" }
        .chars()
        .chain(signature.chars().skip(1))
        .collect();
    url.replace(&signature, &altered)
}

/// `url` with the key id its credential scope names replaced by one nothing was issued under.
fn with_another_key_id(case: &str, url: &str) -> String {
    let credential = query_field(case, url, CREDENTIAL_FIELD);
    let scope = credential
        .split_once("%2F")
        .map(|(_key_id, scope)| scope.to_string())
        .unwrap_or_else(|| panic!("case {case:?}: the credential states a scope, got {credential}"));
    url.replace(&credential, &format!("{UNISSUED_KEY_ID}%2F{scope}"))
}

/// The two log addresses this service hands out, each as `(case, the address)`: a job run's
/// system log and a session's.
async fn log_addresses(router: &MultiServiceRouter) -> Vec<(&'static str, String)> {
    let created = signed_call(
        router,
        "CreateJob",
        &json!({
            "Name": JOB,
            "Role": ROLE,
            "Command": {
                "Name": "glueetl",
                "PythonVersion": "3",
                "ScriptLocation": "s3://download-refusal-scripts/etl.py",
            },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        200,
        "case \"the job run\": CreateJob must be served, got {}",
        created.summary()
    );
    let started = signed_call(router, "StartJobRun", &json!({ "JobName": JOB })).await;
    assert_eq!(
        started.status,
        200,
        "case \"the job run\": StartJobRun must be served, got {}",
        started.summary()
    );
    let run_id = started.json()["JobRunId"]
        .as_str()
        .unwrap_or_else(|| panic!("StartJobRun answers a JobRunId, got {}", started.summary()))
        .to_string();
    let run_log = signed_call(
        router,
        "GetSystemLogsForJobRun",
        &json!({ "JobName": JOB, "RunId": run_id }),
    )
    .await;
    assert_eq!(
        run_log.status,
        200,
        "case \"the job run\": the log address must be served, got {}",
        run_log.summary()
    );

    let opened = signed_call(
        router,
        "CreateSession",
        &json!({ "Id": SESSION, "Role": ROLE, "Command": { "Name": "glueetl" } }),
    )
    .await;
    assert_eq!(
        opened.status,
        200,
        "case \"the session\": CreateSession must be served, got {}",
        opened.summary()
    );
    let session_log = signed_call(
        router,
        "GetSystemLogsForSession",
        &json!({ "Id": SESSION }),
    )
    .await;
    assert_eq!(
        session_log.status,
        200,
        "case \"the session\": the log address must be served, got {}",
        session_log.summary()
    );

    vec![
        (
            "a job run's system log",
            run_log.json()["SystemLogsUrl"]
                .as_str()
                .unwrap_or_else(|| panic!("the answer carries a SystemLogsUrl, got {}", run_log.summary()))
                .to_string(),
        ),
        (
            "a session's system log",
            session_log.json()["SystemLogsUrl"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("the answer carries a SystemLogsUrl, got {}", session_log.summary())
                })
                .to_string(),
        ),
    ]
}

/// RULE: a refusal of a followed log address is the object store's `<Error>` document, and which
/// class it names follows from how the presented address differs from the one handed out.
#[tokio::test]
async fn a_refused_log_download_answers_the_object_stores_error_document() {
    let router = authenticating_router();
    let addresses = log_addresses(&router).await;

    for (address_case, url) in &addresses {
        // The address exactly as it was handed out still serves the log, so every refusal below
        // is about what was presented rather than about the address itself.
        let served = follow(&router, url).await;
        assert_eq!(
            served.status,
            200,
            "case {address_case:?}: the address as handed out serves the log, got {}",
            served.summary()
        );

        // (case, the address as a client presents it, the class it earns, the sentence that
        // class is worded with)
        let mut rows: Vec<(String, String, &str, &str)> = vec![
            (
                format!("{address_case}: one digit of the signature rewritten"),
                with_an_altered_signature(address_case, url),
                SIGNATURE_MISMATCH_CODE,
                SIGNATURE_MISMATCH_MESSAGE,
            ),
            (
                format!("{address_case}: a credential nothing was issued under"),
                with_another_key_id(address_case, url),
                ACCESS_DENIED_CODE,
                ACCESS_DENIED_MESSAGE,
            ),
        ];
        // The signature presented over the OTHER log's path: a SigV4 signature covers the path
        // it was minted for, so an address replayed against another log does not verify.
        let other = addresses
            .iter()
            .find(|(case, _)| case != address_case)
            .map(|(_, other)| other.clone())
            .unwrap_or_default();
        let replayed = format!(
            "{}?{}",
            other.split_once('?').map_or(other.as_str(), |(at, _)| at),
            url.split_once('?').map_or("", |(_, query)| query)
        );
        rows.push((
            format!("{address_case}: its signature replayed against the other log"),
            replayed,
            SIGNATURE_MISMATCH_CODE,
            SIGNATURE_MISMATCH_MESSAGE,
        ));

        for (case, presented, code, message) in rows {
            let refused = follow(&router, &presented).await;
            assert_eq!(
                refused.status,
                REFUSAL_STATUS,
                "case {case:?}: expected HTTP {REFUSAL_STATUS}, got {}",
                refused.summary()
            );
            assert_eq!(
                refused.content_type,
                ERROR_CONTENT_TYPE,
                "case {case:?}: the refusal travels as {ERROR_CONTENT_TYPE}, got {:?} with {}",
                refused.content_type,
                refused.summary()
            );
            assert_eq!(
                refused.element("Code"),
                code,
                "case {case:?}: expected the class {code}, got {}",
                refused.summary()
            );
            assert_eq!(
                refused.element("Message"),
                message,
                "case {case:?}: expected the sentence {message:?}, got {}",
                refused.summary()
            );
            assert!(
                !refused.text().contains("__type"),
                "case {case:?}: the refusal is no API envelope, got {}",
                refused.summary()
            );
        }
    }
}
