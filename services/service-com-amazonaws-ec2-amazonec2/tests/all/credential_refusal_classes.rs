// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal this API answers a caller whose credentials it will not validate, driven over
//! the wire the service actually speaks on an emulator that VERIFIES every request — which is
//! how a client reaches it.
//!
//! The emulator verifies every signature and a service never checks one itself, so what reaches
//! this service is ONE structural verdict — authentication refused the caller — whichever way
//! the credential failed. EC2 answers that verdict as its OWN query error, in two classes told
//! apart by whether the request presented an ACCESS KEY ID at all:
//!
//! RULE 1 — a call that presented none, in neither of SigV4's two presentations or in a
//! presentation whose credential component is absent, never named a caller to look up. This
//! API is an AWS Query API, whose caller's key id is a PARAMETER of the request as far as its
//! front door is concerned, so such a call is refused HTTP 400 `MissingParameter` with `The
//! request must contain the parameter AWSAccessKeyId`.
//!
//! RULE 2 — every other refused call DID name one, and what failed is the credential itself: a
//! key id that was never issued, a signature that does not verify under that credential's
//! secret, a request dated far from the service clock. EC2 answers all of those HTTP 401
//! `AuthFailure` with `AWS was not able to validate the provided access credentials` — not the
//! emulator layer's own `AccessDenied`, `SignatureDoesNotMatch` or `RequestTimeTooSkewed`, and
//! not at the `403` an authorization denial carries, because an SDK's credential-refresh path
//! branches on exactly this code and status.
//!
//! The rows span what each rule generalises over: which presentation the call uses, which
//! component of it is missing, which half of the credential pair is wrong, how far the request
//! is dated from the clock, and the action named — with a correctly signed call of the same
//! action as the contrast, so no assertion can pass by refusing everything. The codes, statuses
//! and sentences are spelled out here as literals rather than read from the service's own
//! constants: a suite importing those would pass by agreeing with itself.

use std::sync::Arc;

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{error_code, error_message, API_VERSION};

/// The Region every call here is addressed in and signed for.
const REGION: &str = "us-west-2";

/// The class a call that presented no access key id falls in.
const MISSING_PARAMETER: &str = "MissingParameter";
const MISSING_CREDENTIAL_SENTENCE: &str = "The request must contain the parameter AWSAccessKeyId";

/// The class a call whose credentials are not validated falls in.
const AUTH_FAILURE: &str = "AuthFailure";
const CREDENTIAL_SENTENCE: &str = "AWS was not able to validate the provided access credentials";

/// An access key id of the published form that this emulator never issued.
const UNISSUED_KEY_ID: &str = "AKIAIOSFODNN7EXAMPLE";

/// The instant the skewed row dates its request at: a fixed past date, which is far outside
/// the window any SigV4 front door admits however fast or slow the host running this suite is.
/// Stated in the basic ISO 8601 form SigV4 writes `x-amz-date` in.
const FAR_FROM_THE_CLOCK: &str = "20200101T000000Z";

/// What a row expects: the status, the code and the whole sentence — or that the call is
/// SERVED.
enum Expected {
    Refused(u16, &'static str, &'static str),
    Served,
}

/// What a row does to the signed request's headers before it is dispatched, which is how the
/// rows that strike a component out of a complete presentation, or date it away from the clock,
/// are built.
type Rewrite = fn(&mut ::http::HeaderMap);

/// One row of the table: the case, the credential pair it signs with, the parameters it carries,
/// the rewrite applied to its headers, and the class it must be answered with.
type Row<'r> = (
    &'static str,
    String,
    String,
    &'r [(&'r str, &'r str)],
    Rewrite,
    Expected,
);

/// An emulator that VERIFIES every request, as the served emulator does.
fn emulator() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(true);
    router.register_service(ec2::EmulatedService::new(Arc::new(
        engine::InMemoryEngine::new(),
    )));
    router
}

