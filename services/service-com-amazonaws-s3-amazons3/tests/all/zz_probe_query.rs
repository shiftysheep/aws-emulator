// SPDX-License-Identifier: CC0-1.0

//! The one place the two SIGNED-LISTING suites beside this one put a request on the wire.
//!
//! [`super::signed_query_as_sent`] asserts WHICH string a signature of a query verifies
//! against, and [`super::signed_address_forms`] asserts that the address form a request reached
//! the endpoint in does not change it. Both need the same thing of this module: one `GET`,
//! addressed to a host, carrying a path and a query, signed with the key pair the emulator
//! published over a canonical request the CALLER states the canonical query of — which is what
//! lets one suite vary that string while the other varies the address.
//!
//! Nothing here asserts anything: each suite states its own rule.

use std::time::SystemTime;

use super::bucket_lifecycle::Answer;
use super::signature_refusal_wording::{
    amz_date_at, credential_scope, Emulator, SIGV4_ALGORITHM,
};

/// The Region the credential scope names, and the signing name S3 verifies under.
pub(crate) const REGION: &str = "us-east-1";
/// See [`REGION`].
pub(crate) const SIGNING_NAME: &str = "s3";

/// The header a request declares the digest of its payload in.
const CONTENT_SHA256: &str = "x-amz-content-sha256";

/// The hex SHA-256 of `bytes`, which is how SigV4 writes every digest it carries.
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    hex::encode(sha2::Sha256::digest(bytes))
}

/// The `Authorization` a request signing nothing carries, for the fixture calls a suite makes
/// with request authentication OFF.
pub(crate) fn unverified_authorization(access_key_id: &str) -> (String, String) {
    (
        "authorization".to_string(),
        format!(
            "{SIGV4_ALGORITHM} Credential={access_key_id}/20260101/{REGION}/{SIGNING_NAME}/\
             aws4_request, SignedHeaders=host, Signature=not-verified"
        ),
    )
}

/// `GET <host><path>?<sent_query>`, signed over a canonical request whose canonical query is
/// `canonical_query` — the string the SENDER states it signed, which is what each suite varies.
///
/// The three headers every row signs are the host it addressed, the digest of its (empty)
/// payload and the instant it signed at; the signature itself is computed with the SDK signer's
/// own key schedule, so what the emulator recomputes is what a client computed.
pub(crate) async fn signed_get(
    emulator: &Emulator,
    host: &str,
    path: &str,
    sent_query: &str,
    canonical_query: &str,
) -> Answer {
    let now = SystemTime::now();
    let amz_date = amz_date_at(now);
    let scope = credential_scope(&emulator.access_key_id, &amz_date);
    let digest = sha256_hex(b"");
    let signed_headers = "host;x-amz-content-sha256;x-amz-date";
    let canonical_headers =
        format!("host:{host}\n{CONTENT_SHA256}:{digest}\nx-amz-date:{amz_date}\n");
    let canonical_request = format!(
        "GET\n{path}\n{canonical_query}\n{canonical_headers}\n{signed_headers}\n{digest}"
    );
    let scoped: Vec<&str> = scope.split('/').skip(1).collect();
    let string_to_sign = format!(
        "{SIGV4_ALGORITHM}\n{amz_date}\n{}\n{}",
        scoped.join("/"),
        sha256_hex(canonical_request.as_bytes())
    );
    let key = aws_sigv4::sign::v4::generate_signing_key(
        &emulator.secret_access_key,
        now,
        REGION,
        SIGNING_NAME,
    );
    let signature = aws_sigv4::sign::v4::calculate_signature(key, string_to_sign.as_bytes());
    let headers: Vec<(String, String)> = vec![
        (
            "authorization".to_string(),
            format!(
                "{SIGV4_ALGORITHM} Credential={scope}, SignedHeaders={signed_headers}, \
                 Signature={signature}"
            ),
        ),
        (CONTENT_SHA256.to_string(), digest),
        ("x-amz-date".to_string(), amz_date),
    ];
    emulator
        .fetch(
            host,
            "GET",
            &format!("https://{host}{path}?{sent_query}"),
            &headers,
            b"",
        )
        .await
}
