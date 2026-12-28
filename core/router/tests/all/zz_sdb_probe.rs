// SPDX-License-Identifier: CC0-1.0

//! The probe the Amazon SimpleDB suite `sdb_query_api_claims_its_own_requests.rs` drives the
//! assembled emulator with: how one Amazon SimpleDB request is addressed, written, SIGNED,
//! dispatched and read back.
//!
//! It pins no rule of its own — the rule and its rows live in that suite — and sits in its
//! own file so that suite reads as the rule it pins rather than as request plumbing. The
//! form encoder and the XML element readers are this test crate's own, from
//! [`crate::query_wire`]; the Signature Version 2 signing below is done the way a CLIENT
//! does it, from the scheme's published definition rather than from the service's own code.

use std::sync::Arc;

use aws_emulator_router::{build_router, InMemoryEngine};
use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::form_encode;

/// Keep this at or above `boot_serve.rs`'s stack: the same assembly runs here.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The Region every call is addressed in.
pub(crate) const REGION: &str = "us-east-1";

/// The emulator's own address, which is what a client is pointed at: an address, so the
/// `Host` header names no service.
pub(crate) const EMULATOR_HOST: &str = "127.0.0.1:9297";

/// The Amazon SimpleDB Query API version this endpoint serves, as its requests name it.
pub(crate) const API_VERSION: &str = "2009-04-15";

/// The XML namespace every document of that API carries.
pub(crate) const SDB_NAMESPACE: &str = "http://sdb.amazonaws.com/doc/2009-04-15/";

/// How a request names — or fails to name — the service it is for.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Addressed {
    /// NOTHING in the request names a service: no SigV4 credential scope, no
    /// `X-Amz-Target`, and the emulator's own loopback address in the `Host` header. This
    /// is how a conforming client of the 2009-04-15 API arrives, because that API is
    /// signed with Signature Version 2 — the credential travels among the request's own
    /// parameters, and no `Authorization` header is sent.
    Nothing,
    /// A SigV4 credential scope naming this endpoint's signing name.
    CredentialScope,
    /// This endpoint's own regional host, unsigned.
    EndpointHost,
}

impl Addressed {
    /// A one-character tag, so each addressing works on domains of its own.
    pub(crate) fn tag(self) -> &'static str {
        match self {
            Self::Nothing => "u",
            Self::CredentialScope => "s",
            Self::EndpointHost => "h",
        }
    }

    /// The authority a request addressed this way carries in its `Host` header, which is
    /// also the authority a Signature Version 2 client signs for (the scheme signs the
    /// method, the authority, the path and the parameters).
    pub(crate) fn host(self) -> String {
        match self {
            Self::Nothing | Self::CredentialScope => EMULATOR_HOST.to_string(),
            Self::EndpointHost => format!("sdb.{REGION}.amazonaws.com"),
        }
    }

    fn credential_scope(self) -> Option<String> {
        match self {
            Self::CredentialScope => Some(sdb_credential_scope()),
            Self::Nothing | Self::EndpointHost => None,
        }
    }
}

/// A credential scope naming this endpoint, the primary routing signal. The signature is
/// never verified here (see [`emulator`]); what the scope carries is the routing key.
fn sdb_credential_scope() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDSDBTEST/20260101/{REGION}/sdb/aws4_request, \
         SignedHeaders=host, Signature=not-verified"
    )
}

/// What one call answered.
#[derive(Debug)]
pub(crate) struct Answer {
    pub(crate) status: u16,
    pub(crate) body: String,
}