/// The key pair that emulator accepts: the one it publishes at start, which is what a client of
/// it is configured with.
fn published_credentials() -> (String, String) {
    let published =
        ::emulator_server::request_authentication::SigV4Authenticator::minted_credentials()
            .expect("an authenticating emulator publishes its key pair");
    (
        published.access_key_id.clone(),
        published.secret_access_key.clone(),
    )
}

/// This API's own regional endpoint host.
fn endpoint_host() -> String {
    format!("ec2.{REGION}.amazonaws.com")
}

/// What one call answered.
struct Answer {
    status: u16,
    body: String,
}

/// The form body `parameters` makes, as a client's own encoder writes it.
fn form(parameters: &[(&str, &str)]) -> String {
    parameters
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<String>>()
        .join("&")
}

/// Dispatch one request and read the answer a client sees off it.
async fn answered(router: &MultiServiceRouter, request: ::http::Request<bytes::Bytes>) -> Answer {
    let response = router.dispatch(request).await;
    Answer {
        status: response.status().as_u16(),
        body: String::from_utf8_lossy(response.body()).to_string(),
    }
}

/// One `POST "/"` of `parameters`, SIGNED with `key_id`/`secret` — the emulator's own signing
/// recipe, the one its verifier re-signs with, so a row that is served is a call the emulator
/// really admits rather than one this suite waved through.
///
/// `rewrite` is applied to the signed request's headers before it is dispatched, which is how
/// the rows that strike a component out of a complete presentation, or date it away from the
/// clock, are built.
async fn signed_with(
    router: &MultiServiceRouter,
    key_id: &str,
    secret: &str,
    parameters: &[(&str, &str)],
    rewrite: impl Fn(&mut ::http::HeaderMap),
) -> Answer {
    let host = endpoint_host();
    let mut request = ::http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host.as_str())
        .header("content-type", "application/x-www-form-urlencoded")
        .body(form(parameters).into_bytes())
        .expect("a well-formed ec2Query request");
    ::service_common::in_process_sigv4::sign_in_process_request_as(
        &mut request,
        "ec2",
        REGION,
        key_id,
        secret,
    )
    .await
    .expect("the request signs");
    rewrite(request.headers_mut());
    let (parts, body) = request.into_parts();
    answered(router, ::http::Request::from_parts(parts, bytes::Bytes::from(body))).await
}

/// The `Authorization` header `headers` carries with its `Credential=` component struck out —
/// the presentation of a client whose signer wrote every component but the one this front door
/// reads a caller's key id from.
fn without_the_credential_component(headers: &mut ::http::HeaderMap) {
    let presented = headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .expect("the signed request carries an Authorization header")
        .to_string();
    let (scheme, components) = presented
        .split_once(' ')
        .expect("a SigV4 header names its algorithm and then its components");
    let kept: Vec<&str> = components
        .split(',')
        .map(str::trim)
        .filter(|component| !component.starts_with("Credential="))
        .collect();
    let rewritten = format!("{scheme} {}", kept.join(", "));
    headers.insert(
        "authorization",
        ::http::HeaderValue::from_str(&rewritten).expect("a header value"),
    );
}

/// The request dated far from the service clock: the instant `x-amz-date` states replaced by
/// [`FAR_FROM_THE_CLOCK`].
fn dated_far_from_the_clock(headers: &mut ::http::HeaderMap) {
    headers.insert(
        "x-amz-date",
        ::http::HeaderValue::from_static(FAR_FROM_THE_CLOCK),
    );
}

