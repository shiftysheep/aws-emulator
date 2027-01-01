// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal this endpoint answers a caller whose credentials the emulator will not
//! validate, driven over the wire on an emulator that VERIFIES every request — which is how a
//! client reaches it.
//!
//! The emulator verifies every signature and a service never checks one itself, so what
//! reaches this service is ONE structural verdict — authentication refused the caller — and
//! the generic codes the layer names it with (`AccessDenied`, `SignatureDoesNotMatch`) are not
//! what an AWS identity endpoint answers. This one answers them in the vocabulary of the
//! JSON-protocol identity services:
//!
//! RULE: a signature that does not verify under a credential that DID resolve is HTTP 403
//! `InvalidSignatureException` with AWS's fixed signature sentence; an access key id that
//! resolves to no credential at all is HTTP 403 `UnrecognizedClientException` with AWS's fixed
//! unknown-credential sentence. The shape is named in the `x-amzn-ErrorType` header and the
//! body carries the one member the document models — the `message` — exactly as a modelled
//! refusal of this endpoint carries only the members its error shape models.
//!
//! The rows span what the rule generalises over: which half of the credential pair is wrong,
//! the form of the key id presented, and the route the call is made on — with a correctly
//! signed call as the contrast, so no assertion can pass by refusing everything. The codes and
//! sentences are spelled out here as literals rather than read from the code under test: a
//! suite importing those would pass by agreeing with itself.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_ssooidc_awsssooidcservice as ssooidc;

/// The Region every call here is addressed in and signed for.
const REGION: &str = "us-west-2";

/// The signing name this service's model declares (`smithy_query(query="service_info")`
/// reports `sigv4Name: sso-oauth`), which a signed call's credential scope must name.
const SIGNING_NAME: &str = "sso-oauth";

/// The route `CreateTokenWithIAM` is bound to — the one operation of this service the model
/// leaves signed, so the only one whose caller the authenticator reads a credential for.
const IAM_TOKEN_PATH: &str = "/token?aws_iam=t";

/// An access key id of the published form that this emulator never issued.
const UNISSUED_KEY_ID: &str = "AKIAIOSFODNN7EXAMPLE";

/// A secret that is no credential's own.
const WRONG_SECRET: &str = "wJalrXUtnFEMI-K7MDENG-bPxRfiCY-EXAMPLEKEY";

/// The class a call whose signature does not verify falls in, and AWS's fixed sentence for it.
const INVALID_SIGNATURE: &str = "InvalidSignatureException";
const SIGNATURE_SENTENCE: &str = "The request signature we calculated does not match the \
     signature you provided. Check your AWS Secret Access Key and signing method. Consult the \
     service documentation for details.";

/// The class a call whose access key id resolves to no credential falls in, and AWS's fixed
/// sentence for it.
const UNRECOGNIZED_CLIENT: &str = "UnrecognizedClientException";
const UNRECOGNIZED_SENTENCE: &str = "The security token included in the request is invalid.";

/// An emulator that VERIFIES every request, as the served emulator does.
fn emulator() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(true);
    router.register_service(ssooidc::EmulatedService::new(Arc::new(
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

/// What one call answered: the status, the shape the `x-amzn-ErrorType` header names, and the
/// parsed body.
struct Answer {
    status: u16,
    error_type: Option<String>,
    body: Value,
}

impl Answer {
    fn summary(&self) -> String {
        format!(
            "{} {} (x-amzn-errortype: {:?})",
            self.status, self.body, self.error_type
        )
    }
}

/// One `CreateTokenWithIAM` call, SIGNED with `key_id`/`secret` through the emulator's own
/// signing recipe — the one its verifier re-signs with, so a call that is admitted is one the
/// emulator really admits rather than one this suite waved through.
async fn signed_with(
    router: &MultiServiceRouter,
    key_id: &str,
    secret: &str,
    body: &Value,
) -> Answer {
    let host = format!("oidc.{REGION}.amazonaws.com");
    let mut request = ::http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}{IAM_TOKEN_PATH}"))
        .header("host", host.as_str())
        .header("content-type", "application/json")
        .body(body.to_string().into_bytes())
        .expect("a well-formed restJson1 request");
    ::service_common::in_process_sigv4::sign_in_process_request_as(
        &mut request,
        SIGNING_NAME,
        REGION,
        key_id,
        secret,
    )
    .await
    .expect("the request signs");
    let (parts, body) = request.into_parts();
    let response = router
        .dispatch(::http::Request::from_parts(
            parts,
            bytes::Bytes::from(body),
        ))
        .await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "the response body is not JSON ({error}): {}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    Answer {
        status,
        error_type,
        body: parsed,
    }
}

/// RULE (above): each way a credential fails is answered in this endpoint's own class, with
/// AWS's fixed sentence for it and nothing else in the body.
#[tokio::test]
async fn a_refused_credential_is_answered_in_this_endpoints_own_class() {
    let router = emulator();
    let (key_id, secret) = published_credentials();
    // A grant this service never issued, so a call the authenticator ADMITS is answered by the
    // handler and no row can pass because the request was malformed.
    let grant = json!({
        "clientId": "arn:aws:sso::111122223333:application/ssoins-0000000000000000/apl-0000000000000000",
        "grantType": "refresh_token",
        "refreshToken": "a-refresh-token-nothing-issued",
    });

    // (case, the key id, the secret, the class, the sentence)
    let rows: Vec<(&str, String, String, &str, &str)> = vec![
        (
            "the published key id with a secret that is no credential's",
            key_id.clone(),
            WRONG_SECRET.to_string(),
            INVALID_SIGNATURE,
            SIGNATURE_SENTENCE,
        ),
        (
            "the published key id with another published-looking secret",
            key_id.clone(),
            format!("{}0", WRONG_SECRET),
            INVALID_SIGNATURE,
            SIGNATURE_SENTENCE,
        ),
        (
            "an access key id this emulator never issued",
            UNISSUED_KEY_ID.to_string(),
            secret.clone(),
            UNRECOGNIZED_CLIENT,
            UNRECOGNIZED_SENTENCE,
        ),
        (
            "an access key id of no published form at all",
            "not-an-access-key-id".to_string(),
            WRONG_SECRET.to_string(),
            UNRECOGNIZED_CLIENT,
            UNRECOGNIZED_SENTENCE,
        ),
    ];

    for (case, row_key_id, row_secret, class, sentence) in rows {
        let answer = signed_with(&router, &row_key_id, &row_secret, &grant).await;
        assert_eq!(
            answer.status,
            403,
            "case {case:?}: expected HTTP 403, got {}",
            answer.summary()
        );
        assert_eq!(
            answer.error_type.as_deref(),
            Some(class),
            "case {case:?}: expected the {class} shape in the error-type header, got {}",
            answer.summary()
        );
        assert_eq!(
            answer.body,
            json!({"message": sentence}),
            "case {case:?}: expected the document of its class and nothing else, got {}",
            answer.summary()
        );
    }

    // The contrast: the published pair is admitted, so the refusals above are about the
    // credential and not about the call. The handler answers from grant resolution.
    let admitted = signed_with(&router, &key_id, &secret, &grant).await;
    assert_eq!(
        admitted.status,
        400,
        "case \"the published pair\": expected the handler's refusal of the grant, got {}",
        admitted.summary()
    );
    assert_eq!(
        admitted.body["error"].as_str(),
        Some("invalid_grant"),
        "case \"the published pair\": expected the handler's invalid-grant refusal, got {}",
        admitted.summary()
    );
}
