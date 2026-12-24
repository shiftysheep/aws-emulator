// SPDX-License-Identifier: CC0-1.0

//! An SSE-KMS-only encryption member is refused without SSE-KMS, and the sentence states
//! which half of the request the caller has to change.
//!
//! The rule under test: three request members name something only SSE-KMS has — "this
//! parameter is allowed if and only if `SSEAlgorithm` is set to `aws:kms` or `aws:kms:dsse`"
//! (`ApplyServerSideEncryptionByDefault$KMSMasterKeyID`), the encryption context that "gets
//! passed on to Amazon Web Services KMS" (`PutObjectOutput$SSEKMSEncryptionContext`), and the
//! S3 Bucket Key that `BucketKeyEnabled` switches on. A write that names one of them without
//! SSE-KMS is refused HTTP 400 `InvalidArgument` with ONE sentence, whichever member asked for
//! it and whether the write named a non-SSE-KMS algorithm or named none at all — what the
//! caller has to do either way is make `x-amz-server-side-encryption` carry an SSE-KMS value,
//! which is what that sentence states: "Server Side Encryption with AWS KMS managed key
//! requires HTTP header x-amz-server-side-encryption : aws:kms" (recorded response). The
//! sentence states no value, so the `<ArgumentName>` / `<ArgumentValue>` pair beside it names
//! that header and the algorithm the request supplied for it, and a write that supplied none
//! names no value at all.
//!
//! The one of the three that carries no value of its own, the S3 Bucket Key, is SERVED beside
//! no algorithm at all: such a write asked for the encryption its bucket's default settles,
//! which may be an SSE-KMS one, so the member contradicts nothing (recorded behaviour, and the
//! rows below pin it).
//!
//! The rows differ along what the rule generalises over: which of the three KMS-only members
//! the request carries, which OPERATION carries it (`PutObject`, `CopyObject` and
//! `CreateMultipartUpload` all bind the same members), and whether an encryption header is
//! absent or names a non-KMS algorithm. The boundary rows are the combinations the rule
//! admits — a Bucket Key switched OFF, which asks for nothing KMS-only, and a non-KMS
//! algorithm by itself — which are served, so the refusal is about the rule and not about the
//! headers appearing at all.

use super::bucket_lifecycle::{router, send, send_bytes};
use super::object_and_tagging_roundtrip::{bucket, put_object, text};

/// The code S3 answers a parameter that is not valid for the request with.
const INVALID_ARGUMENT: &str = "InvalidArgument";

/// The sentence S3 states for every one of these combinations: fixed text in full, naming the
/// header the caller has to make carry an SSE-KMS value and the value it has to carry.
const NEEDS_THE_HEADER: &str = "Server Side Encryption with AWS KMS managed key requires HTTP \
                                header x-amz-server-side-encryption : aws:kms";

/// The request field that sentence is about, which the refusal's document names in its
/// `<ArgumentName>`.
const ENCRYPTION_ARGUMENT: &str = "x-amz-server-side-encryption";

/// The three members only SSE-KMS has, as the API names them on the wire, with a value each
/// that is well formed for the member — so what a row is refused for is the COMBINATION and
/// never the value. The context is "a Base64-encoded string holding a UTF-8 encoded JSON of
/// additional encryption context key-value pairs"
/// (`PutObjectRequest$SSEKMSEncryptionContext`); the value below is `{"tenant":"blue"}`.
const KMS_ONLY_MEMBERS: [(&str, &str); 3] = [
    (
        "x-amz-server-side-encryption-aws-kms-key-id",
        "alias/aws/s3",
    ),
    (
        "x-amz-server-side-encryption-context",
        "eyJ0ZW5hbnQiOiJibHVlIn0=",
    ),
    ("x-amz-server-side-encryption-bucket-key-enabled", "true"),
];

/// The one of those members that carries no value for S3 to encrypt with: a write naming it
/// beside NO algorithm has asked for nothing that contradicts the encryption its bucket settles,
/// so that one combination is served rather than refused.
const BUCKET_KEY_MEMBER: &str = "x-amz-server-side-encryption-bucket-key-enabled";

