// SPDX-License-Identifier: CC0-1.0

//! The wire harness the Cognito suites of this test target share, and nothing else.
//!
//! The suite that lived here — a user pool's groups putting their roles into the identity
//! token a sign-in issues, and an identity pool's `Token` role mapping resolving the vended
//! role from exactly those claims — needed only this crate's own four Cognito-federated
//! services (`cognito-idp`, `cognito-identity`, `iam`, `sts`), every one of them a dependency
//! of the Amazon Cognito Identity crate, so it was RELOCATED, in full and row for row, into
//! that crate's own test target as
//! `services/service-com-amazonaws-cognitoidentity-awscognitoidentityservice/tests/all/user_pool_group_role_mapping.rs`.
//! Nothing it asserted is unasserted now, and this crate's one integration-test target —
//! which links every service crate of the workspace and has to stay inside the link budget —
//! no longer compiles its rows.
//!
//! What stays is the harness below, because the sibling suites of this target that DO need
//! services from several crates read it from here rather than holding a second copy: the
//! dispatch helpers, the awsQuery and awsJson callers, the JWS claim reader, the
//! caller-identity and session-ARN helpers, and the constants they read. The role SEEDING
//! helpers went with the suite, because the relocated crate's own suites are the only readers
//! left for them.

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

/// Keep this at or above `boot_serve.rs`'s stack: the same assembly runs in the suites that
/// read it.
pub(crate) const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The Region every call through this harness is signed for, and so the Region the pools
/// live in.
pub(crate) const REGION: &str = "us-east-1";

/// The emulator's own address: an address, so the `Host` header names no service and the
/// unsigned legs carry their service name in `X-Amz-Target` alone.
pub(crate) const EMULATOR_HOST: &str = "127.0.0.1:9297";

/// The access key id every signed setup call carries.
pub(crate) const SETUP_KEY_ID: &str = "AKIDTEST";

/// The `RoleSessionName` every session an identity pool vends carries, as AWS publishes it
/// in the caller ARN of such a session.
pub(crate) const VENDED_ROLE_SESSION_NAME: &str = "CognitoIdentityCredentials";

/// The STS API version every `awsQuery` call to STS carries.
pub(crate) const STS_API_VERSION: &str = "2011-06-15";

/// The IAM API version every `awsQuery` call to IAM carries.
pub(crate) const IAM_API_VERSION: &str = "2010-05-08";

/// A password satisfying a default user pool's password policy.
pub(crate) const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// What one call answered.
pub(crate) struct Answer {
    pub(crate) status: u16,
    pub(crate) body: bytes::Bytes,
}

impl Answer {
    pub(crate) fn json(&self) -> Value {
        if self.body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&self.body).unwrap_or(Value::Null)
        }
    }

    pub(crate) fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
}

/// Dispatch one request, signed with `access_key_id` for `signing_name`, or unsigned when
/// `signing_name` is `None` — which is how an SDK sends an operation a client calls before
/// it holds any credential.
pub(crate) fn dispatch(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    signing_name: Option<(&str, &str)>,
    headers: &[(&str, &str)],
    body: bytes::Bytes,
) -> Answer {
    let host = match signing_name {
        Some((name, _)) => format!("{name}.{REGION}.amazonaws.com"),
        None => EMULATOR_HOST.to_string(),
    };
    let mut builder = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host.clone());
    if let Some((signing_name, access_key_id)) = signing_name {
        // The signature is never checked: this router runs with authentication off. What
        // the scope carries is the key id and the Region a handler reads.
        builder = builder.header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential={access_key_id}/20260101/{REGION}/{signing_name}/aws4_request, \
                 SignedHeaders=host, Signature=not-verified"
            ),
        );
    }
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = builder.body(body).expect("a well-formed request");
    let response = runtime.block_on(router.dispatch(request));
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        body,
    }
}

/// One awsJson1_1 call to `target`, signed for `signing_name` with [`SETUP_KEY_ID`] or
/// unsigned.
pub(crate) fn rpc(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    signing_name: Option<&str>,
    target: &str,
    body: &Value,
) -> Answer {
    dispatch(
        router,
        runtime,
        signing_name.map(|name| (name, SETUP_KEY_ID)),
        &[
            ("content-type", "application/x-amz-json-1.1"),
            ("x-amz-target", target),
        ],
        bytes::Bytes::from(body.to_string()),
    )
}

/// One awsJson1_1 call that must be served.
pub(crate) fn ok(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    signing_name: Option<&str>,
    target: &str,
    body: &Value,
) -> Value {
    let answered = rpc(router, runtime, signing_name, target, body);
    assert_eq!(
        answered.status,
        200,
        "{target} must be served, got {} with {:?}",
        answered.status,
        answered.text()
    );
    answered.json()
}

/// One awsQuery call, which is how IAM and STS are called, signed with `access_key_id`.
pub(crate) fn query(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    signing_name: &str,
    access_key_id: &str,
    body: String,
) -> Answer {
    dispatch(
        router,
        runtime,
        Some((signing_name, access_key_id)),
        &[("content-type", "application/x-www-form-urlencoded")],
        bytes::Bytes::from(body),
    )
}

/// The text of the first `<name>…</name>` element of an XML body.
pub(crate) fn xml_element(body: &str, name: &str) -> String {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = body
        .find(&open)
        .unwrap_or_else(|| panic!("no <{name}> in {body}"))
        + open.len();
    let end = body[start..]
        .find(&close)
        .unwrap_or_else(|| panic!("no </{name}> in {body}"))
        + start;
    body[start..end].to_string()
}

/// A base64url JWS segment's bytes (RFC 7515 §2).
pub(crate) fn decode_base64url(segment: &str) -> Vec<u8> {
    let mut standard = segment.replace('-', "+").replace('_', "/");
    while !standard.len().is_multiple_of(4) {
        standard.push('=');
    }
    aws_smithy_types::base64::decode(&standard)
        .unwrap_or_else(|error| panic!("{segment:?} must be base64url ({error})"))
}

/// The claim set of a compact-serialized JWS.
pub(crate) fn claims_of(token: &str) -> Value {
    let segments: Vec<&str> = token.split('.').collect();
    assert_eq!(
        segments.len(),
        3,
        "a JWS compact serialization has three segments, got {token}"
    );
    serde_json::from_slice(&decode_base64url(segments[1]))
        .unwrap_or_else(|error| panic!("the claims must be JSON ({error}): {token}"))
}

/// `sts:GetCallerIdentity` under `access_key_id`, answering the caller ARN.
pub(crate) fn caller_arn(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    access_key_id: &str,
) -> String {
    let answered = query(
        router,
        runtime,
        "sts",
        access_key_id,
        format!("Action=GetCallerIdentity&Version={STS_API_VERSION}"),
    );
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: GetCallerIdentity under the vended credential must answer 200, got \
         {} with {:?}",
        answered.status,
        answered.text()
    );
    xml_element(&answered.text(), "Arn")
}

/// The assumed-role ARN a session of `role_name` speaks for.
pub(crate) fn session_arn(role_name: &str) -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/{role_name}/{VENDED_ROLE_SESSION_NAME}",
        engine::emulator_account_id()
    )
}
