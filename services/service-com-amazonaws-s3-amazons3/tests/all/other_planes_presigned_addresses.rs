// SPDX-License-Identifier: CC0-1.0

//! A presigned address ANOTHER data plane of this emulator published is not this store's,
//! even though its credential scope names this store.
//!
//! The rule under test: a presigned object address states the signing name of the service that
//! SERVES the object — `s3`, for every address a client follows as an S3 presigned URL — so
//! the routing key the front door resolves for a fetch of one is this store's whatever plane
//! published it. What tells the two apart is the ADDRESS: this emulator serves its own data
//! planes under a reserved first path segment
//! (`service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE`), which no bucket of any
//! account is reached under, so a presigned address under it belongs to the plane that
//! namespace names and this service declines it. Claiming it would leave two claimants for one
//! address, which the router answers `500 AmbiguousService` for — and no document at the end
//! of a URL the publishing service announced.
//!
//! A request this service declines has NO claimant on the one-service router this suite
//! mounts, which the router answers `UnknownService` for; every row that stays this service's
//! is asserted to be answered by this service instead — its own error code, in its own
//! `<Error>` document — rather than by the absence of a routing refusal.
//!
//! The rows differ along what the rule generalises over: WHICH plane the namespace segment
//! names, how deep the address reaches under it, whether the address carries a receipt of its
//! own beside the six signing fields, the HOST the fetch is addressed to (this store's own
//! endpoint, and the loopback address a client of this emulator reaches it at), and WHERE the
//! credential travels — the query string (a presigned address), an `Authorization` header (an
//! API call, which this rule leaves alone) and nowhere at all (an anonymous read, already
//! declined under that namespace).

use service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE;
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, Answer};
use super::object_and_tagging_roundtrip::bucket;

/// The signing algorithm a presigned address names in `X-Amz-Algorithm`.
const SIGV4_ALGORITHM: &str = "AWS4-HMAC-SHA256";

/// The code the router answers when NO service claimed a request: what a declined address
/// earns on the one-service router this suite mounts.
const UNCLAIMED_CODE: &str = "UnknownService";

/// This store's own endpoint host, whose first label names this service.
const ENDPOINT_HOST: &str = "s3.us-east-1.amazonaws.com";

/// The address a client on the machine this emulator runs on reaches it at, which names no
/// service at all — so such a request routes on what it presents and on its address alone.
const LOOPBACK_HOST: &str = "127.0.0.1";

/// How the credential of one row travels.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Credential {
    /// In the query string, the form a presigned address carries it in.
    PresignedQuery,
    /// In an `Authorization` header, the form an API call carries it in.
    Header,
    /// Nowhere: an anonymous request.
    None,
}

/// The six query-string-authentication fields a presigned address carries, scoped for this
/// store, with the scope separators percent-encoded the way a signer writes them.
fn presigned_query() -> String {
    let scope = "emulator-test-key/20260101/us-east-1/s3/aws4_request".replace('/', "%2F");
    format!(
        "X-Amz-Algorithm={SIGV4_ALGORITHM}&X-Amz-Credential={scope}\
         &X-Amz-Date=20260101T000000Z&X-Amz-Expires=899&X-Amz-SignedHeaders=host\
         &X-Amz-Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// The `Authorization` header an API call of this store carries. Neither the key id nor the
/// signature is a credential: this harness's router has request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=emulator-test-key/20260101/us-east-1/s3/aws4_request, \
     SignedHeaders=host, Signature=not-verified";

/// Dispatch one `GET` of `path` to `host`, with the credential travelling where `credential`
/// says.
async fn fetch(
    router: &MultiServiceRouter,
    host: &str,
    path: &str,
    credential: Credential,
) -> Answer {
    let uri = match credential {
        Credential::PresignedQuery => {
            let separator = if path.contains('?') { '&' } else { '?' };
            format!("https://{host}{path}{separator}{}", presigned_query())
        }
        _ => format!("https://{host}{path}"),
    };
    let mut builder = http::Request::builder()
        .method("GET")
        .uri(uri)
        .header("host", host);
    if credential == Credential::Header {
        builder = builder.header("authorization", AUTHORIZATION);
    }
    let request = builder
        .body(bytes::Bytes::new())
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

#[tokio::test]
async fn a_presigned_address_under_the_reserved_namespace_is_not_this_stores() {
    let router = router();
    // A bucket this store HOLDS, so the rows that stay this service's are answered about a
    // bucket rather than about a name.
    bucket(&router, "presigned-claim-held").await;

    let namespace = EMULATOR_PATH_NAMESPACE;
    let document =
        format!("/{namespace}/artifact/report/download/report/report-0123456789abcdef/v1/soc-2.pdf");
    // (case, host, path, where the credential travels, whether this service answers it)
    let rows: Vec<(String, &str, String, Credential, bool)> = vec![
        (
            "a presigned document address of the artifact plane".to_string(),
            ENDPOINT_HOST,
            document.clone(),
            Credential::PresignedQuery,
            false,
        ),
        (
            "the same address on the loopback endpoint, carrying the plane's own receipt"
                .to_string(),
            LOOPBACK_HOST,
            format!("{document}?termToken=a-term-grant"),
            Credential::PresignedQuery,
            false,
        ),
        (
            "a presigned address of another plane entirely".to_string(),
            ENDPOINT_HOST,
            format!("/{namespace}/lex/export/archive.zip"),
            Credential::PresignedQuery,
            false,
        ),
        (
            "a presigned address one segment under the namespace".to_string(),
            ENDPOINT_HOST,
            format!("/{namespace}/artifact"),
            Credential::PresignedQuery,
            false,
        ),
        (
            "a presigned object address of this store".to_string(),
            ENDPOINT_HOST,
            "/presigned-claim-held/reports/absent.json".to_string(),
            Credential::PresignedQuery,
            true,
        ),
        (
            "a presigned object address of a bucket nothing holds".to_string(),
            ENDPOINT_HOST,
            "/presigned-claim-absent/reports/absent.json".to_string(),
            Credential::PresignedQuery,
            true,
        ),
        (
            "an API call under the reserved namespace, signed in a header".to_string(),
            ENDPOINT_HOST,
            format!("/{namespace}/artifact/report/download"),
            Credential::Header,
            true,
        ),
        (
            "an anonymous read under the reserved namespace".to_string(),
            LOOPBACK_HOST,
            format!("/{namespace}/artifact/report/download"),
            Credential::None,
            false,
        ),
    ];

    for (case, host, path, credential, answered_here) in rows {
        let answer = fetch(&router, host, &path, credential).await;
        let code = answer.error_code();
        if answered_here {
            assert_ne!(
                code, UNCLAIMED_CODE,
                "case {case:?}: this service answers {path:?}, got {} with {:?}",
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
        } else {
            assert_eq!(
                code, UNCLAIMED_CODE,
                "case {case:?}: expected no claimant for {path:?}, got {} with {:?}",
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
        }
    }
}