/// RULE: a KMS-only encryption member without SSE-KMS is refused `InvalidArgument`, with the
/// missing-header sentence when the write named no encryption header and the member sentence
/// when it named a non-KMS algorithm — on every write that binds those members.
#[tokio::test]
async fn a_kms_only_member_without_sse_kms_is_refused_for_what_is_missing() {
    let router = router();
    let name = "kms-only-members";
    bucket(&router, name).await;
    // The source a copy row reads, stored with no encryption member at all.
    let stored = put_object(&router, name, "source.txt", b"the stored bytes", &[]).await;
    assert_eq!(
        stored.status, 200,
        "the copy source must be stored first, got {} with body {:?}",
        stored.status,
        text(&stored)
    );

    for (member, value) in KMS_ONLY_MEMBERS {
        // How the write states its algorithm: a value that is not an SSE-KMS one, and — for
        // the members carrying a VALUE S3 would have to encrypt with, which are refused
        // without the header whatever the bucket's default is — no header at all. The Bucket
        // Key beside no algorithm is served, and is asserted below.
        let mut conditions: Vec<Option<&str>> = vec![Some("AES256")];
        if member != BUCKET_KEY_MEMBER {
            conditions.push(None);
        }
        for algorithm in conditions {
            let mut headers: Vec<(&str, &str)> = vec![(member, value)];
            if let Some(algorithm) = algorithm {
                headers.push(("x-amz-server-side-encryption", algorithm));
            }
            let case = format!("{member} with the algorithm {algorithm:?}");

            // `PutObject`.
            let written = put_object(&router, name, "written.txt", b"the bytes", &headers).await;
            assert_refused(&written, &case, "PutObject", algorithm);

            // `CopyObject` — the same members, on the write that reads another object's
            // bytes.
            let source = format!("/{name}/source.txt");
            let mut copy = headers.clone();
            copy.push(("x-amz-copy-source", source.as_str()));
            let copied = send_bytes(
                &router,
                "PUT",
                &format!("/{name}/copied.txt"),
                &copy,
                b"",
            )
            .await;
            assert_refused(&copied, &case, "CopyObject", algorithm);

            // `CreateMultipartUpload` — the initiation settles the encryption every part of
            // the upload is stored under, so it is judged by the same rule.
            let initiated = send(
                &router,
                "POST",
                &format!("/{name}/multipart.bin?uploads"),
                &headers,
                "",
            )
            .await;
            assert_refused(&initiated, &case, "CreateMultipartUpload", algorithm);
        }
    }

    // The boundaries of the rule, all served: an S3 Bucket Key asks for nothing that
    // contradicts the encryption the bucket settles — switched OFF it asks for nothing at all
    // ("setting this header to true causes Amazon S3 to use an S3 Bucket Key",
    // `PutObjectRequest$BucketKeyEnabled`), and switched ON beside no algorithm it qualifies
    // whatever that default is — and a non-KMS algorithm by itself names no KMS-only member to
    // disagree with.
    for (case, headers) in [
        (
            "an S3 Bucket Key switched off and no encryption header",
            vec![(BUCKET_KEY_MEMBER, "false")],
        ),
        (
            "an S3 Bucket Key switched on and no encryption header",
            vec![(BUCKET_KEY_MEMBER, "true")],
        ),
        (
            "a non-KMS algorithm with no KMS-only member",
            vec![("x-amz-server-side-encryption", "AES256")],
        ),
    ] {
        let written = put_object(&router, name, "admitted.txt", b"the bytes", &headers).await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: the rule admits it, expected HTTP 200, got {} with body {:?}",
            written.status,
            text(&written)
        );
    }

    // Refused before anything was written: neither refused key holds an object.
    for key in ["written.txt", "copied.txt"] {
        let read = super::object_and_tagging_roundtrip::get_object(&router, name, key, "", &[])
            .await;
        assert_eq!(
            read.status, 404,
            "case {key:?}: a refused write must store nothing, got HTTP {} with body {:?}",
            read.status,
            text(&read)
        );
    }
}

/// `answer` is the refusal the rule states: 400 `InvalidArgument` carrying the one published
/// sentence, the `<ArgumentName>` naming the encryption header and the `<ArgumentValue>`
/// carrying `algorithm` — the value the request supplied for that header, and no value at all
/// for a request that supplied none.
fn assert_refused(
    answer: &super::bucket_lifecycle::Answer,
    case: &str,
    operation: &str,
    algorithm: Option<&str>,
) {
    let message = NEEDS_THE_HEADER;
    assert_eq!(
        answer.element("ArgumentName").as_deref(),
        Some(ENCRYPTION_ARGUMENT),
        "case {case:?} on {operation}: the refusal names the header the caller must change, got \
         {:?}",
        answer.element("ArgumentName")
    );
    assert_eq!(
        answer.element("ArgumentValue").as_deref(),
        algorithm,
        "case {case:?} on {operation}: the refusal echoes the algorithm the request supplied, \
         got {:?}",
        answer.element("ArgumentValue")
    );
    assert_eq!(
        answer.status, 400,
        "case {case:?} on {operation}: expected HTTP 400, got {} with body {:?}",
        answer.status,
        text(answer)
    );
    assert_eq!(
        answer.error_code(),
        INVALID_ARGUMENT,
        "case {case:?} on {operation}: expected the error code {INVALID_ARGUMENT:?}, got {:?}",
        answer.error_code()
    );
    assert_eq!(
        answer.error_message(),
        message,
        "case {case:?} on {operation}: expected the message {message:?}, got {:?}",
        answer.error_message()
    );
}