/// One AWS Query API call: a form-encoded POST of the root path, addressed as `addressed`
/// says. The body is written with this test crate's own form encoder
/// ([`crate::query_wire::form_encode`]), so a value carrying a reserved character reaches
/// the service exactly as an SDK would send it.
pub(crate) fn query(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    addressed: Addressed,
    parameters: &[(&str, &str)],
) -> Answer {
    let form = parameters
        .iter()
        .map(|(name, value)| format!("{}={}", form_encode(name), form_encode(value)))
        .collect::<Vec<String>>()
        .join("&");
    let host = addressed.host();
    let mut builder = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", host.as_str())
        .header(
            "content-type",
            "application/x-www-form-urlencoded; charset=utf-8",
        );
    if let Some(scope) = addressed.credential_scope() {
        builder = builder.header("authorization", scope);
    }
    let request = builder
        .body(bytes::Bytes::from(form))
        .expect("a well-formed test request");
    let response = runtime.block_on(router.dispatch(request));
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        body: String::from_utf8_lossy(&body).to_string(),
    }
}

/// One call of the 2009-04-15 API that must be SERVED, returning the document it answered
/// with: HTTP 200 and that action's own response envelope in that API's namespace.
pub(crate) fn served(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    addressed: Addressed,
    action: &str,
    parameters: &[(&str, &str)],
) -> String {
    let mut form: Vec<(&str, &str)> = vec![("Action", action), ("Version", API_VERSION)];
    form.extend_from_slice(parameters);
    let answer = query(router, runtime, addressed, &form);
    assert_eq!(
        answer.status, 200,
        "case {action} addressed {addressed:?}: expected HTTP 200, got {answer:?}"
    );
    assert!(
        answer
            .body
            .contains(&format!("<{action}Response xmlns=\"{SDB_NAMESPACE}\">")),
        "case {action} addressed {addressed:?}: expected the {action}Response envelope in \
         the 2009-04-15 namespace, got {answer:?}"
    );
    answer.body
}

/// One modelled `/v2/*` export call, addressed by this endpoint's credential scope, which
/// is how the modelled surface's own SigV4 client addresses it.
pub(crate) fn modelled(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("/v2/{operation}"))
        .header("host", EMULATOR_HOST)
        .header("content-type", "application/json")
        .header("authorization", sdb_credential_scope())
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed test request");
    let response = runtime.block_on(router.dispatch(request));
    let (parts, body) = response.into_parts();
    let answered: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    (parts.status.as_u16(), answered)
}

/// The assembled emulator — every service on one engine — and the runtime its requests are
/// driven on.
///
/// Request authentication is off: these cases are about which service CLAIMS and SERVES a
/// request, and a credential scope a case carries is a routing signal rather than a
/// signature anything verifies.
pub(crate) fn emulator() -> (MultiServiceRouter, tokio::runtime::Runtime) {
    let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
    let mut router = build_router(engine);
    router.set_request_authentication(false);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("a current-thread runtime");
    (router, runtime)
}

/// The assembled emulator with request authentication ON, as the emulator serves traffic
/// by default, and the runtime its requests are driven on.
pub(crate) fn emulator_verifying() -> (MultiServiceRouter, tokio::runtime::Runtime) {
    let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
    let mut router = build_router(engine);
    router.set_request_authentication(true);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("a current-thread runtime");
    (router, runtime)
}

/// The credential parameters Signature Version 2 travels in, as a client adds them.
const ACCESS_KEY_ID_PARAMETER: &str = "AWSAccessKeyId";
const SIGNATURE_VERSION_PARAMETER: &str = "SignatureVersion";
const SIGNATURE_METHOD_PARAMETER: &str = "SignatureMethod";
const TIMESTAMP_PARAMETER: &str = "Timestamp";
const SIGNATURE_PARAMETER: &str = "Signature";

/// The one signature version this API publishes, and the hash a current client names.
const SIGNATURE_VERSION: &str = "2";
const HMAC_SHA256: &str = "HmacSHA256";

/// The instant a signed call states. It is inside the string the signature covers, so it
/// cannot be altered without invalidating the signature; its value is the caller's.
const TIMESTAMP: &str = "2026-01-01T00:00:00Z";