/// RULE 1 and RULE 2 over one table: how a call presents itself, and the class it is answered
/// with.
#[tokio::test]
async fn a_refused_callers_class_follows_whether_it_named_an_access_key_id() {
    let router = emulator();
    let (key_id, secret) = published_credentials();
    let read = [("Action", "DescribeSecurityGroups"), ("Version", API_VERSION)];
    let other_read = [("Action", "DescribeKeyPairs"), ("Version", API_VERSION)];
    let host = endpoint_host();

    // A call that presents NOTHING: no Authorization header at all, built here rather than
    // through the signer.
    let unsigned = ::http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host.as_str())
        .header("content-type", "application/x-www-form-urlencoded")
        .body(bytes::Bytes::from(form(&read)))
        .expect("a well-formed ec2Query request");
    let answer = answered(&router, unsigned).await;
    assert_class(
        "a call that presents no credential at all",
        &answer,
        &Expected::Refused(400, MISSING_PARAMETER, MISSING_CREDENTIAL_SENTENCE),
    );

    // (case, the key id it signs with, the secret, the parameters, the rewrite, the class)
    let no_rewrite: Rewrite = |_headers| {};
    let rows: Vec<Row<'_>> = vec![
        (
            "a signed call whose presentation names no credential scope",
            key_id.clone(),
            secret.clone(),
            &read,
            without_the_credential_component as Rewrite,
            Expected::Refused(400, MISSING_PARAMETER, MISSING_CREDENTIAL_SENTENCE),
        ),
        (
            "the published key id under the wrong secret",
            key_id.clone(),
            "a-secret-this-emulator-never-minted".to_string(),
            &read,
            no_rewrite,
            Expected::Refused(401, AUTH_FAILURE, CREDENTIAL_SENTENCE),
        ),
        (
            "an access key id this emulator never issued",
            UNISSUED_KEY_ID.to_string(),
            secret.clone(),
            &read,
            no_rewrite,
            Expected::Refused(401, AUTH_FAILURE, CREDENTIAL_SENTENCE),
        ),
        (
            "another action signed with an access key id never issued, so the answer is the \
             front door's and not one handler's",
            UNISSUED_KEY_ID.to_string(),
            secret.clone(),
            &other_read,
            no_rewrite,
            Expected::Refused(401, AUTH_FAILURE, CREDENTIAL_SENTENCE),
        ),
        (
            "a MUTATION signed with an access key id never issued, refused before it writes",
            UNISSUED_KEY_ID.to_string(),
            secret.clone(),
            &[
                ("Action", "CreateSecurityGroup"),
                ("Version", API_VERSION),
                ("GroupName", "refused-group"),
                ("GroupDescription", "refused"),
            ],
            no_rewrite,
            Expected::Refused(401, AUTH_FAILURE, CREDENTIAL_SENTENCE),
        ),
        (
            "a call dated far from the service clock",
            key_id.clone(),
            secret.clone(),
            &read,
            dated_far_from_the_clock as Rewrite,
            Expected::Refused(401, AUTH_FAILURE, CREDENTIAL_SENTENCE),
        ),
        (
            "a correctly signed call of the same action",
            key_id.clone(),
            secret.clone(),
            &read,
            no_rewrite,
            Expected::Served,
        ),
    ];

    for (case, row_key_id, row_secret, parameters, rewrite, expected) in rows {
        let answer = signed_with(&router, &row_key_id, &row_secret, parameters, rewrite).await;
        assert_class(case, &answer, &expected);
    }
}

/// Assert `answer` is the class `expected` names.
fn assert_class(case: &str, answer: &Answer, expected: &Expected) {
    match expected {
        Expected::Served => assert_eq!(
            answer.status, 200,
            "case {case:?}: expected the call to be served, got {} with {}",
            answer.status, answer.body
        ),
        Expected::Refused(status, code, sentence) => {
            assert_eq!(
                answer.status, *status,
                "case {case:?}: expected HTTP {status}, got {} with {}",
                answer.status, answer.body
            );
            assert_eq!(
                error_code(&answer.body),
                *code,
                "case {case:?}: expected the code {code:?}, got {}",
                answer.body
            );
            assert_eq!(
                error_message(&answer.body),
                *sentence,
                "case {case:?}: expected {sentence:?}, got {:?}",
                error_message(&answer.body)
            );
        }
    }
}