/// The key pair this emulator accepts: the one it publishes at start, which is what a client
/// of it is configured with.
pub(crate) fn published_credentials() -> (String, String) {
    let published =
        ::emulator_server::request_authentication::SigV4Authenticator::minted_credentials()
            .expect("an authenticating emulator publishes its key pair");
    (
        published.access_key_id.clone(),
        published.secret_access_key.clone(),
    )
}

/// `parameters` plus the Signature Version 2 credential a client computes for the authority
/// `host` — the signing done the way a CLIENT does it, from the scheme's published
/// definition rather than from the service's own code.
fn signed_fields(host: &str, parameters: &[(&str, &str)]) -> Vec<(String, String)> {
    let (key_id, secret) = published_credentials();
    let mut fields: Vec<(String, String)> = parameters
        .iter()
        .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
        .collect();
    fields.push((ACCESS_KEY_ID_PARAMETER.to_string(), key_id));
    fields.push((
        SIGNATURE_VERSION_PARAMETER.to_string(),
        SIGNATURE_VERSION.to_string(),
    ));
    fields.push((
        SIGNATURE_METHOD_PARAMETER.to_string(),
        HMAC_SHA256.to_string(),
    ));
    fields.push((TIMESTAMP_PARAMETER.to_string(), TIMESTAMP.to_string()));
    let signature = signature_of(host, &secret, &fields);
    fields.push((SIGNATURE_PARAMETER.to_string(), signature));
    fields
}

/// The signature those fields carry: the base64 HMAC-SHA256, under the caller's secret, of
/// the canonical string this scheme defines — the HTTP method, the authority addressed, the
/// path, then every parameter sorted by name and percent-encoded down to RFC 3986's
/// unreserved set ([`form_encode`]).
///
/// The HMAC itself is computed by the maintained `aws-sigv4` crate this test crate already
/// declares, which renders a MAC in hex; it is decoded and re-encoded in the base64 this
/// scheme carries a signature in. (`core/router/Cargo.toml` is a pinned path in this
/// repository, so this test crate can take no dependency of its own — see the note in
/// `query_wire.rs`.)
fn signature_of(host: &str, secret: &str, fields: &[(String, String)]) -> String {
    let canonical: std::collections::BTreeMap<&str, &str> = fields
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let query = canonical
        .iter()
        .map(|(name, value)| format!("{}={}", form_encode(name), form_encode(value)))
        .collect::<Vec<String>>()
        .join("&");
    let string_to_sign = format!("POST\n{host}\n/\n{query}");
    let rendered =
        ::aws_sigv4::sign::v4::calculate_signature(secret.as_bytes(), string_to_sign.as_bytes());
    let mac = ::hex::decode(rendered).expect("the crate renders the MAC in hex");
    ::aws_smithy_types::base64::encode(&mac)
}

/// One call of this API as a conforming client makes it: `parameters` signed for the
/// authority `addressed` sends the request to, and posted there with no `Authorization`
/// header — which is what a Signature Version 2 request is.
pub(crate) fn signed_query(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    addressed: Addressed,
    parameters: &[(&str, &str)],
) -> Answer {
    let fields = signed_fields(&addressed.host(), parameters);
    let borrowed: Vec<(&str, &str)> = fields
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    query(router, runtime, addressed, &borrowed)
}

/// Run `cases` on a thread with the stack assembling the whole router needs.
///
/// The body is handed to a non-generic inner driver as a trait object, so the thread and the
/// wait are compiled ONCE for this test target rather than once per calling suite: this target
/// links every service crate and its compiled code has to stay inside the link budget.
pub(crate) fn on_a_sized_thread(name: &'static str, cases: impl FnOnce() + Send + 'static) {
    fn driven(name: &'static str, cases: Box<dyn FnOnce() + Send + 'static>) {
        std::thread::Builder::new()
            .name(name.to_string())
            .stack_size(BOOT_STACK_SIZE)
            .spawn(cases)
            .expect("the sized thread spawns")
            .join()
            .expect("the suite runs to completion");
    }
    driven(name, Box::new(cases));
}
